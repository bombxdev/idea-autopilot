//! Which AI drew a picture with code and what its turn cost, read back from the agent's own log when the app did
//! not see it live (ISSUE-212): Mistral Vibe keeps one session per chat message (journal with a usage block per
//! model call, the model in the session's runtime state); Claude Code keeps a transcript per chat (usage and model on
//! every answer). Codex chats are counted live (codex_chat.rs); Gemini, OpenCode and the bot's runs are not read here.
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One chat turn that made pictures.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    /// tells turns apart: the pictures of one turn share its tokens
    pub key: String,
    /// "Mistral_MrTeam · GLM-5.3 (Mistral Hosted)"-like, ready to show
    pub model: String,
    /// input + output + cache read + cache write of the whole turn
    pub tokens: i64,
    /// the turn is over (its numbers will not grow)
    pub done: bool,
}

fn ts(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp())
}

fn same_dir(a: &str, b: &Path) -> bool {
    let n = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    n(a) == n(&b.to_string_lossy())
}

fn account_homes(root: &Path) -> Vec<(String, PathBuf)> {
    std::fs::read_dir(root.join("data").join("accounts"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.file_name().to_string_lossy().to_string(), e.path()))
        .collect()
}

/// The display name of a Vibe model from the home's config.toml (`[[models]]` blocks with name / alias / display_name).
pub fn vibe_model_name(config: &str, model: &str) -> String {
    for block in config.split("[[models]]").skip(1) {
        let val = |k: &str| {
            block.lines().find_map(|l| {
                let (key, v) = l.split_once('=')?;
                (key.trim() == k).then(|| v.trim().trim_matches('"').to_string())
            })
        };
        if val("name").as_deref() == Some(model) || val("alias").as_deref() == Some(model) {
            if let Some(d) = val("display_name").filter(|d| !d.is_empty()) {
                return d;
            }
        }
    }
    model.to_string()
}

/// The model a Vibe session ran on: `active_model` of its newest generation.
fn vibe_active_model(session: &Path) -> Option<String> {
    let mut gens: Vec<PathBuf> = std::fs::read_dir(session.join("generations")).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    gens.sort();
    gens.iter().rev().find_map(|g| {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(g.join("runtime-state.json")).ok()?).ok()?;
        let m = v["session_metadata"]["active_model"].as_str().or(v["active_model"].as_str()).unwrap_or("").to_string();
        (!m.is_empty()).then_some(m)
    })
}

fn vibe(root: &Path, idea_dir: &Path, at: i64, now: i64) -> Option<Turn> {
    let mut homes = account_homes(root);
    if let Some(h) = dirs::home_dir() {
        homes.push(("Mistral Vibe".into(), h.join(".vibe")));
    }
    for (account, home) in homes {
        let Ok(rd) = std::fs::read_dir(home.join("logs").join("session").join("unified")) else { continue };
        for e in rd.flatten() {
            let session = e.path();
            let Some(meta) = std::fs::read_to_string(session.join("meta.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) else { continue };
            if !meta["environment"]["working_directory"].as_str().is_some_and(|d| same_dir(d, idea_dir)) {
                continue;
            }
            let Some(start) = meta["start_time"].as_str().and_then(ts) else { continue };
            let end = meta["end_time"].as_str().and_then(ts);
            if at < start - 5 || at > end.unwrap_or(now) + 5 {
                continue;
            }
            let mut journals = Vec::new();
            if let Ok(jd) = std::fs::read_dir(session.join("journal")) {
                journals.extend(jd.flatten().map(|j| j.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")));
            }
            let text: String = journals.iter().filter_map(|j| std::fs::read_to_string(j).ok()).collect::<Vec<_>>().join("\n");
            let tokens = crate::log_tokens::vibe_total(&text).map(|t| t.iter().sum()).unwrap_or(0);
            let config = std::fs::read_to_string(home.join("config.toml")).unwrap_or_default();
            let model = vibe_active_model(&session).map(|m| vibe_model_name(&config, &m)).unwrap_or_else(|| "Mistral Vibe".into());
            return Some(Turn {
                key: format!("vibe:{}", session.display()),
                model: format!("{account} · {model}"),
                tokens,
                done: end.is_some_and(|e| e < now - 30),
            });
        }
    }
    None
}

/// A Claude Code transcript of the chat for this idea: the owner's prompts and every answer's usage and model.
/// Returns the turn holding `at` (from the owner's last prompt before it to the next one).
pub fn claude_turn(text: &str, at: i64, now: i64) -> Option<(i64, String, i64, bool)> {
    let mut prompts: Vec<i64> = Vec::new();
    let mut answers: HashMap<String, (i64, String, i64)> = HashMap::new();
    let mut last = 0;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let Some(t) = v["timestamp"].as_str().and_then(ts) else { continue };
        last = last.max(t);
        let m = &v["message"];
        if v["type"] == "user" {
            // the owner's own words (a string, or text parts) — not a tool result handed back to the model
            let own = m["content"].is_string() || m["content"].as_array().is_some_and(|a| a.iter().any(|p| p["type"] == "text"));
            if own && v["isMeta"] != true {
                prompts.push(t);
            }
            continue;
        }
        let (Some(id), true) = (m["id"].as_str(), m["usage"].is_object()) else { continue };
        let model = m["model"].as_str().unwrap_or("").to_string();
        if model == "<synthetic>" {
            continue;
        }
        let u = &m["usage"];
        let g = |k: &str| u[k].as_i64().unwrap_or(0);
        let sum = g("input_tokens") + g("output_tokens") + g("cache_read_input_tokens") + g("cache_creation_input_tokens");
        answers.insert(id.to_string(), (t, model, sum));
    }
    let start = prompts.iter().copied().filter(|p| *p <= at).max()?;
    let next = prompts.iter().copied().filter(|p| *p > at).min();
    let inside = |t: i64| t >= start && next.is_none_or(|n| t < n);
    let mut tokens = 0;
    let mut model = (0i64, String::new());
    for (t, m, s) in answers.values() {
        if inside(*t) {
            tokens += s;
            if *t >= model.0 && !m.is_empty() {
                model = (*t, m.clone());
            }
        }
    }
    let done = next.is_some() || last < now - 120;
    Some((start, model.1, tokens, done))
}

fn claude(root: &Path, idea_id: i64, at: i64, now: i64, label: &dyn Fn(&str, &str) -> String) -> Option<Turn> {
    let project = crate::activity::encode_path(root);
    let mut homes = account_homes(root);
    if let Some(h) = dirs::home_dir() {
        homes.push((String::new(), h.join(".claude")));
    }
    let mark = format!("remote session for idea #{idea_id}:");
    let since = std::time::UNIX_EPOCH + std::time::Duration::from_secs((at - 60).max(0) as u64);
    for (account, home) in homes {
        let Ok(rd) = std::fs::read_dir(home.join("projects").join(&project)) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x == "jsonl") || std::fs::metadata(&p).and_then(|m| m.modified()).is_ok_and(|m| m < since) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            // the chat's own SessionStart hook names the idea (like chat_usage.rs): another transcript that merely
            // quotes the brief (a coding session reading SESSION.md) is not this chat
            if !text.lines().take(60).any(|l| l.contains("SessionStart") && l.contains(&mark)) {
                continue;
            }
            if let Some((start, model, tokens, done)) = claude_turn(&text, at, now) {
                return Some(Turn { key: format!("claude:{}:{start}", p.display()), model: label(&account, &model), tokens, done });
            }
        }
    }
    None
}

/// The chat turn that drew a picture at `at` in this idea's folder, from whichever agent's log holds it.
pub fn turn_at(root: &Path, idea_id: i64, idea_dir: &Path, at: i64, label: &dyn Fn(&str, &str) -> String) -> Option<Turn> {
    let now = crate::db::now();
    vibe(root, idea_dir, at, now).or_else(|| claude(root, idea_id, at, now, label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vibe_model_gets_its_display_name() {
        let cfg = "[[models]]\nname = \"mistral-large-4-0\"\nalias = \"mistral-large-4-0-3\"\ndisplay_name = \"Mistral Large 4\"\n\n[[models]]\nname = \"zai-glm-5-3\"\nalias = \"glm-5-3\"\ndisplay_name = \"GLM-5.3 (Mistral Hosted)\"\n";
        assert_eq!(vibe_model_name(cfg, "glm-5-3"), "GLM-5.3 (Mistral Hosted)");
        assert_eq!(vibe_model_name(cfg, "mistral-large-4-0-3"), "Mistral Large 4");
        assert_eq!(vibe_model_name(cfg, "other"), "other");
    }

    #[test]
    fn a_claude_turn_runs_from_the_owners_prompt_to_the_next() {
        let t = r#"{"type":"user","timestamp":"2026-11-29T09:44:53Z","message":{"role":"user","content":"by age group"}}
{"type":"assistant","timestamp":"2026-11-29T09:45:10Z","message":{"id":"a1","model":"claude-opus-5-5","usage":{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":100,"cache_creation_input_tokens":0}}}
{"type":"user","timestamp":"2026-11-29T09:45:11Z","message":{"role":"user","content":[{"type":"tool_result","content":"ok"}]}}
{"type":"assistant","timestamp":"2026-11-29T09:47:00Z","message":{"id":"a2","model":"claude-opus-5-5","usage":{"input_tokens":1,"output_tokens":4,"cache_read_input_tokens":200,"cache_creation_input_tokens":10}}}
{"type":"user","timestamp":"2026-11-29T10:00:00Z","message":{"role":"user","content":"something else"}}
{"type":"assistant","timestamp":"2026-11-29T10:00:30Z","message":{"id":"a3","model":"claude-opus-5-5","usage":{"input_tokens":1,"output_tokens":1,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#;
        let at = ts("2026-11-29T09:47:30Z").unwrap();
        let (start, model, tokens, done) = claude_turn(t, at, at + 10).unwrap();
        assert_eq!(start, ts("2026-11-29T09:44:53Z").unwrap());
        assert_eq!(model, "claude-opus-5-5");
        assert_eq!(tokens, 115 + 215);
        assert!(done);
    }
}
