//! The story-video flow (ISSUE-262): a film job goes 1) concept → 2) storyboard + script → 3) the owner approves or
//! asks for a change → 4) the app renders → 5) the result with its check sheet. The bot stops after the concept and
//! after the storyboard and waits for the owner, unless the owner turned on auto-approve. Everything is read from the
//! files the bot already writes in the job's `src/` (`story.md`, `storyboard.md`, `scene.json`); the app's own state is
//! one small `src/flow.json`.

use crate::state::AppState;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, State};

type R<T> = Result<T, String>;

/// The setting that skips both stops (the owner trusts the bot to go straight on).
pub const AUTO: &str = "film_auto_approve";
/// The tap answers on the storyboard question (the first approves).
pub const APPROVE: &str = "อนุมัติ ทำวิดีโอเลย";
const CHANGE: &str = "ขอแก้ (พิมพ์ว่าแก้อะไร)";
const QUESTION: &str = "สตอรี่บอร์ดและบทพูดพร้อมแล้ว — เปิด “ดูสตอรี่บอร์ด” อ่านทีละช็อต แล้วอนุมัติให้ทำวิดีโอ หรือบอกว่าแก้อะไร";

/// A story film (an engine look that tells a story — not a Top 5 of places).
pub fn is_film(via: &str) -> bool {
    via != "top" && crate::styles::look_of(via).is_some()
}

pub fn auto(c: &rusqlite::Connection) -> bool {
    crate::db::get_setting(c, AUTO).as_deref() == Some("1")
}

fn flow_path(job: &Path) -> PathBuf {
    job.join("src").join("flow.json")
}

fn read_flow(job: &Path) -> Value {
    std::fs::read_to_string(flow_path(job)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}))
}

fn write_flow(job: &Path, mut v: Value) {
    v["updated"] = json!(crate::db::now());
    let _ = std::fs::create_dir_all(job.join("src"));
    let _ = std::fs::write(flow_path(job), serde_json::to_string_pretty(&v).unwrap_or_default());
}

/// One scene, the same however it was spaced: FNV-1a of the parsed JSON written back compactly.
pub fn scene_key(text: &str) -> String {
    let canon = serde_json::from_str::<Value>(text).map(|v| v.to_string()).unwrap_or_else(|_| text.trim().to_string());
    let mut h: u64 = 0xcbf29ce484222325;
    for b in canon.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn via_of(st: &AppState, id: i64) -> Option<String> {
    st.db.lock().query_row("SELECT via FROM media_ideas WHERE idea_id=?1", [id], |r| r.get(0)).ok()
}

fn job_of(st: &AppState, id: i64) -> R<(crate::db::Idea, PathBuf)> {
    let idea = crate::db::get_idea(&st.db.lock(), id).map_err(|e| e.to_string())?;
    let dir = crate::workspace::idea_dir(&st.ws, &idea.slug);
    Ok((idea, dir))
}

fn mtime(p: &Path) -> i64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The newest video in the job's media/ and when it was made.
fn last_video(job: &Path) -> Option<(PathBuf, i64)> {
    std::fs::read_dir(job.join("media"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4")))
        .map(|p| {
            let t = mtime(&p);
            (p, t)
        })
        .max_by_key(|x| x.1)
}

/// `ia style` on a film scene: held for the owner unless they approved this very scene or turned on auto-approve.
/// `Some(reply)` = held (nothing is drawn); `None` = go on and render.
pub fn gate(st: &AppState, job: &Path, via: &str, text: &str) -> R<Option<Value>> {
    if !is_film(via) {
        return Ok(None);
    }
    let key = scene_key(text);
    let mut flow = read_flow(job);
    let idea = crate::media::idea_of_dir(st, job);
    if auto(&st.db.lock()) || flow["approved"].as_str() == Some(key.as_str()) {
        flow["stage"] = json!("render");
        flow["waiting"] = json!(false);
        flow["via"] = json!(via);
        write_flow(job, flow);
        return Ok(None);
    }
    // the scene the owner reads is the scene that will be drawn
    let _ = std::fs::create_dir_all(job.join("src"));
    let scene_file = job.join("src").join("scene.json");
    if std::fs::read_to_string(&scene_file).map(|s| scene_key(&s)).ok().as_deref() != Some(key.as_str()) {
        std::fs::write(&scene_file, text).map_err(|e| e.to_string())?;
    }
    // ISSUE-279: the owner sees each shot as a picture, not only as a table of words
    let board = job.join("src").join("board");
    if read(&board.join("key.txt")) != key {
        if let Ok(scene) = serde_json::from_str::<Value>(text) {
            if let Err(e) = crate::styles::board_frames(&st.root, via, &scene, &key, &board) {
                eprintln!("storyboard stills: {e}");
            }
        }
    }
    let mut qid = Value::Null;
    if let Some(id) = idea {
        let c = st.db.lock();
        // one open storyboard question at a time
        if let Some(old) = flow["qid"].as_i64() {
            let _ = c.execute("UPDATE questions SET answer='(สตอรี่บอร์ดใหม่มาแทน)', answered=?2 WHERE id=?1 AND answer IS NULL", rusqlite::params![old, crate::db::now()]);
        }
        if crate::db::insert_question(&c, id, QUESTION, &[APPROVE.to_string(), CHANGE.to_string()], None).is_ok() {
            qid = json!(c.last_insert_rowid());
        }
        crate::db::log_event(&c, "media", Some(id), "🎬 สตอรี่บอร์ดและบทพูดพร้อมแล้ว — รอเจ้าของอนุมัติก่อนทำวิดีโอ");
        let _ = c.execute("UPDATE ideas SET summary=?2, updated=?3 WHERE id=?1", rusqlite::params![id, "รอเจ้าของอนุมัติสตอรี่บอร์ด", crate::db::now()]);
    }
    write_flow(job, json!({ "stage": "storyboard", "waiting": true, "key": key, "via": via, "qid": qid, "notes": flow["notes"].clone() }));
    Ok(Some(json!({
        "held": true,
        "message": "เก็บสตอรี่บอร์ดและบทไว้ให้เจ้าของอนุมัติแล้ว — ยังไม่ทำวิดีโอ (แอปจะทำเองเมื่อเจ้าของกดอนุมัติ). ตอนนี้: เขียน REPORT.md สั้นๆ (เรื่องย่อ + ลิงก์ src/storyboard.md) และ STATUS.json summary = \"รอเจ้าของอนุมัติสตอรี่บอร์ด\" แล้วหยุด ไม่ต้องรัน ia style ซ้ำ",
    })))
}

/// The step the job is on: 1 concept · 2 storyboard · 3 approve · 4 render · 5 result, and whether it waits for the
/// owner (`waiting`) or for the bot / the app.
pub fn stage(st: &AppState, id: i64) -> Value {
    let Ok((idea, job)) = job_of(st, id) else { return Value::Null };
    let flow = read_flow(&job);
    let src = job.join("src");
    let (story_t, scene_t) = (mtime(&src.join("story.md")), mtime(&src.join("scene.json")));
    let video = last_video(&job);
    let video_t = video.as_ref().map(|v| v.1).unwrap_or(0);
    let open_q = crate::db::questions(&st.db.lock(), Some(id), true).map(|v| !v.is_empty()).unwrap_or(false);
    let busy = matches!(idea.status.as_str(), "active" | "inbox");
    let updated = flow["updated"].as_i64().unwrap_or(0);
    let s = flow["stage"].as_str().unwrap_or("");
    let (step, waiting) = if s == "render" && video_t < updated {
        (4, false)
    } else if s == "failed" {
        (3, true)
    } else if s == "storyboard" && flow["waiting"].as_bool() == Some(true) {
        (3, true)
    } else if s == "redo" && video_t < updated {
        (if flow["from"].as_str() == Some("concept") { 1 } else { 2 }, open_q)
    } else if video_t > 0 && video_t + 5 >= scene_t && !(busy && scene_t > video_t) {
        (5, false)
    } else if scene_t > 0 && scene_t >= story_t {
        (if busy { 4 } else { 3 }, !busy)
    } else if story_t > 0 {
        if open_q { (1, true) } else { (2, false) }
    } else {
        (1, open_q)
    };
    json!({ "step": step, "waiting": waiting, "error": flow["error"], "auto": auto(&st.db.lock()) })
}

/// ISSUE-279: draw a storyboard's stills off the UI thread (a storyboard made before stills existed, or whose drawing
/// failed at the gate) — once per folder at a time; the page shows them on its next refresh.
fn draw_stills_later(root: PathBuf, via: String, scene: Value, key: String, dir: PathBuf) {
    static BUSY: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    {
        let mut b = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if b.contains(&dir) {
            return;
        }
        b.push(dir.clone());
    }
    // a scene whose stills could not be drawn is not tried again on every refresh
    if read(&dir.with_extension("failed")) == key {
        BUSY.lock().unwrap_or_else(|e| e.into_inner()).retain(|d| d != &dir);
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = crate::styles::board_frames(&root, &via, &scene, &key, &dir) {
            eprintln!("storyboard stills: {e}");
            let _ = std::fs::write(dir.with_extension("failed"), &key);
        }
        BUSY.lock().unwrap_or_else(|e| e.into_inner()).retain(|d| d != &dir);
    });
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

fn str_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// What a person in a shot is: name, where (left / middle / right), doing what, with which face.
fn actor_line(cast: &Value, a: &Value) -> Value {
    let id = str_of(&a["id"]);
    let c = &cast[&id];
    let name = c["name"].as_str().map(String::from).unwrap_or_else(|| id.clone());
    let at = |x: f64| if x < 0.36 { "ซ้าย" } else if x > 0.64 { "ขวา" } else { "กลาง" };
    let mut wh = a["x"].as_f64().map(|x| at(x).to_string()).unwrap_or_default();
    if let Some(to) = a["to"].as_f64() {
        wh = format!("{wh} → {}", at(to));
    }
    let mut does: Vec<String> = Vec::new();
    for k in ["pose", "body", "emote"] {
        let v = str_of(&a[k]);
        if !v.is_empty() && v != "idle" {
            does.push(v);
        }
    }
    if let Some(t) = a["then"].as_object() {
        let then: Vec<String> = ["pose", "face", "emote"].iter().filter_map(|k| t.get(*k).map(str_of)).filter(|s| !s.is_empty()).collect();
        if !then.is_empty() {
            let on = t.get("on").map(str_of).filter(|s| !s.is_empty()).map(|w| format!(" ตอนพูด “{w}”")).unwrap_or_default();
            does.push(format!("แล้ว {}{on}", then.join(" ")));
        }
    }
    json!({ "name": name, "species": c["species"], "where": wh.trim(), "does": does.join(" · "), "face": str_of(&a["face"]) })
}

/// Everything the storyboard view shows, read from the job's files (no raw JSON for the owner).
pub fn view(st: &AppState, id: i64) -> R<Value> {
    let (idea, job) = job_of(st, id)?;
    let via = via_of(st, id).unwrap_or_default();
    let src = job.join("src");
    let scene: Value = serde_json::from_str(&read(&src.join("scene.json"))).unwrap_or(Value::Null);
    let cast = &scene["cast"];
    let shots = scene["shots"].as_array().cloned().unwrap_or_default();
    // who speaks with which voice: the same choice the render makes
    let setting = crate::db::get_setting(&st.db.lock(), "media_voice").unwrap_or_default();
    let lines = crate::voice::first_voice(&setting).map(|f| crate::voice::lines(&scene, f)).unwrap_or_default();
    let voice_name = |v: &str| {
        if v.contains("Premwadee") || v.contains("Achara") {
            "เสียงหญิง"
        } else if v.contains("Niwat") {
            "เสียงชาย"
        } else {
            "เสียงอื่น"
        }
    };
    // ISSUE-279: the stills drawn for this very scene (none when they belong to an older one)
    let stills = src.join("board");
    let key = scene_key(&read(&src.join("scene.json")));
    let fresh = !read(&stills.join("key.txt")).is_empty() && read(&stills.join("key.txt")) == key;
    if !fresh && !scene.is_null() {
        draw_stills_later(st.root.clone(), via.clone(), scene.clone(), key, stills.clone());
    }
    let mut t = 0.0;
    let board: Vec<Value> = shots
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let props: Vec<String> = s["props"].as_array().map(|l| l.iter().map(|p| str_of(&p["icon"])).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
            let sounds: Vec<String> = s["sfx"].as_array().map(|l| l.iter().map(|x| str_of(&x["sound"])).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
            let place = [str_of(&s["bg"]), str_of(&s["time"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
            let dur = s["dur"].as_f64().unwrap_or(3.0);
            let at = t;
            t += dur;
            let spoken = lines.iter().find(|l| l.shot == i);
            let (who, text) = if let Some(w) = s["say"]["who"].as_str().filter(|_| !s["say"]["text"].is_null()) {
                (cast[w]["name"].as_str().unwrap_or(w).to_string(), str_of(&s["say"]["text"]))
            } else {
                ("คนเล่า".to_string(), [str_of(&s["narrate"]), str_of(&s["speak"])].into_iter().find(|x| !x.is_empty()).unwrap_or_default())
            };
            json!({
                "n": i + 1, "at": at, "dur": dur,
                "see": str_of(&s["see"]), "result": str_of(&s["result"]), "action": str_of(&s["action"]),
                "place": place, "cam": str_of(&s["cam"]), "caption": str_of(&s["caption"]), "big": str_of(&s["big"]),
                "actors": s["actors"].as_array().map(|l| l.iter().map(|a| actor_line(cast, a)).collect::<Vec<_>>()).unwrap_or_default(),
                "props": props, "sounds": sounds,
                "who": if text.is_empty() { String::new() } else { who }, "line": text,
                "voice": spoken.map(|l| voice_name(&l.voice)).unwrap_or(""),
                "pic": Some(stills.join(format!("shot-{:02}.jpg", i + 1))).filter(|p| fresh && p.is_file()).map(|p| p.display().to_string()),
            })
        })
        .collect();
    let people: Vec<Value> = cast
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(k, c)| {
                    let v = lines.iter().find(|l| &l.who == k).map(|l| voice_name(&l.voice)).unwrap_or("");
                    json!({ "key": k, "name": c["name"], "species": c["species"], "role": c["role"], "voice": v })
                })
                .collect()
        })
        .unwrap_or_default();
    let video = last_video(&job);
    let check = video.as_ref().map(|v| v.0.with_extension("check.jpg")).filter(|p| p.is_file());
    let meta: Value = video.as_ref().and_then(|v| std::fs::read_to_string(v.0.with_extension("check.json")).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    let flow = read_flow(&job);
    let question = crate::db::questions(&st.db.lock(), Some(id), true).ok().and_then(|v| v.last().map(|q| json!({ "id": q.id, "text": q.question, "options": q.options })));
    Ok(json!({
        "id": id, "title": idea.title, "status": idea.status, "via": via, "label": crate::styles::label(&via),
        "stage": stage(st, id),
        "concept": read(&src.join("story.md")),
        "storyboard": read(&src.join("storyboard.md")),
        "message": scene["message"], "mood": scene["mood"], "scene_title": scene["title"], "lead": scene["lead"], "activity": scene["activity"],
        "cast": people, "shots": board, "seconds": t,
        "has_scene": !scene.is_null(),
        "question": question,
        "notes": flow["notes"], "error": flow["error"], "render_note": flow["note"],
        "video": video.map(|v| v.0.display().to_string()),
        "check": check.map(|p| p.display().to_string()),
        "repeat": meta["repeat_percent"],
    }))
}

/// Answer the bot's open question on this idea quietly (the flow acts on it itself, no extra steer).
fn close_question(st: &AppState, qid: Option<i64>, answer: &str) {
    if let Some(q) = qid {
        let _ = crate::db::answer_question(&st.db.lock(), q, answer);
    }
}

/// Approve the step the job waits on: the concept → the bot goes on to the storyboard; the storyboard → the app
/// renders the film now (no AI).
pub fn approve(app: &AppHandle, id: i64) -> R<String> {
    let st = app.state::<AppState>();
    let (idea, job) = job_of(&st, id)?;
    let step = stage(&st, id)["step"].as_i64().unwrap_or(0);
    if step <= 2 {
        let open = crate::db::questions(&st.db.lock(), Some(id), true).map_err(|e| e.to_string())?;
        let Some(q) = open.last() else { return Err("ยังไม่มีเรื่องย่อรออนุมัติ — บอทกำลังเขียนอยู่".into()) };
        crate::commands::answer_question(app.clone(), app.state::<AppState>(), q.id, "ทำเลย — เรื่องนี้ใช้ได้ เขียนสตอรี่บอร์ดและบทพูดต่อ".into())?;
        // the bot may have stopped already: make sure it picks the job up again
        if !matches!(idea.status.as_str(), "active" | "inbox" | "done" | "ready") {
            crate::scheduler::steer(&st, id, "เจ้าของอนุมัติเรื่องย่อแล้ว — เขียน src/storyboard.md และ src/scene.json แล้วรัน ia style (แอปจะเก็บไว้ให้เจ้าของดูก่อนทำวิดีโอ)").map_err(|e| e.to_string())?;
        }
        let mut flow = read_flow(&job);
        flow["stage"] = json!("redo");
        flow["from"] = json!("storyboard");
        flow["waiting"] = json!(false);
        write_flow(&job, flow);
        return Ok("อนุมัติเรื่องย่อแล้ว — บอทจะเขียนสตอรี่บอร์ดและบทพูดต่อ".into());
    }
    let text = read(&job.join("src").join("scene.json"));
    if text.trim().is_empty() {
        return Err("ยังไม่มีสตอรี่บอร์ด".into());
    }
    let mut flow = read_flow(&job);
    if flow["stage"] == "render" && crate::db::now() - flow["updated"].as_i64().unwrap_or(0) < 900 && last_video(&job).map(|v| v.1).unwrap_or(0) < flow["updated"].as_i64().unwrap_or(0) {
        return Err("กำลังทำวิดีโออยู่แล้ว".into());
    }
    let via = via_of(&st, id).or_else(|| flow["via"].as_str().map(String::from)).filter(|v| is_film(v)).ok_or("งานนี้ไม่ใช่วิดีโอเล่าเรื่อง")?;
    close_question(&st, flow["qid"].as_i64(), APPROVE);
    flow["approved"] = json!(scene_key(&text));
    flow["stage"] = json!("render");
    flow["waiting"] = json!(false);
    flow["error"] = Value::Null;
    write_flow(&job, flow);
    render(app, id, via, text, idea.title, job);
    Ok("อนุมัติแล้ว — แอปกำลังทำวิดีโอ (ไม่ใช้ AI) ประมาณ 1–3 นาที".into())
}

fn render(app: &AppHandle, id: i64, via: String, text: String, title: String, job: PathBuf) {
    let app = app.clone();
    {
        let st = app.state::<AppState>();
        let c = st.db.lock();
        let _ = c.execute("UPDATE ideas SET summary='กำลังทำวิดีโอจากสตอรี่บอร์ดที่อนุมัติ', updated=?2 WHERE id=?1", rusqlite::params![id, crate::db::now()]);
        crate::db::log_event(&c, "media", Some(id), "🎬 เจ้าของอนุมัติสตอรี่บอร์ด — แอปเริ่มทำวิดีโอ");
    }
    let _ = app.emit("state-changed", ());
    std::thread::spawn(move || {
        let st = app.state::<AppState>();
        let r = crate::styles::make(&st, Some(id), &via, &text, &job.join("media"));
        let mut flow = read_flow(&job);
        let line = match r {
            Ok(v) => {
                let file = PathBuf::from(v["file"].as_str().unwrap_or(""));
                let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                let note = v["note"].as_str().unwrap_or("").to_string();
                flow["stage"] = json!("done");
                flow["note"] = json!(note);
                write_flow(&job, flow);
                let check = file.with_extension("check.jpg");
                let mut block = format!("## วิดีโอจากสตอรี่บอร์ดที่อนุมัติ\n- ไฟล์: [{name}](media/{name})\n");
                if check.is_file() {
                    let c = check.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    block.push_str(&format!("- ภาพตรวจทุกช็อต: ![ภาพตรวจ](media/{c})\n"));
                }
                if !note.is_empty() {
                    block.push_str(&format!("- ข้อสังเกตจากการตรวจ: {note}\n"));
                }
                let report = job.join("REPORT.md");
                let old = read(&report);
                let new = match old.split_once('\n') {
                    Some((head, rest)) if head.starts_with('#') => format!("{head}\n\n{block}\n{rest}"),
                    _ if old.trim().is_empty() => format!("# {title}\n\n{block}"),
                    _ => format!("{block}\n{old}"),
                };
                let _ = std::fs::write(&report, new);
                let summary = format!("ทำวิดีโอแล้ว ({name}) — อยากแก้ กด “ดูสตอรี่บอร์ด” แล้ว “ขอแก้”");
                let c = st.db.lock();
                let _ = c.execute("UPDATE ideas SET status='done', summary=?2, updated=?3 WHERE id=?1", rusqlite::params![id, summary, crate::db::now()]);
                format!("🎬 ไอเดีย #{id}: ทำวิดีโอจากสตอรี่บอร์ดแล้ว — {name}")
            }
            Err(e) => {
                flow["stage"] = json!("failed");
                flow["error"] = json!(e);
                write_flow(&job, flow);
                format!("🎬 ไอเดีย #{id}: ทำวิดีโอไม่สำเร็จ ({e}) — กด “ขอแก้” ให้บอทแก้ฉาก")
            }
        };
        crate::db::log_event(&st.db.lock(), "media", Some(id), &line);
        st.push_log(line);
        let _ = app.emit("state-changed", ());
    });
}

/// "Change this": one line from the owner goes to the bot, which rewrites the step it is on and stops again.
pub fn change(app: &AppHandle, id: i64, text: &str) -> R<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("พิมพ์สั้นๆ ว่าอยากแก้อะไร".into());
    }
    let st = app.state::<AppState>();
    let (_, job) = job_of(&st, id)?;
    let step = stage(&st, id)["step"].as_i64().unwrap_or(0);
    let mut flow = read_flow(&job);
    let mut notes = flow["notes"].as_array().cloned().unwrap_or_default();
    notes.push(json!({ "at": crate::db::now(), "step": step, "text": text }));
    let concept = step <= 2;
    // the open question gets the change as its answer, so it is not asked again
    let open = crate::db::questions(&st.db.lock(), Some(id), true).unwrap_or_default();
    for q in &open {
        let _ = crate::db::answer_question(&st.db.lock(), q.id, &format!("ขอแก้: {text}"));
    }
    flow["notes"] = json!(notes);
    flow["stage"] = json!("redo");
    flow["from"] = json!(if concept { "concept" } else { "storyboard" });
    flow["waiting"] = json!(false);
    flow["error"] = Value::Null;
    write_flow(&job, flow);
    let ask = if concept {
        format!("เจ้าของขอแก้เรื่องย่อ: \"{text}\" — แก้ src/story.md ตามนี้ ใส่บทย่อใหม่บนสุดของ REPORT.md แล้วถามเจ้าของอีกครั้งด้วย ia question ว่าใช้ได้ไหม แล้วหยุด (ยังไม่ทำสตอรี่บอร์ด)")
    } else {
        format!("เจ้าของขอแก้สตอรี่บอร์ด/บทพูด: \"{text}\" — แก้ src/story.md (ถ้าเรื่องเปลี่ยน) src/storyboard.md และ src/scene.json ตามนี้ แล้วรัน ia style อีกครั้ง (แอปจะเก็บไว้ให้เจ้าของอนุมัติก่อนทำวิดีโอ)")
    };
    crate::scheduler::steer(&st, id, &ask).map_err(|e| e.to_string())?;
    let _ = app.emit("state-changed", ());
    Ok(if concept { "ส่งให้บอทแก้เรื่องย่อแล้ว — เสร็จแล้วจะรอให้ดูอีกครั้ง" } else { "ส่งให้บอทแก้สตอรี่บอร์ดแล้ว — เสร็จแล้วจะรอให้ดูอีกครั้ง" }.into())
}

/// The owner answered the storyboard question from anywhere (the question list, the phone): act on it here.
/// `true` = it was the storyboard question and it is handled.
pub fn on_answer(app: &AppHandle, idea: i64, qid: i64, answer: &str) -> bool {
    let st = app.state::<AppState>();
    let Ok((_, job)) = job_of(&st, idea) else { return false };
    let flow = read_flow(&job);
    if flow["qid"].as_i64() != Some(qid) {
        return false;
    }
    let a = answer.trim();
    let r = if a == APPROVE || a.starts_with("อนุมัติ") || a == "ทำเลย" || a.eq_ignore_ascii_case("ok") {
        approve(app, idea)
    } else {
        change(app, idea, a.trim_start_matches("ขอแก้").trim_start_matches(|c: char| c == ':' || c == ' ' || c == '(').trim())
    };
    if let Err(e) = r {
        st.push_log(format!("🎬 ไอเดีย #{idea}: {e}"));
    }
    true
}

/// For the bot's brief (media.rs `lean_prompt`): the steps it walks and where it stops.
pub fn brief_note(auto_on: bool) -> String {
    if auto_on {
        "- **ลำดับงาน (เจ้าของเปิดอนุมัติอัตโนมัติ):** เขียน src/story.md (เรื่องย่อ) → src/storyboard.md + src/scene.json → `ia style` ทำวิดีโอต่อได้เลย ไม่ต้องถามเจ้าของ (ข้าม ia question ในขั้น 1)\n".into()
    } else {
        "- **ลำดับงาน (แอปโชว์เป็นขั้นให้เจ้าของ):** 1) เรื่องย่อ src/story.md: logline · ตัวละคร · ฮุก 2 วินาทีแรก · ตอนจบ → ถามเจ้าของแล้วหยุด · 2) สตอรี่บอร์ด src/storyboard.md + src/scene.json (ทุกช็อตมี see, ใครอยู่ไหนทำอะไร, หน้า, ของ, กล้อง, เสียง, บทพูด) → `ia style` แอปจะ**เก็บไว้ให้เจ้าของอนุมัติก่อน** (ยังไม่ทำวิดีโอ) → เขียน STATUS.json แล้วหยุด · 3) เมื่อเจ้าของอนุมัติ แอปทำวิดีโอเอง · ถ้าเจ้าของขอแก้ คำสั่งจะมาใน DIRECTIVES.md\n".into()
    }
}

#[tauri::command]
pub fn film_flow(app: AppHandle, st: State<AppState>, id: i64) -> R<Value> {
    // ISSUE-279: the window may read the storyboard stills (that folder only — the asset scope is media/ otherwise,
    // ISSUE-194); without this every still showed as a broken picture
    if let Ok((_, job)) = job_of(&st, id) {
        let board = job.join("src").join("board");
        let _ = std::fs::create_dir_all(&board);
        let _ = app.asset_protocol_scope().allow_directory(&board, false);
    }
    view(&st, id)
}

#[tauri::command]
pub fn film_flow_approve(app: AppHandle, id: i64) -> R<String> {
    approve(&app, id)
}

#[tauri::command]
pub fn film_flow_change(app: AppHandle, id: i64, text: String) -> R<String> {
    change(&app, id, &text)
}

#[tauri::command]
pub fn film_flow_auto(st: State<AppState>, on: bool) -> R<()> {
    crate::db::set_setting(&st.db.lock(), AUTO, if on { "1" } else { "0" }).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_scene_one_key_however_it_is_spaced() {
        let a = r#"{"title":"x","shots":[{"see":"a"}]}"#;
        let b = "{\n  \"title\": \"x\",\n  \"shots\": [ { \"see\": \"a\" } ]\n}";
        assert_eq!(scene_key(a), scene_key(b));
        assert_ne!(scene_key(a), scene_key(r#"{"title":"y","shots":[{"see":"a"}]}"#));
    }

    #[test]
    fn only_story_films_wait_for_the_owner() {
        assert!(is_film("stickman"));
        assert!(!is_film("top"));
        assert!(!is_film("quiz"));
    }

    #[test]
    fn a_shot_reads_as_people_doing_things() {
        let cast = json!({ "t": { "name": "เต่า", "species": "turtle" } });
        let a = actor_line(&cast, &json!({ "id": "t", "x": 0.2, "to": 0.8, "pose": "point", "face": "happy", "then": { "on": "ชนะ", "pose": "cheer" } }));
        assert_eq!(a["name"], "เต่า");
        assert_eq!(a["where"], "ซ้าย → ขวา");
        assert!(a["does"].as_str().unwrap().contains("point") && a["does"].as_str().unwrap().contains("ตอนพูด “ชนะ”"));
        assert_eq!(a["face"], "happy");
    }
}
