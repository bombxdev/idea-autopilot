//! The phone talks to this PC directly when it can reach it — the same Wi-Fi at home, or anywhere through Tailscale
//! (its 100.x address works like a home one) — and goes through the GitHub sync repo only when it cannot (ISSUE-266).
//!
//! * Pairing: Settings → มือถือ shows a QR code (`ideaautopilot://pair?c=IA1-…`): the PC's addresses, the port and a
//!   random 256-bit key, plus the GitHub repo and a phone token when the owner set one. Scanned once, nothing typed.
//! * Every request and answer is AES-256-GCM sealed with that key, so someone else on the same Wi-Fi reads nothing and
//!   can send nothing; only private / Tailscale / loopback addresses are answered at all. A new key unpairs old phones.
//! * The phone asks for the same files it reads from GitHub (`state/*.json`, `leader.json`, `workspace/…`) and sends the
//!   same command / photo files — here they are made on the spot and run at once; nothing is stored for the phone.
//! * "wait" holds a request open until something changes (≤ 25 s), so the phone sees the bot move as it moves.
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use base64::Engine;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::io::Read;
use std::net::IpAddr;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};

use crate::db;
use crate::state::AppState;

pub const PORT: u16 = 47822;
/// a request older or newer than this is refused (a copied request cannot be sent again later)
const SKEW: i64 = 300;
const WAIT_MAX: u64 = 25;
const TEXT_MAX: u64 = 8 * 1024 * 1024;
const BIN_MAX: u64 = 40 * 1024 * 1024;

/// when a phone last reached this PC directly, and from where
static LAST: Mutex<(i64, String)> = Mutex::new((0, String::new()));

pub fn on(st: &AppState) -> bool {
    db::get_setting(&st.db.lock(), "phone_lan").as_deref() != Some("0")
}

/// The pairing key (stays on this PC: its setting name holds "token", see sync::is_local_setting). Made on first pairing.
fn key(st: &AppState, create: bool) -> Option<[u8; 32]> {
    let c = st.db.lock();
    if let Some(k) = db::get_setting(&c, "phone_lan_token").and_then(|s| B64.decode(s.trim()).ok()).filter(|k| k.len() == 32) {
        let mut out = [0u8; 32];
        out.copy_from_slice(&k);
        return Some(out);
    }
    if !create {
        return None;
    }
    let k = fresh_key();
    let _ = db::set_setting(&c, "phone_lan_token", &B64.encode(k));
    Some(k)
}

fn fresh_key() -> [u8; 32] {
    let mut k = [0u8; 32];
    k[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    k[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    k
}

/// short public name of a key, so a phone knows it found the PC it was paired with
fn kid(key: &[u8; 32]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(key).iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// base64(nonce ‖ ciphertext ‖ tag) — what WebCrypto's AES-GCM makes and reads on the phone
pub fn seal(key: &[u8; 32], plain: &[u8]) -> String {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let mut iv = [0u8; 12];
    iv.copy_from_slice(&uuid::Uuid::new_v4().as_bytes()[..12]);
    let ct = cipher.encrypt(Nonce::from_slice(&iv), plain).unwrap_or_default();
    let mut out = iv.to_vec();
    out.extend(ct);
    B64.encode(out)
}

pub fn open(key: &[u8; 32], sealed: &str) -> Option<Vec<u8>> {
    let raw = B64.decode(sealed.trim()).ok()?;
    if raw.len() < 12 + 16 {
        return None;
    }
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    cipher.decrypt(Nonce::from_slice(&raw[..12]), &raw[12..]).ok()
}

/// Tailscale and other CGNAT-range VPN addresses (100.64.0.0/10)
fn tailscale(ip: &std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (64..128).contains(&o[1])
}

/// Only the home network, Tailscale and this PC itself are answered — never an address out on the internet.
pub fn allowed_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local() || tailscale(&v),
        IpAddr::V6(v) => {
            if let Some(m) = v.to_ipv4_mapped() {
                return allowed_peer(IpAddr::V4(m));
            }
            let s = v.segments()[0];
            v.is_loopback() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80
        }
    }
}

/// This PC's addresses a phone can try, home ones first, then Tailscale.
pub fn hosts() -> Vec<String> {
    let mut v: Vec<(u8, String)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(a) if !a.is_loopback() && !a.is_link_local() && (a.is_private() || tailscale(&a)) => {
                let o = a.octets();
                let rank = if o[0] == 192 { 0 } else if o[0] == 10 { 1 } else if o[0] == 172 { 2 } else { 3 };
                Some((rank, a.to_string()))
            }
            _ => None,
        })
        .collect();
    v.sort();
    v.dedup_by(|a, b| a.1 == b.1);
    // 172.16/12 next to a 192.168 / 10.x one is WSL / Hyper-V / Docker inside this PC, not the Wi-Fi: leave it out
    if v.iter().any(|x| x.0 < 2) {
        v.retain(|x| x.0 != 2);
    }
    v.into_iter().map(|x| x.1).collect()
}

/// What live.json says about reaching this PC directly (no key): lets a paired phone outside learn a new address.
pub fn advert(st: &AppState) -> Value {
    match key(st, false) {
        Some(k) if on(st) => json!({ "port": PORT, "hosts": hosts(), "kid": kid(&k), "machine": crate::sync::machine() }),
        _ => Value::Null,
    }
}

pub fn uploads_dir(st: &AppState) -> PathBuf {
    st.root.join("data").join("phone-uploads")
}

/// owner/name of the sync folder's GitHub repo, if it is one
fn github_repo(st: &AppState) -> Option<String> {
    let dir = crate::sync::sync_dir(st)?;
    let url = crate::sync::git_run(Some(&dir), &["remote", "get-url", "origin"]).ok()?;
    repo_of(url.trim())
}

fn repo_of(url: &str) -> Option<String> {
    let i = url.find("github.com")?;
    let rest = url[i + "github.com".len()..].trim_start_matches([':', '/']);
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = rest.split('/');
    let (o, n) = (parts.next()?, parts.next()?);
    (!o.is_empty() && !n.is_empty() && parts.next().is_none()).then(|| format!("{o}/{n}"))
}

/// The pairing code the QR carries: `IA1-` + base64url(JSON).
fn pair_code(key: &[u8; 32], hosts: &[String], repo: Option<&str>, token: Option<&str>) -> String {
    let mut v = json!({ "v": 1, "k": B64.encode(key), "h": hosts, "p": PORT, "m": crate::sync::machine() });
    if let Some(r) = repo {
        v["r"] = json!(r);
        if let Some(t) = token {
            v["t"] = json!(t);
        }
    }
    format!("IA1-{}", B64URL.encode(v.to_string()))
}

fn link_info(st: &AppState) -> Value {
    let k = key(st, true).unwrap_or_else(fresh_key);
    let hosts = hosts();
    let repo = github_repo(st);
    let token = db::get_setting(&st.db.lock(), "phone_gh_token").filter(|t| !t.trim().is_empty());
    let code = pair_code(&k, &hosts, repo.as_deref(), token.as_deref());
    let link = format!("ideaautopilot://pair?c={code}");
    let qr = qrcode::QrCode::with_error_correction_level(link.as_bytes(), qrcode::EcLevel::L)
        .map(|q| q.render::<qrcode::render::svg::Color>().min_dimensions(240, 240).quiet_zone(true).build())
        .unwrap_or_default();
    let (seen, peer) = LAST.lock().clone();
    json!({
        "on": on(st), "port": PORT, "hosts": hosts, "machine": crate::sync::machine(), "kid": kid(&k),
        "repo": repo, "has_gh_token": token.is_some(), "code": code, "link": link, "qr": qr,
        "last_seen": seen, "last_peer": peer,
    })
}

#[tauri::command]
pub fn phone_link(st: State<AppState>) -> Value {
    link_info(&st)
}

/// A new key: every phone paired before must scan the new QR.
#[tauri::command]
pub fn phone_link_reset(st: State<AppState>) -> Value {
    let _ = db::set_setting(&st.db.lock(), "phone_lan_token", &B64.encode(fresh_key()));
    *LAST.lock() = (0, String::new());
    link_info(&st)
}

/// `workspace/<area>/…` → the real file under this PC's workspace; anything else (or a way out of it) → None
fn ws_path(st: &AppState, p: &str) -> Option<PathBuf> {
    let rest = p.strip_prefix("workspace/")?;
    if rest.is_empty() || rest.contains("..") || rest.contains('\\') || rest.contains(':') || rest.starts_with('/') {
        return None;
    }
    Some(st.ws.join(rest))
}

fn read_capped(p: &std::path::Path, max: u64) -> Option<Vec<u8>> {
    let m = std::fs::metadata(p).ok()?;
    if !m.is_file() || m.len() > max {
        return None;
    }
    std::fs::read(p).ok()
}

/// One file the phone would otherwise read from the GitHub repo, made now.
fn get_text(st: &AppState, p: &str) -> Option<String> {
    match p {
        "state/live.json" => Some(serde_json::to_string(&crate::sync::live_value(st).0).unwrap_or_default()),
        "leader.json" => Some(crate::sync::leader_value().to_string()),
        _ if p.starts_with("state/") => crate::sync::state_file(&st.db.lock(), &p["state/".len()..]).ok().flatten(),
        _ => ws_path(st, p).and_then(|f| read_capped(&f, TEXT_MAX)).and_then(|b| String::from_utf8(b).ok()),
    }
}

/// what changes whenever the phone has something new to show
fn signature(st: &AppState) -> String {
    let ev: i64 = st.db.lock().query_row("SELECT COALESCE(MAX(id),0) FROM events", [], |r| r.get(0)).unwrap_or(0);
    format!("{}|{ev}", crate::sync::live_value(st).1)
}

fn put(app: &AppHandle, p: &str, b64: &str) -> Result<Value, String> {
    let st = app.state::<AppState>();
    let bytes = B64.decode(b64.trim()).map_err(|_| "ไฟล์ที่ส่งมาเสียหาย".to_string())?;
    if let Some(name) = p.strip_prefix("uploads/") {
        if name.is_empty() || name.contains(['/', '\\', ':']) || name.contains("..") {
            return Err(format!("ชื่อไฟล์ไม่ถูกต้อง: {p}"));
        }
        let dir = uploads_dir(&st);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(name), bytes).map_err(|e| e.to_string())?;
        return Ok(Value::Null);
    }
    if p.starts_with("commands/") {
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| "คำสั่งอ่านไม่ออก".to_string())?;
        let cmd = v["cmd"].as_str().unwrap_or("");
        let res = crate::api::dispatch(app, cmd, v["args"].clone());
        st.push_log(format!("[มือถือ] คำสั่งตรงจากมือถือ: {cmd} {}", if res.is_ok() { "✓" } else { "✕" }));
        return res;
    }
    Err(format!("ส่งไฟล์นี้มาไม่ได้: {p}"))
}

fn rpc(app: &AppHandle, req: &Value) -> Value {
    let st = app.state::<AppState>();
    let p = req["p"].as_str().unwrap_or("");
    match req["op"].as_str().unwrap_or("") {
        "hello" => json!({ "machine": crate::sync::machine(), "version": env!("CARGO_PKG_VERSION") }),
        "get" => json!({ "text": get_text(&st, p) }),
        "bin" => json!({ "b64": ws_path(&st, p).and_then(|f| read_capped(&f, BIN_MAX)).map(|b| B64.encode(b)) }),
        "put" => match put(app, p, req["b64"].as_str().unwrap_or("")) {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "error": e }),
        },
        "wait" => {
            let was = req["sig"].as_str().unwrap_or("").to_string();
            let secs = req["secs"].as_u64().unwrap_or(WAIT_MAX).min(WAIT_MAX);
            let mut sig = signature(&st);
            let mut waited = 0;
            while sig == was && waited < secs {
                std::thread::sleep(std::time::Duration::from_secs(1));
                waited += 1;
                sig = signature(&st);
            }
            json!({ "sig": sig, "changed": sig != was })
        }
        _ => json!({ "error": "unknown op" }),
    }
}

fn header(k: &str, v: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}

fn reply(req: tiny_http::Request, code: u16, body: String) {
    let resp = tiny_http::Response::from_string(body)
        .with_status_code(code)
        // the phone's page runs from a file (origin "null"): it may read these answers; they are sealed anyway
        .with_header(header("Access-Control-Allow-Origin", "*"))
        .with_header(header("Access-Control-Allow-Methods", "GET, POST, OPTIONS"))
        .with_header(header("Access-Control-Allow-Headers", "Content-Type"))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("Content-Type", "text/plain; charset=utf-8"));
    let _ = req.respond(resp);
}

fn handle(app: &AppHandle, mut req: tiny_http::Request) {
    let st = app.state::<AppState>();
    let peer = req.remote_addr().map(|a| a.ip());
    if !peer.is_some_and(allowed_peer) {
        return reply(req, 403, String::new());
    }
    if *req.method() == tiny_http::Method::Options {
        return reply(req, 204, String::new());
    }
    let Some(k) = key(&st, false).filter(|_| on(&st)) else {
        return reply(req, 403, json!({ "error": "off" }).to_string());
    };
    let url = req.url().split('?').next().unwrap_or("").to_string();
    if url == "/ia/hello" {
        return reply(req, 200, json!({ "app": "idea-autopilot", "kid": kid(&k) }).to_string());
    }
    if url != "/ia/rpc" || *req.method() != tiny_http::Method::Post {
        return reply(req, 404, String::new());
    }
    let mut raw = String::new();
    let _ = req.as_reader().take(BIN_MAX * 2).read_to_string(&mut raw);
    let Some(v) = open(&k, &raw).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
        return reply(req, 401, json!({ "error": "key" }).to_string());
    };
    if (v["ts"].as_i64().unwrap_or(0) - db::now()).abs() > SKEW {
        return reply(req, 401, json!({ "error": "clock" }).to_string());
    }
    *LAST.lock() = (db::now(), peer.map(|p| p.to_string()).unwrap_or_default());
    let out = rpc(app, &v);
    reply(req, 200, seal(&k, out.to_string().as_bytes()));
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let server = match tiny_http::Server::http(("0.0.0.0", PORT)) {
            Ok(s) => s,
            Err(e) => {
                app.state::<AppState>().push_log(format!("[มือถือ] เปิดพอร์ต {PORT} ให้มือถือต่อตรงไม่ได้: {e} — มือถือจะใช้ GitHub แทน"));
                return;
            }
        };
        for req in server.incoming_requests() {
            let app = app.clone();
            // "wait" holds its request open: every request gets its own thread
            std::thread::spawn(move || handle(&app, req));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_key_opens_what_it_sealed() {
        let k = fresh_key();
        let s = seal(&k, b"{\"op\":\"get\"}");
        assert_eq!(open(&k, &s).as_deref(), Some(&b"{\"op\":\"get\"}"[..]));
        assert_eq!(open(&fresh_key(), &s), None);
        assert_ne!(seal(&k, b"x"), seal(&k, b"x"), "a new nonce every time");
        assert_eq!(open(&k, "bm90IHNlYWxlZA=="), None);
    }

    #[test]
    fn only_home_and_tailscale_addresses_are_answered() {
        for ok in ["192.168.1.20", "10.0.0.5", "172.20.1.1", "100.101.102.103", "127.0.0.1", "::1", "fe80::1", "::ffff:192.168.1.9"] {
            assert!(allowed_peer(ok.parse().unwrap()), "{ok}");
        }
        for bad in ["8.8.8.8", "100.200.1.1", "203.0.113.9", "2001:db8::1", "::ffff:1.1.1.1"] {
            assert!(!allowed_peer(bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn the_pairing_code_carries_what_the_phone_needs() {
        let k = fresh_key();
        let code = pair_code(&k, &["192.168.1.20".into()], Some("me/data"), Some("github_pat_x"));
        let v: Value = serde_json::from_slice(&B64URL.decode(code.trim_start_matches("IA1-")).unwrap()).unwrap();
        assert_eq!(B64.decode(v["k"].as_str().unwrap()).unwrap(), k.to_vec());
        assert_eq!(v["h"][0], "192.168.1.20");
        assert_eq!(v["p"], PORT);
        assert_eq!(v["r"], "me/data");
        assert_eq!(v["t"], "github_pat_x");
        let bare: Value = serde_json::from_slice(&B64URL.decode(pair_code(&k, &[], None, Some("t")).trim_start_matches("IA1-")).unwrap()).unwrap();
        assert!(bare.get("t").is_none(), "no token without a repo");
    }

    #[test]
    fn github_remotes_name_their_repo() {
        assert_eq!(repo_of("https://github.com/me/data.git").as_deref(), Some("me/data"));
        assert_eq!(repo_of("git@github.com:me/data.git").as_deref(), Some("me/data"));
        assert_eq!(repo_of("https://gitlab.com/me/data.git"), None);
    }
}
