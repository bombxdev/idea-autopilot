//! Local models (ISSUE-183): an AI running on the owner's own machine — Ollama, LM Studio, llama.cpp's server, vLLM —
//! reached through the OpenAI-compatible API those programs serve (`http://localhost:11434/v1` …). Driven by Qwen
//! Code in its OpenAI mode (catalog.rs vendor `local`): no key needed (a placeholder is sent), no quota, nothing
//! leaves the machine — unless the address points at another computer, which the app warns about.

use crate::accounts::Account;
use serde_json::Value;
use std::time::Duration;

pub const VENDOR: &str = "local";
/// sent as the key when the owner gave none: these servers accept any key, Qwen Code insists on one
pub const NO_KEY: &str = "local";

/// (name, address) the add-account form offers as one-tap choices
pub const PRESETS: &[(&str, &str)] = &[
    ("Ollama", "http://localhost:11434/v1"),
    ("LM Studio", "http://localhost:1234/v1"),
    ("llama.cpp server", "http://localhost:8080/v1"),
    ("vLLM", "http://localhost:8000/v1"),
];

pub fn is(a: &Account) -> bool {
    a.vendor_id() == VENDOR
}

/// The API base as the OpenAI clients want it: a pasted endpoint (`…/v1/chat/completions`, `…/v1/models`) is cut
/// back to `…/v1`, and a bare server address (`http://localhost:11434`) gets the `/v1` these servers serve the API on.
pub fn normalize(url: &str) -> String {
    let mut b = url.trim().trim_end_matches('/').to_string();
    for tail in ["/chat/completions", "/completions", "/models"] {
        if b.to_ascii_lowercase().ends_with(tail) {
            b.truncate(b.len() - tail.len());
            b = b.trim_end_matches('/').to_string();
        }
    }
    let after_host = b.split_once("://").map(|(_, r)| r).unwrap_or(&b);
    if !after_host.contains('/') && !b.is_empty() {
        b.push_str("/v1");
    }
    b
}

/// The account's API base (its own address, else Ollama's).
pub fn base(a: &Account) -> String {
    normalize(if a.base_url.trim().is_empty() { PRESETS[0].1 } else { &a.base_url })
}

/// Does the address stay on this machine? Anything else sends the ideas to that computer.
pub fn is_loopback(url: &str) -> bool {
    let after = url.trim().split_once("://").map(|(_, r)| r).unwrap_or(url.trim());
    let hostport = after.split('/').next().unwrap_or("");
    let host = if let Some(rest) = hostport.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        hostport.rsplit_once(':').map(|(h, _)| h).unwrap_or(hostport)
    }
    .to_ascii_lowercase();
    host == "localhost" || host.ends_with(".localhost") || host == "::1" || host.starts_with("127.")
}

/// The models the local server has (`GET {base}/models`, OpenAI shape), sorted.
pub fn models(base: &str, key: &str) -> Result<Vec<String>, String> {
    let url = format!("{}/models", normalize(base));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let (code, v) = rt.block_on(async {
        let c = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().map_err(|e| e.to_string())?;
        let r = c.get(&url).bearer_auth(key).send().await.map_err(|e| {
            format!("ติดต่อ {url} ไม่ได้ — เปิดโปรแกรมรันโมเดล (Ollama / LM Studio) และเปิด server ไว้หรือยัง? ({e})")
        })?;
        let code = r.status().as_u16();
        Ok::<_, String>((code, r.json::<Value>().await.unwrap_or(Value::Null)))
    })?;
    if code != 200 {
        return Err(format!("{url} ตอบ HTTP {code}"));
    }
    let mut ids: Vec<String> = v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)).collect();
    // embedding-only models cannot do the work
    ids.retain(|m| !m.to_lowercase().contains("embed"));
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Err("server ตอบมาแต่ยังไม่มีโมเดล — โหลดโมเดลก่อน เช่น ollama pull qwen3-coder:30b".into());
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_tidied_and_kept_local() {
        assert_eq!(normalize("http://localhost:11434"), "http://localhost:11434/v1");
        assert_eq!(normalize("http://localhost:11434/"), "http://localhost:11434/v1");
        assert_eq!(normalize("http://localhost:1234/v1/chat/completions"), "http://localhost:1234/v1");
        assert_eq!(normalize("http://127.0.0.1:8000/v1/models/"), "http://127.0.0.1:8000/v1");
        assert_eq!(normalize("http://localhost:11434/v1"), "http://localhost:11434/v1");
        for ok in ["http://localhost:11434/v1", "http://127.0.0.1:1234/v1", "http://[::1]:8080/v1", "http://ai.localhost/v1"] {
            assert!(is_loopback(ok), "{ok}");
        }
        for far in ["http://192.168.1.20:11434/v1", "https://example.com/v1", "http://gpu-box:8000/v1", "http://localhost.evil.test/v1"] {
            assert!(!is_loopback(far), "{far}");
        }
    }

    /// Needs a local server: `cargo test -- --ignored local_server_lists_models`
    #[test]
    #[ignore]
    fn local_server_lists_models() {
        let l = models(PRESETS[0].1, NO_KEY).unwrap();
        assert!(!l.is_empty());
    }
}
