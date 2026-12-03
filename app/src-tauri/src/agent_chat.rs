//! Chatting inside the app with the other AIs (Gemini CLI, OpenCode, Mistral Vibe) — "สั่ง AI แก้ / ทำต่อ".
//!
//! Like codex_chat.rs, but these CLIs have no common way to continue a conversation, so every message is one headless run
//! in the idea's folder (the same command line the bot uses, see providers::build) and the conversation so far is written
//! into the prompt from `logs/agent-chat.md`. Their output lines become the live feed, a message sent while a run is
//! going waits for its turn, and the session looks like any other open session (the bot leaves the idea alone, the
//! Sessions page lists it, it can be closed).
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, LazyLock};
use tauri::{AppHandle, Manager};

use crate::remote::ChatAi;
use crate::state::AppState;
use crate::{db, workspace};

/// A turn is stopped only when the agent has said nothing for this long (stuck) — it used to be stopped after 30
/// minutes whatever it was doing, so a long build was killed mid-way while it was busy (ISSUE-255)
const QUIET_SECS: u64 = 20 * 60;
/// …or after this long in all (a turn that never ends)
const TURN_MAX_SECS: u64 = 3 * 60 * 60;
/// a stopped turn carries on by itself this many times per message of the owner, then waits for the owner
const AUTO_CARRY_MAX: u8 = 2;
/// how much of the earlier conversation goes back into the prompt
const HISTORY_CHARS: usize = 7000;
const REPLY_KEEP: usize = 2500;

/// Never wait for the owner inside a reply: what the owner writes reaches you only after the reply ends, so a step that
/// waits for their answer waits forever (a sign-up tool waited 4 hours for a reply typed in this chat — ISSUE-068).
pub const WAIT_RULE: &str = "\nWhen you need something from the owner (an answer, a choice, a code, a human check on a website): do NOT wait for it inside this reply (no loop or timer waiting for an answer: the owner's messages reach you only after your reply ends). Ask with the app's question command (`ia question <idea id> \"question\" \"option 1|option 2\"`: it goes to the owner's phone as a tap-to-answer question), say so in your reply, and END the reply. The answer comes back to you as the next message.\n";

/// Every turn (a headless AI may not open SESSION.md): build on what the conversation settled — Gemini drew the
/// age chart from 2567 figures right after the chat had moved to 2568 (#41, ISSUE-210).
pub const KEEP_RULE: &str = "Keep what this conversation already settled (data year and source, units, style, names) and build the new request on it. If what you find does not match (only an older year exists), say so plainly and ask before using it. Not sure which way the owner means: ask as above; if no answer comes within 30 seconds the app tells you to pick the way that best fits the owner's latest messages before this one.\n";

/// The AIs this chat can drive.
pub const KINDS: [&str; 3] = ["gemini", "opencode", "mistral"];

#[derive(Default)]
struct Chat {
    agent: String,
    queue: VecDeque<(String, ChatAi)>,
    running: bool,
    child: Option<Arc<Mutex<Child>>>,
    stopped: bool,
    /// when the reply now running started (0 = none)
    since: i64,
    /// the AI the owner's last message chose (an answer to the AI's question goes the same way)
    last_ai: ChatAi,
    /// the owner cut in: the running reply was stopped on purpose, go on with the next message
    cut: bool,
    /// the account the last turn ran with (a later "อัตโนมัติ" message keeps it, ISSUE-199)
    last_account: String,
    /// how many times the current message was carried on by itself after a stop (ISSUE-255)
    auto: u8,
}

static CHATS: LazyLock<Mutex<HashMap<i64, Chat>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Is a chat of this kind open for this idea?
pub fn active(app: &AppHandle, id: i64) -> bool {
    CHATS.lock().contains_key(&id) && app.state::<AppState>().rt.lock().sessions.contains_key(&id)
}

pub fn last_ai(id: i64) -> ChatAi {
    CHATS.lock().get(&id).map(|c| c.last_ai.clone()).unwrap_or_default()
}

/// A reply is running: (since when, messages waiting behind it).
pub fn busy(id: i64) -> Option<(i64, usize)> {
    CHATS.lock().get(&id).filter(|c| c.child.is_some() && c.since > 0).map(|c| (c.since, c.queue.len()))
}

/// The owner cuts in: stop the reply that is running (and everything it started), keep the waiting messages, which
/// then go at once. Returns false when nothing was running (ISSUE-068).
pub fn cut_in(id: i64) -> bool {
    let child = {
        let mut m = CHATS.lock();
        let Some(c) = m.get_mut(&id) else { return false };
        let Some(ch) = c.child.clone() else { return false };
        c.cut = true;
        ch
    };
    kill(&child);
    true
}

/// Stop an agent and everything it started: killing only the launcher (vibe.cmd, a Python shim) left its children
/// holding the output open, so a reply "stopped" after 30 minutes ran on for hours (ISSUE-068).
fn kill(child: &Arc<Mutex<Child>>) {
    let mut c = child.lock();
    crate::runner::kill_tree(c.id());
    let _ = c.kill();
}

pub fn agent_of(id: i64) -> Option<String> {
    CHATS.lock().get(&id).map(|c| c.agent.clone())
}

fn label(agent: &str) -> &'static str {
    match agent {
        "gemini" => "Gemini",
        "opencode" => "OpenCode",
        "mistral" => "Mistral Vibe",
        _ => "AI",
    }
}

fn short(s: &str, n: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > n {
        format!("{}…", flat.chars().take(n).collect::<String>())
    } else {
        flat
    }
}

fn feed(app: &AppHandle, id: i64, text: String, status: Option<&str>) {
    crate::remote::push_feed_pub(app, id, text, status);
}

fn history_path(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("logs").join("agent-chat.md")
}

/// The tail of the conversation so far (whole entries only, newest last).
fn history(dir: &std::path::Path) -> String {
    let raw = std::fs::read_to_string(history_path(dir)).unwrap_or_default();
    if raw.chars().count() <= HISTORY_CHARS {
        return raw;
    }
    let skip = raw.chars().count() - HISTORY_CHARS;
    let cut: String = raw.chars().skip(skip).collect();
    // start at the next entry boundary so a half entry is not shown
    match cut.find("\n## ") {
        Some(i) => cut[i + 1..].to_string(),
        None => cut,
    }
}

fn remember(dir: &std::path::Path, who: &str, text: &str) {
    let p = history_path(dir);
    let _ = std::fs::create_dir_all(p.parent().unwrap_or(dir));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "\n## {who}\n{}", text.trim());
    }
}

/// The prompt of one turn: where to read the rules, what was said before, what the owner says now.
fn build_prompt(id: i64, title: &str, past: &str, text: &str) -> String {
    let mut p = format!("Idea #{id}: {title}\nRead SESSION.md in this folder first (how this chat works), then AGENTS.md (rules and context of this idea), then MEDIA.md when it exists (how this idea's picture or video is made — follow it).\n");
    if !past.trim().is_empty() {
        p.push_str("\nThe conversation so far (oldest first):\n");
        p.push_str(past.trim());
        p.push('\n');
    }
    p.push_str("\nNow do what the owner asks. Answer briefly in the owner's language, then say what you changed.\n");
    p.push_str(WAIT_RULE);
    p.push_str(KEEP_RULE);
    p.push_str("\nOwner: ");
    p.push_str(text);
    p.push('\n');
    p
}

/// Send a message to this AI for the idea (opens the chat the first time).
pub fn ask(app: &AppHandle, id: i64, agent: &str, text: &str, ai: &ChatAi) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("พิมพ์สิ่งที่อยากให้ AI ทำก่อน".into());
    }
    if !KINDS.contains(&agent) {
        return Err(format!("ยังไม่รองรับแชตกับ {agent} ในแอป"));
    }
    if !crate::providers::installed(agent) {
        return Err(format!("ไม่พบ {} ในเครื่องนี้ — กด “ติดตั้ง CLI” ที่ตั้งค่า → บัญชี AI", label(agent)));
    }
    let st = app.state::<AppState>();
    let idea = db::get_idea(&st.db.lock(), id).map_err(|e| e.to_string())?;
    if idea.status == "archived" || idea.status == "deleted" {
        return Err("ไอเดียนี้ถูกเก็บ (archive) แล้ว — กู้คืนก่อนถึงจะคุยต่อได้".into());
    }
    let dir = workspace::idea_dir(&st.ws, &idea.slug);
    if !dir.is_dir() {
        return Err("ไม่พบโฟลเดอร์ของไอเดีย".into());
    }
    let open = st.rt.lock().sessions.contains_key(&id);
    if open {
        match CHATS.lock().get(&id) {
            None => return Err("session นี้เปิดกับ AI ตัวอื่นอยู่ — กด “ปิด session” ก่อน แล้วค่อยส่งใหม่".into()),
            Some(c) if c.agent != agent => {
                return Err(format!("session นี้เปิดกับ {} อยู่ — กด “ปิด session” ก่อน แล้วค่อยส่งให้ {}", label(&c.agent), label(agent)));
            }
            _ => {}
        }
    } else {
        let lang = crate::lang::name(&crate::scheduler::idea_lang(&st, &idea));
        let _ = std::fs::write(dir.join("SESSION.md"), crate::remote::session_brief(id, &idea.title, &dir, lang));
        // the owner takes over: stop the bot if it is working on this idea right now
        if st.rt.lock().current.as_ref().map(|c| c.idea_id) == Some(id) {
            if let Some(c) = st.rt.lock().cancel.clone() {
                c.notify_one();
            }
        }
        st.rt.lock().sessions.insert(
            id,
            crate::remote::RemoteInfo {
                idea_id: id,
                name: format!("Idea#{id} · {}", label(agent)),
                status: "idle".into(),
                started: db::now(),
                sid: agent.to_string(),
                ai: crate::remote::ai_label(&st.db.lock(), &ai.account, label(agent), agent, None, &ai.model),
                agent: agent.to_string(),
                ..Default::default()
            },
        );
        db::log_event(&st.db.lock(), "remote", Some(id), &format!("เปิดแชตกับ {}", label(agent)));
    }
    feed(app, id, format!("🙋 คุณ: {}", short(&crate::remote::shown(text), 400)), None);
    crate::rounds::full_prompt(&app.state::<AppState>().db.lock(), id, &crate::remote::shown(text));
    let start_worker = {
        let mut m = CHATS.lock();
        let c = m.entry(id).or_default();
        c.agent = agent.to_string();
        c.stopped = false;
        c.auto = 0;
        c.queue.push_back((text.to_string(), ai.clone()));
        c.last_ai = ai.clone();
        crate::remote::remember_chat_account(&app.state::<AppState>(), id, &ai.account);
        let go = !c.running;
        c.running = true;
        go
    };
    if start_worker {
        let app2 = app.clone();
        std::thread::spawn(move || worker(&app2, id));
    } else {
        feed(app, id, format!("📨 รับคำสั่งแล้ว จะส่งให้ {} ต่อจากรอบที่กำลังทำ", label(agent)), None);
    }
    Ok(())
}

/// The message that carries a stopped turn on: what happened, then the owner's message again (the agent starts a new
/// process each turn, so it needs the task restated; it reads the chat history and the folder for what is done).
fn carry_on_text(text: &str, why: &str) -> String {
    let what = if why == "quiet" {
        "Your last turn printed nothing for 20 minutes, so it was stopped as stuck (a command that never returned, or a wait on a background process)."
    } else {
        "Your last turn ran for 3 hours, so it was stopped to take a breath."
    };
    // a carry-on of a carry-on keeps only the owner's own words
    let owner = text.split(CARRY_SPLIT).last().unwrap_or(text).trim();
    format!("{what} Carry on with the same task from where you stopped: first check what is already done (the files, PROGRESS.md, logs/agent-chat.md), then go on — do not start over, and do not wait on a background process without a time limit.{CARRY_SPLIT}{owner}")
}

const CARRY_SPLIT: &str = "\n\nThe task (the owner's message) was:\n";

fn worker(app: &AppHandle, id: i64) {
    loop {
        let next = {
            let mut m = CHATS.lock();
            let Some(c) = m.get_mut(&id) else { return };
            match c.queue.pop_front() {
                Some(x) if !c.stopped => Some((x, c.agent.clone())),
                _ => {
                    c.running = false;
                    None
                }
            }
        };
        let Some(((text, ai), agent)) = next else { break };
        // a failed turn is tried again, then handed to a backup (ISSUE-197; a limit goes to the backup at once, ISSUE-176)
        let mut attempt = 1;
        while let Err(e) = turn(app, id, &agent, &text, &ai) {
            feed(app, id, format!("⚠️ {e}"), Some("idle"));
            let stopped = CHATS.lock().get(&id).is_none_or(|c| c.stopped);
            match crate::remote::after_failed_turn(app, id, &text, &ai, &e, attempt, stopped) {
                crate::remote::AfterFail::Retry => attempt += 1,
                crate::remote::AfterFail::Handed => return,
                crate::remote::AfterFail::Stop => break,
            }
        }
    }
    feed(app, id, String::new(), Some("idle"));
}

fn turn(app: &AppHandle, id: i64, agent: &str, text: &str, ai: &ChatAi) -> Result<(), String> {
    let st = app.state::<AppState>();
    let idea = db::get_idea(&st.db.lock(), id).map_err(|e| e.to_string())?;
    let dir = workspace::idea_dir(&st.ws, &idea.slug);
    let want = ai.resolved(&st.db.lock(), id);
    // an account of another kind (the idea's own setting, say) is not this agent's login: use the agent's default
    let mut account = if want.account.is_empty() { None } else { crate::accounts::find(&st.db.lock(), &want.account).filter(|a| a.kind == agent) };
    // no account of this kind named ("อัตโนมัติ" in a chat already open with Mistral): it ran with no key and no
    // VIBE_HOME, so Vibe fell back to the Windows keyring and died "Reading API keys from the system keyring" (exit 1,
    // #41). Use the account this chat last ran with, else the first one of this kind (ISSUE-199)
    if account.is_none() {
        let last = CHATS.lock().get(&id).map(|c| c.last_account.clone()).unwrap_or_default();
        let c = st.db.lock();
        let all: Vec<_> = crate::accounts::usable(&c).into_iter().filter(|a| a.kind == agent).collect();
        account = all.iter().find(|a| a.id == last).or_else(|| all.first()).cloned();
    }
    if let Some(a) = &account {
        if let Some(c) = CHATS.lock().get_mut(&id) {
            c.last_account = a.id.clone();
        }
    }
    let account_id = account.as_ref().map(|a| a.id.clone()).unwrap_or_default();
    let model = match &account {
        Some(a) => {
            let checks = crate::model_check::all(&st.db.lock());
            crate::acct_models::fit(a, &st.root, &want.model, &checks).0
        }
        None => String::new(),
    };

    crate::media::write_chat_brief(&st, &idea, &dir);
    let prompt = build_prompt(id, &idea.title, &history(&dir), text);
    // agents that take a file name read the prompt from logs/prompt.md; the others get it on stdin
    let _ = std::fs::create_dir_all(dir.join("logs"));
    let prompt_file = dir.join("logs").join("prompt.md");
    std::fs::write(&prompt_file, &prompt).map_err(|e| e.to_string())?;
    let mut inv = crate::providers::build(agent, &model, "", "", "", &prompt_file)?;
    // tools (MCP): "always" ones and those picked for this idea with "/", described in TOOLS.md (ISSUE-171)
    let tools = crate::mcp::for_idea(&st.root, &crate::mcp::idea_tools(&st.db.lock(), id), &[]);
    crate::mcp::write_tools_md(&dir, &tools);
    let mut tool_env: Vec<(String, String)> = vec![];
    let media: Vec<(String, serde_json::Value)> = crate::media::mcp_entry(&st, id).into_iter().collect();
    if let Some(p) = crate::mcp::config_for(&st.root, &tools, &format!("chat{id}"), &media) {
        crate::mcp::apply_to_run(agent, &p, &dir, &mut inv.args, &mut tool_env, &[]);
    }
    remember(&dir, "Owner", text);

    if agent == "mistral" {
        // one JSON line per step as it happens: plain text came only at the very end, so a 5-minute search looked
        // stuck at "ส่งให้ Mistral Vibe…" (ISSUE-199)
        inv.args.extend(["--output".to_string(), "streaming".to_string()]);
    }
    let mut cmd = Command::new(&inv.program);
    cmd.envs(tool_env);
    cmd.args(&inv.args).current_dir(&dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(a) = &account {
        for (k, v) in crate::accounts::env_with_secret(a, &st.root) {
            cmd.env(k, v);
        }
    }
    cmd.env("IDEA_AUTOPILOT", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    feed(app, id, format!("⏳ ส่งให้ {}…", label(agent)), Some("working"));
    let mut child = cmd.spawn().map_err(|e| format!("เรียก {} ไม่ได้: {e}", label(agent)))?;
    if let Some(mut si) = child.stdin.take() {
        if inv.stdin_prompt {
            let _ = si.write_all(prompt.as_bytes());
        }
    }
    let stdout = child.stdout.take().ok_or("อ่านผลไม่ได้")?;
    let stderr = child.stderr.take();
    let shared = Arc::new(Mutex::new(child));
    if let Some(c) = CHATS.lock().get_mut(&id) {
        c.child = Some(shared.clone());
        c.since = db::now();
        c.cut = false;
    }
    let watch = shared.clone();
    let started = std::time::Instant::now();
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done2 = done.clone();
    // seconds since `started` when the agent last printed anything (stdout or stderr)
    let heard = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let heard2 = heard.clone();
    let why_stop: Arc<Mutex<Option<&'static str>>> = Arc::new(Mutex::new(None));
    let why2 = why_stop.clone();
    std::thread::spawn(move || {
        while !done2.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let now = started.elapsed().as_secs();
            let quiet = now.saturating_sub(heard2.load(std::sync::atomic::Ordering::Relaxed));
            let why = if quiet > QUIET_SECS { Some("quiet") } else if now > TURN_MAX_SECS { Some("long") } else { None };
            if why.is_some() {
                *why2.lock() = why;
                kill(&watch);
                break;
            }
        }
    });
    let err_tail: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let et = err_tail.clone();
    let heard_err = heard.clone();
    let err_thread = std::thread::spawn(move || {
        if let Some(e) = stderr {
            for l in BufReader::new(e).lines().map_while(Result::ok) {
                heard_err.store(started.elapsed().as_secs(), std::sync::atomic::Ordering::Relaxed);
                let mut g = et.lock();
                g.push(crate::runner::strip_ansi(&l));
                let n = g.len();
                if n > 12 {
                    g.drain(..n - 12);
                }
            }
        }
    });

    let mut reply = String::new();
    let mut seen = std::collections::HashSet::new();
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        heard.store(started.elapsed().as_secs(), std::sync::atomic::Ordering::Relaxed);
        let clean = crate::runner::strip_ansi(&line);
        let mut t = clean.trim();
        if t.is_empty() {
            continue;
        }
        let said;
        if agent == "mistral" {
            match vibe_line(t, &mut seen) {
                VibeLine::Say(s) => {
                    said = s;
                    t = &said;
                }
                VibeLine::Step(s) => {
                    feed(app, id, s, None);
                    continue;
                }
                VibeLine::Skip => continue,
            }
        }
        if reply.chars().count() < REPLY_KEEP * 2 {
            reply.push_str(t);
            reply.push('\n');
        }
        feed(app, id, format!("💬 {}", crate::narrate::whole(t)), None); // whole (ISSUE-162)
    }
    let status = shared.lock().wait().ok();
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = err_thread.join();
    let cut = {
        let mut m = CHATS.lock();
        m.get_mut(&id).map(|c| {
            c.child = None;
            c.since = 0;
            std::mem::take(&mut c.cut)
        })
    }
    .unwrap_or(false);
    let timed_out = *why_stop.lock();
    let ok = status.map(|s| s.success()).unwrap_or(false);
    // keep the end of the reply: that is where the agent says what it did
    let n = reply.chars().count();
    let kept: String = if n > REPLY_KEEP { reply.chars().skip(n - REPLY_KEEP).collect() } else { reply.clone() };
    if !kept.trim().is_empty() {
        remember(&dir, label(agent), &kept);
    }
    if cut {
        feed(app, id, "✋ หยุดรอบนี้ตามที่คุณสั่ง — ส่งข้อความของคุณต่อเลย".into(), None);
        return Ok(());
    }
    if let Some(why) = timed_out {
        let mins = started.elapsed().as_secs() / 60;
        let what = if why == "quiet" {
            format!("{} ไม่มีความเคลื่อนไหวเลย {} นาที (น่าจะค้าง) จึงหยุดรอบนี้ หลังทำไป {mins} นาที", label(agent), QUIET_SECS / 60)
        } else {
            format!("{} ทำรอบนี้ครบ {} ชั่วโมง จึงหยุดพักรอบนี้", label(agent), TURN_MAX_SECS / 3600)
        };
        // carry on by itself (up to AUTO_CARRY_MAX times for one message of the owner) instead of leaving the work
        // half done until the owner notices (ISSUE-255)
        let again = {
            let mut m = CHATS.lock();
            match m.get_mut(&id) {
                Some(c) if !c.stopped && c.auto < AUTO_CARRY_MAX => {
                    c.auto += 1;
                    c.queue.push_front((carry_on_text(text, why), ai.clone()));
                    Some(c.auto)
                }
                _ => None,
            }
        };
        if let Some(n) = again {
            feed(app, id, format!("⏱ {what} — ให้ทำต่อเองจากที่ค้าง (ครั้งที่ {n}/{AUTO_CARRY_MAX})"), None);
            return Ok(());
        }
        return Err(format!("{what} — ทำต่อเองครบ {AUTO_CARRY_MAX} ครั้งแล้ว สั่งต่อได้เลย (มันอ่านบทสนทนาเดิมและไฟล์ในโฟลเดอร์ต่อ)"));
    }
    if !ok {
        let tail = err_tail.lock().join("\n");
        let why = format!("{reply}\n{tail}");
        if !account_id.is_empty() && crate::runner::looks_like_limit(&why) {
            let snap = st.rt.lock().acct_snaps.get(&account_id).cloned();
            let now = db::now();
            let acct = crate::accounts::find(&st.db.lock(), &account_id);
            let until = crate::vendor_limits::limit_until(acct.as_ref(), &why, snap.as_ref(), now);
            let reason = crate::limits::why(&why);
            crate::limits::set(&st.db.lock(), &account_id, until, &reason);
            return Err(format!("บัญชีนี้ชนลิมิต: {reason} — รอถึง {}", crate::limits::when_text(until, now)));
        }
        let code = status.and_then(|s| s.code()).map(|c| c.to_string()).unwrap_or_else(|| "?".into());
        return Err(format!("{} จบก่อนเวลา (exit {code}): {}", label(agent), short(if tail.trim().is_empty() { &reply } else { &tail }, 400)));
    }
    feed(app, id, "✅ จบรอบนี้".into(), None);
    Ok(())
}

enum VibeLine {
    /// words the AI says to the owner (the reply)
    Say(String),
    /// a step it takes, shown in the feed so a long turn does not look stuck
    Step(String),
    Skip,
}

/// One line of Vibe's `--output streaming` (ISSUE-199). A line that is not JSON is kept as words (an older Vibe).
fn vibe_line(l: &str, seen: &mut std::collections::HashSet<String>) -> VibeLine {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else { return VibeLine::Say(l.to_string()) };
    let s = |p: &str| v.pointer(p).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    match s("/type").as_str() {
        "message" if s("/role") == "assistant" => {
            let text: Vec<String> = v["content"]
                .as_array()
                .map(|a| a.iter().filter_map(|c| c["text"].as_str()).map(str::to_string).collect())
                .unwrap_or_default();
            let text = text.join("\n");
            if text.trim().is_empty() {
                VibeLine::Skip
            } else {
                VibeLine::Say(text)
            }
        }
        "effect" => {
            // the same step may come again as it finishes: show it once
            if !seen.insert(s("/id")) {
                return VibeLine::Skip;
            }
            let what = [s("/detail/display/summary"), s("/detail/display/message"), s("/title")].into_iter().find(|x| !x.is_empty()).unwrap_or_default();
            let one: String = what.split_whitespace().collect::<Vec<_>>().join(" ");
            let one = if one.chars().count() > 140 { format!("{}…", one.chars().take(140).collect::<String>()) } else { one };
            let icon = match s("/detail/kind").as_str() {
                "shell" => "⚙️",
                k if k.contains("web") || one.contains("http") => "🌐",
                _ => "🔧",
            };
            VibeLine::Step(format!("{icon} {one}"))
        }
        _ => VibeLine::Skip,
    }
}

/// Close the chat: stop a running turn and forget the queue (the conversation stays in logs/agent-chat.md and is
/// continued when the owner writes again).
pub fn stop(id: i64) {
    let child = {
        let mut m = CHATS.lock();
        let Some(c) = m.get_mut(&id) else { return };
        c.queue.clear();
        c.stopped = true;
        c.child.take()
    };
    if let Some(ch) = child {
        kill(&ch);
    }
    CHATS.lock().remove(&id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_turn_carries_on_with_the_owners_own_words() {
        let once = carry_on_text("build the demo clip", "quiet");
        assert!(once.contains("stuck") && once.ends_with("build the demo clip"));
        // carried on twice: the task is said once, not nested
        let twice = carry_on_text(&once, "long");
        assert!(twice.contains("3 hours") && twice.ends_with("build the demo clip"));
        assert_eq!(twice.matches(CARRY_SPLIT).count(), 1);
    }

    #[test]
    fn vibe_streaming_lines_become_steps_and_the_reply() {
        let mut seen = std::collections::HashSet::new();
        let user = r#"{"id":"u1","type":"message","role":"user","content":[{"type":"text","text":"hi"}]}"#;
        assert!(matches!(vibe_line(user, &mut seen), VibeLine::Skip));
        let think = r#"{"id":"r1","type":"reasoning","text":"thinking"}"#;
        assert!(matches!(vibe_line(think, &mut seen), VibeLine::Skip));
        let step = r#"{"id":"e1","type":"effect","title":"file_system.bash","detail":{"kind":"shell","display":{"summary":"bash: ls -la"}}}"#;
        assert!(matches!(vibe_line(step, &mut seen), VibeLine::Step(s) if s == "⚙️ bash: ls -la"));
        assert!(matches!(vibe_line(step, &mut seen), VibeLine::Skip), "the same step once");
        let say = r#"{"id":"a1","type":"message","role":"assistant","content":[{"type":"text","text":"Done."}]}"#;
        assert!(matches!(vibe_line(say, &mut seen), VibeLine::Say(s) if s == "Done."));
        assert!(matches!(vibe_line("plain words", &mut seen), VibeLine::Say(s) if s == "plain words"));
    }

    #[test]
    fn the_prompt_carries_the_conversation_and_the_new_message() {
        let p = build_prompt(7, "Demo", "## Owner\nhello\n\n## Gemini\nhi", "make it blue");
        assert!(p.contains("SESSION.md") && p.contains("## Gemini") && p.trim_end().ends_with("Owner: make it blue"));
        // never wait for the owner inside a reply: ask with ia question and end it (ISSUE-068)
        assert!(p.contains("ia question") && p.contains("END the reply"));
        assert!(!build_prompt(7, "Demo", "", "x").contains("conversation so far"));
    }

    #[test]
    fn old_history_is_cut_at_an_entry_boundary() {
        let dir = std::env::temp_dir().join(format!("ia-agentchat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for i in 0..40 {
            remember(&dir, "Owner", &format!("{i} {}", "x".repeat(400)));
        }
        let h = history(&dir);
        assert!(h.chars().count() <= HISTORY_CHARS);
        assert!(h.starts_with("## "), "starts at an entry: {}", &h[..20.min(h.len())]);
        assert!(h.contains("39 xxx"));
    }
}
