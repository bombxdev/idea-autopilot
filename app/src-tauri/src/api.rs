//! Local control API for the `ia` CLI (and anything else on this machine, e.g. Claude Code).
//! Listens on 127.0.0.1 only; every request must carry the token from `data/api.json`.
use serde_json::{json, Value};
use std::io::Read;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands;
use crate::state::AppState;

pub const PORT: u16 = 47821;

fn token(st: &AppState) -> String {
    let path = st.root.join("data").join("api.json");
    if let Ok(v) = std::fs::read_to_string(&path).map(|s| serde_json::from_str::<Value>(&s).unwrap_or_default()) {
        if let Some(t) = v.get("token").and_then(Value::as_str) {
            return t.to_string();
        }
    }
    use std::hash::{BuildHasher, Hasher};
    let mut t = String::new();
    for i in 0..4 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
        h.write_u32(std::process::id() + i);
        t.push_str(&format!("{:016x}", h.finish()));
    }
    let _ = std::fs::write(&path, json!({ "port": PORT, "token": t }).to_string());
    t
}

pub fn start(app: AppHandle) {
    let tok = token(&app.state::<AppState>());
    std::thread::spawn(move || {
        let server = match tiny_http::Server::http(("127.0.0.1", PORT)) {
            Ok(s) => s,
            Err(e) => {
                app.state::<AppState>().push_log(format!("[api] เปิดพอร์ต {PORT} ไม่ได้: {e}"));
                return;
            }
        };
        for mut req in server.incoming_requests() {
            let authed = req
                .headers()
                .iter()
                .any(|h| h.field.equiv("X-Token") && h.value.as_str() == tok);
            let (code, body) = if !authed {
                (401, json!({"error": "bad token"}))
            } else {
                let mut raw = String::new();
                let _ = req.as_reader().take(1 << 20).read_to_string(&mut raw);
                let v: Value = serde_json::from_str(&raw).unwrap_or_default();
                let cmd = v.get("cmd").and_then(Value::as_str).unwrap_or("");
                // a part handed to another AI takes minutes: answer it from its own thread, keep serving the rest
                if cmd == "delegate" {
                    let app2 = app.clone();
                    let args = v.get("args").cloned().unwrap_or(Value::Null);
                    std::thread::spawn(move || {
                        let (code, body) = match crate::team::delegate(&app2, &args) {
                            Ok(r) => (200, json!({"ok": r})),
                            Err(e) => (400, json!({"error": e})),
                        };
                        let resp = tiny_http::Response::from_string(body.to_string())
                            .with_status_code(code)
                            .with_header("Content-Type: application/json; charset=utf-8".parse::<tiny_http::Header>().unwrap());
                        let _ = req.respond(resp);
                    });
                    continue;
                }
                // a picture can take a minute or more (ISSUE-183): its own thread, like a screenshot
                if cmd == "media_gen" || cmd == "media_render" || cmd == "media_style" || cmd == "media_record" {
                    let app2 = app.clone();
                    let args = v.get("args").cloned().unwrap_or(Value::Null);
                    let render = cmd == "media_render";
                    let style = cmd == "media_style";
                    let rec = cmd == "media_record";
                    std::thread::spawn(move || {
                        let r = if rec { crate::media::record(&app2.state::<AppState>(), &args) } else if style { crate::styles::make_file(&app2.state::<AppState>(), &args) } else if render { crate::media::render(&app2.state::<AppState>(), &args) } else { media_gen(&app2, &args) };
                        let (code, body) = match r {
                            Ok(r) => (200, json!({"ok": r})),
                            Err(e) => (400, json!({"error": e})),
                        };
                        let resp = tiny_http::Response::from_string(body.to_string())
                            .with_status_code(code)
                            .with_header("Content-Type: application/json; charset=utf-8".parse::<tiny_http::Header>().unwrap());
                        let _ = req.respond(resp);
                    });
                    continue;
                }
                if cmd == "webshot" {
                    let ws = app.state::<AppState>().ws.clone();
                    let args = v.get("args").cloned().unwrap_or(Value::Null);
                    std::thread::spawn(move || {
                        let (code, body) = match crate::webshot::shot(&ws, &args) {
                            Ok(r) => (200, json!({"ok": r})),
                            Err(e) => (400, json!({"error": e})),
                        };
                        let resp = tiny_http::Response::from_string(body.to_string())
                            .with_status_code(code)
                            .with_header("Content-Type: application/json; charset=utf-8".parse::<tiny_http::Header>().unwrap());
                        let _ = req.respond(resp);
                    });
                    continue;
                }
                match dispatch(&app, cmd, v.get("args").cloned().unwrap_or(Value::Null)) {
                    Ok(r) => (200, json!({"ok": r})),
                    Err(e) => (400, json!({"error": e})),
                }
            };
            let resp = tiny_http::Response::from_string(body.to_string())
                .with_status_code(code)
                .with_header("Content-Type: application/json; charset=utf-8".parse::<tiny_http::Header>().unwrap());
            let _ = req.respond(resp);
        }
    });
}

/// `media_gen`: `out` (a path in the workspace) or `idea` + `name` (saved as `<idea>/media/<name>`), `prompt`, size.
fn media_gen(app: &AppHandle, a: &Value) -> Result<Value, String> {
    let st = app.state::<AppState>();
    let out = match a.get("out").and_then(Value::as_str) {
        Some(o) => std::path::PathBuf::from(o),
        None => {
            let id = a.get("idea").and_then(Value::as_i64).ok_or("ต้องระบุไอเดีย")?;
            let idea = crate::db::get_idea(&st.db.lock(), id).map_err(|e| e.to_string())?;
            let name: String = a.get("name").and_then(Value::as_str).unwrap_or("image").chars().filter(|c| c.is_alphanumeric() || "-_.".contains(*c)).take(60).collect();
            let name = if name.is_empty() { format!("image-{}", crate::db::now()) } else { name };
            let name = if name.contains('.') { name } else { format!("{name}.png") };
            crate::workspace::idea_dir(&st.ws, &idea.slug).join("media").join(name)
        }
    };
    let w = a.get("width").and_then(Value::as_u64).unwrap_or(1024) as u32;
    let h = a.get("height").and_then(Value::as_u64).unwrap_or(1024) as u32;
    crate::media::generate(&st, &out, a.get("prompt").and_then(Value::as_str).unwrap_or(""), w, h, a.get("via").and_then(Value::as_str).unwrap_or(""))
}

fn id(a: &Value) -> Result<i64, String> {
    a.get("id").and_then(Value::as_i64).ok_or_else(|| "ต้องระบุ id".to_string())
}

fn text(a: &Value, k: &str) -> Option<String> {
    a.get(k).and_then(Value::as_str).map(String::from)
}

/// Files the phone uploaded into the sync repo (`uploads/phone-<time>-<name>`) for this command: staged as attachments
/// (the same way a file dropped on the desktop is), then removed from the repo. None when there are none.
fn uploads(app: &AppHandle, a: &Value) -> Result<Option<Vec<String>>, String> {
    let paths: Vec<String> = a.get("files").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
    if paths.is_empty() {
        return Ok(None);
    }
    let st = app.state::<AppState>();
    // a phone on the home network hands its photos straight to this PC (lan.rs); through GitHub they come in the sync repo
    let direct = crate::lan::uploads_dir(&st);
    let dir = crate::sync::sync_dir(&st);
    let mut tokens = vec![];
    for p in paths {
        if !p.starts_with("uploads/") || p.contains("..") || p.contains('\\') || p.matches('/').count() != 1 {
            return Err(format!("ไฟล์แนบไม่ถูกต้อง: {p}"));
        }
        let near = direct.join(p.trim_start_matches("uploads/"));
        let f = if near.exists() { near } else { dir.as_ref().ok_or("ยังไม่ได้ตั้งโฟลเดอร์ sync")?.join(&p) };
        let bytes = std::fs::read(&f).map_err(|e| format!("ไม่พบไฟล์แนบ {p} ({e})"))?;
        let file = p.trim_start_matches("uploads/");
        // phone-<time>-<name> → <name>
        let name = file.splitn(3, '-').nth(2).filter(|n| !n.is_empty()).unwrap_or(file);
        let s = crate::attach::stage_bytes(&st.root, name, &bytes).map_err(|e| format!("{e:#}"))?;
        tokens.push(s.token);
        let _ = std::fs::remove_file(&f);
    }
    Ok(Some(tokens))
}

pub fn dispatch(app: &AppHandle, cmd: &str, a: Value) -> Result<Value, String> {
    if cmd == "team_accounts" {
        let st = app.state::<AppState>();
        let c = st.db.lock();
        return Ok(json!(crate::team::other_accounts(&c, a.get("exclude").and_then(Value::as_str).unwrap_or(""))));
    }
    let st = || app.state::<AppState>();
    let unit = |r: Result<(), String>| r.map(|_| Value::Null);
    match cmd {
        "status" => {
            let mut v = commands::get_state(st());
            if let Some(l) = v.get_mut("live_log").and_then(Value::as_array_mut) {
                let n = l.len().saturating_sub(15);
                l.drain(..n);
            }
            v["open_questions"] = json!(crate::db::questions(&st().db.lock(), None, true).map(|q| q.len()).unwrap_or(0));
            Ok(v)
        }
        "ideas" => commands::list_ideas(st()),
        "idea" => commands::get_idea(st(), id(&a)?),
        // from the phone: `files` = photos it uploaded to the sync repo, `ai` = { account, model, effort } of the new idea
        "add" => commands::add_idea(app.clone(), st(), text(&a, "text").ok_or("ต้องมีข้อความไอเดีย")?, uploads(app, &a)?, a.get("ai").and_then(|v| serde_json::from_value(v.clone()).ok()), text(&a, "scope"), a.get("media").cloned()).map(|i| json!(i)),
        "scope" => commands::idea_scope_set(st(), id(&a)?, text(&a, "scope").unwrap_or_default()).map(|_| json!(null)),
        "edit" => unit(commands::edit_idea(st(), id(&a)?, text(&a, "text").ok_or("ต้องมีข้อความไอเดีย")?)),
        "answer" => {
            let qid = id(&a)?;
            let mut ans = text(&a, "answer").ok_or("ต้องมีคำตอบ")?;
            // "2" picks the 2nd option
            if let Ok(n) = ans.trim().parse::<usize>() {
                let qs = crate::db::questions(&st().db.lock(), None, false).map_err(|e| e.to_string())?;
                if let Some(o) = qs.iter().find(|q| q.id == qid).and_then(|q| q.options.get(n.wrapping_sub(1))) {
                    ans = o.clone();
                }
            }
            unit(commands::answer_question(app.clone(), st(), qid, ans))
        }
        "action" => unit(commands::idea_action(st(), id(&a)?, text(&a, "action").ok_or("ต้องมี action")?, text(&a, "text"), None)),
        "pause" => unit(commands::set_paused(app.clone(), st(), true)),
        "resume" => unit(commands::set_paused(app.clone(), st(), false)),
        "pause_all" => commands::pause_all(app.clone(), st()),
        "resume_all" => commands::resume_all(app.clone(), st()).map(|n| json!(n)),
        "shelf_dismiss" => unit(commands::shelf_dismiss(app.clone(), st())),
        "full" => unit(commands::set_full_mode(st(), a.get("on").and_then(Value::as_bool).unwrap_or(true))),
        "turbo" => unit(commands::set_turbo(st(), a.get("hours").and_then(Value::as_f64).unwrap_or(2.0))),
        "stop" => unit(commands::stop_current(st())),
        "refresh" => unit(commands::refresh_usage(st())),
        "digest" => commands::make_digest(st()),
        "reports" => commands::get_reports(st(), a.get("days").and_then(Value::as_i64).unwrap_or(7)),
        "calendar" => commands::get_calendar(st(), a.get("days").and_then(Value::as_i64).unwrap_or(14)),
        "set_day" => unit(commands::set_day(st(), text(&a, "date").ok_or("ต้องมี date")?, text(&a, "kind"), text(&a, "note"))),
        "run" => unit(commands::run_prototype(app.clone(), st(), id(&a)?)),
        "events" => commands::get_events(st(), a.get("hours").and_then(Value::as_i64).unwrap_or(24)),
        "reorder" => {
            let ids: Vec<i64> = serde_json::from_value(a.get("ids").cloned().unwrap_or_default()).map_err(|e| e.to_string())?;
            unit(commands::reorder(st(), ids))
        }
        "sync" => Ok(json!(crate::sync::role(&st()))),
        "models" => Ok(commands::get_policy(st())),
        "set" => unit(commands::set_setting(st(), text(&a, "key").ok_or("ต้องมี key")?, text(&a, "value").unwrap_or_default())),
        "activity" => commands::get_activity(st(), a.get("days").and_then(Value::as_i64).unwrap_or(1)),
        "runlog" => commands::get_run_log(st(), id(&a)?).map(|v| json!(v)),
        "takeover" => crate::sync::takeover(app).map(|_| Value::Null).map_err(|e| format!("{e:#}")),
        "brain" => crate::brain::export(&st()).map(|p| json!(p)).map_err(|e| format!("{e:#}")),
        "remote" => {
            let on = a.get("on").and_then(Value::as_bool).unwrap_or(true);
            unit(commands::idea_remote(app.clone(), st(), id(&a)?, on))
        }
        "handoff" => crate::commands::idea_handoff(app.clone(), st(), id(&a)?, text(&a, "agent").unwrap_or_default(), text(&a, "text").unwrap_or_default(), None, None).map(|m| json!(m)),
        "agents" => Ok(crate::agents::list_json(&st().db.lock())),
        // `ai` (optional): { account, model, effort } chosen for this message, as in the desktop chat
        "ask" => unit(commands::idea_ask(app.clone(), st(), id(&a)?, text(&a, "text").unwrap_or_default(), uploads(app, &a)?, a.get("ai").and_then(|v| serde_json::from_value(v.clone()).ok()), a.get("replace").and_then(|v| v.as_bool()))),
        "idea_ai" => unit(commands::idea_ai_set(st(), id(&a)?, text(&a, "account"), text(&a, "model"), text(&a, "effort"), None)),
        "hold" => {
            let on = a.get("on").and_then(Value::as_bool).unwrap_or(true);
            unit(commands::idea_hold(app.clone(), st(), id(&a)?, on))
        }
        "note" => unit(commands::idea_note(app.clone(), st(), id(&a)?, text(&a, "text").unwrap_or_default())),
        "reqs" => crate::remote::requests(&st(), id(&a)?),
        "cut_in" => unit(crate::remote::cut_in(app, id(&a)?)),
        // the AI asks the owner something mid-work: a tap-to-answer question on the PC and the phone (ISSUE-068)
        "question" => {
            let idea = id(&a)?;
            let q = text(&a, "text").filter(|t| !t.trim().is_empty()).ok_or("ต้องมีคำถาม")?;
            let opts: Vec<String> = text(&a, "options").unwrap_or_default().split('|').map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
            let qid = {
                let s = st();
                let c = s.db.lock();
                crate::db::insert_question(&c, idea, q.trim(), &opts, None).map_err(|e| e.to_string())?;
                crate::db::log_event(&c, "question", Some(idea), &format!("AI ถาม: {}", q.trim()));
                c.last_insert_rowid()
            };
            // a chat's AI ended its reply to wait: no answer within 30 seconds → it carries on from the owner's latest
            // messages instead of standing still (the question stays open; a later answer still reaches it, ISSUE-210)
            if st().rt.lock().sessions.contains_key(&idea) {
                let (app2, q2) = (app.clone(), q.trim().to_string());
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(30));
                    let s = app2.state::<AppState>();
                    let open = crate::db::questions(&s.db.lock(), Some(idea), true).map(|v| v.iter().any(|x| x.id == qid)).unwrap_or(false);
                    if !open || !s.rt.lock().sessions.contains_key(&idea) {
                        return;
                    }
                    let _ = s.db.lock().execute("UPDATE questions SET guess=?1 WHERE id=?2", rusqlite::params!["(ไม่มีคำตอบใน 30 วิ — AI เลือกจากบริบทล่าสุด)", qid]);
                    crate::remote::push_feed_pub(&app2, idea, format!("⏱ ไม่มีคำตอบใน 30 วิ — ให้ AI เลือกทางจากคำสั่งล่าสุดก่อนหน้าแล้วทำต่อ (ยังตอบคำถามได้ AI จะปรับตาม)"), None);
                    let _ = crate::remote::tell_open(&app2, idea, &format!(
                        "No answer from the owner within 30 seconds to your question \"{q2}\". Do not wait: pick the way that best fits the owner's latest messages before it (this conversation and DIRECTIVES.md, newest first) and what was already settled, carry on, and say in one line which way you picked and why. If the owner answers later you will be told and can adjust."
                    ));
                });
            }
            st().rt.lock().sync_dirty = true;
            crate::scheduler::notify_idea(app, idea, "AI ถามคุณ", q.trim());
            let _ = app.emit("state-changed", ());
            Ok(Value::Null)
        }
        "req" => unit(crate::remote::set_request(app, a.get("rid").and_then(Value::as_i64).ok_or("ต้องระบุเลขคำสั่ง")?, &text(&a, "state").unwrap_or_default(), &text(&a, "note").unwrap_or_default(), false)),
        "ui" => {
            crate::show_main(app, None);
            let _ = app.emit_to("main", "navigate", json!({ "page": text(&a, "page"), "idea": a.get("id") }));
            Ok(Value::Null)
        }
        // accounts: their state, the models each can run, and a short real run (the same as the buttons in Settings)
        "accounts" => Ok(commands::accounts_list(st())),
        "account_models" => tauri::async_runtime::block_on(commands::account_models(app.clone(), text(&a, "account").ok_or("ต้องระบุ account")?)),
        "model_check" => commands::model_check_now(st(), text(&a, "account").ok_or("ต้องระบุ account")?, a.get("models").and_then(|v| serde_json::from_value(v.clone()).ok())).map(|n| json!(n)),
        "model_checks" => Ok(json!(crate::model_check::all(&st().db.lock()))),
        "model_checks_export" => crate::model_check::export(&st()).map(|p| json!(p)),
        "account_test" => tauri::async_runtime::block_on(commands::account_test(app.clone(), text(&a, "account").ok_or("ต้องระบุ account")?)),
        other => Err(format!("ไม่รู้จักคำสั่ง {other}")),
    }
}
