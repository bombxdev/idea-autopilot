//! `ia` — command-line control for Idea Autopilot (talks to the running app on 127.0.0.1).
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

const HELP: &str = r#"ia — สั่ง Idea Autopilot จาก command line

  ia status                     สถานะบอท โควต้า และงานที่ทำอยู่
  ia add "ข้อความ"              จดไอเดีย (! นำหน้า = ด่วน, ? = ขอแค่ research)
  ia list [--all]               รายการไอเดีย
  ia show <id>                  รายละเอียด + คำถาม + สิ่งที่ต้องทำเอง
  ia report <id> [knowledge|plan|progress|run]   อ่านเอกสารของไอเดีย (ค่าเริ่มต้น: report)
  ia questions                  คำถามที่รอคุณตอบ
  ia answer <qid> <คำตอบ|เลขตัวเลือก>
  ia go|deeper|alt|stop|urgent|archive|restore|retry|now <id> [ข้อความเพิ่ม]
  ia say <id> "คำสั่ง"           สั่งงานสั้นๆ ให้ไอเดียนั้น
  ia play <id>                  เปิดโปรแกรมที่สร้างเสร็จ
  ia pause | resume | stop      พักบอท / ทำต่อ / หยุดงานที่ทำอยู่
  ia turbo [ชั่วโมง]             ใช้โควต้าเต็มที่ชั่วคราว (0 = ปิด)
  ia full [on|off]              โหมดใช้เต็มที่: ใช้โควต้าได้จนหมด ค้างไว้จนกว่าจะสั่ง off
  ia digest                     สรุปล่าสุด
  ia day <YYYY-MM-DD> off|work|half|clear [หมายเหตุ]   ตั้งวันหยุด/วันทำงาน
  ia ui [morning|board|quota|library|settings] [id]  เปิดหน้าต่างไปหน้านั้น
  ia log [วัน]                  บันทึกย้อนหลัง: ทำอะไร ไอเดียไหน กี่โมง ผลเป็นยังไง (ค่าเริ่มต้น 1 วัน)
  ia runlog <run id>            ดู log ของรอบงานนั้น
  ia brain                      export สมองพกพา (ส่วนตัว / งาน) ตอนนี้เลย
  ia remote <id> [off]          เปิด/ปิด session "Idea#<id> : ชื่อไอเดีย" ในแอป Claude (คุยต่อจากมือถือ)
  ia handoff <id> <agent> "ข้อความ"  ส่งงานให้ AI อื่นผ่าน Orca (codex, gemini, …) · ia agents = ดูว่ามีตัวไหนบ้าง
  ia ask <id> "ข้อความ"         สั่ง AI แก้/ทำต่อในไอเดียนั้น (ส่งเข้า session เดิม ถ้าไม่มีจะเปิดให้)
  ia hold <id> [off]            บอกบอทว่ากำลังคุยไอเดียนี้อยู่ (บอทจะเว้นไว้ 3 ชม.) / ปล่อยคืน
  ia shot <url> [ไฟล์.png] [--size 390x844] [--wait 2000]
  ia gen-image "<สิ่งที่จะวาด>" [media/ชื่อ.png] [--size 1024x1024] [--via auto|ai|codex:<บัญชี>|cloudflare|pollinations]   ให้แอปสร้างภาพ (ฟรีก่อน)
  ia render <ไฟล์.svg|.html> [media/ชื่อ.png] [--size 1200x630]   วาดด้วยโค้ด → PNG (กราฟ แผนภาพ ข้อความไทย)
  ia render --bg media/bg.png --title "ข้อความไทย" [--sub "…"] [--pos top|center|bottom] media/ชื่อ.png   วางข้อความไทยบนภาพ
  ia record <ไฟล์.html> [media/ชื่อ.mp4] [--secs 15] [--fps 30] [--size 1080x1920] [--sound media/เสียง.mp3]
                                บันทึกหน้า HTML ที่เคลื่อนไหว (GSAP / CSS animation / window.__frame) เป็น MP4 ทีละเฟรม
                                ถ่ายภาพหน้าเว็บ (localhost หรือไฟล์ในโฟลเดอร์งาน) — แอปเปิด Edge ให้ ไม่ติด sandbox
  ia note <id> "สรุป"            บันทึกความคืบหน้าลงไอเดีย (แจ้งเจ้าของทาง Telegram/แอป)
  ia question <id> "คำถาม" "ตัวเลือก1|ตัวเลือก2"  ถามเจ้าของ (ขึ้นในแอปและมือถือให้แตะตอบ คำตอบส่งกลับเข้าแชต)
  ia models                     โมเดลที่ระบบเลือกแต่ละขั้น + สถิติที่ใช้ตัดสิน + เวอร์ชันโมเดลล่าสุด
  ia sync                       สถานะ sync หลายเครื่อง
  ia set <key> <value>          ตั้งค่า เช่น ia set sync_dir "D:\my-sync-repo" (key: sync_dir, brain_dir, extra_inbox,
                                reserve_per_hour, model_default, autostart)
  ia takeover                   ย้ายเครื่องหลักมาที่เครื่องนี้

  เพิ่ม --json ท้ายคำสั่งเพื่อดูผลแบบ JSON"#;

fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("IDEA_AUTOPILOT_HOME") {
        return PathBuf::from(p).join("data");
    }
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors().skip(1) {
            if anc.join("data").join("api.json").exists() {
                return anc.join("data");
            }
        }
    }
    dirs::home_dir().unwrap_or_default().join("IdeaAutopilot").join("data")
}

fn call(cmd: &str, args: Value) -> Result<Value, String> {
    call_t(cmd, args, 30)
}

fn call_t(cmd: &str, args: Value, secs: u64) -> Result<Value, String> {
    let cfg: Value = std::fs::read_to_string(data_dir().join("api.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .ok_or("ไม่พบ data/api.json — เปิด Idea Autopilot อย่างน้อยหนึ่งครั้งก่อน")?;
    let port = cfg["port"].as_u64().unwrap_or(47821);
    let token = cfg["token"].as_str().unwrap_or("");
    let body = json!({ "cmd": cmd, "args": args }).to_string();
    let mut s = TcpStream::connect(("127.0.0.1", port as u16)).map_err(|_| "Idea Autopilot ไม่ได้เปิดอยู่ (ต่อพอร์ตไม่ได้)")?;
    s.set_read_timeout(Some(Duration::from_secs(secs))).ok();
    write!(
        s,
        "POST /cmd HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4).unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split]).to_ascii_lowercase();
    // big replies come chunked (hex size, CRLF, data, CRLF ... 0): join on bytes, a Thai char can span chunks
    let body = if head.contains("transfer-encoding: chunked") { dechunk(&raw[split..]) } else { raw[split..].to_vec() };
    let json_part = String::from_utf8_lossy(&body);
    let v: Value = serde_json::from_str(json_part.trim()).map_err(|_| format!("ตอบกลับผิดรูปแบบ: {}", json_part.chars().take(300).collect::<String>()))?;
    if let Some(e) = v.get("error") {
        return Err(e.as_str().unwrap_or("error").to_string());
    }
    Ok(v["ok"].clone())
}

fn dechunk(mut rest: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = rest.windows(2).position(|w| w == b"\r\n") {
        let n = usize::from_str_radix(String::from_utf8_lossy(&rest[..eol]).trim(), 16).unwrap_or(0);
        let data = &rest[eol + 2..];
        if n == 0 || data.len() < n {
            break;
        }
        out.extend_from_slice(&data[..n]);
        rest = data[n..].strip_prefix(b"\r\n").unwrap_or(&data[n..]);
    }
    out
}

fn s(v: &Value) -> String {
    v.as_str().map(String::from).unwrap_or_default()
}

fn pct(v: &Value) -> String {
    v.as_f64().map(|x| format!("{x:.0}%")).unwrap_or("—".into())
}

fn local(ts: &Value) -> String {
    ts.as_i64()
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map(|d| d.with_timezone(&chrono::Local).format("%a %d/%m %H:%M").to_string())
        .unwrap_or("—".into())
}

fn status_label(st: &str) -> &str {
    match st {
        "inbox" => "รอตีความ",
        "active" => "กำลังทำ",
        "ready" => "พร้อมใช้ ▶",
        "done" => "เสร็จแล้ว",
        "failed" => "ติดปัญหา",
        "archived" => "เก็บแล้ว",
        x => x,
    }
}

fn print_status(v: &Value) {
    let d = &v["decision"];
    println!("บอท: {}", if v["paused"].as_bool() == Some(true) { "พักอยู่ (pause)" } else if d["allow"].as_bool() == Some(true) { "ทำงานได้" } else { "รออยู่" });
    println!("เหตุผล: {}", s(&d["reason"]));
    // one line per account (ISSUE-193); an older app sends only the one quota
    match v["quota_lines"].as_array().filter(|l| !l.is_empty()) {
        Some(lines) => {
            println!("โควต้าสัปดาห์:");
            for l in lines {
                println!("  {}", s(l));
            }
        }
        None => println!(
            "โควต้าสัปดาห์: {} (กันให้งาน {}, บอทใช้ได้อีก {}) · 5 ชม.: {} / เพดาน {} · รีเซ็ต {}",
            pct(&d["week_pct"]),
            pct(&d["reserve"]),
            pct(&d["bot_budget"]),
            pct(&d["five_pct"]),
            pct(&d["five_cap"]),
            local(&v["snap"]["week_reset"])
        ),
    }
    if let Some(c) = v["current"].as_object() {
        println!("กำลังทำ: #{} {} — ขั้น {}", c["idea_id"], s(&c["title"]), s(&c["stage"]));
        for l in v["live_log"].as_array().into_iter().flatten().rev().take(5).collect::<Vec<_>>().into_iter().rev() {
            println!("   {}", s(l).chars().take(140).collect::<String>());
        }
    } else {
        println!("กำลังทำ: —");
    }
    let q = v["open_questions"].as_u64().unwrap_or(0);
    if q > 0 {
        println!("คำถามรอคุณ: {q} ข้อ (ia questions)");
    }
}

fn print_list(v: &Value, all: bool) {
    let qs = v["questions"].as_array().cloned().unwrap_or_default();
    for i in v["ideas"].as_array().into_iter().flatten() {
        let st = s(&i["status"]);
        if !all && (st == "archived" || st == "deleted") {
            continue;
        }
        let nq = qs.iter().filter(|q| q["idea_id"] == i["id"]).count();
        let verdict = i["verdict"].as_str().map(|x| format!(" [{x}]")).unwrap_or_default();
        let urgent = if i["priority"].as_i64().unwrap_or(0) > 0 { "⚡" } else { "" };
        println!(
            "#{:<3} {urgent}{}{verdict} — {}{}",
            i["id"],
            s(&i["title"]),
            status_label(&st),
            if nq > 0 { format!(" · 🙋 {nq} คำถาม") } else { String::new() }
        );
        let sum = s(&i["summary"]);
        if !sum.is_empty() {
            println!("     {}", sum.chars().take(160).collect::<String>());
        }
    }
}

fn print_questions(qs: &[Value], titles: &Value) {
    if qs.is_empty() {
        println!("ไม่มีคำถามรอคุณ");
    }
    for q in qs {
        let title = titles["ideas"]
            .as_array()
            .and_then(|a| a.iter().find(|i| i["id"] == q["idea_id"]))
            .map(|i| s(&i["title"]))
            .unwrap_or_default();
        println!("Q{} [#{} {}] {}", q["id"], q["idea_id"], title, s(&q["question"]));
        for (n, o) in q["options"].as_array().into_iter().flatten().enumerate() {
            let mark = if o == &q["guess"] { "  ← ใช้ไปก่อน" } else { "" };
            println!("   {}. {}{mark}", n + 1, s(o));
        }
    }
}

/// `ia shot <url> [file.png] [--size WxH] [--wait ms]`: a relative file is under the current folder (the
/// idea folder for a bot); without one the picture goes to `screenshots/shot-<time>.png`.
/// `ia gen-image "<prompt>" [file] [--size WxH]` (ISSUE-183): the file is under the current folder, default
/// `media/image-<time>.png`; the app makes the picture with the owner's providers.
fn gen_args(a: &[String]) -> Result<Value, String> {
    let (mut prompt, mut file) = (None::<String>, None::<String>);
    let (mut w, mut h) = (1024u64, 1024u64);
    let mut via = String::new();
    let mut i = 0;
    while i < a.len() {
        match a[i].as_str() {
            "--via" => {
                i += 1;
                via = a.get(i).ok_or("--via ต้องตามด้วยชื่อ เช่น ai หรือ codex:codex01")?.clone();
            }
            "--size" => {
                i += 1;
                let v = a.get(i).ok_or("--size ต้องตามด้วยขนาด เช่น 1024x768")?;
                let (x, y) = v.split_once(['x', 'X']).ok_or("--size ต้องเป็น กว้างxสูง")?;
                w = x.trim().parse().map_err(|_| "--size ไม่ถูกต้อง")?;
                h = y.trim().parse().map_err(|_| "--size ไม่ถูกต้อง")?;
            }
            x if prompt.is_none() => prompt = Some(x.to_string()),
            x if file.is_none() => file = Some(x.to_string()),
            x => return Err(format!("ไม่รู้จัก “{x}”")),
        }
        i += 1;
    }
    let prompt = prompt.ok_or("ต้องบอกว่าจะวาดอะไร เช่น ia gen-image \"a cozy coffee shop logo\" media/logo.png")?;
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let file = file.unwrap_or_else(|| format!("media/image-{}.png", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)));
    Ok(json!({ "prompt": prompt, "out": cwd.join(file), "width": w, "height": h, "via": via }))
}

/// `ia render <file.svg|.html> [out.png] [--size WxH]` or `ia render --bg <pic> --title "…" [--sub "…"] [--pos …] <out.png>`
/// (ISSUE-184): the browser draws it; paths are under the current folder.
fn style_args(a: &[String]) -> Result<Value, String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let (via, file) = match a {
        [v, f, ..] => (v.clone(), f.clone()),
        _ => return Err("ใช้แบบนี้: ia style <top|quiz|chat|kinetic|carousel|meme|comic> src/script.txt".into()),
    };
    Ok(json!({ "via": via, "src": cwd.join(file).to_string_lossy() }))
}

/// `ia record page.html [media/out.mp4] [--secs N] [--fps 30] [--size 1080x1920] [--sound media/voice.mp3]` (ISSUE-265)
fn record_args(a: &[String]) -> Result<Value, String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut v = json!({});
    let mut files: Vec<String> = vec![];
    let mut i = 0;
    while i < a.len() {
        let k = a[i].as_str();
        match k {
            "--size" => {
                i += 1;
                let s = a.get(i).ok_or("--size ต้องตามด้วยขนาด เช่น 1080x1920")?;
                let (x, y) = s.split_once(['x', 'X']).ok_or("--size ต้องเป็น กว้างxสูง")?;
                v["width"] = json!(x.trim().parse::<u64>().map_err(|_| "--size ไม่ถูกต้อง")?);
                v["height"] = json!(y.trim().parse::<u64>().map_err(|_| "--size ไม่ถูกต้อง")?);
            }
            "--secs" | "--fps" => {
                i += 1;
                let n: f64 = a.get(i).and_then(|x| x.parse().ok()).ok_or(format!("{k} ต้องเป็นตัวเลข"))?;
                v[&k[2..]] = json!(n);
            }
            "--sound" => {
                i += 1;
                let f = a.get(i).ok_or("--sound ต้องตามด้วยไฟล์เสียง")?;
                v["sound"] = json!(cwd.join(f).to_string_lossy());
            }
            x => files.push(x.to_string()),
        }
        i += 1;
    }
    let (src, out) = match files.as_slice() {
        [s] => (s.clone(), format!("media/{}.mp4", std::path::Path::new(s).file_stem().and_then(|x| x.to_str()).unwrap_or("video"))),
        [s, o] => (s.clone(), o.clone()),
        _ => return Err("ใช้: ia record src/anim.html media/ชื่อ.mp4 [--secs 15] [--size 1080x1920] [--sound media/voice.mp3]".into()),
    };
    v["src"] = json!(cwd.join(src).to_string_lossy());
    v["out"] = json!(cwd.join(out).to_string_lossy());
    Ok(v)
}

fn render_args(a: &[String]) -> Result<Value, String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut v = json!({});
    let mut files: Vec<String> = vec![];
    let mut i = 0;
    while i < a.len() {
        let k = a[i].as_str();
        match k {
            "--size" => {
                i += 1;
                let s = a.get(i).ok_or("--size ต้องตามด้วยขนาด เช่น 1200x630")?;
                let (x, y) = s.split_once(['x', 'X']).ok_or("--size ต้องเป็น กว้างxสูง")?;
                v["width"] = json!(x.trim().parse::<u64>().map_err(|_| "--size ไม่ถูกต้อง")?);
                v["height"] = json!(y.trim().parse::<u64>().map_err(|_| "--size ไม่ถูกต้อง")?);
            }
            "--bg" | "--title" | "--sub" | "--pos" => {
                i += 1;
                let val = a.get(i).ok_or(format!("{k} ต้องตามด้วยค่า"))?;
                v[&k[2..]] = json!(if k == "--bg" { cwd.join(val).to_string_lossy().into_owned() } else { val.clone() });
            }
            x => files.push(x.to_string()),
        }
        i += 1;
    }
    let overlay = v.get("bg").is_some() || v.get("title").is_some();
    let (src, out) = match (overlay, files.as_slice()) {
        (false, [s]) => (Some(s.clone()), std::path::Path::new(s).with_extension("png").to_string_lossy().into_owned()),
        (false, [s, o]) => (Some(s.clone()), o.clone()),
        (true, [o]) => (None, o.clone()),
        (true, []) => (None, format!("media/cover-{}.png", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))),
        _ => return Err("ใช้: ia render media/x.svg media/x.png  หรือ  ia render --bg media/bg.png --title \"ข้อความ\" media/x.png".into()),
    };
    if let Some(s) = src {
        v["src"] = json!(cwd.join(s).to_string_lossy());
    }
    v["out"] = json!(cwd.join(out).to_string_lossy());
    Ok(v)
}

/// `ia media-mcp --idea N`: the `generate_image` tool for every AI (ISSUE-183); the app makes the picture.
fn media_mcp(args: &[String]) {
    use std::io::BufRead;
    let idea: i64 = args.iter().position(|a| a == "--idea").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(0);
    let tools = json!([
        { "name": "generate_image", "description": "Make a picture (a real image, not a drawing in code) with the owner's free image services and save it in the idea's media/ folder. Returns the file path. Describe the picture in English, in detail (subject, style, colours, composition).",
          "inputSchema": { "type": "object", "required": ["prompt"], "properties": {
            "prompt": { "type": "string", "description": "what to draw, in English, detailed" },
            "name": { "type": "string", "description": "file name, e.g. cover.png (saved in media/)" },
            "width": { "type": "integer", "description": "pixels, default 1024" },
            "height": { "type": "integer", "description": "pixels, default 1024" },
            "via": { "type": "string", "description": "optional: ai (the owner's order), or one source like codex:<account>, cloudflare, pollinations" } } } }
    ]);
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = req.get("id").cloned() else { continue };
        let method = req["method"].as_str().unwrap_or("");
        let resp = match method {
            "initialize" => json!({ "jsonrpc": "2.0", "id": id, "result": { "protocolVersion": req["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"), "capabilities": { "tools": {} }, "serverInfo": { "name": "idea-autopilot-media", "version": env!("CARGO_PKG_VERSION") } } }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            "tools/list" => json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": tools } }),
            "tools/call" => {
                let p = &req["params"]["arguments"];
                let r = call_t("media_gen", json!({ "idea": idea, "prompt": p["prompt"], "name": p["name"], "width": p["width"], "height": p["height"], "via": p["via"] }), 600);
                let result = match r {
                    Ok(v) => json!({ "content": [{ "type": "text", "text": format!("Saved {} (made by {}). Open it to check it; link it in REPORT.md with a path relative to the idea folder.", v["file"].as_str().unwrap_or(""), v["provider"].as_str().unwrap_or("")) }] }),
                    Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
                };
                json!({ "jsonrpc": "2.0", "id": id, "result": result })
            }
            _ => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("method not found: {method}") } }),
        };
        let _ = writeln!(out, "{resp}");
        let _ = out.flush();
    }
}

fn shot_args(a: &[String]) -> Result<Value, String> {
    let mut url = None;
    let mut file = None;
    let (mut w, mut h, mut wait) = (1280u64, 800u64, 2000u64);
    let mut i = 0;
    while i < a.len() {
        match a[i].as_str() {
            "--size" => {
                i += 1;
                let v = a.get(i).ok_or("--size ต้องตามด้วยขนาด เช่น 390x844")?;
                let (x, y) = v.split_once(['x', 'X']).ok_or("--size ต้องเป็น กว้างxสูง เช่น 390x844")?;
                w = x.trim().parse().map_err(|_| "--size ไม่ถูกต้อง")?;
                h = y.trim().parse().map_err(|_| "--size ไม่ถูกต้อง")?;
            }
            "--wait" => {
                i += 1;
                wait = a.get(i).and_then(|v| v.parse().ok()).ok_or("--wait ต้องเป็นมิลลิวินาที")?;
            }
            x if url.is_none() => url = Some(x.to_string()),
            x if file.is_none() => file = Some(x.to_string()),
            x => return Err(format!("ไม่รู้จัก “{x}”")),
        }
        i += 1;
    }
    let url = url.ok_or("ต้องระบุ url เช่น ia shot http://localhost:5173 screenshots/home.png")?;
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    // a file in the current folder becomes file:///<full path>
    let url = if url.contains("://") {
        url
    } else {
        let p = cwd.join(&url);
        if !p.is_file() {
            return Err(format!("ไม่พบไฟล์ {}", p.display()));
        }
        format!("file:///{}", p.display().to_string().replace('\\', "/"))
    };
    let out = match file {
        Some(f) => cwd.join(f),
        None => cwd.join("screenshots").join(format!("shot-{}.png", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))),
    };
    Ok(json!({ "url": url, "out": out.display().to_string(), "width": w, "height": h, "wait_ms": wait }))
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let as_json = args.iter().any(|a| a == "--json");
    let all = args.iter().any(|a| a == "--all");
    args.retain(|a| a != "--json" && a != "--all");
    let cmd = args.first().cloned().unwrap_or_default();
    let arg = |n: usize| args.get(n).cloned();
    let rest = |n: usize| if args.len() > n { Some(args[n..].join(" ")) } else { None };
    let num = |n: usize| arg(n).and_then(|x| x.trim_start_matches(['#', 'Q', 'q']).parse::<i64>().ok()).ok_or("ต้องระบุเลข id");

    let out = match cmd.as_str() {
        "" | "help" | "-h" | "--help" => {
            println!("{HELP}");
            return Ok(());
        }
        "status" | "st" => call("status", Value::Null)?,
        "add" | "a" => call("add", json!({ "text": rest(1).ok_or("ต้องมีข้อความไอเดีย")? }))?,
        "list" | "ls" => call("ideas", Value::Null)?,
        "show" | "report" => call("idea", json!({ "id": num(1)? }))?,
        "questions" | "q" => call("ideas", Value::Null)?,
        "answer" => call("answer", json!({ "id": num(1)?, "answer": rest(2).ok_or("ต้องมีคำตอบ")? }))?,
        "go" | "deeper" | "alt" | "stop-idea" | "urgent" | "archive" | "restore" | "retry" | "now" | "say" => {
            let action = match cmd.as_str() {
                "now" => "run_now",
                "stop-idea" => "stop",
                x => x,
            };
            call("action", json!({ "id": num(1)?, "action": action, "text": rest(2) }))?
        }
        "play" => call("run", json!({ "id": num(1)? }))?,
        "pause" => call("pause", Value::Null)?,
        "resume" => call("resume", Value::Null)?,
        "stop" => match arg(1).and_then(|x| x.parse::<i64>().ok()) {
            Some(id) => call("action", json!({ "id": id, "action": "stop" }))?,
            None => call("stop", Value::Null)?,
        },
        "turbo" => call("turbo", json!({ "hours": arg(1).and_then(|x| x.parse::<f64>().ok()).unwrap_or(2.0) }))?,
        "full" => call("full", json!({ "on": !matches!(arg(1).as_deref(), Some("off" | "0" | "ปิด")) }))?,
        "digest" => call("digest", Value::Null)?,
        "day" => {
            let kind = arg(2).ok_or("ต้องระบุ off|work|half|clear")?;
            call("set_day", json!({ "date": arg(1).ok_or("ต้องระบุวันที่")?, "kind": if kind == "clear" { Value::Null } else { json!(kind) }, "note": rest(3) }))?
        }
        "brain" => call("brain", Value::Null)?,
        "log" => call("activity", json!({ "days": arg(1).and_then(|x| x.parse::<i64>().ok()).unwrap_or(1) }))?,
        "runlog" => call("runlog", json!({ "id": num(1)? }))?,
        "sync" => call("sync", Value::Null)?,
        "models" => call("models", Value::Null)?,
        "remote" => call("remote", json!({ "id": num(1)?, "on": arg(2).map(|x| x != "off").unwrap_or(true) }))?,
        "handoff" => call("handoff", json!({ "id": num(1)?, "agent": arg(2).ok_or("ต้องระบุ agent เช่น codex")?, "text": rest(3).ok_or("ต้องมีข้อความคำสั่ง")? }))?,
        "agents" => call("agents", Value::Null)?,
        "ask" => call("ask", json!({ "id": num(1)?, "text": rest(2).ok_or("ต้องมีข้อความคำสั่ง")? }))?,
        "hold" => call("hold", json!({ "id": num(1)?, "on": arg(2).map(|x| x != "off").unwrap_or(true) }))?,
        "note" => call("note", json!({ "id": num(1)?, "text": rest(2).ok_or("ต้องมีข้อความสรุป")? }))?,
        "shot" => shot_args(&args[1..]).and_then(|a| call_t("webshot", a, 200))?,
        "gen-image" => gen_args(&args[1..]).and_then(|a| call_t("media_gen", a, 600))?,
        "render" => render_args(&args[1..]).and_then(|a| call_t("media_render", a, 200))?,
        "record" => record_args(&args[1..]).and_then(|a| call_t("media_record", a, 1800))?,
        // a rule-based style from a script the AI wrote (ISSUE-219): ia style top src/script.txt
        "style" => style_args(&args[1..]).and_then(|a| call_t("media_style", a, 600))?,
        "reqs" => call("reqs", json!({ "id": num(1)? }))?,
        "question" => call("question", json!({ "id": num(1)?, "text": arg(2).ok_or("ต้องมีคำถาม")?, "options": arg(3).unwrap_or_default() }))?,
        "req" => call("req", json!({ "rid": num(1)?, "state": arg(2).ok_or("ต้องระบุ done หรือ no")?, "note": rest(3).unwrap_or_default() }))?,
        "set" => call("set", json!({ "key": arg(1).ok_or("ต้องมี key")?, "value": rest(2).unwrap_or_default() }))?,
        "takeover" => call("takeover", Value::Null)?,
        "ui" => call("ui", json!({ "page": arg(1), "id": arg(2).and_then(|x| x.parse::<i64>().ok()) }))?,
        other => return Err(format!("ไม่รู้จักคำสั่ง “{other}” — ดู ia help")),
    };

    if as_json {
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        return Ok(());
    }
    match cmd.as_str() {
        "status" | "st" => print_status(&out),
        "list" | "ls" => print_list(&out, all),
        "questions" | "q" => {
            let qs = out["questions"].as_array().cloned().unwrap_or_default();
            print_questions(&qs, &out);
        }
        "add" | "a" if out.as_i64() == Some(0) => println!("ส่งไปเครื่องหลักแล้ว — จะเข้าคิวในรอบ sync ถัดไป"),
        "add" | "a" => println!("จดแล้ว #{} — AI จะเริ่มคิดเมื่อมีโควต้าว่าง", out),
        "brain" => println!("export สมองแล้วที่ {}", s(&out)),
        "models" => {
            for (agent, a) in out["agents"].as_object().into_iter().flatten() {
                let v: Vec<String> = a["versions"].as_object().into_iter().flatten().map(|(k, v)| format!("{k}={}", s(v))).collect();
                println!("[{agent}] เวอร์ชันล่าสุดที่เห็น: {}", if v.is_empty() { "—".into() } else { v.join(", ") });
                for (stage, p) in a["stages"].as_object().into_iter().flatten() {
                    let st: Vec<String> = p["stats"].as_object().into_iter().flatten()
                        .map(|(t, x)| format!("{t} {}/{}", x["good"], x["runs"])).collect();
                    println!("  {stage:<10} ตาราง {:<6} → ใช้ {:<6} [{}] {}", s(&p["base"]), s(&p["chosen"]), st.join(", "), s(&p["note"]));
                }
            }
        }
        "runlog" => {
            for l in out.as_array().into_iter().flatten() {
                println!("{}", s(l));
            }
        }
        "log" => {
            let stt = &out["stats"];
            println!(
                "รอบงาน {} (สำเร็จ {}, ไม่สำเร็จ {}) · บอททำงานรวม {} นาที · โควต้า {:.1}% · {:.1}M token",
                stt["runs"], stt["ok"], stt["failed"],
                stt["busy_secs"].as_i64().unwrap_or(0) / 60,
                stt["pct"].as_f64().unwrap_or(0.0),
                stt["tokens"].as_f64().unwrap_or(0.0) / 1e6
            );
            let mut runs: Vec<Value> = out["runs"].as_array().cloned().unwrap_or_default();
            runs.reverse();
            for r in &runs {
                println!(
                    "{}  {:>3} นาที  #{} {} · {} · {}·{} → {}{}",
                    local(&r["started"]),
                    r["secs"].as_i64().unwrap_or(0) / 60,
                    r["idea_id"], s(&r["title"]), s(&r["stage"]), s(&r["model"]),
                    r["effort"].as_str().unwrap_or("-"), s(&r["status"]),
                    r["summary"].as_str().map(|x| format!(" — {}", x.chars().take(90).collect::<String>())).unwrap_or_default()
                );
            }
            if let Some(w) = out["waits"].as_object().filter(|w| !w.is_empty()) {
                let parts: Vec<String> = w.iter().map(|(k, v)| format!("{k} {} นาที", v)).collect();
                println!("เวลาตามสถานะบอท: {}", parts.join(" · "));
            }
            for e in out["eta"].as_array().into_iter().flatten() {
                println!("คิว #{} {} — เหลือ {} ขั้น ~{} นาทีงานบอท", e["id"], s(&e["title"]), e["stages_left"], e["secs"].as_i64().unwrap_or(0) / 60);
            }
        }
        "sync" => println!(
            "โหมด: {} · เครื่องนี้: {} · เครื่องหลัก: {} · heartbeat {} · โฟลเดอร์: {}{}",
            s(&out["mode"]),
            s(&out["machine"]),
            out["leader"].as_str().unwrap_or("—"),
            local(&out["heartbeat"]),
            out["sync_dir"].as_str().unwrap_or("(ยังไม่ตั้ง)"),
            if out["git"].as_bool() == Some(true) { " (git)" } else { "" }
        ),
        "show" => {
            let i = &out["idea"];
            println!("#{} {} — {}", i["id"], s(&i["title"]), status_label(&s(&i["status"])));
            if let Some(v) = i["verdict"].as_str() {
                println!("คำตัดสิน: {v}");
            }
            let intents: Vec<String> = i["intents"].as_array().into_iter().flatten().map(s).collect();
            println!("เป้าหมาย: {}", intents.join(", "));
            let recipe: Vec<String> = i["recipe"].as_array().into_iter().flatten().map(s).collect();
            let idx = i["stage_idx"].as_u64().unwrap_or(0) as usize;
            let steps: Vec<String> = recipe
                .iter()
                .enumerate()
                .map(|(n, r)| if n < idx { format!("✓{r}") } else if n == idx { format!("[{r}]") } else { r.clone() })
                .collect();
            println!("ขั้นตอน: {}", steps.join(" → "));
            println!("สรุป: {}", s(&i["summary"]));
            for n in i["needs"].as_array().into_iter().flatten() {
                println!("ต้องการจากคุณ: {}", s(n));
            }
            let open: Vec<Value> = out["questions"].as_array().into_iter().flatten().filter(|q| q["answer"].is_null()).cloned().collect();
            if !open.is_empty() {
                println!();
                print_questions(&open, &json!({ "ideas": [i] }));
            }
            println!("\nโฟลเดอร์: {}", s(&out["dir"]));
        }
        "report" => {
            let key = match arg(2).as_deref() {
                Some("knowledge") => "knowledge",
                Some("plan") => "plan",
                Some("progress") => "progress",
                Some("run") => "how_to_run",
                Some("idea") => "idea",
                _ => "report",
            };
            match out["files"][key].as_str() {
                Some(t) => println!("{t}"),
                None => println!("ยังไม่มีเอกสารนี้"),
            }
        }
        "digest" => {
            let b = &out["body"];
            println!("{}", s(&b["headline"]));
            for (k, label) in [("ready", "พร้อมลองเล่น"), ("finished", "เสร็จ"), ("progressed", "คืบหน้า")] {
                for i in b[k].as_array().into_iter().flatten() {
                    println!("  [{label}] #{} {} — {}", i["id"], s(&i["title"]), s(&i["summary"]));
                }
            }
        }
        "reqs" => {
            let v = out.as_array().cloned().unwrap_or_default();
            if v.is_empty() {
                println!("ยังไม่มีคำสั่งที่ต้องติ๊ก");
            }
            for r in v {
                let mark = match r["state"].as_str().unwrap_or("") {
                    "done" => "[~] AI ว่าเสร็จ รอเจ้าของยืนยัน",
                    "ok" => "[x] เจ้าของยืนยันแล้ว",
                    "no" => "[!] ทำไม่ได้",
                    _ => "[ ] รอทำ",
                };
                let note = r["note"].as_str().filter(|n| !n.is_empty()).map(|n| format!(" — {n}")).unwrap_or_default();
                println!("#{} {mark}: {}{note}", r["id"], r["text"].as_str().unwrap_or(""));
            }
        }
        "shot" => println!("ถ่ายแล้ว: {} ({}x{}, {:.1} วินาที)", s(&out["file"]), out["width"], out["height"], out["seconds"].as_f64().unwrap_or(0.0)),
        "gen-image" => println!("สร้างภาพแล้ว: {} (โดย {}, {:.0} วินาที)", s(&out["file"]), s(&out["provider"]), out["seconds"].as_f64().unwrap_or(0.0)),
        "render" => println!("วาดแล้ว: {} ({}x{})", s(&out["file"]), out["width"], out["height"]),
        "record" => println!("บันทึกวิดีโอแล้ว: {} ({}x{}, {} fps, ยาว {:.1} วินาที, ใช้เวลา {:.0} วินาที)", s(&out["file"]), out["width"], out["height"], out["fps"], out["secs"].as_f64().unwrap_or(0.0), out["seconds"].as_f64().unwrap_or(0.0)),
        "style" if out["held"].as_bool() == Some(true) => println!("{}", out["message"].as_str().unwrap_or("รอเจ้าของอนุมัติ")),
        "style" => {
            println!("ทำแล้ว: {} ({:.0} วินาที) — ไม่ใช้ AI", s(&out["file"]), out["seconds"].as_f64().unwrap_or(0.0));
            if let Some(n) = out["note"].as_str() {
                println!("หมายเหตุ: {n}");
            }
        }
        _ => println!("เรียบร้อย"),
    }
    Ok(())
}

/// `ia team-mcp --idea N --exclude <account>`: a tiny MCP server (JSON-RPC over stdio) for a team run (team.rs).
/// The lead gets `list_other_ais` and `ask_other_ai`; the work itself is done by the app (`delegate`), so the
/// account's key, model choice and limits stay where they belong.
fn team_mcp(args: &[String]) {
    use std::io::BufRead;
    let flag = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    let idea: i64 = flag("--idea").parse().unwrap_or(0);
    let exclude = flag("--exclude");
    let tools = json!([
        { "name": "list_other_ais", "description": "List the other AI accounts (other vendors such as Codex or Gemini, or other Claude accounts) this team may hand a part of the work to.", "inputSchema": { "type": "object", "properties": {} } },
        { "name": "ask_other_ai", "description": "Hand ONE self-contained part of the work to another AI account and wait for it (minutes). It works only inside `folder` (a sub-folder of the idea folder) and sees nothing but `task`, so write the task completely. Returns its report.",
          "inputSchema": { "type": "object", "required": ["account", "folder", "task"], "properties": {
            "account": { "type": "string", "description": "an account id from list_other_ais" },
            "folder": { "type": "string", "description": "sub-folder of the idea folder for this part, e.g. parts/api" },
            "task": { "type": "string", "description": "the whole task: goal, files to make, how to check it" },
            "role": { "type": "string", "description": "optional: the slug of the owner's team role this AI plays (from the team list in your brief)" } } } }
    ]);
    // each reply is one whole line: a lock keeps two answers from interleaving
    let out = std::sync::Arc::new(std::sync::Mutex::new(std::io::stdout()));
    let reply = |out: &std::sync::Mutex<std::io::Stdout>, id: Value, result: Result<Value, Value>| {
        let resp = match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
        };
        if let Ok(mut o) = out.lock() {
            let _ = writeln!(o, "{resp}");
            let _ = o.flush();
        }
    };
    let stdin = std::io::stdin();
    let mut calls = Vec::new();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = req.get("id").cloned() else { continue }; // a notification: nothing to answer
        let method = req["method"].as_str().unwrap_or("").to_string();
        match method.as_str() {
            "initialize" => reply(&out, id, Ok(json!({ "protocolVersion": req["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"), "capabilities": { "tools": {} }, "serverInfo": { "name": "idea-autopilot-team", "version": env!("CARGO_PKG_VERSION") } }))),
            "ping" => reply(&out, id, Ok(json!({}))),
            "tools/list" => reply(&out, id, Ok(json!({ "tools": tools }))),
            // a tool call can take many minutes (a helper doing its part): each runs on its own thread, so the
            // lead can hand out several parts at once and they work side by side (the app caps how many)
            "tools/call" => {
                let (out, exclude) = (out.clone(), exclude.clone());
                calls.push(std::thread::spawn(move || {
                    let p = &req["params"]["arguments"];
                    let r = match req["params"]["name"].as_str().unwrap_or("") {
                        "list_other_ais" => call("team_accounts", json!({ "exclude": exclude })),
                        "ask_other_ai" => call_t("delegate", json!({ "idea": idea, "account": p["account"], "folder": p["folder"], "task": p["task"], "role": p["role"] }), 40 * 60),
                        other => Err(format!("unknown tool {other}")),
                    };
                    reply(&out, id, Ok(match r {
                        Ok(v) => json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }] }),
                        Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
                    }));
                }));
            }
            _ => reply(&out, id, Err(json!({ "code": -32601, "message": format!("method not found: {method}") }))),
        }
    }
    // the lead closed its side: still answer the calls already running before leaving
    for c in calls {
        let _ = c.join();
    }
}

#[path = "../speech_engine.rs"]
mod speech_engine;

fn main() {
    // the video & sound add-on runs its speech engine here, outside the app (speech_engine.rs)
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("team-mcp") {
        team_mcp(&args[1..]);
        return;
    }
    if args.first().map(String::as_str) == Some("media-mcp") {
        media_mcp(&args[1..]);
        return;
    }
    if args.first().map(String::as_str) == Some("speech") {
        if let Err(e) = speech_engine::cli(&args[1..]) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = run() {
        eprintln!("ผิดพลาด: {e}");
        std::process::exit(1);
    }
}
