//! Making pictures (and helping with video) for ideas (ISSUE-183) — phase 1, free first.
//!
//! The **app** makes the picture, not the AI (like `ia shot`): every AI asks with `ia gen-image` or the MCP tool
//! `generate_image`, the app tries the owner's providers in order, keeps the keys to itself and writes one ledger
//! (`media_jobs`). Providers now:
//! - `codex`: Codex CLI's own image tool, on the owner's ChatGPT plan (no key; uses that plan's quota)
//! - `cloudflare`: Workers AI FLUX.1 schnell — free daily allowance with a free Cloudflare account (account id + token)
//! - `pollinations`: free, no key needed (slower; a key from enter.pollinations.ai raises the limits)
//! Pictures go to `<idea>/media/` (synced to the phone; a big one also gets a small `.thumb.jpg` the phone can take).
//! Video in phase 1 is made with code (ffmpeg / Manim / Motion Canvas) by the AI itself — see `rule()`.
//! Paid providers (fal.ai, Gemini/Veo, Kling, Seedance…) and the money guard are on the roadmap (docs/ROADMAP.md).

use crate::state::AppState;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;

pub const PROVIDERS: &[(&str, &str, &str)] = &[
    ("codex", "Codex (แพ็กเกจ ChatGPT)", "ใช้เครื่องมือสร้างภาพของ Codex ด้วยบัญชี Codex ที่ล็อกอินไว้ — ไม่ต้องมี key แต่ใช้โควต้าของแพ็กเกจนั้น"),
    ("cloudflare", "Cloudflare Workers AI (FLUX schnell)", "ฟรีวันละประมาณ 500 ภาพด้วยบัญชี Cloudflare ฟรี — ใส่ Account ID และ API token (สิทธิ์ Workers AI)"),
    ("pollinations", "Pollinations", "ฟรี ไม่ต้องมี key (ช้ากว่า อาจมีลายน้ำ) — ใส่ key จาก enter.pollinations.ai เพื่อเพิ่มลิมิตได้"),
];
const DEFAULT_ORDER: &str = "codex,cloudflare,pollinations";
const THUMB_OVER: u64 = 480 * 1024;

pub fn migrate(c: &Connection) {
    let _ = c.execute_batch(
        "CREATE TABLE IF NOT EXISTS media_jobs (
            id INTEGER PRIMARY KEY,
            ts INTEGER NOT NULL,
            idea_id INTEGER,
            kind TEXT NOT NULL,
            provider TEXT NOT NULL,
            prompt TEXT NOT NULL,
            path TEXT NOT NULL DEFAULT '',
            cost_usd REAL NOT NULL DEFAULT 0,
            status TEXT NOT NULL,
            error TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS media_ideas (idea_id INTEGER PRIMARY KEY, kind TEXT NOT NULL, via TEXT NOT NULL DEFAULT 'auto');",
    );
    // which model made each picture and what it cost in tokens (ISSUE-211). tokens: > 0 counted · 0 not known (yet) ·
    // -1 counted on the round's last picture · -2 a tool that uses no tokens
    for col in ["model TEXT NOT NULL DEFAULT ''", "run_id INTEGER", "tokens INTEGER NOT NULL DEFAULT 0"] {
        let _ = c.execute(&format!("ALTER TABLE media_jobs ADD COLUMN {col}"), []);
    }
}

/// Who is making pictures for this idea right now (ISSUE-211): the bot's run on it ("account · model", and the run,
/// whose tokens the history shows), else the open chat's "account · model".
fn maker(st: &AppState, idea: Option<i64>) -> (String, Option<i64>) {
    let Some(id) = idea else { return (String::new(), None) };
    let (run, acct, chat) = {
        let rt = st.rt.lock();
        (rt.current.as_ref().filter(|c| c.idea_id == id).map(|c| c.run_id), rt.account.clone(), rt.sessions.get(&id).map(|s| s.ai.clone()))
    };
    if let Some(run) = run {
        let c = st.db.lock();
        let model: String = c.query_row("SELECT model FROM runs WHERE id=?1", [run], |r| r.get(0)).unwrap_or_default();
        let (aid, kind) = acct.map(|a| (a.id, a.kind)).unwrap_or_default();
        return (crate::remote::ai_label(&c, &aid, &kind, &kind, Some(&model), &model), Some(run));
    }
    (chat.unwrap_or_default(), None)
}

/// Pictures already looked for in the agents' logs without a match (not looked for again while the app runs).
static NO_TURN: std::sync::LazyLock<parking_lot::Mutex<std::collections::HashSet<i64>>> = std::sync::LazyLock::new(Default::default);

/// Pictures drawn with code in a chat the app could not count live (Mistral Vibe, Claude Code — and everything made
/// before ISSUE-211): fill in the model and the turn's tokens from the agent's own log, once the turn is over
/// (ISSUE-212). The turn's tokens go on its last picture, the others say "counted on the last one".
pub fn fill_costs(st: &AppState, idea_id: i64) {
    let rows: Vec<(i64, i64)> = {
        let c = st.db.lock();
        c.prepare("SELECT id, ts FROM media_jobs WHERE idea_id=?1 AND status='ok' AND provider='code' AND run_id IS NULL AND tokens=0 ORDER BY id")
            .and_then(|mut s| s.query_map([idea_id], |r| Ok((r.get(0)?, r.get(1)?))).map(|it| it.flatten().collect()))
            .unwrap_or_default()
    };
    let skip = NO_TURN.lock().clone();
    let rows: Vec<(i64, i64)> = rows.into_iter().filter(|(id, _)| !skip.contains(id)).collect();
    if rows.is_empty() {
        return;
    }
    let Ok(idea) = crate::db::get_idea(&st.db.lock(), idea_id) else { return };
    let dir = crate::workspace::idea_dir(&st.ws, &idea.slug);
    // a transcript in ~/.claude is this PC's own sign-in: name its account like the rest of the app does
    let own = crate::accounts::list(&st.db.lock()).into_iter().find(|a| a.kind == "claude" && a.home.is_empty() && !a.uses_key() && !crate::omniroute::is(a)).map(|a| a.id).unwrap_or_default();
    let label = |account: &str, model: &str| {
        let c = st.db.lock();
        let account = if account.is_empty() { own.as_str() } else { account };
        crate::remote::ai_label(&c, account, "Claude", "claude", (!model.is_empty()).then_some(model), model)
    };
    let now = crate::db::now();
    let mut turns: Vec<(crate::pic_cost::Turn, Vec<i64>)> = Vec::new();
    for (id, ts) in rows {
        match crate::pic_cost::turn_at(&st.root, idea_id, &dir, ts, &label) {
            Some(t) if t.done => match turns.iter_mut().find(|(x, _)| x.key == t.key) {
                Some((_, ids)) => ids.push(id),
                None => turns.push((t, vec![id])),
            },
            Some(_) => {}
            None if ts < now - 600 => {
                NO_TURN.lock().insert(id);
            }
            None => {}
        }
    }
    let c = st.db.lock();
    for (t, ids) in turns {
        let last = *ids.iter().max().unwrap_or(&0);
        for id in ids {
            let tok = if id != last { -1 } else if t.tokens > 0 { t.tokens } else { -3 };
            let _ = c.execute("UPDATE media_jobs SET tokens=?1, model=CASE WHEN model='' OR model LIKE '%\u{0e04}\u{0e48}\u{0e32}\u{0e40}\u{0e23}\u{0e34}\u{0e48}\u{0e21}\u{0e15}\u{0e49}\u{0e19}%' THEN ?2 ELSE model END WHERE id=?3", params![tok, t.model, id]);
        }
    }
}

/// The model behind a picture tool, in plain words.
fn image_model(source: &str) -> &'static str {
    match source {
        s if s.starts_with("codex:") => "gpt-image (Codex)",
        "cloudflare" => "FLUX.1 schnell",
        "pollinations" => "flux (Pollinations)",
        _ => "",
    }
}

/// "tokens used: 12,345" (or the number on the next line) at the end of `codex exec`'s output.
fn codex_tokens(out: &str) -> i64 {
    let Some(i) = out.rfind("tokens used") else { return 0 };
    let rest = &out[i + "tokens used".len()..];
    let n: String = rest.trim_start_matches(|c: char| !c.is_ascii_digit()).chars().take_while(|c| c.is_ascii_digit() || *c == ',').filter(|c| c.is_ascii_digit()).collect();
    n.parse().unwrap_or(0)
}

/// A chat turn finished with its token count (Codex reports one per turn): it goes on the last picture the turn made,
/// the turn's other pictures say "counted on the last one" (ISSUE-211).
pub fn settle_turn_tokens(st: &AppState, idea: i64, since: i64, total: i64) {
    if since <= 0 || total <= 0 {
        return;
    }
    let c = st.db.lock();
    let last: Option<i64> = c
        .query_row("SELECT max(id) FROM media_jobs WHERE idea_id=?1 AND ts>=?2 AND status='ok' AND run_id IS NULL AND tokens=0", params![idea, since], |r| r.get(0))
        .ok()
        .flatten();
    if let Some(l) = last {
        let _ = c.execute("UPDATE media_jobs SET tokens=-1 WHERE idea_id=?1 AND ts>=?2 AND status='ok' AND run_id IS NULL AND tokens=0 AND id<>?3", params![idea, since, l]);
        let _ = c.execute("UPDATE media_jobs SET tokens=?1 WHERE id=?2", params![total, l]);
    }
}

/// A picture or short video made with code: one short brief instead of the whole build stage (ISSUE-191).
/// #39 took 17 steps on a 21 KB brief (other ideas, skills, tools, a web server check) = 1060k tokens counted.
pub fn lean_prompt(st: &AppState, idea: &crate::db::Idea) -> Option<String> {
    let (kind, via): (String, String) = st.db.lock().query_row("SELECT kind, via FROM media_ideas WHERE idea_id=?1", [idea.id], |r| Ok((r.get(0)?, r.get(1)?))).ok()?;
    let ia = crate::remote::ia_path();
    let ask = if idea.body.trim().is_empty() { idea.title.clone() } else { idea.body.clone() };
    let head = format!(
        "# งาน: {title} (ไอเดีย #{id})\n\nสิ่งที่เจ้าของอยากได้: {ask}\n\n\
         - อ่านแค่ DIRECTIVES.md (คำสั่งล่าสุด) และสรุปบนสุดของ REPORT.md ถ้ามี (ยึดปี/ตัวเลข/สไตล์ที่ใช้ไปแล้ว ถ้าทำตามนั้นไม่ได้ให้บอกตรงๆ) ไม่ต้องอ่านไฟล์อื่น ไม่ต้องค้นเว็บ ไม่ต้องสร้าง prototype ไม่ต้องเปิดเซิร์ฟเวอร์\n",
        title = idea.title,
        id = idea.id,
    );
    let end = "- จบแล้ว: เขียน `REPORT.md` สั้นๆ 2–3 บรรทัด (ลิงก์ไฟล์ผลงานแบบ `[ชื่อ](media/ชื่อไฟล์)`) และ `STATUS.json` = `{\"summary\":\"สรุป 1 บรรทัด\"}` แล้วหยุด\n- ห้าม git commit · ห้ามสมัคร/จ่ายเงิน\n";
    let body = if crate::styles::is_style(&via) {
        let flow = if crate::storyflow::is_film(&via) { crate::storyflow::brief_note(crate::storyflow::auto(&st.db.lock())) } else { String::new() };
        flow + &crate::styles::brief(&via, &ia).replace("<ID>", &idea.id.to_string()) + &crate::styles::recent_films(&st.root, &via)
    } else if kind == "video" {
        let ff = crate::video::ffmpeg(&st.root).map(|f| format!("`{}`", f.0.display())).unwrap_or_else(|| "ffmpeg".into());
        let how = match via.as_str() {
            "html" => "motion graphic ด้วยหน้า HTML ที่เคลื่อนไหว (GSAP หรือ CSS animation) แล้วบันทึกด้วย `ia record`",
            "manim" => "แอนิเมชันอธิบายด้วย Manim (`uvx manim`)",
            "motion" => "motion graphic ด้วย Motion Canvas หรือ Remotion (`npx`)",
            "slides" => "สไลด์ภาพ + ข้อความด้วย ffmpeg",
            _ => "ที่เหมาะกับเรื่องที่สุด (ข้อความไทย/อินโฟกราฟิก/motion → HTML + `ia record` · สมการ/กราฟคณิต → Manim · ภาพนิ่งต่อกัน → ffmpeg)",
        };
        // how to record an animated page (ISSUE-265): one recorder, frame-exact, Thai text shaped by the browser
        let rec = if matches!(via.as_str(), "html" | "auto" | "") {
            format!(
                "- **HTML → MP4**: เขียน `src/<ชื่อ>.html` ขนาดเท่าวิดีโอ (ค่าเริ่มต้น 1080×1920 แนวตั้ง) ข้อความไทยใช้ font-family 'IBM Plex Sans Thai' (แอปใส่ฟอนต์ให้เอง) \
                 ทำให้เคลื่อนไหวด้วย GSAP (`<script src=\"https://cdn.jsdelivr.net/npm/gsap@3.13.0/dist/gsap.min.js\"></script>` timeline เดียว) หรือ CSS `@keyframes` \
                 แล้ว `\"{ia}\" record src/<ชื่อ>.html media/<ชื่อ>.mp4 [--secs 15] [--size 1920x1080] [--sound media/<เสียง>.mp3]` \
                 แอปเลื่อนเวลา GSAP/CSS ไปทีละเฟรมเอง (30 fps ลื่น ไม่หลุดเฟรม) ไม่ต้องตั้ง --secs ถ้าแอนิเมชันมีความยาวชัด · canvas/โค้ดวาดเอง: กำหนด `window.__frame = (t) => {{ ... }}` (t = วินาที) · \
                 ห้ามพึ่ง setTimeout/Date.now/requestAnimationFrame ในการจับจังหวะ · ห้ามติดตั้ง Playwright/Puppeteer/MoviePy (แอปบันทึกให้แล้ว)\n\
                 - **ของเสริมในหน้า HTML (ใช้เมื่อเข้ากับเรื่อง):** \
                 **Lottie** = แอนิเมชันสำเร็จรูป เช่นอีโมจิขยับ (`<script src=\"https://cdn.jsdelivr.net/npm/lottie-web@5.12.2/build/player/lottie.min.js\"></script>`) \
                 อีโมจิขยับฟรีของ Google: ดาวน์โหลด `https://fonts.gstatic.com/s/e/notoemoji/latest/<รหัส emoji เช่น 1f525>/lottie.json` แล้วเก็บเป็น `src/<ชื่อ>.js` รูปแบบ `window.<ชื่อ> = <json>;` \
                 (หน้าไฟล์ในเครื่องอ่าน .json ตรงๆ ไม่ได้) แล้ว `lottie.loadAnimation({{ container, renderer: 'svg', loop: false, autoplay: false, animationData: window.<ชื่อ> }})` แอปเลื่อนเฟรม Lottie เอง \
                 ใบอนุญาต CC BY 4.0 → ใส่เครดิต “Noto Emoji animation by Google” ใน REPORT.md · \
                 **Rough.js** = ลายเส้นวาดมือ/ไวท์บอร์ด (`<script src=\"https://cdn.jsdelivr.net/npm/roughjs@4.6.6/bundled/rough.js\"></script>`, `rough.svg(svg)`) \
                 ใส่ `seed` ตายตัวทุกรูป (ไม่งั้นเส้นสั่นทุกเฟรม) และทำให้ค่อยๆ วาดด้วย GSAP DrawSVGPlugin (`https://cdn.jsdelivr.net/npm/gsap@3.13.0/dist/DrawSVGPlugin.min.js`)\n"
            )
        } else {
            String::new()
        };
        format!(
            "- ทำวิดีโอสั้น ≤ 60 วินาที ≤ 1080p แบบ{how} ใช้ ffmpeg ที่ {ff} · ภาพประกอบใช้ `\"{ia}\" gen-image` หรือ `\"{ia}\" render` ได้\n{rec}\
             - โค้ด/สคริปต์ (HTML, Manim, Motion Canvas, ffmpeg) เก็บใน `src/` · MP4 ที่ render แล้วเก็บที่ `media/<ชื่อสั้นภาษาอังกฤษ>.mp4` · ตรวจผลครั้งเดียว (ffprobe ดูความยาว/ขนาด) แก้ได้ไม่เกิน 1 ครั้ง\n"
        )
    } else if via == "code" || (via == "auto" && looks_like_code(&ask)) {
        format!(
            "- วาดด้วยโค้ด: เขียน SVG ไฟล์เดียว (หรือ HTML ถ้าจำเป็น) ที่ `media/<ชื่อสั้นภาษาอังกฤษ>.svg` ข้อความไทยใช้ font-family 'IBM Plex Sans Thai' (ฟอนต์เดียวกับแอป ตัวหนังสือในกราฟ/แผนภูมิด้วย — ตอน render แอปใส่ไฟล์ฟอนต์ให้เอง)\n\
             - แปลงเป็น PNG: `\"{ia}\" render media/<ชื่อ>.svg media/<ชื่อ>.png` แล้วเปิดดูภาพ 1 ครั้ง\n\
             - **render รวมไม่เกิน 3 ครั้ง** (แก้ได้ 2 ครั้ง) ถ้ายังไม่ดีพอให้จบและบอกตรงๆ ใน REPORT.md ว่าอะไรยังไม่ดี\n"
        )
    } else {
        format!(
            "- สร้างภาพจริง (ไม่ใช่วาดด้วยโค้ด): เขียน prompt ภาษาอังกฤษที่ละเอียด แล้วรัน `\"{ia}\" gen-image \"<prompt>\" media/<ชื่อสั้นภาษาอังกฤษ>.png{via_arg}`\n\
             - เปิดดูภาพ 1 ครั้ง ไม่ตรงก็สร้างใหม่ได้อีกไม่เกิน 1 ครั้ง · ถ้าสร้างไม่ได้ 2 ครั้ง ให้วาดด้วยโค้ดแทน (SVG แล้ว `\"{ia}\" render`)\n",
            via_arg = if matches!(via.as_str(), "" | "auto") { String::new() } else { format!(" --via {via}") },
        )
    };
    Some(format!("{head}{body}{end}"))
}

/// How to make this idea's picture or video, for an AI chatting on it (ISSUE-228): the same brief a bot run gets
/// (story recipe, scene format, story-confirm step), kept in `MEDIA.md` — a chat never saw it before, so "follow the
/// brief" pointed at nothing. Not a media idea: the file goes.
pub fn write_chat_brief(st: &AppState, idea: &crate::db::Idea, dir: &Path) -> bool {
    match lean_prompt(st, idea) {
        Some(p) => std::fs::write(dir.join("MEDIA.md"), format!("# วิธีทำภาพ/วิดีโอของไอเดียนี้ (ไอเดีย #{})

{p}", idea.id)).is_ok(),
        None => {
            let _ = std::fs::remove_file(dir.join("MEDIA.md"));
            false
        }
    }
}

fn setting(c: &Connection, k: &str) -> String {
    crate::db::get_setting(c, k).unwrap_or_default()
}

/// On unless the owner turned it off (ISSUE-184: on from the start).
pub fn on(c: &Connection) -> bool {
    setting(c, "media_on") != "0"
}

/// One place a picture can come from (ISSUE-184): every Codex account the owner added is its own row, so each
/// person picks from what they have; then the free web services; Gemini accounts with an API key are listed but
/// wait for the money guard (phase 2).
#[derive(Clone, Debug)]
pub struct Source {
    pub id: String,
    pub label: String,
    pub note: String,
}

fn sources(st: &AppState) -> Vec<Source> {
    let accts = crate::accounts::list(&st.db.lock());
    let name = |a: &crate::accounts::Account| if a.label.trim().is_empty() { a.id.clone() } else { a.label.clone() };
    let mut v = vec![];
    for a in accts.iter().filter(|a| a.enabled && a.kind == "codex") {
        v.push(Source { id: format!("codex:{}", a.id), label: format!("Codex · {}", name(a)), note: PROVIDERS[0].2.into() });
    }
    for p in &PROVIDERS[1..] {
        v.push(Source { id: p.0.into(), label: p.1.into(), note: p.2.into() });
    }
    for a in accts.iter().filter(|a| a.enabled && a.kind == "gemini" && a.auth == "key") {
        v.push(Source {
            id: format!("gemini:{}", a.id),
            label: format!("Gemini · {} (Nano Banana / Veo)", name(a)),
            note: "ใช้ API key ของบัญชีนี้ — เสียเงินตามที่ Google คิด จะเลือกได้เมื่อมีเพดานเงินต่อเดือน (เฟส 2)".into(),
        });
    }
    v
}

/// The sources in the owner's order (`media_order`; the old single "codex" stands for every Codex account).
fn order(st: &AppState) -> Vec<Source> {
    let stored: Vec<String> = {
        let s = setting(&st.db.lock(), "media_order");
        (if s.is_empty() { DEFAULT_ORDER.to_string() } else { s }).split(',').map(|x| x.trim().to_string()).collect()
    };
    let rank = |id: &str| {
        stored.iter().position(|x| x == id).or_else(|| if id.starts_with("codex:") { stored.iter().position(|x| x == "codex") } else { None }).unwrap_or(usize::MAX)
    };
    let mut v = sources(st);
    v.sort_by_key(|s| rank(&s.id));
    v
}

fn off(c: &Connection) -> Vec<String> {
    setting(c, "media_off").split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

fn key_path(root: &Path, id: &str) -> PathBuf {
    root.join("data").join("media").join(id).join("key")
}

pub fn key(root: &Path, id: &str) -> String {
    std::fs::read_to_string(key_path(root, id)).map(|s| s.trim().to_string()).unwrap_or_default()
}

pub fn set_key(root: &Path, id: &str, k: &str) -> R<()> {
    if !PROVIDERS.iter().any(|p| p.0 == id) {
        return Err("ไม่รู้จักผู้ให้บริการนี้".into());
    }
    let p = key_path(root, id);
    if k.trim().is_empty() {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&p, k.trim()).map_err(|e| e.to_string())
}

/// A Codex account that can work now (the image tool runs on its plan).
fn codex_account(st: &AppState, id: &str) -> Option<crate::accounts::Account> {
    let c = st.db.lock();
    crate::accounts::usable(&c).into_iter().find(|a| a.kind == "codex" && a.id == id && crate::fallback::available(st, &c, &a.id))
}

/// Can this provider work now, and if not, why (for the settings card).
fn ready(st: &AppState, id: &str) -> Result<(), String> {
    match id {
        x if x.starts_with("codex:") => codex_account(st, &x[6..]).map(|_| ()).ok_or_else(|| "บัญชีนี้ใช้ไม่ได้ตอนนี้ (ปิดอยู่ ชนลิมิต หรือหลุดล็อกอิน)".to_string()),
        x if x.starts_with("gemini:") => Err("รอเพดานเงิน (เฟส 2)".into()),
        "cloudflare" => {
            let acct = setting(&st.db.lock(), "media_cf_account");
            if acct.is_empty() || key(&st.root, "cloudflare").is_empty() { Err("ใส่ Account ID และ API token ก่อน".into()) } else { Ok(()) }
        }
        "pollinations" => Ok(()),
        _ => Err("ไม่รู้จัก".into()),
    }
}

pub fn status(st: &AppState) -> Value {
    let (is_on, offs, cf) = {
        let c = st.db.lock();
        (on(&c), off(&c), setting(&c, "media_cf_account"))
    };
    let list: Vec<Value> = order(st)
        .iter()
        .map(|s| {
            let r = ready(st, &s.id);
            let has_key = !s.id.contains(':') && !key(&st.root, &s.id).is_empty();
            json!({ "id": s.id, "label": s.label, "note": s.note, "enabled": !offs.iter().any(|x| x == &s.id), "ready": r.is_ok(), "why": r.err().unwrap_or_default(), "has_key": has_key })
        })
        .collect();
    let ff = crate::video::ffmpeg(&st.root).map(|f| f.0.to_string_lossy().into_owned()).unwrap_or_default();
    let voice = crate::db::get_setting(&st.db.lock(), "media_voice").unwrap_or_default();
    json!({ "on": is_on, "providers": list, "cf_account": cf, "ffmpeg": ff, "voice": voice, "voice_status": crate::voice::status() })
}

/// The MCP server entry that gives a run the `generate_image` tool (None when the feature is off or nothing works).
pub fn mcp_entry(st: &AppState, idea_id: i64) -> Option<(String, Value)> {
    if !on(&st.db.lock()) || !any_ready(st) {
        return None;
    }
    Some(("idea-autopilot-media".into(), json!({ "command": crate::remote::ia_path(), "args": ["media-mcp", "--idea", idea_id.to_string()] })))
}

fn any_ready(st: &AppState) -> bool {
    let offs = off(&st.db.lock());
    order(st).iter().any(|s| !offs.contains(&s.id) && ready(st, &s.id).is_ok())
}

/// What the jot box offers when its picture / video button is on (ISSUE-184): "auto", drawing with code, then the
/// sources the owner has (only those that can make that kind of media).
/// Members of a team whose own AI can draw pictures (a Codex account): (role name, account id, account name) (ISSUE-185).
pub fn drawers(st: &AppState, team: &str) -> Vec<(String, String, String)> {
    let Some(t) = crate::teams::find(&st.root, team) else { return vec![] };
    let accts = crate::accounts::list(&st.db.lock());
    pick_drawers(&crate::teams::members(&st.root, &t), &accts)
}

fn pick_drawers(roles: &[crate::roles::Role], accts: &[crate::accounts::Account]) -> Vec<(String, String, String)> {
    roles
        .iter()
        .filter_map(|r| {
            let a = accts.iter().find(|a| a.id == r.account && a.enabled && a.kind == "codex")?;
            let role = if r.name.trim().is_empty() { r.slug.clone() } else { r.name.clone() };
            Some((role, a.id.clone(), if a.label.trim().is_empty() { a.id.clone() } else { a.label.clone() }))
        })
        .collect()
}

/// A source id as the owner knows it (`codex:codex01` → "Codex · Codex งาน", "code" → "วาดด้วยโค้ด").
pub fn source_label(st: &AppState, id: &str) -> String {
    if id == "code" {
        return "วาดด้วยโค้ด".into();
    }
    if id == "style" || crate::styles::is_style(id) {
        return if id == "style" { "แอปทำเอง ไม่ใช้ AI".into() } else { crate::styles::label(id) };
    }
    sources(st).into_iter().find(|s| s.id == id).map(|s| s.label).unwrap_or_else(|| id.to_string())
}

pub fn choices(st: &AppState, team: &str) -> Value {
    let offs = off(&st.db.lock());
    let mut image = vec![
        json!({ "id": "auto", "label": "อัตโนมัติ (เลือกตามสิ่งที่พิมพ์)", "ready": true, "group": "" }),
    ];
    // the picker shows 3 groups (ISSUE-217): "free" the app makes it by rules (no AI) · "code" an AI writes code (chat
    // tokens only, nothing paid per picture/video) · "gen" a picture / video AI makes it
    // rule-based styles the app makes itself, no AI (ISSUE-215)
    image.extend(crate::styles::choices("image"));
    image.push(json!({ "id": "code", "label": "วาดด้วยโค้ด — กราฟ แผนภาพ ข้อความไทย", "ready": true, "group": "code" }));
    let has_ff = crate::video::ffmpeg(&st.root).is_some();
    let mut video = vec![json!({ "id": "auto", "label": "อัตโนมัติ — AI เลือกวิธีทำด้วยโค้ด", "ready": true, "group": "" })];
    video.extend(crate::styles::choices("video").into_iter().map(|mut c| {
        if !has_ff {
            c["ready"] = json!(false);
            c["why"] = json!("ติดตั้ง ffmpeg ที่ ตั้งค่า → สร้างภาพและวิดีโอ ก่อน");
        }
        c
    }));
    video.extend([
        json!({ "id": "html", "label": "Motion graphic ข้อความไทย (HTML + GSAP)", "ready": true, "group": "code" }),
        json!({ "id": "slides", "label": "สไลด์ภาพ + ข้อความ (ffmpeg)", "ready": true, "group": "code" }),
        json!({ "id": "manim", "label": "แอนิเมชันอธิบาย (Manim)", "ready": true, "group": "code" }),
        json!({ "id": "motion", "label": "Motion graphic (Motion Canvas / Remotion)", "ready": true, "group": "code" }),
    ]);
    for s in order(st).into_iter().filter(|s| !offs.contains(&s.id)) {
        let r = ready(st, &s.id);
        let row = json!({ "id": s.id, "label": s.label, "ready": r.is_ok(), "why": r.err().unwrap_or_default(), "group": "gen" });
        if s.id.starts_with("gemini:") {
            video.push(json!({ "id": s.id, "label": s.label.replace("Nano Banana / Veo", "Veo"), "ready": false, "why": "รอเพดานเงิน (เฟส 2)", "group": "gen" }));
        }
        image.push(row);
    }
    let is_on = on(&st.db.lock());
    // what "อัตโนมัติ" uses first, and who in the team draws with their own account — for the jot box's sentence
    let first = order(st).into_iter().find(|s| !offs.contains(&s.id) && ready(st, &s.id).is_ok()).map(|s| s.label.split(" · ").last().unwrap_or(&s.label).split(" (").next().unwrap_or("").to_string());
    let team_name = crate::teams::find(&st.root, team).map(|t| t.name).unwrap_or_default();
    let drawers: Vec<Value> = drawers(st, team).into_iter().map(|(role, account, name)| json!({ "role": role, "account": account, "name": name })).collect();
    json!({ "on": is_on, "image": image, "video": video, "first": first, "team": { "name": team_name, "drawers": drawers } })
}

/// Pictures that code draws better than an image AI (exact numbers and Thai text, free, instant).
pub fn looks_like_code(prompt: &str) -> bool {
    let p = prompt.to_lowercase();
    const WORDS: &[&str] = &["chart", "charts", "graph", "graphs", "diagram", "diagrams", "flowchart", "flowcharts", "infographic", "infographics", "qr", "mindmap", "wireframe", "wireframes"];
    const THAI: &[&str] = &["กราฟ", "แผนภูมิ", "แผนภาพ", "แผนผัง", "ผังงาน", "ผังองค์กร", "ตาราง", "อินโฟกราฟิก", "คิวอาร์", "ไดอะแกรม", "โฟลว์ชาร์ต", "มายด์แมพ"];
    p.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| WORDS.contains(&w)) || p.contains("mind map") || p.contains("flow chart") || THAI.iter().any(|t| p.contains(t))
}

/// On/off + the app folder, kept for the AGENTS.md / SESSION.md writers that have no AppState.
static RULE_STATE: parking_lot::Mutex<Option<(bool, PathBuf)>> = parking_lot::Mutex::new(None);

/// Called at start and whenever `media_on` changes.
pub fn set_rule_state(is_on: bool, root: &Path) {
    *RULE_STATE.lock() = Some((is_on, root.to_path_buf()));
}

/// The lines in AGENTS.md / SESSION.md that tell an AI how to make pictures and video (empty when off).
pub fn rule(ia: &str) -> String {
    let Some((true, root)) = RULE_STATE.lock().clone() else {
        return String::new();
    };
    let ff = crate::video::ffmpeg(&root).map(|f| format!("`{}`", f.0.display())).unwrap_or_else(|| "ffmpeg (not installed yet — ask the owner to install it in Settings → Make images & video)".into());
    format!(
        "- **Pictures — code first when it must be exact**: charts, graphs, diagrams, flowcharts, tables, infographics, UI mockups, \
         banners/covers with text, simple icons or letter logos, QR codes → write SVG or HTML in `media/` and turn it into a PNG with \
         `\"{ia}\" render media/<name>.svg media/<name>.png [--size 1200x630]` (free, instant, Thai text comes out right). \
         Photos, illustrations, scenes, characters, moods → ask the app for a real picture: the `generate_image` tool if you have it, else \
         `\"{ia}\" gen-image \"<what to draw, in English, detailed>\" media/<name>.png [--size 1024x1024] [--via <source>]`. \
         A nice picture WITH Thai text: make the picture without text, then `\"{ia}\" render --bg media/bg.png --title \"<Thai text>\" [--sub \"…\"] [--pos top|center|bottom] media/<name>.png`. \
         Never sign up for or pay for an image service. Open the result to check it, and link it in REPORT.md as `[name](media/<name>.png)`. \
         If it fails twice, say so once and carry on. \
         **Font**: all text in pictures, charts and diagrams uses `font-family: 'IBM Plex Sans Thai', sans-serif` (the app's own font); \
         `render` embeds it for you, so draw charts as SVG/HTML (hand-written SVG, or Chart.js/ECharts in an HTML page) and render them rather than matplotlib.\n\
         - **Video**: make it with code (no paid video AI). Motion graphics, Thai text, infographics → an animated HTML page (GSAP from \
         `https://cdn.jsdelivr.net/npm/gsap@3.13.0/dist/gsap.min.js`, or CSS `@keyframes`; font 'IBM Plex Sans Thai') recorded frame by frame with \
         `\"{ia}\" record src/<name>.html media/<name>.mp4 [--secs N] [--size 1080x1920] [--sound media/<voice>.mp3]` — the app seeks GSAP/CSS to each \
         frame itself (canvas code: define `window.__frame = (t) => ...`), so do not install Playwright, Puppeteer or MoviePy. \
         Extras that record cleanly: Lottie (lottie-web@5.12.2 from jsdelivr; free animated emoji from \
         `https://fonts.gstatic.com/s/e/notoemoji/latest/<codepoint>/lottie.json`, CC BY 4.0 — credit Google; save it as `src/<name>.js` = `window.<name> = <json>;` \
         and pass `animationData`, a local page cannot fetch .json) and Rough.js (roughjs@4.6.6, hand-drawn lines; always a fixed `seed`, draw it on with GSAP DrawSVGPlugin). \
         Skip libraries that run on their own real-time clock (particles, fluid/smoke, live audio visuals) — they record jerky; draw such effects in `window.__draw(t)`. \
         Slides/clips + text with {ff} (`-loop 1 -t`, `zoompan` for a Ken Burns move, `drawtext`, `concat`), maths/graphs with Manim (`uvx manim`), \
         or Motion Canvas / Remotion (`npx`, Remotion is free for teams of 3 or fewer). Save the final MP4 in `media/` and keep it short (≤ 60 s, ≤ 1080p).\n"
    )
}

// ---------- making a picture ----------

pub(crate) fn idea_of_dir(st: &AppState, dir: &Path) -> Option<i64> {
    let c = st.db.lock();
    crate::db::list_ideas(&c).ok()?.into_iter().find(|i| dir.starts_with(crate::workspace::idea_dir(&st.ws, &i.slug))).map(|i| i.id)
}

/// What an image file really is, by its first bytes.
fn ext_of(b: &[u8]) -> &'static str {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        "webp"
    } else {
        ""
    }
}

/// `https://image.pollinations.ai/prompt/<prompt>?…`
pub fn pollinations_url(prompt: &str, w: u32, h: u32, seed: u64) -> String {
    let p: String = url_escape(prompt.trim());
    format!("https://image.pollinations.ai/prompt/{p}?width={w}&height={h}&model=flux&nologo=true&seed={seed}")
}

fn url_escape(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Cloudflare Workers AI answer → picture bytes: `{"result":{"image":"<base64>"},"success":true}`.
pub fn cloudflare_image(v: &Value) -> R<Vec<u8>> {
    use base64::Engine;
    if v["success"].as_bool() == Some(false) {
        return Err(v["errors"].to_string());
    }
    let b = v["result"]["image"].as_str().ok_or("Cloudflare ไม่ได้ส่งภาพกลับมา")?;
    base64::engine::general_purpose::STANDARD.decode(b).map_err(|e| e.to_string())
}

fn http() -> R<reqwest::Client> {
    reqwest::Client::builder().timeout(std::time::Duration::from_secs(180)).build().map_err(|e| e.to_string())
}

async fn via_pollinations(st: &AppState, prompt: &str, w: u32, h: u32) -> R<Vec<u8>> {
    let seed = (crate::db::now() as u64) % 1_000_000;
    let mut rq = http()?.get(pollinations_url(prompt, w, h, seed));
    let k = key(&st.root, "pollinations");
    if !k.is_empty() {
        rq = rq.bearer_auth(k);
    }
    let r = rq.send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("Pollinations ตอบ {}", r.status()));
    }
    Ok(r.bytes().await.map_err(|e| e.to_string())?.to_vec())
}

async fn via_cloudflare(st: &AppState, prompt: &str) -> R<Vec<u8>> {
    let acct = setting(&st.db.lock(), "media_cf_account");
    let url = format!("https://api.cloudflare.com/client/v4/accounts/{acct}/ai/run/@cf/black-forest-labs/flux-1-schnell");
    let r = http()?.post(url).bearer_auth(key(&st.root, "cloudflare")).json(&json!({ "prompt": prompt, "steps": 4 })).send().await.map_err(|e| e.to_string())?;
    let code = r.status();
    let v: Value = r.json().await.map_err(|e| format!("Cloudflare ตอบ {code}: {e}"))?;
    cloudflare_image(&v)
}

/// Codex CLI's own image tool, on the owner's ChatGPT plan: it is asked to save the picture as `out`.
/// The picture, and the tokens Codex says it used (ISSUE-211).
fn via_codex(st: &AppState, account: &str, prompt: &str, w: u32, h: u32, out: &Path) -> R<(Vec<u8>, i64)> {
    let a = codex_account(st, account).ok_or("ไม่มีบัญชี Codex ที่ใช้ได้")?;
    crate::quota_parts::touch(&a.id);
    let bin = crate::providers::resolve_bin("codex").ok_or("ไม่พบ Codex ในเครื่องนี้")?;
    let dir = out.parent().ok_or("ที่เก็บภาพไม่ถูกต้อง")?;
    let name = out.file_name().and_then(|n| n.to_str()).ok_or("ชื่อไฟล์ไม่ถูกต้อง")?;
    let ask = format!(
        "Use your image generation tool to create this picture (about {w}x{h} pixels): {prompt}\n\
         Then save the generated image into the current folder as `{name}` (copy it from where the tool put it). Do nothing else, write no other file."
    );
    let mut cmd = std::process::Command::new(bin);
    cmd.args(["exec", "--skip-git-repo-check", "-s", "workspace-write", "-"]).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    for (k, v) in crate::accounts::env_with_secret(&a, &st.root) {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let _ = std::fs::remove_file(out);
    let mut child = cmd.spawn().map_err(|e| format!("เรียก Codex ไม่ได้: {e}"))?;
    if let Some(mut si) = child.stdin.take() {
        use std::io::Write;
        let _ = si.write_all(ask.as_bytes());
    }
    let t0 = std::time::Instant::now();
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        crate::quota_parts::touch(&a.id);
        if t0.elapsed().as_secs() > 300 {
            let _ = child.kill();
            return Err("Codex ใช้เวลานานเกิน 5 นาที".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let mut said = String::new();
    {
        use std::io::Read;
        if let Some(mut o) = child.stdout.take() {
            let _ = o.read_to_string(&mut said);
        }
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut said);
        }
    }
    let bytes = std::fs::read(out).map_err(|_| "Codex ไม่ได้บันทึกภาพ (แพ็กเกจนี้อาจไม่มีเครื่องมือสร้างภาพ)".to_string())?;
    Ok((bytes, codex_tokens(&said)))
}

/// A small JPEG beside a big picture, so the phone (≤ 512 KB per picture) can show it.
pub fn thumb(path: &Path) -> Option<PathBuf> {
    if std::fs::metadata(path).ok()?.len() <= THUMB_OVER {
        return None;
    }
    let img = image::open(path).ok()?;
    let small = img.thumbnail(768, 768);
    let t = path.with_extension("thumb.jpg");
    let mut f = std::fs::File::create(&t).ok()?;
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 80);
    enc.encode_image(&small.to_rgb8()).ok()?;
    Some(t)
}

/// Make one picture: `out` must be inside the workspace (normally `<idea>/media/<name>.png`).
/// `via`: "" / "auto" = the owner's order (pictures better drawn with code are sent to `ia render`), "ai" = the
/// order without that check, or one source id (`codex:<account>`, `cloudflare`, `pollinations`).
pub fn generate(st: &AppState, out: &Path, prompt: &str, w: u32, h: u32, via: &str) -> R<Value> {
    let prompt = prompt.trim();
    let via = via.trim();
    if prompt.is_empty() {
        return Err("บอกว่าจะให้วาดอะไร".into());
    }
    if via == "code" {
        return Err("วาดด้วยโค้ด: เขียน SVG หรือ HTML ใน media/ แล้วรัน ia render media/x.svg media/x.png".into());
    }
    if matches!(via, "" | "auto") && looks_like_code(prompt) {
        return Err("ภาพแบบกราฟ/แผนภาพ/ตาราง ทำด้วยโค้ดได้แม่นกว่าและฟรี: เขียน SVG หรือ HTML ใน media/ แล้วรัน ia render media/x.svg media/x.png — ถ้าต้องการภาพจาก AI จริงๆ ให้ใส่ --via ai".into());
    }
    if !on(&st.db.lock()) {
        return Err("การสร้างภาพยังปิดอยู่ — เจ้าของเปิดได้ที่ ตั้งค่า → สร้างภาพและวิดีโอ".into());
    }
    if !out.is_absolute() || out.components().any(|c| matches!(c, std::path::Component::ParentDir)) || !out.starts_with(&st.ws) {
        return Err("ที่เก็บภาพต้องอยู่ในโฟลเดอร์ไอเดีย".into());
    }
    let (w, h) = (w.clamp(256, 2048), h.clamp(256, 2048));
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let idea = out.parent().and_then(|d| idea_of_dir(st, d));
    let offs = off(&st.db.lock());
    let picked: Vec<String> = if matches!(via, "" | "auto" | "ai") {
        order(st).into_iter().map(|s| s.id).filter(|id| !offs.contains(id)).collect()
    } else if via == "codex" {
        order(st).into_iter().map(|s| s.id).filter(|id| id.starts_with("codex:")).collect()
    } else {
        vec![via.to_string()]
    };
    let t0 = std::time::Instant::now();
    let mut errors = vec![];
    for p in picked.iter() {
        if let Err(why) = ready(st, p) {
            errors.push(format!("{p}: {why}"));
            continue;
        }
        // free tools use no tokens (-2); Codex says how many it used
        let mut toks: i64 = -2;
        let got = match p.as_str() {
            x if x.starts_with("codex:") => via_codex(st, &x[6..], prompt, w, h, out).map(|(b, t)| {
                toks = t;
                b
            }),
            "cloudflare" => tauri::async_runtime::block_on(via_cloudflare(st, prompt)),
            "pollinations" => tauri::async_runtime::block_on(via_pollinations(st, prompt, w, h)),
            _ => continue,
        };
        match got {
            Ok(bytes) if !ext_of(&bytes).is_empty() => {
                // keep the name the AI asked for, with the extension of what really came back
                let real = out.with_extension(ext_of(&bytes));
                if real != *out {
                    let _ = std::fs::remove_file(out);
                }
                std::fs::write(&real, &bytes).map_err(|e| e.to_string())?;
                let small = thumb(&real);
                let model = image_model(p);
                let meta = json!({ "prompt": prompt, "provider": p, "model": model, "size": [w, h], "made": crate::db::now(), "cost_usd": 0.0 });
                let _ = std::fs::write(real.with_extension("json"), serde_json::to_string_pretty(&meta).unwrap_or_default());
                let _ = st.db.lock().execute(
                    "INSERT INTO media_jobs(ts,idea_id,kind,provider,prompt,path,cost_usd,status,model,tokens) VALUES(?1,?2,'image',?3,?4,?5,0,'ok',?6,?7)",
                    params![crate::db::now(), idea, p, prompt, real.to_string_lossy(), model, toks],
                );
                return Ok(json!({ "file": real, "provider": p, "seconds": t0.elapsed().as_secs_f64(), "thumb": small }));
            }
            Ok(_) => errors.push(format!("{p}: ได้ไฟล์ที่ไม่ใช่ภาพ")),
            Err(e) => errors.push(format!("{p}: {}", e.chars().take(200).collect::<String>())),
        }
    }
    let _ = st.db.lock().execute(
        "INSERT INTO media_jobs(ts,idea_id,kind,provider,prompt,status,error) VALUES(?1,?2,'image','',?3,'error',?4)",
        params![crate::db::now(), idea, prompt, errors.join(" · ")],
    );
    Err(if errors.is_empty() { "ยังไม่ได้เปิดผู้ให้บริการภาพตัวไหนเลย".into() } else { format!("สร้างภาพไม่สำเร็จ: {}", errors.join(" · ")) })
}

// ---------- drawing with code (ISSUE-184) ----------

pub fn file_url(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let enc: String = s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/:._-~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("file:///{}", enc.trim_start_matches('/'))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The size an SVG asks for (`width`/`height`, else its `viewBox`).
pub fn svg_size(svg: &str) -> Option<(u32, u32)> {
    let head = &svg[..svg.find('>').map(|i| i + 1).unwrap_or(svg.len()).min(svg.len())];
    let num = |name: &str| -> Option<f64> {
        let i = head.find(&format!(" {name}=\""))? + name.len() + 3;
        let rest = &head[i..];
        let v: String = rest[..rest.find('"')?].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        v.parse().ok()
    };
    if let (Some(w), Some(h)) = (num("width"), num("height")) {
        return Some((w as u32, h as u32));
    }
    let i = head.find("viewBox=\"")? + 9;
    let parts: Vec<f64> = head[i..].split('"').next()?.split([' ', ',']).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
    (parts.len() == 4).then(|| (parts[2] as u32, parts[3] as u32))
}

// ---------- the app's own font in pictures drawn with code (ISSUE-208) ----------

/// The font the app itself uses (IBM Plex Sans Thai, SIL OFL — fonts/LICENSE-OFL.txt), then what Windows has.
pub const FONT_STACK: &str = "'IBM Plex Sans Thai','Leelawadee UI',Tahoma,sans-serif";

static FONTS: [(&str, u16, &[u8]); 8] = [
    ("thai", 400, include_bytes!("../fonts/plex-thai-400.woff2")),
    ("latin", 400, include_bytes!("../fonts/plex-latin-400.woff2")),
    ("thai", 500, include_bytes!("../fonts/plex-thai-500.woff2")),
    ("latin", 500, include_bytes!("../fonts/plex-latin-500.woff2")),
    ("thai", 600, include_bytes!("../fonts/plex-thai-600.woff2")),
    ("latin", 600, include_bytes!("../fonts/plex-latin-600.woff2")),
    ("thai", 700, include_bytes!("../fonts/plex-thai-700.woff2")),
    ("latin", 700, include_bytes!("../fonts/plex-latin-700.woff2")),
];

/// @font-face rules for the app's font with the files inline: a page opened from disk cannot count on loading fonts
/// from other files, and the PC drawing it need not have the font installed.
pub fn font_css() -> String {
    use base64::Engine;
    FONTS
        .iter()
        .map(|(sub, w, b)| {
            let range = if *sub == "thai" { "U+0E01-0E5B,U+200C-200D,U+25CC" } else { "U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215,U+FEFF,U+FFFD" };
            format!(
                "@font-face{{font-family:'IBM Plex Sans Thai';font-style:normal;font-weight:{w};font-display:block;src:url(data:font/woff2;base64,{}) format('woff2');unicode-range:{range}}}",
                base64::engine::general_purpose::STANDARD.encode(b)
            )
        })
        .collect()
}

/// The SVG/HTML text with the app's font added: the font files, and the font as the page's default — a font the
/// picture names itself still wins (a rule on the root only, which the picture's own text styles override).
pub fn with_app_font(text: &str, svg: bool) -> String {
    let css = format!("{}{}{{font-family:{FONT_STACK}}}", font_css(), if svg { "svg" } else { "html" });
    let tag = format!("<style>{css}</style>");
    let lower = text.to_ascii_lowercase();
    let at = if svg {
        lower.find("<svg").and_then(|i| lower[i..].find('>').map(|j| i + j + 1))
    } else {
        lower.find("<head").and_then(|i| lower[i..].find('>').map(|j| i + j + 1))
    };
    match at {
        Some(i) => format!("{}{tag}{}", &text[..i], &text[i..]),
        None if svg => text.to_string(),
        None => format!("{tag}{text}"),
    }
}

/// A picture with Thai text over a background picture, as a small HTML page.
pub fn overlay_html(bg: Option<&Path>, title: &str, sub: &str, pos: &str, w: u32, h: u32) -> String {
    let just = match pos { "top" => "flex-start", "center" | "middle" => "center", _ => "flex-end" };
    let shade = match pos { "top" => "linear-gradient(rgba(0,0,0,.65),transparent)", "center" | "middle" => "rgba(0,0,0,.35)", _ => "linear-gradient(transparent,rgba(0,0,0,.65))" };
    let bg_css = bg.map(|b| format!("url('{}') center/cover no-repeat", file_url(b))).unwrap_or_else(|| "linear-gradient(135deg,#0f766e,#1e3a8a)".into());
    let fs = (w.min(h * 2) / 14).max(18);
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>html,body{{margin:0;width:{w}px;height:{h}px;overflow:hidden}}\
         body{{background:#111 {bg_css};font-family:{FONT_STACK};display:flex;flex-direction:column;justify-content:{just}}}\
         .box{{padding:{pad}px;background:{shade};color:#fff;text-align:{align}}}h1{{margin:0;font-size:{fs}px;line-height:1.3;font-weight:700;text-shadow:0 2px 10px rgba(0,0,0,.55)}}\
         p{{margin:.35em 0 0;font-size:{fs2}px;line-height:1.4;opacity:.93;text-shadow:0 1px 6px rgba(0,0,0,.5)}}</style></head>\
         <body><div class=\"box\"><h1>{title}</h1>{subp}</div></body></html>",
        pad = fs,
        align = if matches!(pos, "center" | "middle") { "center" } else { "left" },
        fs2 = fs * 5 / 9,
        title = html_escape(title),
        subp = if sub.trim().is_empty() { String::new() } else { format!("<p>{}</p>", html_escape(sub)) },
    )
}

/// `ia render`: an SVG / HTML file in the workspace (or a background + Thai title) → a PNG, drawn by the browser.
pub fn render(st: &AppState, a: &Value) -> R<Value> {
    let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let out = PathBuf::from(s("out")).with_extension("png");
    let inside = |p: &Path| p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir)) && p.starts_with(&st.ws);
    if !inside(&out) {
        return Err("ที่เก็บภาพต้องอยู่ในโฟลเดอร์ไอเดีย".into());
    }
    let dir = out.parent().ok_or("ที่เก็บภาพไม่ถูกต้อง")?.to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut w = a.get("width").and_then(Value::as_u64).map(|v| v as u32);
    let mut h = a.get("height").and_then(Value::as_u64).map(|v| v as u32);
    let mut temp: Option<PathBuf> = None;
    let src: PathBuf = if !s("src").is_empty() {
        let p = PathBuf::from(s("src"));
        if !inside(&p) || !p.is_file() {
            return Err("ไฟล์ SVG/HTML ต้องอยู่ในโฟลเดอร์ไอเดีย".into());
        }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "svg" | "html" | "htm") {
            return Err("render ใช้ได้กับไฟล์ .svg หรือ .html".into());
        }
        if ext == "svg" && (w.is_none() || h.is_none()) {
            if let Some((sw, sh)) = std::fs::read_to_string(&p).ok().as_deref().and_then(svg_size) {
                w = w.or(Some(sw));
                h = h.or(Some(sh));
            }
        }
        p
    } else {
        let (title, sub) = (s("title"), s("sub"));
        let bg = if s("bg").is_empty() { None } else { Some(PathBuf::from(s("bg"))) };
        if title.is_empty() && bg.is_none() {
            return Err("ต้องมีไฟล์ SVG/HTML หรือ --bg / --title".into());
        }
        if let Some(b) = &bg {
            if !inside(b) || !b.is_file() {
                return Err("ภาพพื้นหลังต้องอยู่ในโฟลเดอร์ไอเดีย".into());
            }
            if let Ok((bw, bh)) = image::image_dimensions(b) {
                let k = (1600.0 / bw.max(bh) as f64).min(1.0);
                w = w.or(Some((bw as f64 * k) as u32));
                h = h.or(Some((bh as f64 * k) as u32));
            }
        }
        let (ww, hh) = (w.unwrap_or(1200), h.unwrap_or(630));
        let t = dir.join(format!(".render-{}.html", crate::db::now()));
        std::fs::write(&t, overlay_html(bg.as_deref(), &title, &sub, &s("pos"), ww, hh)).map_err(|e| e.to_string())?;
        temp = Some(t.clone());
        t
    };
    let (w, h) = (w.unwrap_or(1200).clamp(64, 4000), h.unwrap_or(630).clamp(64, 4000));
    // drawn from a copy beside it with the app's own font added (ISSUE-208): pictures and charts match the app
    let svg = src.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    let fonted = std::fs::read_to_string(&src).ok().and_then(|t| {
        let p = dir.join(format!(".render-font-{}.{}", crate::db::now(), if svg { "svg" } else { "html" }));
        std::fs::write(&p, with_app_font(&t, svg)).ok().map(|_| p)
    });
    let draw = fonted.clone().unwrap_or_else(|| src.clone());
    let shot = crate::webshot::capture(&st.ws, &json!({ "url": file_url(&draw), "out": out.to_string_lossy(), "width": w, "height": h, "wait_ms": 600 }));
    for t in [temp, fonted].into_iter().flatten() {
        let _ = std::fs::remove_file(t);
    }
    let r = shot?;
    let small = thumb(&out);
    let what = if s("title").is_empty() { src.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string() } else { s("title") };
    let idea = idea_of_dir(st, &dir);
    // the AI writing the code: its model, and the bot's run (its tokens show on the run's last picture, ISSUE-211)
    let (model, run) = maker(st, idea);
    let meta = json!({ "prompt": what, "provider": "code", "model": model, "size": [w, h], "made": crate::db::now(), "cost_usd": 0.0 });
    let _ = std::fs::write(out.with_extension("json"), serde_json::to_string_pretty(&meta).unwrap_or_default());
    let _ = st.db.lock().execute(
        "INSERT INTO media_jobs(ts,idea_id,kind,provider,prompt,path,cost_usd,status,model,run_id) VALUES(?1,?2,'image','code',?3,?4,0,'ok',?5,?6)",
        params![crate::db::now(), idea, what, out.to_string_lossy(), model, run],
    );
    Ok(json!({ "file": out, "provider": "code", "seconds": r["seconds"], "thumb": small, "width": w, "height": h }))
}

// ---------- the jot box's picture / video button (ISSUE-184) ----------

/// What a team is told when its idea is a picture (ISSUE-185): the owner's tool wins; on "auto" the members whose own
/// AI can draw use their own account, exact pictures are drawn with code, and 2+ drawers each make one version.
pub fn team_note(team: &str, drawers: &[(String, String, String)], via: &str, label: &str) -> String {
    let head = format!("โหมดสร้างภาพ (เจ้าของเปิดตอนจดไอเดีย) — ทีม {team}: เป้าหมายคือภาพตามข้อความนี้ ทำให้เสร็จ ไม่ต้อง research ยาว · ");
    match via {
        "code" => head + "ทุกคนวาดด้วยโค้ด: เขียน SVG หรือ HTML ใน media/ แล้วแปลงเป็น PNG ด้วย ia render",
        "auto" | "" => {
            let who: Vec<String> = drawers.iter().map(|(r, a, n)| format!("{r} ({n}) ใช้ ia gen-image --via codex:{a}")).collect();
            let mut s = head;
            if who.is_empty() {
                s += "ภาพจริงสร้างด้วย ia gen-image";
            } else {
                s += &format!("สมาชิกที่วาดด้วยบัญชีตัวเองได้: {} · คนอื่นใช้ ia gen-image", who.join(", "));
            }
            s += " · ภาพที่ต้องแม่นยำ (กราฟ แผนภาพ ข้อความไทย) วาดด้วยโค้ดแล้ว ia render";
            if drawers.len() >= 2 {
                s += " · ให้คนที่วาดได้ทำคนละแบบ (ตั้งชื่อ media/<บทบาท>-….png) แล้วหัวหน้าเลือกแบบที่ดีที่สุด";
            }
            s
        }
        v => head + &format!("ทุกคนใช้ {label}: ia gen-image --via {v}"),
    }
}

fn label_of(st: &AppState, kind: &str, via: &str) -> String {
    let c = choices(st, "");
    c[kind].as_array().and_then(|l| l.iter().find(|x| x["id"] == via)).and_then(|x| x["label"].as_str()).unwrap_or(via).to_string()
}

/// Let the app's own window read (stream) the files in a job's `media/` folder through the asset protocol — that
/// folder only: the job's logs, code or a stray .env stay unreadable (ISSUE-194).
pub fn allow_media(app: &tauri::AppHandle, job_dir: &std::path::Path) {
    use tauri::Manager;
    let m = job_dir.join("media");
    let _ = std::fs::create_dir_all(&m);
    let _ = app.asset_protocol_scope().allow_directory(&m, true);
}

/// Picture and video jobs made before they had folders of their own move from ideas/ to images/ and videos/, once
/// (ISSUE-194). Runs at start, before any run or chat; a job with a Super Autopilot worktree waits (its git links
/// point at the old path). A rename only — a job that cannot move stays where it is and keeps working.
pub fn migrate_folders(st: &AppState) -> Vec<String> {
    let rows: Vec<(i64, String, String)> = {
        let c = st.db.lock();
        let mut q = match c.prepare("SELECT m.idea_id, m.kind, i.slug FROM media_ideas m JOIN ideas i ON i.id=m.idea_id WHERE i.status<>'deleted'") {
            Ok(q) => q,
            Err(_) => return Vec::new(),
        };
        let v = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map(|it| it.flatten().collect()).unwrap_or_default();
        v
    };
    let wt = st.ws.join(".super").join("wt");
    let mut moved = Vec::new();
    for (id, kind, slug) in rows {
        let area = crate::workspace::area_for_kind(&kind);
        if area == "ideas" || crate::workspace::area_of(&st.ws, &slug) == area {
            continue;
        }
        let busy = std::fs::read_dir(&wt).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().starts_with(&format!("{slug}-p")));
        if busy {
            continue;
        }
        match crate::workspace::move_to_area(&st.ws, &slug, area) {
            Ok(true) => {
                if let Some(sd) = crate::sync::sync_dir(st) {
                    let w = sd.join("workspace");
                    if w.join("ideas").join(&slug).is_dir() && !w.join(area).join(&slug).exists() {
                        let _ = std::fs::create_dir_all(w.join(area));
                        let _ = std::fs::rename(w.join("ideas").join(&slug), w.join(area).join(&slug));
                    }
                }
                crate::db::log_event(&st.db.lock(), "moved", Some(id), &format!("ย้ายโฟลเดอร์งานสื่อไป {area}/{slug}"));
                moved.push(format!("{area}/{slug}"));
            }
            Ok(false) => {}
            Err(e) => st.push_log(format!("[media] ย้าย {slug} ไป {area}/ ไม่ได้ ({e}) — ใช้ที่เดิมต่อ")),
        }
    }
    moved
}

/// A new idea jotted with the picture or video button on: tell the AI the goal, and for a picture the app makes the
/// first one right away (no AI tokens) into `media/`.
pub fn start_for_idea(app: &tauri::AppHandle, id: i64, kind: &str, via: &str, text: &str, team: &str) {
    use tauri::Manager;
    let st = app.state::<AppState>();
    let via = if via.trim().is_empty() { "auto" } else { via.trim() };
    let label = label_of(&st, if kind == "video" { "video" } else { "image" }, via);
    let team_name = crate::teams::find(&st.root, team).map(|t| t.name);
    // a team on "auto" works the way its roles say: the app does not make the first picture for it
    // a rule-based style (ISSUE-215): the app makes it from the words, for a team too — no AI at all
    let styled = crate::styles::is_style(via);
    // only a topic typed ("5 ที่เที่ยวเชียงใหม่"): one short AI turn writes the lines first, then the app makes it (ISSUE-219)
    let filled = styled && crate::styles::enough(via, text);
    let direct = filled || (kind == "image" && via != "code" && !(via == "auto" && (looks_like_code(text) || team_name.is_some())));
    let note = if styled && !filled {
        format!("โหมดสร้าง{} (เจ้าของเปิดตอนจดไอเดีย): แบบ {label} — ข้อความยังเป็นแค่หัวข้อ ให้เขียนบทสั้นๆ ตามรูปแบบใน src/script.txt แล้วรัน ia style {via} src/script.txt แอปทำไฟล์ให้เอง ไม่ต้องเขียนโค้ด", if kind == "video" { "วิดีโอ" } else { "ภาพ" })
    } else if styled {
        format!("โหมดสร้าง{} (เจ้าของเปิดตอนจดไอเดีย): แบบ {label} — แอปทำจากข้อความนี้เองตามกฎ ไม่ใช้ AI ไฟล์อยู่ใน media/ · ถ้าเจ้าของสั่งแก้ ให้แก้ข้อความแล้วทำใหม่ หรือเขียน HTML ใน src/ แล้ว ia render", if kind == "video" { "วิดีโอ" } else { "ภาพ" })
    } else if let (Some(name), "image") = (&team_name, kind) {
        team_note(name, &drawers(&st, team), via, &label)
    } else if kind == "video" {
        format!("โหมดสร้างวิดีโอ (เจ้าของเปิดตอนจดไอเดีย): เป้าหมายคือวิดีโอสั้นตามข้อความนี้ ทำให้เสร็จ ไม่ต้อง research ยาว · วิธี: {label} — ทำด้วยโค้ด (HTML + GSAP แล้ว ia record / ffmpeg / Manim / Motion Canvas / Remotion) เก็บโค้ด/สคริปต์ใน src/ และ MP4 ที่ render แล้วใน media/ ยาวไม่เกิน 60 วินาที ภาพประกอบใช้ ia gen-image หรือ ia render ได้")
    } else if direct {
        format!("โหมดสร้างภาพ (เจ้าของเปิดตอนจดไอเดีย): เป้าหมายคือภาพตามข้อความนี้ ทำให้เสร็จ ไม่ต้อง research ยาว · ใช้: {label} — แอปกำลังสร้างภาพแรกให้ใน media/ ดูผลก่อน ถ้ายังไม่ตรงให้เขียน prompt ภาษาอังกฤษที่ละเอียดขึ้นแล้วสร้างใหม่ด้วย ia gen-image --via {via}")
    } else {
        format!("โหมดสร้างภาพ (เจ้าของเปิดตอนจดไอเดีย): เป้าหมายคือภาพตามข้อความนี้ ทำให้เสร็จ ไม่ต้อง research ยาว · ใช้: วาดด้วยโค้ด — เขียน SVG หรือ HTML ใน media/ แล้วแปลงเป็น PNG ด้วย ia render")
    };
    let idea = {
        let c = st.db.lock();
        let _ = crate::db::add_directive(&c, id, &note);
        crate::db::get_idea(&c, id).ok()
    };
    let Some(idea) = idea else { return };
    // a media idea skips the long road (clarify → build → verify, ~700k tokens for one picture in #38, ISSUE-190):
    // with a picture tool the app makes it and the idea is done with no AI stage at all; drawing with code, a video or
    // a team gets one short "build" stage
    // its own area of the workspace (ISSUE-194): made there already when jotted; a job started another way moves now
    let area = crate::workspace::area_for_kind(kind);
    let _ = crate::workspace::move_to_area(&st.ws, &idea.slug, area);
    let _ = crate::workspace::create_idea_folder_in(&st.ws, &idea.slug, area, &idea.title, &idea.body);
    allow_media(app, &crate::workspace::idea_dir(&st.ws, &idea.slug));
    {
        let c = st.db.lock();
        let _ = c.execute("INSERT OR REPLACE INTO media_ideas(idea_id, kind, via) VALUES(?1,?2,?3)", rusqlite::params![id, kind, via]);
        let _ = c.execute(
            "UPDATE ideas SET status='active', recipe=?2, stage_idx=0, updated=?3 WHERE id=?1",
            rusqlite::params![id, if direct { "[]" } else { r#"["build"]"# }, crate::db::now()],
        );
    }
    if !direct {
        return;
    }
    let dir = crate::workspace::idea_dir(&st.ws, &idea.slug);
    let out = dir.join("media").join(format!("image-{}.png", crate::db::now()));
    let (app, text, via) = (app.clone(), text.to_string(), via.to_string());
    std::thread::spawn(move || {
        let st = app.state::<AppState>();
        let r = if crate::styles::is_style(&via) {
            crate::styles::make(&st, Some(id), &via, &text, &dir.join("media"))
        } else {
            generate(&st, &out, &text, 1024, 1024, if via == "auto" { "ai" } else { &via })
        };
        let what = if r.as_ref().ok().and_then(|v| v["kind"].as_str()) == Some("video") { "วิดีโอ" } else { "ภาพ" };
        let line = match &r {
            Ok(v) => {
                let file = PathBuf::from(v["file"].as_str().unwrap_or(""));
                let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("image.png").to_string();
                let who = if crate::styles::is_style(&via) { format!("{} · ไม่ใช้ AI", crate::styles::label(&via)) } else { source_label(&st, v["provider"].as_str().unwrap_or("")) };
                let secs = v["seconds"].as_f64().unwrap_or(0.0);
                let summary = format!("สร้าง{what}แล้ว ({who}, {secs:.0} วินาที) — อยากปรับ พิมพ์สั่งในช่อง “สั่ง AI แก้”");
                // every page of a carousel (ISSUE-218), else the one picture
                let names: Vec<String> = v["files"].as_array().map(|l| l.iter().filter_map(|f| PathBuf::from(f.as_str()?).file_name()?.to_str().map(String::from)).collect::<Vec<_>>()).filter(|l| !l.is_empty()).unwrap_or_else(|| vec![name.clone()]);
                let show = if what == "ภาพ" { names.iter().map(|n| format!("\n![{n}](media/{n})\n")).collect() } else { String::new() };
                let report = format!("# {}\n\n## สรุป 30 วินาที\n- {summary}\n- ไฟล์: [media/{name}](media/{name})\n{show}", idea.title);
                let _ = std::fs::write(dir.join("REPORT.md"), report);
                let c = st.db.lock();
                let _ = c.execute("UPDATE ideas SET status='done', summary=?2, updated=?3 WHERE id=?1", rusqlite::params![id, summary, crate::db::now()]);
                format!("🖼 ไอเดีย #{id}: สร้าง{what}แล้ว ({who}, {secs:.0} วินาที) — ไม่ใช้รอบ AI")
            }
            Err(e) => {
                // the tool failed: one short AI stage tries instead
                let c = st.db.lock();
                let _ = c.execute("UPDATE ideas SET status='active', recipe=?2, stage_idx=0, updated=?3 WHERE id=?1", rusqlite::params![id, r#"["build"]"#, crate::db::now()]);
                format!("🖼 ไอเดีย #{id}: แอปสร้าง{what}ไม่สำเร็จ ({e}) — ให้ AI ทำแทน 1 รอบ")
            }
        };
        crate::db::log_event(&st.db.lock(), "media", Some(id), &line);
        st.push_log(line);
        st.wake.notify_one();
        let _ = tauri::Emitter::emit(&app, "state-changed", ());
    });
}

/// What was made for an idea (pictures by a tool or with code), newest first — the idea's history shows it (ISSUE-190),
/// with the model and the tokens (ISSUE-211): a bot run's tokens go on the run's last picture.
pub fn history(c: &Connection, idea_id: i64) -> Vec<Value> {
    type Row = (i64, i64, String, String, String, String, String, String, Option<i64>, i64);
    let rows: Vec<Row> = c
        .prepare("SELECT id, ts, provider, prompt, path, status, error, model, run_id, tokens FROM media_jobs WHERE idea_id=?1 ORDER BY id DESC LIMIT 50")
        .and_then(|mut s| {
            s.query_map([idea_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)))
                .map(|it| it.flatten().collect())
        })
        .unwrap_or_default();
    let mut last_of_run: std::collections::HashMap<i64, i64> = Default::default();
    for r in rows.iter().filter(|r| r.5 == "ok") {
        if let Some(run) = r.8 {
            let e = last_of_run.entry(run).or_insert(r.0);
            *e = (*e).max(r.0);
        }
    }
    rows.into_iter()
        .map(|(id, ts, provider, prompt, path, status, error, model, run, tokens)| {
            let (tok, note): (Option<i64>, &str) = match run {
                Some(run) if last_of_run.get(&run) == Some(&id) => {
                    let t: i64 = c.query_row("SELECT input_tokens+output_tokens+cache_read+cache_write FROM runs WHERE id=?1", [run], |r| r.get(0)).unwrap_or(0);
                    if t > 0 { (Some(t), "ทั้งรอบ") } else { (None, "ยังไม่ได้นับ") }
                }
                Some(_) => (None, "รวมในภาพล่าสุดของรอบ"),
                None => match tokens {
                    t if t > 0 => (Some(t), if provider == "code" { "ทั้งรอบ" } else { "" }),
                    -1 => (None, "รวมในภาพล่าสุดของรอบ"),
                    -2 => (None, "ไม่ใช้ token"),
                    -3 => (None, "AI ไม่รายงาน token"),
                    _ if status == "ok" => (None, "ไม่ได้นับ"),
                    _ => (None, ""),
                },
            };
            json!({ "ts": ts, "provider": provider, "prompt": prompt, "file": Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or(""),
                "status": status, "error": error, "model": model, "tokens": tok, "tokens_note": note })
        })
        .collect()
}

/// The newest history entry of a file (matched by name without extension: chart.svg = chart.png) onto a gallery item.
fn with_job(it: &mut Value, hist: &[Value]) {
    let stem = |n: &str| Path::new(n).file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    let name = stem(it["name"].as_str().unwrap_or(""));
    if let Some(h) = hist.iter().find(|h| h["status"] == "ok" && stem(h["file"].as_str().unwrap_or("")) == name) {
        if !h["model"].as_str().unwrap_or("").is_empty() {
            it["model"] = h["model"].clone();
        }
        it["tokens"] = h["tokens"].clone();
        it["tokens_note"] = h["tokens_note"].clone();
    }
}

/// The pictures and videos in an idea's `media/` folder, newest first, with small previews of the pictures.
pub fn list(idea_dir: &Path) -> Vec<Value> {
    let dir = idea_dir.join("media");
    let mut v: Vec<(i64, Value)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?.to_string();
            let ext = p.extension()?.to_str()?.to_ascii_lowercase();
            let kind = match ext.as_str() {
                "png" | "jpg" | "jpeg" | "webp" | "gif" => "image",
                "mp4" | "webm" | "mov" | "gif_" => "video",
                _ => return None,
            };
            if name.contains(".thumb.") {
                return None;
            }
            let m = e.metadata().ok()?;
            let when = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            let meta: Value = std::fs::read_to_string(p.with_extension("json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
            let preview = if kind == "image" {
                let small = p.with_extension("thumb.jpg");
                data_url(if small.is_file() { &small } else { &p }, 3_000_000)
            } else {
                // a video shows a picture from inside it (ISSUE-220), made once beside it
                video_poster(&p).and_then(|t| data_url(&t, 3_000_000))
            };
            Some((when, json!({ "name": name, "kind": kind, "bytes": m.len(), "made": when, "prompt": meta["prompt"], "provider": meta["provider"], "preview": preview })))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// `ia record` (ISSUE-265): an animated HTML page the AI wrote (GSAP, CSS animations, a canvas, or its own
/// `window.__frame(t)`) recorded frame by frame into an MP4 — the same recorder the app's own styles use, so the AI
/// gets smooth 30 fps motion with Thai text shaped by the browser, without installing Playwright or Remotion.
/// Args: `src` (.html in the workspace), `out` (.mp4), optional `secs`, `fps`, `width`, `height`, `sound`.
pub fn record(st: &AppState, a: &Value) -> R<Value> {
    let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let inside = |p: &Path| p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir)) && p.starts_with(&st.ws);
    let src = PathBuf::from(s("src"));
    if !inside(&src) || !src.is_file() {
        return Err("ไฟล์ HTML ต้องอยู่ในโฟลเดอร์ไอเดีย".into());
    }
    if !src.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm")) {
        return Err("record ใช้กับไฟล์ .html".into());
    }
    let out = PathBuf::from(s("out")).with_extension("mp4");
    if !inside(&out) {
        return Err("ที่เก็บวิดีโอต้องอยู่ในโฟลเดอร์ไอเดีย".into());
    }
    let sound = match s("sound") {
        x if x.is_empty() => None,
        x => {
            let p = PathBuf::from(x);
            if !inside(&p) || !p.is_file() {
                return Err("ไฟล์เสียงต้องอยู่ในโฟลเดอร์ไอเดีย".into());
            }
            Some(p)
        }
    };
    let (ff, _, _) = crate::video::ffmpeg(&st.root).ok_or("ยังไม่มี ffmpeg — ติดตั้งที่ ตั้งค่า → สร้างภาพและวิดีโอ")?;
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let num = |k: &str| a.get(k).and_then(Value::as_f64);
    let (w, h) = (num("width").unwrap_or(1080.0).clamp(64.0, 3840.0) as u32, num("height").unwrap_or(1920.0).clamp(64.0, 3840.0) as u32);
    let fps = num("fps").unwrap_or(30.0).clamp(1.0, 60.0) as u32;
    // a copy beside the page with the app's font added, so relative paths (node_modules/gsap, pictures) still work
    let text = std::fs::read_to_string(&src).map_err(|e| e.to_string())?;
    let copy = src.with_file_name(format!(".record-{}.html", crate::db::now()));
    std::fs::write(&copy, with_app_font(&text, false)).map_err(|e| e.to_string())?;
    let started = std::time::Instant::now();
    let r = (|| -> R<f64> {
        let mut p = crate::cdp::Page::open(&copy, w, h)?;
        // the page's own clock when it has none: GSAP and CSS / Web Animations are seeked to each frame's time
        let found = p.eval(crate::cdp::AUTO_FRAME)?;
        let secs = match num("secs") {
            Some(x) => x,
            None => found.as_f64().filter(|x| *x > 0.0).ok_or("บอกความยาวด้วย --secs (หรือตั้ง window.__duration ในหน้า)")?,
        }
        .clamp(0.5, 180.0);
        crate::cdp::record(&mut p, &ff, fps, secs, sound.as_deref(), &out, &|_, _| {})?;
        Ok(secs)
    })();
    let _ = std::fs::remove_file(&copy);
    let secs = r?;
    let _ = std::fs::remove_file(out.with_extension("thumb.jpg"));
    let _ = video_poster(&out);
    let idea = out.parent().and_then(|d| idea_of_dir(st, d));
    let (model, _) = maker(st, idea);
    let what = src.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    let meta = json!({ "prompt": what, "provider": "code", "model": model, "size": [w, h], "made": crate::db::now(), "cost_usd": 0.0 });
    let _ = std::fs::write(out.with_extension("json"), serde_json::to_string_pretty(&meta).unwrap_or_default());
    Ok(json!({ "file": out.to_string_lossy(), "width": w, "height": h, "fps": fps, "secs": secs, "seconds": started.elapsed().as_secs_f64() }))
}

/// A video's poster `<name>.thumb.jpg` (a frame 1.5 s in, or the first one), made with ffmpeg the first time.
pub fn video_poster(p: &Path) -> Option<PathBuf> {
    let out = p.with_extension("thumb.jpg");
    if out.is_file() {
        return Some(out);
    }
    let root = crate::video::root()?;
    let (ff, _, _) = crate::video::ffmpeg(root)?;
    for at in ["1.5", "0"] {
        let mut c = std::process::Command::new(&ff);
        c.args(["-y", "-v", "error", "-ss", at, "-i"]).arg(p).args(["-frames:v", "1", "-vf", "scale=360:-2", "-q:v", "4"]).arg(&out);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        if crate::runner::output_within(&mut c, 20).is_ok() && out.is_file() {
            return Some(out);
        }
    }
    None
}

/// A picture as a `data:` URL (inline in the page), up to `max` bytes.
pub fn data_url(p: &Path, max: u64) -> Option<String> {
    use base64::Engine;
    if std::fs::metadata(p).ok()?.len() > max {
        return None;
    }
    let b = std::fs::read(p).ok()?;
    let mime = match ext_of(&b) {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "webp" => "image/webp",
        _ if p.extension().and_then(|e| e.to_str()) == Some("gif") => "image/gif",
        _ => return None,
    };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))
}

// ---------- commands ----------

use tauri::{AppHandle, Emitter, Manager, State};

/// Text that asks for a picture or a video itself — "สร้างภาพจิงโจ้…", "วาดรูป…", "ทำวิดีโอ…", "draw a …" — so a job
/// jotted without the picture button still goes the picture way (#39 was drawn as a web page, ISSUE-216).
/// Only the opening words count; an app, web page or game that has pictures in it is not a picture job.
pub fn wants_media(text: &str) -> Option<&'static str> {
    let t = text.trim().trim_start_matches(['!', '?']).trim().to_lowercase();
    const NOT: &[&str] = &["รูปแบบ", "ภาพรวม", "แอป", "แอพ", "เว็บ", "เว็ป", "โปรแกรม", "เกม", "ระบบ", "website", "web app", " app", "game"];
    if NOT.iter().any(|w| t.contains(w)) {
        return None;
    }
    const VIDEO: &[&str] = &["สร้างวิดีโอ", "ทำวิดีโอ", "สร้างวีดีโอ", "ทำวีดีโอ", "สร้างคลิป", "ทำคลิป", "make a video", "create a video"];
    const IMAGE: &[&str] = &[
        "สร้างภาพ", "สร้างรูป", "วาดภาพ", "วาดรูป", "วาด", "ทำภาพ", "ทำรูป", "เจนภาพ", "เจนรูป", "ขอภาพ", "ขอรูป", "อยากได้ภาพ", "อยากได้รูป",
        "generate an image", "generate a picture", "create an image", "create a picture", "make an image", "make a picture", "draw ",
    ];
    if VIDEO.iter().any(|w| t.starts_with(w)) {
        Some("video")
    } else if IMAGE.iter().any(|w| t.starts_with(w)) {
        Some("image")
    } else {
        None
    }
}

/// Make a job that already exists a picture / video job ("image" / "video"), or a normal idea again ("none"): its
/// folder moves to images/ / videos/ (or back to ideas/) and its pictures show in the gallery. Nothing is made again.
#[tauri::command]
pub fn media_adopt(app: AppHandle, st: State<AppState>, id: i64, kind: String) -> R<String> {
    let idea = crate::db::get_idea(&st.db.lock(), id).map_err(|e| e.to_string())?;
    if st.rt.lock().current.as_ref().map(|c| c.idea_id) == Some(id) {
        return Err("บอทกำลังทำไอเดียนี้อยู่ — รอให้รอบนี้จบก่อนแล้วกดใหม่".into());
    }
    let kind = match kind.as_str() {
        "image" | "video" => kind,
        _ => String::new(),
    };
    let area = crate::workspace::area_for_kind(&kind);
    crate::workspace::move_to_area(&st.ws, &idea.slug, area).map_err(|e| format!("ย้ายโฟลเดอร์ไป {area}/ ไม่ได้ ({e}) — ปิดหน้าต่างที่เปิดโฟลเดอร์นี้อยู่แล้วลองใหม่"))?;
    let c = st.db.lock();
    let msg = if kind.is_empty() {
        let _ = c.execute("DELETE FROM media_ideas WHERE idea_id=?1", [id]);
        format!("#{id} กลับเป็นไอเดียปกติแล้ว — อยู่บนบอร์ด ไม่อยู่ในแกลเลอรี")
    } else {
        let _ = c.execute("INSERT OR REPLACE INTO media_ideas(idea_id, kind, via) VALUES(?1,?2,'auto')", rusqlite::params![id, kind]);
        allow_media(&app, &crate::workspace::idea_dir(&st.ws, &idea.slug));
        if kind == "video" { format!("ย้าย #{id} ไปเป็นงานวิดีโอแล้ว — ดูได้ที่หน้าแกลเลอรี") } else { format!("ย้าย #{id} ไปเป็นงานภาพแล้ว — ดูได้ที่หน้าแกลเลอรี") }
    };
    crate::db::log_event(&c, "moved", Some(id), &msg);
    drop(c);
    let _ = app.emit("state-changed", ());
    Ok(msg)
}

#[tauri::command]
pub fn media_status(st: State<AppState>) -> Value {
    status(&st)
}

#[tauri::command]
pub fn media_key(st: State<AppState>, id: String, key: String) -> R<()> {
    set_key(&st.root, &id, &key)
}

/// Try the providers with a test picture; the result stays in `data/media/test/` (outside every idea).
#[tauri::command]
pub async fn media_test(app: AppHandle, prompt: String) -> R<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let dir = st.ws.join(".media-test");
        let out = dir.join(format!("test-{}.png", crate::db::now()));
        let mut r = generate(&st, &out, &prompt, 768, 768, "ai")?;
        let f = PathBuf::from(r["file"].as_str().unwrap_or(""));
        r["preview"] = json!(data_url(&f.with_extension("thumb.jpg"), 3_000_000).or_else(|| data_url(&f, 3_000_000)));
        Ok(r)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn media_history(st: State<AppState>, id: i64) -> Vec<Value> {
    fill_costs(&st, id);
    let mut v = history(&st.db.lock(), id);
    for m in v.iter_mut() {
        let p = m["provider"].as_str().unwrap_or("").to_string();
        m["provider_label"] = json!(if p.is_empty() { String::new() } else { source_label(&st, &p) });
    }
    v
}

#[tauri::command]
pub fn media_choices(st: State<AppState>, team: Option<String>) -> Value {
    choices(&st, team.as_deref().unwrap_or(""))
}

#[tauri::command]
pub fn media_list(app: tauri::AppHandle, st: State<AppState>, id: i64) -> R<Vec<Value>> {
    let idea = crate::db::get_idea(&st.db.lock(), id).map_err(|e| e.to_string())?;
    let dir = crate::workspace::idea_dir(&st.ws, &idea.slug);
    allow_media(&app, &dir);
    let mut v = list(&dir);
    for m in v.iter_mut() {
        let name = m["name"].as_str().unwrap_or_default().to_string();
        m["path"] = json!(dir.join("media").join(&name).display().to_string());
    }
    // who made it, the way the owner knows the account ("Codex · Codex งาน"), with the model and tokens (ISSUE-211)
    fill_costs(&st, id);
    let hist = history(&st.db.lock(), id);
    for m in v.iter_mut() {
        with_job(m, &hist);
        if let Some(p) = m["provider"].as_str().filter(|p| !p.is_empty()).map(String::from) {
            m["provider_label"] = json!(source_label(&st, &p));
        }
    }
    Ok(v)
}

/// One file of the gallery (ISSUE-194): where it is (the window streams it through the asset protocol — no base64,
/// so a long video plays and seeks), its small copy for the grid, and what the sidecar says about it.
fn gallery_items(dir: &Path) -> Vec<Value> {
    let media = dir.join("media");
    let mut v: Vec<(i64, Value)> = std::fs::read_dir(&media)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?.to_string();
            if name.contains(".thumb.") || name.starts_with('.') {
                return None;
            }
            let kind = match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
                "png" | "jpg" | "jpeg" | "webp" | "gif" => "image",
                "mp4" | "webm" | "mov" | "m4v" => "video",
                _ => return None,
            };
            let m = e.metadata().ok()?;
            let when = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            let meta: Value = std::fs::read_to_string(p.with_extension("json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
            let small = p.with_extension("thumb.jpg");
            Some((when, json!({
                "name": name, "kind": kind, "bytes": m.len(), "made": when,
                "path": p.display().to_string(),
                "thumb": if kind == "image" && small.is_file() { small.display().to_string() } else { p.display().to_string() },
                // a video's poster (ISSUE-220): the grid shows a picture instead of loading the video
                "poster": if kind == "video" { video_poster(&p).map(|t| t.display().to_string()) } else { None },
                "prompt": meta["prompt"], "provider": meta["provider"], "size": meta["size"], "cost_usd": meta["cost_usd"],
            })))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// The gallery page: every picture and video of the picture / video jobs, newest first, plus the jobs still being
/// made. Each job's `media/` folder is let into the asset protocol as it is listed.
#[tauri::command]
pub fn media_gallery(app: tauri::AppHandle, st: State<AppState>) -> Value {
    let rows: Vec<(i64, String, String)> = {
        let c = st.db.lock();
        let mut q = match c.prepare("SELECT idea_id, kind, via FROM media_ideas") {
            Ok(q) => q,
            Err(_) => return json!({ "images": [], "videos": [], "running": [] }),
        };
        let v = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<String>>(2)?.unwrap_or_default()))).map(|it| it.flatten().collect()).unwrap_or_default();
        v
    };
    let (mut images, mut videos, mut running) = (Vec::new(), Vec::new(), Vec::new());
    for (id, kind, via) in rows {
        let Ok(idea) = crate::db::get_idea(&st.db.lock(), id) else { continue };
        if idea.status == "deleted" {
            continue;
        }
        let dir = crate::workspace::idea_dir(&st.ws, &idea.slug);
        allow_media(&app, &dir);
        // ISSUE-262: a story film shows the step it is on, and one waiting for the owner stays in "being made"
        let flow = if crate::storyflow::is_film(&via) { crate::storyflow::stage(&st, id) } else { Value::Null };
        let job = json!({ "id": id, "title": idea.title, "scope": idea.scope, "status": idea.status, "kind": kind, "flow": flow });
        let waits = flow["waiting"].as_bool() == Some(true);
        if matches!(idea.status.as_str(), "inbox" | "active") || (waits && idea.status != "archived") {
            running.push(json!({ "id": id, "title": idea.title, "scope": idea.scope, "status": idea.status, "kind": kind, "summary": idea.summary, "updated": idea.updated, "flow": flow }));
        }
        fill_costs(&st, id);
        let hist = history(&st.db.lock(), id);
        for mut it in gallery_items(&dir) {
            with_job(&mut it, &hist);
            if let Some(p) = it["provider"].as_str().filter(|p| !p.is_empty()).map(String::from) {
                it["provider_label"] = json!(source_label(&st, &p));
            }
            it["job"] = job.clone();
            if it["kind"] == "video" { videos.push(it) } else { images.push(it) }
        }
    }
    let newest = |a: &Value, b: &Value| b["made"].as_i64().cmp(&a["made"].as_i64());
    images.sort_by(newest);
    videos.sort_by(newest);
    json!({ "images": images, "videos": videos, "running": running })
}

/// Put a gallery file in the bin (`workspace/.deleted/`, kept 30 days like a deleted idea) with its sidecar and
/// small copy. Only a file name of that job's `media/` folder.
#[tauri::command]
pub fn media_delete(st: State<AppState>, id: i64, name: String) -> R<()> {
    let idea = crate::db::get_idea(&st.db.lock(), id).map_err(|e| e.to_string())?;
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return Err("ชื่อไฟล์ไม่ถูกต้อง".into());
    }
    let p = crate::workspace::idea_dir(&st.ws, &idea.slug).join("media").join(&name);
    if !p.is_file() {
        return Err("ไม่พบไฟล์".into());
    }
    let bin = st.ws.join(".deleted").join(format!("media-{}-{}", idea.slug, crate::db::now()));
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    for f in [p.clone(), p.with_extension("json"), p.with_extension("thumb.jpg")] {
        if f.is_file() {
            let _ = std::fs::rename(&f, bin.join(f.file_name().unwrap_or_default()));
        }
    }
    crate::db::log_event(&st.db.lock(), "media", Some(id), &format!("ลบไฟล์ {name} (อยู่ใน .deleted 30 วัน)"));
    Ok(())
}

/// A picture inside an idea folder (a report's `media/x.png`) as a data URL, for showing it inline.
#[tauri::command]
pub fn idea_image(st: State<AppState>, id: i64, path: String) -> Option<String> {
    let idea = crate::db::get_idea(&st.db.lock(), id).ok()?;
    let dir = crate::workspace::idea_dir(&st.ws, &idea.slug);
    let rel = path.trim().trim_start_matches("./").replace('\\', "/");
    if rel.contains("..") || rel.contains(':') || rel.starts_with('/') {
        return None;
    }
    data_url(&dir.join(rel), 6_000_000)
}

#[cfg(test)]
mod wants_media_tests {
    use super::wants_media;

    #[test]
    fn a_picture_asked_for_in_words_is_a_picture_job() {
        assert_eq!(wants_media("สร้างภาพจิงโจ้ต่อยกับแมวส้ม จิงโจ้เป็นฝ่ายแดง"), Some("image"));
        assert_eq!(wants_media("! วาดรูปแมวใส่หมวก"), Some("image"));
        assert_eq!(wants_media("Draw a fox in the snow"), Some("image"));
        assert_eq!(wants_media("ทำวิดีโอสั้นแนะนำร้านกาแฟ"), Some("video"));
        assert_eq!(wants_media("สร้างรูปแบบการทำงานใหม่"), None, "รูปแบบ = a way of working");
        assert_eq!(wants_media("ทำภาพรวมยอดขาย"), None, "ภาพรวม = an overview");
        assert_eq!(wants_media("สร้างเว็บแต่งภาพ"), None);
        assert_eq!(wants_media("แอปจดรายจ่ายด้วยเสียง"), None);
        assert_eq!(wants_media("หาข้อมูลภาพยนตร์ไทย"), None, "only the opening words count");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_says_how_many_tokens_a_picture_took() {
        assert_eq!(codex_tokens("...\ntokens used\n12,345\n"), 12345);
        assert_eq!(codex_tokens("tokens used: 980"), 980);
        assert_eq!(codex_tokens("no count here"), 0);
    }

    #[test]
    fn pictures_drawn_with_code_get_the_apps_font() {
        let svg = with_app_font("<?xml version=\"1.0\"?><svg width=\"10\" height=\"10\"><text font-family=\"Tahoma\">\u{0e01}</text></svg>", true);
        assert!(svg.starts_with("<?xml version=\"1.0\"?><svg width=\"10\" height=\"10\"><style>@font-face"));
        assert_eq!(svg.matches("@font-face").count(), 8);
        assert!(svg.contains("svg{font-family:'IBM Plex Sans Thai'") && svg.contains("<text font-family=\"Tahoma\">"));
        let html = with_app_font("<html><HEAD><title>x</title></HEAD><body>\u{0e01}</body></html>", false);
        assert!(html.starts_with("<html><HEAD><style>@font-face") && html.contains("html{font-family:"));
        assert!(with_app_font("<div>\u{0e01}</div>", false).starts_with("<style>"));
    }

    #[test]
    fn the_gallery_lists_pictures_and_videos_by_path() {
        let d = std::env::temp_dir().join(format!("ia-gal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("media")).unwrap();
        for f in ["a.png", "a.thumb.jpg", "a.json", "clip.mp4", "notes.txt", ".hidden.png"] {
            std::fs::write(d.join("media").join(f), if f == "a.json" { r#"{"prompt":"a cat","provider":"pollinations"}"# } else { "x" }).unwrap();
        }
        let v = gallery_items(&d);
        let names: Vec<&str> = v.iter().filter_map(|x| x["name"].as_str()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        let png = v.iter().find(|x| x["name"] == "a.png").unwrap();
        assert_eq!(png["kind"], "image");
        assert_eq!(png["prompt"], "a cat");
        assert!(png["thumb"].as_str().unwrap().ends_with("a.thumb.jpg"), "the small copy for the grid");
        assert!(png.get("preview").is_none(), "no base64 in the gallery");
        assert_eq!(v.iter().find(|x| x["name"] == "clip.mp4").unwrap()["kind"], "video");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_team_draws_with_its_own_accounts_and_the_owners_tool_wins() {
        let role = |slug: &str, account: &str| crate::roles::Role { slug: slug.into(), name: slug.into(), account: account.into(), ..Default::default() };
        let acct = |id: &str, kind: &str| crate::accounts::Account { id: id.into(), kind: kind.into(), label: format!("{id} งาน"), enabled: true, home: String::new(), model: "auto".into(), effort: "auto".into(), vendor: String::new(), auth: "login".into(), base_url: String::new() };
        let d = pick_drawers(&[role("นักวาด", "cx1"), role("นักเขียน", "cl1"), role("ผู้ช่วย", "")], &[acct("cx1", "codex"), acct("cl1", "claude")]);
        assert_eq!(d, vec![("นักวาด".to_string(), "cx1".to_string(), "cx1 งาน".to_string())]);
        let auto = team_note("ออกแบบ", &d, "auto", "");
        assert!(auto.contains("--via codex:cx1") && auto.contains("ia render") && !auto.contains("คนละแบบ"));
        let two = team_note("ออกแบบ", &[d[0].clone(), ("นักวาด2".into(), "cx2".into(), "cx2".into())], "auto", "");
        assert!(two.contains("คนละแบบ"));
        assert!(team_note("ออกแบบ", &d, "code", "").contains("ทุกคนวาดด้วยโค้ด"));
        assert!(team_note("ออกแบบ", &d, "pollinations", "Pollinations").contains("--via pollinations"));
    }

    #[test]
    fn a_media_idea_gets_a_short_brief_with_a_render_limit() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c);
        c.execute("INSERT INTO media_ideas(idea_id,kind,via) VALUES(5,'image','code')", []).unwrap();
        let (k, v): (String, String) = c.query_row("SELECT kind, via FROM media_ideas WHERE idea_id=5", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((k.as_str(), v.as_str()), ("image", "code"));
    }

    #[test]
    fn charts_and_diagrams_go_to_code_and_photos_to_ai() {
        assert!(looks_like_code("bar chart of sales 2026"));
        assert!(looks_like_code("กราฟยอดขายรายเดือน"));
        assert!(looks_like_code("flow chart of the login"));
        assert!(!looks_like_code("a photograph of a fox in snow"));
        assert!(!looks_like_code("a wooden table in a cafe"));
        assert!(!looks_like_code("โลโก้ร้านกาแฟโทนอบอุ่น"));
    }

    #[test]
    fn an_svg_says_its_size_and_thai_text_is_kept_safe() {
        assert_eq!(svg_size(r#"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="450">"#), Some((800, 450)));
        assert_eq!(svg_size(r#"<svg viewBox="0 0 1200 630" xmlns="http://www.w3.org/2000/svg">"#), Some((1200, 630)));
        let h = overlay_html(None, "ร้านกาแฟ <ใหม่>", "", "bottom", 1200, 630);
        assert!(h.contains("ร้านกาแฟ &lt;ใหม่&gt;") && h.contains("width:1200px"));
        assert!(file_url(Path::new("C:/ws/a b/ภาพ.png")).starts_with("file:///C:/ws/a%20b/%E0%B8"));
    }

    #[test]
    fn a_pollinations_address_and_a_cloudflare_answer() {
        let u = pollinations_url("a red fox, ภาพสีน้ำ", 1024, 768, 7);
        assert!(u.starts_with("https://image.pollinations.ai/prompt/a%20red%20fox%2C%20%E0%B8"));
        assert!(u.ends_with("?width=1024&height=768&model=flux&nologo=true&seed=7"));
        let png = [0x89u8, b'P', b'N', b'G', 1, 2, 3];
        use base64::Engine;
        let v = json!({ "success": true, "result": { "image": base64::engine::general_purpose::STANDARD.encode(png) } });
        assert_eq!(cloudflare_image(&v).unwrap(), png.to_vec());
        assert!(cloudflare_image(&json!({ "success": false, "errors": [{ "message": "no" }] })).is_err());
        assert_eq!((ext_of(&png), ext_of(&[0xFF, 0xD8, 0xFF, 0]), ext_of(b"hello")), ("png", "jpg", ""));
    }

    #[test]
    fn a_big_picture_gets_a_small_copy_for_the_phone() {
        let d = std::env::temp_dir().join(format!("ia_media_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        // a noisy 1400x1400 PNG is well over 480 KB
        let img = image::RgbImage::from_fn(1400, 1400, |x, y| image::Rgb([(x * 7 % 256) as u8, (y * 13 % 256) as u8, ((x ^ y) % 256) as u8]));
        let p = d.join("big.png");
        img.save(&p).unwrap();
        let t = thumb(&p).expect("a thumb for a big picture");
        assert!(std::fs::metadata(&t).unwrap().len() <= 512 * 1024);
        assert!(list(&d.parent().unwrap().join("nothing-here")).is_empty());
        std::fs::create_dir_all(d.join("media")).unwrap();
        std::fs::copy(&p, d.join("media").join("x.png")).unwrap();
        let _ = thumb(&d.join("media").join("x.png"));
        let l = list(&d);
        assert_eq!(l.len(), 1, "the thumb is not listed as a picture of its own");
        assert!(l[0]["preview"].as_str().unwrap_or("").starts_with("data:image/jpeg"));
    }
}
