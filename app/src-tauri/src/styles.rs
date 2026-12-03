//! Rule-based picture and video styles (ISSUE-215): the app makes the file itself from the words the owner typed —
//! no AI, no tokens, nothing to pay. Each style is a template filled by plain rules:
//! - `comic` (picture): a 4-panel stickman comic — one panel per sentence, the pose picked from the sentence's words
//!   (a question scratches its head, good news jumps, bad news slumps), the sentence in a speech bubble.
//! - `kinetic` (video): kinetic typography — phrases pop in word by word, numbers and "!" words big in the accent
//!   colour, one colour set per phrase. 9:16, for Reels / TikTok / Shorts.
//! - `chat` (video): a chat story — each line a message bubble that appears in turn ("name: text" picks the side),
//!   with a typing dot before the other person's messages. 9:16.
//!
//! Frames are HTML drawn by the browser (Thai text shaped right, the app's own font), many frames on one tall picture
//! so the browser opens once or twice, cut apart here and joined with ffmpeg into an MP4.
use crate::state::AppState;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;

/// (id, kind, label) — what the jot box's "เครื่องมือ" picker shows.
pub const STYLES: &[(&str, &str, &str)] = &[
    // the most popular on social media first (ISSUE-218)
    ("carousel", "image", "Carousel"),
    ("meme", "image", "Meme — Expectation vs Reality"),
    ("comic", "image", "Stickman comic"),
    ("stickman", "video", "Stickman story"),
    ("top", "video", "Top 5 countdown"),
    ("chat", "video", "Chat story"),
    ("quiz", "video", "Quiz"),
    ("kinetic", "video", "Kinetic typography"),
    ("podcast", "video", "Podcast"),
    ("chalkboard", "video", "Chalkboard"),
    ("rubberhose", "video", "Rubber hose 1930s"),
    // 3D worlds (ISSUE-221)
    ("blockfilm", "video", "Blockfilm"),
    ("toon3d", "video", "Cartoon 3D + physics"),
    ("retrofps", "video", "Retro FPS"),
    // R6-style blocky avatars on a studded baseplate (ISSUE-261)
    ("obby", "video", "Obby — Roblox-style blocky avatars"),
];

pub fn is_style(via: &str) -> bool {
    STYLES.iter().any(|s| s.0 == via)
}

pub fn choices(kind: &str) -> Vec<Value> {
    STYLES.iter().filter(|s| s.1 == kind).map(|s| json!({ "id": s.0, "label": s.2, "ready": true, "free": true, "group": "free" })).collect()
}

pub fn label(via: &str) -> String {
    STYLES.iter().find(|s| s.0 == via).map(|s| s.2.split(" — ").next().unwrap_or(s.2).split(" (").next().unwrap_or(s.2).to_string()).unwrap_or_default()
}

// ---------- reading the words ----------

const ASK: &[&str] = &["ทำพอดแคสต์", "ทำพ็อดแคสต์", "ทำ podcast", "ทำกระดาน", "ทำสติ๊กแมน", "ทำ stickman", "ทำมีม", "ทำโพสต์", "ทำควิซ", "ทำภาพ", "ทำรูป", "สร้างภาพ", "วาดภาพ", "ทำวิดีโอ", "ทำคลิป", "สร้างวิดีโอ", "สร้างคลิป", "ทำการ์ตูน", "ทำ blockfilm", "ทำบล็อก", "ทำ 3d", "ทำ3d", "วิดีโอ", "คลิป", "การ์ตูน", "make a", "create a"];

/// The words to show: a first line that only asks for the media ("ทำคลิปตัวหนังสือ") is the title, and "…: text" on
/// one line keeps the part after the colon.
pub fn content(text: &str) -> (String, Vec<String>) {
    let lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let mut title = String::new();
    let mut body = lines.clone();
    if let Some(first) = lines.first() {
        let low = first.to_lowercase();
        let asks = ASK.iter().any(|a| low.starts_with(a));
        if asks {
            if let Some(i) = first.find([':', '：']) {
                let rest = first[i..].trim_start_matches([':', '：']).trim().to_string();
                title = clean_title(&first[..i]);
                body[0] = rest;
                body.retain(|l| !l.is_empty());
            } else if lines.len() > 1 {
                title = clean_title(first);
                body.remove(0);
            }
        }
    }
    (title, body)
}

/// A title without the asking words: "ทำการ์ตูนเรื่องกาแฟ" → "กาแฟ", "ทำคลิปตัวหนังสือ" → "".
pub fn clean_title(t: &str) -> String {
    let mut s = t.trim().to_string();
    let low = s.to_lowercase();
    if let Some(a) = ASK.iter().filter(|a| low.starts_with(*a)).max_by_key(|a| a.len()) {
        s = s[a.len()..].trim().to_string();
    }
    for w in ["วิดีโอ", "คลิป", "ภาพ", "รูป", "การ์ตูน", "กระดานดำ", "กระดาน", "สติ๊กแมน", "stickman", "carousel", "Carousel", "คาร์รูเซล", "มีม", "ควิซ", "quiz", "แนวเกม", "เกม", "3 มิติ", "3มิติ", "3D", "3d", "blockfilm", "Blockfilm", "บล็อก", "สั้น", "เรื่อง", "เกี่ยวกับ"] {
        s = s.strip_prefix(w).unwrap_or(&s).trim().to_string();
    }
    const STYLE_WORDS: &[&str] = &["ตัวหนังสือ", "ตัวอักษร", "แชท", "แชทสตอรี่", "ก้างปลา", "การ์ตูนก้างปลา", "kinetic", "4 ช่อง", "fps", "retro fps", "doom"];
    if s.is_empty() || STYLE_WORDS.iter().any(|w| s.eq_ignore_ascii_case(w)) {
        return String::new();
    }
    s
}

/// Sentences: lines, then sentence ends; one long line with spaces becomes short phrases.
pub fn sentences(lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in lines {
        let mut cur = String::new();
        for c in l.chars() {
            cur.push(c);
            if matches!(c, '.' | '!' | '?' | '。' | '！' | '？' | 'ฯ') {
                if !cur.trim().is_empty() && cur.trim().chars().count() > 1 {
                    out.push(cur.trim().to_string());
                }
                cur.clear();
            }
        }
        if !cur.trim().is_empty() {
            out.push(cur.trim().to_string());
        }
    }
    if out.len() == 1 {
        let words: Vec<&str> = out[0].split_whitespace().collect();
        if words.len() >= 4 {
            let per = words.len().div_ceil(words.len().div_ceil(4).max(2)).max(2);
            return words.chunks(per).map(|c| c.join(" ")).collect();
        }
    }
    out
}

/// The words of a phrase, as they pop in: spaces split them; a long Thai run without spaces stays one.
pub fn words(phrase: &str) -> Vec<String> {
    phrase.split_whitespace().map(|w| w.to_string()).collect()
}

/// A word that should shout: a number, a price, a percent, or one ending in "!".
pub fn loud(w: &str) -> bool {
    w.chars().any(|c| c.is_ascii_digit() || ('๐'..='๙').contains(&c)) || w.ends_with('!') || w.ends_with('！') || w.contains('%') || w.contains('฿')
}

/// A stick figure's pose from a sentence's words.
pub fn pose(s: &str) -> &'static str {
    let l = s.to_lowercase();
    const Q: &[&str] = &["?", "？", "ไหม", "มั้ย", "อะไร", "ทำไม", "ยังไง", "อย่างไร", "เท่าไร", "เท่าไหร่", "ที่ไหน", "เมื่อไร", "ใคร", "why", "how", "what"];
    const UP: &[&str] = &["!", "เย้", "สำเร็จ", "ได้แล้ว", "ดีมาก", "เยี่ยม", "ชนะ", "สุดยอด", "รวย", "ลด", "ฟรี", "ปัง", "รัก", "ขอบคุณ", "yay", "win", "great", "free"];
    const DOWN: &[&str] = &["เศร้า", "เสียใจ", "พัง", "หมด", "แย่", "เหนื่อย", "ไม่ได้", "ล้มเหลว", "เจ็บ", "ร้องไห้", "ขาดทุน", "เบื่อ", "sad", "fail", "tired"];
    if DOWN.iter().any(|w| l.contains(w)) {
        "down"
    } else if Q.iter().any(|w| l.contains(w)) {
        "think"
    } else if UP.iter().any(|w| l.contains(w)) {
        "up"
    } else {
        "talk"
    }
}

/// "name: text" → (Some(name), text); a name is short and has no spaces at its ends.
pub fn speaker(line: &str) -> (Option<String>, String) {
    if let Some(i) = line.find([':', '：']) {
        let name = line[..i].trim();
        let rest = line[i..].trim_start_matches([':', '：']).trim();
        if !name.is_empty() && name.chars().count() <= 16 && !rest.is_empty() && !name.starts_with("http") {
            return (Some(name.to_string()), rest.to_string());
        }
    }
    (None, line.to_string())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A small, steady number from text: the same words make the same picture.
fn seed(s: &str) -> u64 {
    s.bytes().fold(1469598103934665603u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211))
}

// ---------- the comic ----------

fn figure(pose: &str, x: f64, flip: bool, colour: &str) -> String {
    // a stick figure 150 tall standing on y=300, facing right (flip = facing left)
    let (arms, head_tilt, extra) = match pose {
        "up" => ("M0,-95 L-38,-140 M0,-95 L38,-140", 0.0, String::new()),
        "down" => ("M0,-95 L-22,-45 M0,-95 L22,-45", 14.0, "<path d='M-14,-150 q4,8 0,14' stroke='#60a5fa' fill='none' stroke-width='3'/>".to_string()),
        "think" => ("M0,-95 L-28,-55 M0,-95 L24,-120 L10,-150", -8.0, "<text x='30' y='-175' font-size='44' font-weight='700' fill='#f59e0b'>?</text>".to_string()),
        _ => ("M0,-95 L-26,-55 M0,-95 L44,-112", 0.0, String::new()),
    };
    let mouth = match pose {
        "up" => "<path d='M-10,-158 q10,12 20,0' fill='none' stroke='#111' stroke-width='3'/>",
        "down" => "<path d='M-10,-150 q10,-10 20,0' fill='none' stroke='#111' stroke-width='3'/>",
        "think" => "<path d='M-6,-155 h12' stroke='#111' stroke-width='3'/>",
        _ => "<ellipse cx='4' cy='-156' rx='7' ry='5' fill='#111'/>",
    };
    let sx = if flip { -1 } else { 1 };
    format!(
        "<g transform='translate({x},300) scale({sx},1)' filter='url(#rough)' stroke='#111' stroke-width='5' stroke-linecap='round' fill='none'>\
         <path d='M0,-95 L0,-30 M0,-30 L-24,0 M0,-30 L24,0 {arms}'/>\
         <g transform='rotate({head_tilt} 0 -160)'><circle cx='0' cy='-160' r='26' fill='{colour}'/>\
         <circle cx='-9' cy='-166' r='3.5' fill='#111' stroke='none'/><circle cx='9' cy='-166' r='3.5' fill='#111' stroke='none'/>{mouth}</g>{extra}</g>"
    )
}

/// The comic as one HTML page, `size`×`size`: up to 4 panels (more sentences are joined into the last).
pub fn comic_html(title: &str, said: &[String], size: u32) -> String {
    let mut lines: Vec<String> = said.iter().take(4).cloned().collect();
    if said.len() > 4 {
        lines[3] = said[3..].join(" ");
    }
    if lines.is_empty() {
        lines.push(title.to_string());
    }
    let n = lines.len();
    let cols = if n == 1 { 1 } else { 2 };
    let rows = n.div_ceil(cols);
    let tones = ["#fff7ed", "#ecfeff", "#f0fdf4", "#fdf2f8"];
    let heads = ["#fde68a", "#bfdbfe"];
    let mut names: Vec<String> = Vec::new();
    let panels: String = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let (who, text) = speaker(l);
            let who_i = match &who {
                Some(w) => {
                    if !names.contains(w) {
                        names.push(w.clone());
                    }
                    names.iter().position(|x| x == w).unwrap_or(0) % 2
                }
                None => i % 2,
            };
            let p = pose(&text);
            let other = if p == "down" { "talk" } else if p == "think" { "up" } else { "think" };
            // the speaker stands on the side of the bubble's tail; the friend listens
            let (sx, ox) = if who_i == 0 { (110.0, 290.0) } else { (290.0, 110.0) };
            let fig = figure(p, sx, who_i == 1, heads[who_i]) + &figure(if i == 0 { "talk" } else { other }, ox, who_i == 0, heads[1 - who_i]).replace("stroke-width='5'", "stroke-width='4' opacity='.55'");
            let tail = if who_i == 0 { "left:26%" } else { "right:26%" };
            let len = text.chars().count();
            let fs = if len > 70 { 17 } else if len > 40 { 20 } else { 24 };
            format!(
                "<div class='p' style='background:{bg}'><span class='no'>{num}</span>\
                 <div class='b' style='font-size:{fs}px'>{who_tag}{t}<i style='{tail}'></i></div>\
                 <svg viewBox='0 0 400 310' preserveAspectRatio='xMidYMax meet'><path d='M10,302 L390,300' stroke='#111' stroke-width='3' filter='url(#rough)'/>{fig}</svg></div>",
                bg = tones[i % 4],
                num = i + 1,
                who_tag = who.map(|w| format!("<b>{}</b>", esc(&w))).unwrap_or_default(),
                t = esc(&text),
            )
        })
        .collect();
    let head = if title.trim().is_empty() { String::new() } else { format!("<h1>{}</h1>", esc(title)) };
    let gap = 14;
    format!(
        "<!doctype html><html><head><meta charset='utf-8'><style>\
         html,body{{margin:0;width:{size}px;height:{size}px;overflow:hidden;background:#fffdf7}}\
         body{{display:flex;flex-direction:column;padding:{gap}px;box-sizing:border-box;gap:{gap}px}}\
         h1{{margin:0;font-size:34px;text-align:center;color:#111}}\
         .g{{flex:1;display:grid;grid-template-columns:repeat({cols},1fr);grid-template-rows:repeat({rows},1fr);gap:{gap}px;min-height:0}}\
         .p{{position:relative;border:5px solid #111;border-radius:6px;overflow:hidden;display:flex;flex-direction:column;justify-content:space-between}}\
         .no{{position:absolute;left:8px;top:4px;font-weight:700;color:#0008;font-size:18px}}\
         .b{{position:relative;margin:30px 18px 0;padding:12px 16px;background:#fff;border:3px solid #111;border-radius:22px;line-height:1.35;color:#111;font-weight:500}}\
         .b b{{display:block;font-size:.75em;color:#0f766e}}\
         .b i{{position:absolute;bottom:-17px;width:0;height:0;border:9px solid transparent;border-top:16px solid #111}}\
         svg{{width:100%;height:55%;display:block}}\
         </style></head><body>{head}<div class='g'>{panels}</div>\
         <svg width='0' height='0' style='position:absolute'><filter id='rough'><feTurbulence type='fractalNoise' baseFrequency='0.03' numOctaves='2' seed='{sd}'/><feDisplacementMap in='SourceGraphic' scale='4'/></filter></svg>\
         </body></html>",
        sd = seed(&lines.join("")) % 97
    )
}

// ---------- the videos: frames ----------

const VW: u32 = 720;
const VH: u32 = 1280;

/// Kinetic typography frames: (html body of one frame, seconds on screen).
pub fn kinetic_frames(title: &str, said: &[String]) -> Vec<(String, f64)> {
    let sets = [("#111827", "#f9fafb", "#facc15"), ("#0f766e", "#ffffff", "#fde047"), ("#fef3c7", "#1f2937", "#dc2626"), ("#1e3a8a", "#ffffff", "#f472b6"), ("#7c2d12", "#fff7ed", "#fdba74")];
    let mut out = Vec::new();
    let mut phrases: Vec<String> = said.to_vec();
    if phrases.is_empty() && !title.is_empty() {
        phrases.push(title.to_string());
    }
    for (pi, ph) in phrases.iter().take(12).enumerate() {
        let (bg, fg, ac) = sets[(pi + seed(ph) as usize) % sets.len()];
        let ws = words(ph);
        let ws: Vec<String> = if ws.is_empty() { vec![ph.clone()] } else { ws };
        let tilt = [-3, 2, 0, -2, 3][pi % 5];
        for k in 0..ws.len() {
            let shown: String = ws[..=k]
                .iter()
                .enumerate()
                .map(|(j, w)| {
                    let big = loud(w);
                    let newest = j == k;
                    let size = if big { 1.7 } else if newest { 1.25 } else { 1.0 };
                    let col = if big || newest { ac } else { fg };
                    format!("<span style='font-size:{size}em;color:{col}'>{}</span> ", esc(w))
                })
                .collect();
            let len: usize = ws[k].chars().count();
            let mut secs = 0.32 + 0.04 * len.min(15) as f64;
            if k == ws.len() - 1 {
                secs += 1.1;
            }
            let fs = { let total: usize = ph.chars().count(); if total > 60 { 60 } else if total > 30 { 76 } else { 96 } };
            out.push((
                format!(
                    "<div class='f' style='background:{bg};color:{fg}'><div class='k' style='font-size:{fs}px;transform:rotate({tilt}deg)'>{shown}</div><div class='bar' style='background:{ac};width:{w}%'></div></div>",
                    w = (k + 1) * 100 / ws.len()
                ),
                secs,
            ));
        }
    }
    if !title.is_empty() && !phrases.is_empty() {
        out.insert(0, (format!("<div class='f' style='background:#111827;color:#fff'><div class='k' style='font-size:64px'>{}</div></div>", esc(title)), 1.4));
    }
    out
}

/// Chat-story frames: each shows the messages so far, newest at the bottom.
pub fn chat_frames(title: &str, said: &[String]) -> Vec<(String, f64)> {
    let mut names: Vec<String> = Vec::new();
    let msgs: Vec<(usize, Option<String>, String)> = said
        .iter()
        .take(24)
        .enumerate()
        .map(|(i, l)| {
            let (who, t) = speaker(l);
            let side = match &who {
                Some(w) => {
                    if !names.contains(w) {
                        names.push(w.clone());
                    }
                    // the first name is the other person (left); the second is me (right)
                    names.iter().position(|x| x == w).unwrap_or(0) % 2
                }
                None => i % 2,
            };
            (side, who, t)
        })
        .collect();
    let contact = names.first().cloned().unwrap_or_else(|| if title.is_empty() { "เพื่อน".into() } else { title.to_string() });
    let head = format!("<div class='top'><span class='av'>{}</span><div><b>{}</b><small>ออนไลน์</small></div></div>", esc(&contact.chars().next().unwrap_or('?').to_string()), esc(&contact));
    let bubble = |m: &(usize, Option<String>, String)| format!("<div class='m {}'>{}</div>", if m.0 == 1 { "me" } else { "them" }, esc(&m.2));
    let mut out = Vec::new();
    out.push((format!("<div class='c'>{head}<div class='list'></div></div>"), 0.6));
    for i in 0..msgs.len() {
        let before: String = msgs[..i].iter().map(bubble).collect();
        if msgs[i].0 == 0 {
            out.push((format!("<div class='c'>{head}<div class='list'>{before}<div class='m them dots'><i></i><i></i><i></i></div></div></div>"), 0.7));
        }
        let now: String = msgs[..=i].iter().map(bubble).collect();
        let secs = 1.0 + msgs[i].2.chars().count().min(120) as f64 / 18.0;
        out.push((format!("<div class='c'>{head}<div class='list'>{now}</div></div>"), secs));
    }
    if let Some(last) = out.last_mut() {
        last.1 += 1.0;
    }
    out
}

const FRAME_CSS: &str = "\
 .f{width:720px;height:1280px;display:flex;align-items:center;justify-content:center;position:relative;overflow:hidden;box-sizing:border-box;padding:60px}\
 .k{font-weight:700;line-height:1.25;text-align:center;word-break:break-word}\
 .k span{display:inline-block;margin:0 .08em}\
 .bar{position:absolute;left:0;bottom:0;height:14px}\
 .c{width:720px;height:1280px;background:#e5ddd5;display:flex;flex-direction:column;overflow:hidden;box-sizing:border-box}\
 .top{display:flex;gap:16px;align-items:center;background:#075e54;color:#fff;padding:48px 28px 22px}\
 .top b{display:block;font-size:30px}.top small{font-size:20px;opacity:.8}\
 .av{width:62px;height:62px;border-radius:50%;background:#25d366;display:flex;align-items:center;justify-content:center;font-size:30px;font-weight:700}\
 .list{flex:1;display:flex;flex-direction:column;justify-content:flex-end;gap:14px;padding:24px 22px 40px;overflow:hidden}\
 .m{max-width:76%;padding:16px 22px;border-radius:22px;font-size:30px;line-height:1.4;box-shadow:0 1px 2px #0003;word-break:break-word}\
 .them{align-self:flex-start;background:#fff;color:#111;border-top-left-radius:6px}\
 .me{align-self:flex-end;background:#dcf8c6;color:#111;border-top-right-radius:6px}\
 .dots{display:flex;gap:8px;padding:22px 26px}.dots i{width:14px;height:14px;border-radius:50%;background:#999;display:block}";

/// Frames (`w`×`h` each) laid out on one sheet `cols` across, as HTML.
pub fn sheet_html(frames: &[String], cols: usize, w: u32, h: u32) -> String {
    let cells: String = frames.iter().map(|f| format!("<div class='cell'>{f}</div>")).collect();
    format!(
        "<!doctype html><html><head><meta charset='utf-8'><style>html,body{{margin:0;background:#000}}\
         .sheet{{display:grid;grid-template-columns:repeat({cols},{w}px);grid-auto-rows:{h}px}}.cell{{width:{w}px;height:{h}px;overflow:hidden}}{FRAME_CSS}{MORE_CSS}</style></head>\
         <body><div class='sheet'>{cells}</div></body></html>"
    )
}

// ---------- the popular formats (ISSUE-218): Top 5, quiz, carousel, two-panel meme ----------

/// One colour set per piece, steady for the same words: (background, text, accent).
fn theme(s: &str) -> (&'static str, &'static str, &'static str) {
    const SETS: [(&str, &str, &str); 5] = [("#111827", "#f9fafb", "#facc15"), ("#0f766e", "#ffffff", "#fde047"), ("#1e3a8a", "#ffffff", "#f472b6"), ("#7c2d12", "#fff7ed", "#fdba74"), ("#4c1d95", "#f5f3ff", "#34d399")];
    SETS[(seed(s) % SETS.len() as u64) as usize]
}

/// "1. ", "1) ", "#1 ", "อันดับ 1 ", "- " in front of a list line go.
pub fn strip_number(l: &str) -> String {
    let mut s = l.trim();
    for p in ["อันดับที่", "อันดับ", "#", "-", "•", "*"] {
        s = s.strip_prefix(p).unwrap_or(s).trim_start();
    }
    let digits: usize = s.chars().take_while(|c| c.is_ascii_digit() || ('๐'..='๙').contains(c)).map(char::len_utf8).sum();
    if digits > 0 && digits < s.len() {
        let rest = &s[digits..];
        if let Some(r) = rest.strip_prefix(['.', ')', ':']).or_else(|| rest.strip_prefix("- ")) {
            return r.trim().to_string();
        }
        if rest.starts_with(' ') {
            return rest.trim().to_string();
        }
    }
    s.to_string()
}

/// A list line as (headline, detail): "name — detail", "name: detail", "name - detail".
pub fn head_sub(l: &str) -> (String, String) {
    for sep in [" — ", " – ", " - ", ": ", "：", " | "] {
        if let Some(i) = l.find(sep) {
            let (h, s) = (l[..i].trim(), l[i + sep.len()..].trim());
            if !h.is_empty() && !s.is_empty() {
                return (h.to_string(), s.to_string());
            }
        }
    }
    (l.trim().to_string(), String::new())
}

/// The topic of a "Top 5 …" ask: "top 5 ร้านกาแฟเชียงใหม่" → "ร้านกาแฟเชียงใหม่".
pub fn topic(t: &str) -> String {
    let mut s = clean_title(t);
    for p in ["top", "Top", "TOP", "ท็อป", "ท๊อป", "จัดอันดับ", "อันดับ"] {
        s = s.strip_prefix(p).unwrap_or(&s).trim().to_string();
    }
    let d: usize = s.chars().take_while(|c| c.is_ascii_digit()).map(char::len_utf8).sum();
    s = s[d..].trim().to_string();
    s = s.strip_prefix("อันดับ").unwrap_or(&s).trim().to_string();
    s
}

fn card(bg: &str, fg: &str, inner: &str) -> String {
    format!("<div class='f col' style='background:{bg};color:{fg}'>{inner}</div>")
}

/// "ตลาดน้ำคลองแห (Khlong Hae Floating Market)" → the Thai name and the English one (for finding a photo).
pub fn split_en(h: &str) -> (String, Option<String>) {
    if let (Some(a), Some(b)) = (h.rfind('('), h.rfind(')')) {
        let inner = h[a + 1..b].trim();
        if b > a && inner.chars().any(|c| c.is_ascii_alphabetic()) {
            return (format!("{}{}", h[..a].trim(), h[b + 1..].trim()).trim().to_string(), Some(inner.to_string()));
        }
    }
    (h.trim().to_string(), None)
}

/// The place a topic is about, for a photo of it: "ที่เที่ยวเชียงใหม่ ห้ามพลาด" → "เชียงใหม่".
pub fn place_of(about: &str) -> String {
    let mut s = about.trim().to_string();
    for w in ["ห้ามพลาด", "ต้องไป", "ที่ต้องไป", "ยอดนิยม", "สุดฮิต", "ปี 2026", "2026"] {
        s = s.replace(w, " ");
    }
    for p in ["สถานที่ท่องเที่ยว", "ที่เที่ยว", "ที่กิน", "ร้านอาหาร", "ร้านกาแฟ", "คาเฟ่", "ร้าน", "ของกิน", "ของฝาก", "ที่พัก", "โรงแรม", "ใน", "ที่"] {
        s = s.trim().strip_prefix(p).unwrap_or(s.trim()).to_string();
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Top N on the film engine (ISSUE-223): a hook on the topic's photo, then one place per shot from the last rank to
/// number 1 — its photo slowly zooming, the rank, the name and a line the voice reads — then a question to comment.
pub fn top_scene(title: &str, lines: &[String]) -> Value {
    let items: Vec<(String, String)> = lines.iter().map(|l| head_sub(&strip_number(l))).filter(|x| !x.0.is_empty()).take(10).collect();
    let n = items.len();
    let about = topic(title);
    let place = place_of(&about);
    let tag = format!("TOP {n} {about}").trim().to_string();
    let mut shots = vec![json!({
        "caption": tag, "narrate": "ดูให้จบ อันดับ 1 อยู่ท้ายสุด",
        "speak": format!("{n} {about} ดูให้จบ อันดับหนึ่งอยู่ท้ายสุด").trim().to_string(),
        "photo_q": { "th": if place.is_empty() { about.clone() } else { place.clone() }, "loose": true }, "dur": 3.0,
    })];
    for (i, (h, detail)) in items.iter().enumerate().rev() {
        let rank = i + 1;
        let (name, en) = split_en(h);
        let len = name.chars().count() + detail.chars().count();
        shots.push(json!({
            "rank": rank, "name": name, "tag": tag, "narrate": detail,
            "speak": format!("อันดับ {rank} {name} {detail}").trim().to_string(),
            "photo_q": { "th": name, "en": en, "near": place },
            "dur": (1.8 + len as f64 / 9.0).max(4.0) + if rank == 1 { 0.8 } else { 0.0 },
        }));
    }
    shots.push(json!({ "caption": "อันดับ 1 ของคุณคืออะไร?", "narrate": "คอมเมนต์บอกกันหน่อย", "speak": "อันดับหนึ่งของคุณคืออะไร คอมเมนต์บอกกันหน่อย", "dur": 2.8, "photo_q": { "th": place, "loose": true } }));
    json!({ "look": "top", "title": about, "shots": shots, "cta": "กดติดตามไว้ มีที่เด็ดอีกเยอะ" })
}

/// Photos for the shots that ask for one (`photo_q`), each place fetched once; a place with no photo of its own gets
/// the topic's (the city) when that exists.
fn add_photos(scene: &mut Value, work: &Path) {
    let mut cache: std::collections::HashMap<String, Option<(String, String)>> = std::collections::HashMap::new();
    let mut get = |q: &str, en: Option<&str>, loose: bool| -> Option<(String, String)> {
        if q.trim().is_empty() {
            return None;
        }
        cache
            .entry(q.to_string())
            .or_insert_with(|| {
                let stem = format!("photo-{:08x}", seed(q) as u32);
                crate::photos::find(q, en, work, &stem, loose).map(|p| (crate::media::file_url(&p.file), p.credit))
            })
            .clone()
    };
    let near = scene["shots"].as_array().and_then(|l| l.iter().find_map(|s| s["photo_q"]["near"].as_str().map(str::to_string))).unwrap_or_default();
    // different photos of the area for the places with none of their own, so no two shots look the same
    let mut area: Vec<(String, String)> = Vec::new();
    let mut next = 0;
    let Some(shots) = scene["shots"].as_array_mut() else { return };
    for s in shots.iter_mut() {
        let q = s["photo_q"].clone();
        if q.is_null() {
            continue;
        }
        let th = q["th"].as_str().unwrap_or("");
        // a photo the AI found and checked for this rank comes first (src/photos/<rank>.jpg, ISSUE-223)
        let mut found = s["rank"].as_u64().and_then(|r| ai_photo(work, r));
        if found.is_none() {
            found = get(th, q["en"].as_str(), q["loose"].as_bool().unwrap_or(false));
        }
        if found.is_none() && !near.is_empty() {
            if area.is_empty() {
                area = crate::photos::area_photos(&near, work, 5).into_iter().map(|p| (crate::media::file_url(&p.file), p.credit)).collect();
            }
            if !area.is_empty() {
                found = Some(area[next % area.len()].clone());
                next += 1;
            }
        }
        let found = found.or_else(|| q["near"].as_str().and_then(|n| get(n, None, true)));
        if let Some((url, credit)) = found {
            s["photo"] = json!(url);
            s["credit"] = json!(credit);
        }
    }
}

/// The photo the AI saved for a rank, with its credit from `src/photos/credits.txt` ("3: ผู้ถ่าย · CC BY-SA").
fn ai_photo(work: &Path, rank: u64) -> Option<(String, String)> {
    let dir = work.join("photos");
    let file = ["jpg", "jpeg", "png", "webp"].iter().map(|e| dir.join(format!("{rank}.{e}"))).find(|f| f.metadata().is_ok_and(|m| m.len() > 5_000))?;
    let credits = std::fs::read_to_string(dir.join("credits.txt")).unwrap_or_default();
    let credit = credits
        .lines()
        .find_map(|l| l.split_once([':', '：']).filter(|(k, _)| k.trim().trim_start_matches('#') == rank.to_string()).map(|(_, v)| v.trim().to_string()))
        .filter(|c| !c.is_empty())
        .map(|c| format!("ภาพ: {c}"))
        .unwrap_or_default();
    Some((crate::media::file_url(&file), credit))
}

/// Top N countdown: the first line typed is number 1, shown last.
pub fn top_frames(title: &str, lines: &[String]) -> Vec<(String, f64)> {
    let items: Vec<(String, String)> = lines.iter().map(|l| head_sub(&strip_number(l))).filter(|x| !x.0.is_empty()).take(10).collect();
    let n = items.len();
    let about = topic(title);
    let (bg, fg, ac) = theme(&format!("{about}{n}"));
    let tag = esc(format!("Top {n} {about}").trim());
    let mut out = vec![(card(bg, fg, &format!("<div class='hk' style='color:{ac}'>TOP {n}</div><div class='h'>{}</div><div class='sb'>ดูให้จบ อันดับ 1 อยู่ท้ายสุด 👀</div>", esc(&about))), 1.8)];
    for (i, (h, s)) in items.iter().enumerate().rev() {
        let rank = i + 1;
        out.push((card(bg, fg, &format!("<div class='tag'>{tag}</div><div class='rk pop' style='color:{ac}'>#{rank}</div>")), 0.45));
        let sub = if s.is_empty() { String::new() } else { format!("<div class='sb'>{}</div>", esc(s)) };
        let secs = 1.6 + (h.chars().count() + s.chars().count()).min(90) as f64 / 25.0 + if rank == 1 { 0.8 } else { 0.0 };
        out.push((card(bg, fg, &format!("<div class='tag'>{tag}</div><div class='rk' style='color:{ac}'>#{rank}</div><div class='h'>{}</div>{sub}", esc(h))), secs));
    }
    out.push((card(bg, fg, &format!("<div class='h'>อันดับ 1 ของคุณคืออะไร?</div><div class='sb'>คอมเมนต์บอกกันหน่อย 👇</div><div class='hk' style='color:{ac};font-size:120px'>💬</div>")), 2.2));
    out
}

/// Quiz questions: (question, choices, index of the right one). A line "A. …" / "ก. …" is a choice, "เฉลย: B" (or a
/// choice ending in ✓) marks the right one, any other line starts a new question.
pub fn quiz_items(lines: &[String]) -> Vec<(String, Vec<String>, Option<usize>)> {
    let mut qs: Vec<(String, Vec<String>, Option<usize>)> = Vec::new();
    const KEYS: [&str; 8] = ["A", "B", "C", "D", "ก", "ข", "ค", "ง"];
    for l in lines {
        let t = l.trim();
        let low = t.to_lowercase();
        let ans = ["เฉลย", "คำตอบ", "answer"].iter().find_map(|p| low.strip_prefix(p).map(|r| r.trim_start_matches([':', '：', ' ', '=']).trim().to_string()));
        if let Some(ans) = ans {
            if let Some(q) = qs.last_mut() {
                let up = ans.to_uppercase();
                q.2 = KEYS.iter().position(|k| up.starts_with(k)).map(|p| p % 4).or_else(|| q.1.iter().position(|c| !ans.is_empty() && c.contains(&ans)));
            }
            continue;
        }
        let up = t.to_uppercase();
        let choice = KEYS.iter().position(|k| up.starts_with(&format!("{k}.")) || up.starts_with(&format!("{k})")));
        match (choice, qs.last_mut()) {
            (Some(k), Some(q)) if q.1.len() < 4 => {
                let body = t[KEYS[k].len() + 1..].trim();
                let marked = body.strip_suffix('✓').or_else(|| body.strip_suffix('✅')).or_else(|| body.strip_suffix("(ถูก)"));
                if let Some(b) = marked {
                    q.2 = Some(q.1.len());
                    q.1.push(b.trim().to_string());
                } else {
                    q.1.push(body.to_string());
                }
            }
            _ => qs.push((t.to_string(), Vec::new(), None)),
        }
    }
    qs.into_iter().filter(|q| !q.0.is_empty()).take(8).collect()
}

pub fn quiz_frames(title: &str, lines: &[String]) -> Vec<(String, f64)> {
    let qs = quiz_items(lines);
    let n = qs.len();
    let about = clean_title(title);
    let about = about.strip_prefix("ควิซ").unwrap_or(&about).trim().to_string();
    let (bg, fg, ac) = theme(&format!("quiz{about}{n}"));
    let name = if about.is_empty() { "ทายให้ถูก!".to_string() } else { esc(&about) };
    let mut out = vec![(card(bg, fg, &format!("<div class='hk' style='color:{ac}'>QUIZ</div><div class='h'>{name}</div><div class='sb'>ตอบถูกครบ {n} ข้อ = ตัวจริง 🧠</div>")), 1.8)];
    const LETTER: [&str; 4] = ["A", "B", "C", "D"];
    for (qi, (q, ch, right)) in qs.iter().enumerate() {
        let tag = format!("<div class='tag'>ข้อ {}/{n}</div>", qi + 1);
        let opts = |state: Option<usize>| -> String {
            ch.iter()
                .enumerate()
                .map(|(i, c)| {
                    let cls = match state {
                        Some(r) if r == i => " ok",
                        Some(_) => " no",
                        None => "",
                    };
                    format!("<div class='o{cls}'><b>{}</b>{}</div>", LETTER[i], esc(c))
                })
                .collect()
        };
        let qh = format!("<div class='q'>{}</div>", esc(q));
        out.push((card(bg, fg, &format!("{tag}{qh}")), 1.2 + q.chars().count().min(80) as f64 / 30.0));
        if ch.is_empty() {
            out.push((card(bg, fg, &format!("{tag}{qh}<div class='sb'>คิดคำตอบไว้ แล้วไปดูเฉลยในคอมเมนต์ 👇</div>")), 2.0));
            continue;
        }
        out.push((card(bg, fg, &format!("{tag}{qh}<div class='ch'>{}</div>", opts(None))), 1.8));
        for t in ["3", "2", "1"] {
            out.push((card(bg, fg, &format!("{tag}{qh}<div class='ch'>{}</div><div class='timer' style='color:{ac}'>{t}</div>", opts(None))), 0.7));
        }
        let reveal = match right {
            Some(r) => card(bg, fg, &format!("{tag}{qh}<div class='ch'>{}</div>", opts(Some(*r)))),
            None => card(bg, fg, &format!("{tag}{qh}<div class='ch'>{}</div><div class='sb'>เฉลยในคอมเมนต์ 👇</div>", opts(None))),
        };
        out.push((reveal, 2.0));
    }
    out.push((card(bg, fg, &format!("<div class='h'>ได้กี่ข้อ?</div><div class='sb'>คอมเมนต์คะแนนของคุณ แล้วแท็กเพื่อนมาแข่ง 👇</div><div class='hk' style='color:{ac};font-size:120px'>🏆</div>")), 2.2));
    out
}

const PW: u32 = 1080;
const PH: u32 = 1350;

/// Carousel pages (4:5 for Instagram / Facebook): a cover, one page per line, a "save this" page.
pub fn carousel_pages(title: &str, lines: &[String]) -> Vec<String> {
    let mut items: Vec<(String, String)> = lines.iter().map(|l| head_sub(&strip_number(l))).filter(|x| !x.0.is_empty()).take(10).collect();
    let mut cover = clean_title(title);
    if cover.is_empty() && items.len() > 1 {
        cover = items.remove(0).0;
    }
    let n = items.len();
    let (bg, fg, ac) = theme(&cover);
    let page = |inner: String, i: usize| -> String {
        let dots: String = (0..n + 2).map(|d| format!("<i style='background:{}'></i>", if d == i { ac } else { "#ffffff44" })).collect();
        format!("<div class='pg' style='background:{bg};color:{fg}'>{inner}<div class='dots2'>{dots}</div></div>")
    };
    let mut out = vec![page(format!("<div class='cv'>{}</div><div class='sw' style='color:{ac}'>ปัดดู →</div>", esc(&cover)), 0)];
    for (i, (h, s)) in items.iter().enumerate() {
        let sub = if s.is_empty() { String::new() } else { format!("<div class='pb'>{}</div>", esc(s)) };
        out.push(page(format!("<div class='no2' style='color:{ac}'>{}</div><div class='ph'>{}</div>{sub}<div class='cnt'>{}/{n}</div>", i + 1, esc(h), i + 1), i + 1));
    }
    out.push(page("<div class='cv' style='font-size:80px'>มีประโยชน์ไหม?</div><div class='pb'>🔖 บันทึกไว้ดูทีหลัง · ส่งต่อให้เพื่อนที่ต้องใช้</div>".to_string(), n + 1));
    out
}

/// Two-panel meme ("ตอนคิด / ตอนทำจริง"): two lines, or one line split by " / ".
pub fn meme_html(title: &str, lines: &[String]) -> String {
    let mut two: Vec<String> = lines.to_vec();
    if two.len() == 1 {
        let l = two[0].clone();
        if let Some((a, b)) = l.split_once(" / ").or_else(|| l.split_once(" | ")).or_else(|| l.split_once(" vs ")) {
            two = vec![a.trim().to_string(), b.trim().to_string()];
        }
    }
    two.truncate(2);
    while two.len() < 2 {
        two.push("…".into());
    }
    const LABEL: [&str; 2] = ["ตอนคิด", "ตอนทำจริง"];
    let rows: String = two
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let (who, text) = speaker(l);
            let label = who.unwrap_or_else(|| LABEL[i].to_string());
            let p = match pose(&text) {
                "talk" if i == 0 => "up",
                "talk" => "down",
                p => p,
            };
            let bg = if i == 0 { "#ecfdf5" } else { "#fef2f2" };
            format!(
                "<div class='mr' style='background:{bg}'><div class='mt'><span class='ml'>{}</span><div class='mx'>{}</div></div>\
                 <svg viewBox='0 0 260 320' preserveAspectRatio='xMidYMax meet'>{}</svg></div>",
                esc(&label),
                esc(&text),
                figure(p, 130.0, false, if i == 0 { "#fde68a" } else { "#fecaca" })
            )
        })
        .collect();
    let t = clean_title(title);
    let head = if t.is_empty() { String::new() } else { format!("<h1>{}</h1>", esc(&t)) };
    format!(
        "<!doctype html><html><head><meta charset='utf-8'><style>\
         html,body{{margin:0;width:1080px;height:1080px;overflow:hidden;background:#fff}}\
         body{{display:flex;flex-direction:column}}h1{{margin:0;padding:18px 24px 10px;font-size:40px;text-align:center;color:#111;border-bottom:6px solid #111}}\
         .mr{{flex:1;display:flex;align-items:stretch;border-bottom:6px solid #111;min-height:0}}.mr:last-child{{border-bottom:0}}\
         .mt{{flex:1;padding:36px 40px;display:flex;flex-direction:column;justify-content:center;gap:16px}}\
         .ml{{align-self:flex-start;background:#111;color:#fff;font-weight:700;font-size:30px;padding:6px 18px;border-radius:999px}}\
         .mx{{font-size:50px;font-weight:700;line-height:1.3;color:#111}}.mr svg{{width:300px;height:100%}}\
         </style></head><body>{head}{rows}\
         <svg width='0' height='0' style='position:absolute'><filter id='rough'><feTurbulence type='fractalNoise' baseFrequency='0.03' numOctaves='2' seed='7'/><feDisplacementMap in='SourceGraphic' scale='4'/></filter></svg></body></html>"
    )
}

const MORE_CSS: &str = "\
 .col{flex-direction:column;gap:30px;text-align:center}\
 .hk{font-size:150px;font-weight:700;line-height:1}\
 .h{font-size:66px;font-weight:700;line-height:1.3;word-break:break-word}\
 .sb{font-size:38px;line-height:1.45;opacity:.9}\
 .tag{position:absolute;top:80px;left:40px;right:40px;font-size:34px;font-weight:600;opacity:.85}\
 .rk{font-size:190px;font-weight:700;line-height:1}.pop{font-size:260px}\
 .q{font-size:52px;font-weight:700;line-height:1.35}\
 .ch{width:100%;display:flex;flex-direction:column;gap:18px;text-align:left}\
 .o{background:#ffffff22;border-radius:22px;padding:20px 28px;font-size:38px;line-height:1.35}.o b{margin-right:14px}\
 .o.ok{background:#22c55e;color:#fff}.o.no{opacity:.3}\
 .timer{position:absolute;bottom:90px;font-size:130px;font-weight:700}\
 .pg{width:1080px;height:1350px;box-sizing:border-box;padding:110px 96px;display:flex;flex-direction:column;justify-content:center;gap:34px;position:relative;overflow:hidden}\
 .cv{font-size:96px;font-weight:700;line-height:1.25}.sw{font-size:44px;font-weight:600}\
 .no2{font-size:150px;font-weight:700;line-height:1}.ph{font-size:74px;font-weight:700;line-height:1.3}.pb{font-size:46px;line-height:1.5;opacity:.92}\
 .cnt{position:absolute;top:56px;right:70px;font-size:34px;opacity:.7}\
 .dots2{position:absolute;bottom:60px;left:0;right:0;display:flex;justify-content:center;gap:12px}.dots2 i{width:16px;height:16px;border-radius:50%;display:block}";

// ---------- making the file ----------

fn shoot(ws: &Path, html: &str, work: &Path, out: &Path, w: u32, h: u32) -> R<()> {
    let page = work.join(format!(".style-{}.html", crate::db::now()));
    std::fs::write(&page, crate::media::with_app_font(html, false)).map_err(|e| e.to_string())?;
    let r = crate::webshot::capture(ws, &json!({ "url": crate::media::file_url(&page), "out": out.to_string_lossy(), "width": w, "height": h, "wait_ms": 800 }));
    let _ = std::fs::remove_file(&page);
    r.map(|_| ())
}

/// Draw frames of `w`×`h` with the browser (a few sheets, not one browser per frame) into `dir/<stem>NN.png`.
fn draw_frames(ws: &Path, frames: &[String], w: u32, h: u32, work: &Path, dir: &Path, stem: &str) -> R<Vec<PathBuf>> {
    // the browser takes pictures up to 4000×8000
    let cols = (4000 / w).max(1) as usize;
    let rows = (8000 / h).max(1) as usize;
    let mut out = Vec::new();
    for (si, chunk) in frames.chunks(cols * rows).enumerate() {
        let sheet = work.join(format!(".sheet-{}-{si}.png", crate::db::now()));
        let r_used = chunk.len().div_ceil(cols);
        let w_used = cols.min(chunk.len());
        let drawn = shoot(ws, &sheet_html(chunk, cols, w, h), work, &sheet, (w_used as u32) * w, (r_used as u32) * h);
        let img = drawn.and_then(|_| image::open(&sheet).map_err(|e| format!("อ่านภาพเฟรมไม่ได้: {e}")));
        let _ = std::fs::remove_file(&sheet);
        let img = img?;
        for i in 0..chunk.len() {
            let (x, y) = ((i % cols) as u32 * w, (i / cols) as u32 * h);
            let p = dir.join(format!("{stem}{:02}.png", out.len() + 1));
            img.crop_imm(x, y, w, h).save(&p).map_err(|e| e.to_string())?;
            out.push(p);
        }
    }
    Ok(out)
}

// ---------- sound and motion (ISSUE-219) ----------

/// The sound under a frame when it appears, read from what the frame shows: a countdown ticks, a right answer
/// dings, number 1 booms, a chat message blips, a new scene whooshes, anything new pops.
pub fn sfx_of(i: usize, html: &str, prev: Option<&str>) -> &'static str {
    if i == 0 {
        "whoosh"
    } else if html.contains("class='timer'") {
        "tick"
    } else if html.contains("class='o ok'") {
        "ding"
    } else if html.contains("rk pop") {
        if html.contains(">#1<") { "boom" } else { "whoosh" }
    } else if html.contains("m them dots") {
        ""
    } else if html.contains("class='c'") {
        "msg"
    } else if html.contains("class='hk'") || prev.is_some_and(|p| p.get(..60) != html.get(..60)) {
        "whoosh"
    } else {
        "pop"
    }
}

const SR: u32 = 44100;

/// A small steady random number generator for noise.
struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f64 / u32::MAX as f64) * 2.0 - 1.0
    }
}

/// The sound track, made here (nothing downloaded, no licence to worry about): an upbeat loop (kick, hi-hat, bass,
/// chords, a plucked arpeggio, C–Am–F–G) under sound effects at the frames' times. Mono 16-bit samples.
pub fn soundtrack(total: f64, events: &[(f64, &str)], mood: u64) -> Vec<i16> {
    soundtrack_with(total, events, mood, true)
}

/// The same track with or without its upbeat loop: a story film gets music that fits its feeling instead (ISSUE-234).
pub fn soundtrack_with(total: f64, events: &[(f64, &str)], mood: u64, with_music: bool) -> Vec<i16> {
    use std::f64::consts::PI;
    let n = (total * SR as f64) as usize;
    let bpm = [112.0, 120.0, 100.0][(mood % 3) as usize];
    let beat = 60.0 / bpm;
    let bar = beat * 4.0;
    // C, Am, F, G — then Am, F, C, G for another mood
    let prog: [[f64; 3]; 4] = if mood % 2 == 0 {
        [[261.63, 329.63, 392.0], [220.0, 261.63, 329.63], [174.61, 220.0, 261.63], [196.0, 246.94, 293.66]]
    } else {
        [[220.0, 261.63, 329.63], [174.61, 220.0, 261.63], [261.63, 329.63, 392.0], [196.0, 246.94, 293.66]]
    };
    let mut rng = Noise(0x9E37_79B9 ^ mood as u32);
    let mut whoosh_lp = 0.0;
    let mut out = Vec::with_capacity(n);
    for s in 0..n {
        let t = s as f64 / SR as f64;
        let chord = prog[((t / (bar * 2.0)) as usize) % 4];
        let tb = t % beat;
        // kick: a falling sine on every beat
        let kick = (2.0 * PI * (50.0 * tb + 70.0 / 30.0 * (1.0 - (-30.0 * tb).exp()))).sin() * (-9.0 * tb).exp() * 0.5;
        // hi-hat on the off-beats
        let th = (t + beat / 2.0) % beat;
        let noise = rng.next();
        let hat = noise * (-70.0 * th).exp() * 0.07;
        // bass: the chord's root, an octave down, on every beat
        let bass = (2.0 * PI * chord[0] / 2.0 * t).sin() * (-3.5 * tb).exp() * 0.16;
        let pad = chord.iter().map(|f| (2.0 * PI * f * t).sin()).sum::<f64>() * 0.025 * (0.75 + 0.25 * (2.0 * PI * t / bar).sin());
        let e = beat / 2.0;
        let te = t % e;
        let tones = [chord[0], chord[1], chord[2], chord[0] * 2.0];
        let arp = (2.0 * PI * tones[((t / e) as usize) % 4] * 2.0 * te).sin() * (-11.0 * te).exp() * 0.06;
        let fade = (t / 0.6).min(1.0) * ((total - t) / 1.2).clamp(0.0, 1.0);
        let music = if with_music { (kick + hat + bass + pad + arp) * 0.55 * fade } else { 0.0 };
        // the effects
        let mut fx = 0.0;
        let mut wh = 0.0;
        for (at, kind) in events {
            let d = t - at;
            if d < 0.0 || d > 1.2 {
                continue;
            }
            fx += match *kind {
                "pop" if d < 0.12 => (2.0 * PI * (500.0 * d + 450.0 * d * d / 0.09)).sin() * (-35.0 * d).exp() * 0.45,
                "tick" if d < 0.06 => (2.0 * PI * 2000.0 * d).sin() * (-110.0 * d).exp() * 0.4,
                "ding" if d < 1.1 => ((2.0 * PI * 880.0 * d).sin() + 0.6 * (2.0 * PI * 1320.0 * d).sin() + 0.3 * (2.0 * PI * 1760.0 * d).sin()) * (-4.5 * d).exp() * 0.25,
                "boom" if d < 1.1 => (2.0 * PI * (40.0 * d + 60.0 / 8.0 * (1.0 - (-8.0 * d).exp()))).sin() * (-3.0 * d).exp() * 0.7 + noise * (-18.0 * d).exp() * 0.18,
                "msg" if d < 0.16 => (2.0 * PI * if d < 0.06 { 880.0 } else { 1320.0 } * d).sin() * (-22.0 * d).exp() * 0.35,
                "whoosh" if d < 0.45 => {
                    wh += noise * (PI * d / 0.45).sin().powi(2) * 0.9;
                    0.0
                }
                _ => 0.0,
            };
        }
        whoosh_lp += 0.12 * (wh - whoosh_lp);
        let v = (music + fx + whoosh_lp * 0.6).tanh();
        out.push((v * 0.85 * i16::MAX as f64) as i16);
    }
    out
}

pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&SR.to_le_bytes());
    b.extend_from_slice(&(SR * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

/// The ffmpeg filter that moves each frame: it punches in (zooms from big to normal in a split second) when
/// something new comes, then pushes in slowly while it stays — `punch` 0 for a frame that only adds a little.
pub fn motion_filter(secs: &[f64], punch: &[f64], total: f64) -> String {
    let mut f = String::new();
    for (i, (d, p)) in secs.iter().zip(punch).enumerate() {
        let z = format!("(1+{p:.3}*exp(-t*13)+0.035*t/{d:.2})");
        f += &format!("[{i}:v]scale=w='trunc({VW}*{z}/2)*2':h='trunc({VH}*{z}/2)*2':eval=frame:flags=bicubic,crop={VW}:{VH},setsar=1,fps=30[v{i}];");
    }
    let ins: String = (0..secs.len()).map(|i| format!("[v{i}]")).collect();
    f += &format!("{ins}concat=n={}:v=1:a=0,format=yuv420p,fade=t=in:st=0:d=0.2,fade=t=out:st={:.2}:d=0.4[v]", secs.len(), (total - 0.4).max(0.0));
    f
}

fn video(ws: &Path, root: &Path, frames: Vec<(String, f64)>, media: &Path, name: &str) -> R<PathBuf> {
    if frames.is_empty() {
        return Err("ไม่มีข้อความให้ทำวิดีโอ".into());
    }
    let (ff, _, _) = crate::video::ffmpeg(root).ok_or("ยังไม่มี ffmpeg — ติดตั้งได้ที่ ตั้งค่า → สร้างภาพและวิดีโอ")?;
    let work = media.parent().unwrap_or(media).join("src").join(format!(".frames-{}", crate::db::now()));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let r = (|| -> R<PathBuf> {
        let html: Vec<String> = frames.iter().map(|f| f.0.clone()).collect();
        let files = draw_frames(ws, &html, VW, VH, &work, &work, "f")?;
        // sound: what each frame does when it comes, at its time
        let mut events = Vec::new();
        let mut punch = Vec::new();
        let mut at = 0.0;
        let calm = name == "chat";
        for (i, f) in frames.iter().enumerate() {
            let k = sfx_of(i, &f.0, if i > 0 { Some(frames[i - 1].0.as_str()) } else { None });
            if !k.is_empty() {
                events.push((at, k));
            }
            punch.push(match k {
                _ if calm => if k == "msg" { 0.02 } else { 0.0 },
                "boom" => 0.22,
                "whoosh" | "ding" => 0.12,
                "pop" => 0.07,
                "tick" => 0.05,
                _ => 0.0,
            });
            at += f.1;
        }
        let total = at;
        let mood = seed(&html.concat());
        std::fs::write(work.join("sound.wav"), wav(&soundtrack(total + 0.1, &events, mood))).map_err(|e| e.to_string())?;
        let secs: Vec<f64> = frames.iter().map(|f| f.1).collect();
        std::fs::write(work.join("filter.txt"), motion_filter(&secs, &punch, total)).map_err(|e| e.to_string())?;
        let out = media.join(format!("{name}-{}.mp4", crate::db::now()));
        let mut c = std::process::Command::new(&ff);
        c.current_dir(&work).args(["-y", "-v", "error"]);
        for (p, d) in files.iter().zip(&secs) {
            c.args(["-loop", "1", "-framerate", "30", "-t", &format!("{d:.3}"), "-i"]).arg(p.file_name().unwrap_or_default());
        }
        c.args(["-i", "sound.wav", "-filter_complex_script", "filter.txt", "-map", "[v]", "-map"]).arg(format!("{}:a", files.len()));
        // a key frame every second: the player's time bar and seeking follow the video (ISSUE-219)
        c.args(["-r", "30", "-g", "30", "-c:a", "aac", "-b:a", "160k", "-shortest", "-movflags", "+faststart"]).arg(&out);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        let o = c.output().map_err(|e| format!("เรียก ffmpeg ไม่ได้: {e}"))?;
        if !o.status.success() || !out.is_file() {
            return Err(format!("ffmpeg ทำวิดีโอไม่สำเร็จ: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("")));
        }
        // its poster for the media tab and the gallery (ISSUE-220)
        let _ = crate::media::video_poster(&out);
        Ok(out)
    })();
    let _ = std::fs::remove_dir_all(&work);
    r
}

// ---------- not enough words: one short AI turn writes the script (ISSUE-219) ----------

// ---------- animated films on the engine (ISSUE-220): Stickman story, Podcast, Chalkboard, Rubber hose 1930s ----------

/// The engine, built in; a newer one dropped at `data/styles/engine.js` wins (the style pack updates without a new app).
const ENGINE: &str = include_str!("anim/engine.js");

pub fn engine_js(root: &Path) -> String {
    std::fs::read_to_string(root.join("data").join("styles").join("engine.js")).unwrap_or_else(|_| ENGINE.to_string())
}

/// The 3D worlds (ISSUE-221): three.js and matter-js (both MIT, licences beside them in `anim/`), and the world
/// builder; a newer `data/styles/world3d.js` wins like the engine.
const THREE_JS: &str = include_str!("anim/three.min.js");
const MATTER_JS: &str = include_str!("anim/matter.min.js");
const WORLD3D: &str = include_str!("anim/world3d.js");

fn world3d_js(root: &Path) -> String {
    std::fs::read_to_string(root.join("data").join("styles").join("world3d.js")).unwrap_or_else(|_| WORLD3D.to_string())
}

/// The scripts a film page loads before the engine: nothing for the flat looks, the 3D libraries for the 3D ones.
fn libs_for(root: &Path, look: &str) -> String {
    if !matches!(look, "block" | "toon" | "retro" | "obby") {
        return String::new();
    }
    let tag = |js: &str| format!("<script>{}</script>", js.replace("</script", "<\\/script"));
    let matter = if look == "toon" { tag(MATTER_JS) } else { String::new() };
    format!("{}{}{}", tag(THREE_JS), matter, tag(&world3d_js(root)))
}

/// The styles drawn by the engine, and the look each one asks it for.
pub fn look_of(via: &str) -> Option<&'static str> {
    match via {
        "stickman" => Some("ink"),
        "podcast" => Some("podcast"),
        "chalkboard" => Some("chalk"),
        "rubberhose" => Some("rubberhose"),
        "blockfilm" => Some("block"),
        "toon3d" => Some("toon"),
        "retrofps" => Some("retro"),
        "obby" => Some("obby"),
        // Top 5 plays on the engine too: real photos, a spoken line per place (ISSUE-223)
        "top" => Some("top"),
        _ => None,
    }
}

const CAST_COLORS: [&str; 4] = ["red", "blue", "yellow", "green"];

/// A picture for a line, from its words (rules, no AI): money → a banknote, coffee → a cup, a question → "?"…
pub fn icon_of(s: &str) -> Option<&'static str> {
    let l = s.to_lowercase();
    const MAP: &[(&[&str], &str)] = &[
        (&["บาท", "เงิน", "฿", "ราคา", "จ่าย", "ออม", "money"], "money"),
        (&["เหรียญ", "coin"], "coin"),
        (&["กาแฟ", "coffee", "ชาเย็น", "ชานม"], "coffee"),
        (&["มือถือ", "โทรศัพท์", "phone", "แอป"], "phone"),
        (&["คอม", "โน้ตบุ๊ก", "laptop", "ทำงานออนไลน์"], "laptop"),
        (&["รัก", "ชอบ", "หัวใจ", "love"], "heart"),
        (&["ไอเดีย", "คิดออก", "idea", "เคล็ดลับ"], "idea"),
        (&["เวลา", "นาที", "ชั่วโมง", "สาย", "ตื่น", "clock"], "clock"),
        (&["บ้าน", "house", "ห้อง"], "house"),
        (&["รถ", "car", "ขับ"], "car"),
        (&["หนังสือ", "เรียน", "อ่าน", "สอบ", "book"], "book"),
        (&["กิน", "ข้าว", "อาหาร", "หิว", "food"], "food"),
        (&["ของขวัญ", "รางวัล", "gift"], "gift"),
        (&["ไฟไหม้", "ร้อนมาก", "ด่วน", "fire"], "fire"),
        (&["ขึ้น", "เพิ่ม", "โต", "กำไร"], "chart"),
        (&["ลดลง", "ขาดทุน", "หมดตัว", "ตกลง"], "down"),
        (&["ถูก", "ใช่", "สำเร็จ"], "check"),
        (&["ผิด", "ห้าม", "ไม่ได้"], "cross"),
    ];
    if let Some((_, icon)) = MAP.iter().find(|(ws, _)| ws.iter().any(|w| l.contains(w))) {
        return Some(icon);
    }
    if l.contains('?') || l.contains("ไหม") || l.contains("ทำไม") {
        return Some("question");
    }
    if l.ends_with('!') {
        return Some("exclaim");
    }
    None
}

/// The place a line happens in, from its words.
fn bg_of(s: &str) -> Option<&'static str> {
    let l = s.to_lowercase();
    const MAP: &[(&[&str], &str)] = &[
        // places from the story first (ISSUE-227): the picture follows the words
        (&["ถ้ำ", "cave"], "cave"),
        (&["หิมะ", "น้ำแข็ง", "หนาวจัด", "snow"], "snow"),
        (&["ภูเขา", "ยอดเขา", "สันเขา", "หน้าผา", "ผาหิน", "หุบเขา", "mountain", "cliff"], "mountain"),
        (&["แม่น้ำ", "ลำธาร", "คลอง", "น้ำตก", "ริมน้ำ", "river"], "river"),
        (&["ทะเล", "ชายหาด", "หาดทราย", "beach"], "beach"),
        (&["เนิน", "ขึ้นเขา", "hill"], "hill"),
        (&["ทุ่ง", "ท้องนา", "ไร่", "field"], "field"),
        (&["ในป่า", "กลางป่า", "ป่าลึก", "ผืนป่า", "ป่าไม้", "เข้าป่า", "ชายป่า", "ป่าสน", "ต้นไม้", "forest"], "forest"),
        (&["ออฟฟิศ", "ที่ทำงาน", "บริษัท", "เจ้านาย", "ประชุม", "office"], "office"),
        (&["บ้าน", "ห้อง", "เตียง", "นอน"], "room"),
        (&["ถนน", "เมือง", "ร้าน", "ตลาด", "street"], "street"),
        (&["สวน", "เที่ยว", "park"], "park"),
        (&["กลางคืน", "ดึก", "ตีสาม", "ฝัน", "night"], "night"),
    ];
    MAP.iter().find(|(ws, _)| ws.iter().any(|w| l.contains(w))).map(|(_, b)| *b)
}

/// The time of day a line speaks of (ISSUE-227): evening light or night, once said, stays until it changes.
fn time_of(s: &str) -> Option<&'static str> {
    let l = s.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| l.contains(w));
    if has(&["รุ่งเช้า", "รุ่งสาง", "ตอนเช้า", "เช้าวัน", "กลางวัน", "morning"]) {
        return Some("day");
    }
    if has(&["พระอาทิตย์ตก", "ตอนเย็น", "ยามเย็น", "โพล้เพล้", "sunset"]) {
        return Some("sunset");
    }
    if has(&["กลางคืน", "คืนนี้", "ยามค่ำ", "ค่ำคืน", "ดึก", "ตีสาม", "เที่ยงคืน", "night"]) {
        return Some("night");
    }
    None
}

/// The face and the pose that go with a line.
fn act_of(s: &str, i: usize) -> (&'static str, &'static str) {
    let l = s.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| l.contains(w));
    if has(&["ตกใจ", "อะไรนะ", "ห๊ะ", "หา!", "ว้าย", "เฮ้ย"]) {
        return ("shock", "shock");
    }
    if has(&["โกรธ", "โมโห", "หงุดหงิด"]) {
        return ("angry", "hips");
    }
    if has(&["ร้องไห้", "เสียใจ"]) {
        return ("cry", "sad");
    }
    match pose(s) {
        "down" => ("sad", "sad"),
        "think" => ("think", if i % 2 == 0 { "think" } else { "shrug" }),
        "up" => ("happy", if i % 2 == 0 { "cheer" } else { "wave" }),
        _ => ("normal", ["talk", "point", "talk", "hips"][i % 4]),
    }
}

/// A number worth showing big: "50%", "฿18,250", "3 เท่า".
fn big_of(s: &str) -> Option<String> {
    s.split_whitespace().find(|w| w.chars().any(|c| c.is_ascii_digit()) && w.chars().count() <= 14 && (w.contains('%') || w.contains('฿') || w.contains(',') || w.chars().filter(|c| c.is_ascii_digit()).count() >= 2)).map(String::from)
}

/// A film from plain lines, by rules alone (no AI): each line one shot; "ชื่อ: คำพูด" makes that person say it.
pub fn scene_from_text(via: &str, title: &str, lines: &[String]) -> Value {
    if via == "top" {
        return top_scene(title, lines);
    }
    let look = look_of(via).unwrap_or("ink");
    let mut names: Vec<String> = Vec::new();
    for l in lines {
        if let (Some(n), _) = speaker(l) {
            if !names.contains(&n) && names.len() < 3 {
                names.push(n);
            }
        }
    }
    let teacher = via == "chalkboard";
    if names.is_empty() {
        names.push(if teacher { "ครู".into() } else if via == "podcast" { "พิธีกร".into() } else { "ต้น".into() });
        if via == "podcast" {
            names.push("แขกรับเชิญ".into());
        }
    }
    let ids: Vec<String> = (0..names.len()).map(|i| ["a", "b", "c"][i].to_string()).collect();
    let mut cast = serde_json::Map::new();
    for (i, n) in names.iter().enumerate() {
        let looks = [json!({ "name": n, "color": CAST_COLORS[i % 4], "hair": "tuft" }), json!({ "name": n, "color": CAST_COLORS[i % 4], "tie": true }), json!({ "name": n, "color": CAST_COLORS[i % 4], "hair": "bun" })];
        let mut c = looks[i % 3].clone();
        if teacher {
            c = json!({ "name": n, "color": "white", "glasses": true });
        }
        cast.insert(ids[i].clone(), c);
    }
    let cams = ["wide", "med", "close", "med", "push"];
    let mut board: Vec<String> = Vec::new();
    let mut shots: Vec<Value> = Vec::new();
    let mut place = "plain";
    let mut time = "day";
    for (i, l) in lines.iter().take(30).enumerate() {
        let (who, said) = speaker(l);
        let k = who.as_ref().and_then(|w| names.iter().position(|n| n == w)).unwrap_or(if via == "podcast" { i % names.len() } else { 0 });
        let id = ids[k].clone();
        let (face, pose_name) = act_of(&said, i);
        if let Some(b) = bg_of(&said) {
            place = b;
        }
        if let Some(tm) = time_of(&said) {
            time = tm;
        }
        let mut shot = json!({ "cam": cams[i % cams.len()] });
        let actors: Vec<Value> = ids.iter().map(|a| {
            if *a == id { json!({ "id": a, "pose": pose_name, "face": face }) } else { json!({ "id": a, "pose": "idle", "face": "normal" }) }
        }).collect();
        shot["actors"] = json!(actors);
        if teacher {
            board.push(said.clone());
            let keep = board.len().saturating_sub(3);
            shot["board"] = json!(board[keep..].to_vec());
            shot["actors"] = json!([{ "id": id, "x": 0.82, "size": 0.8, "pose": if i % 2 == 0 { "point" } else { "talk" }, "face": face }]);
            shot["narrate"] = json!(said);
            shot["cam"] = json!("wide");
        } else if who.is_some() || via == "podcast" {
            shot["say"] = json!({ "who": id, "text": said });
        } else {
            shot["narrate"] = json!(said);
        }
        if !teacher {
            shot["bg"] = json!(place);
            if time != "day" {
                shot["time"] = json!(time);
            }
            if let Some(icon) = icon_of(&said) {
                shot["props"] = json!([{ "icon": icon, "x": if k == 0 { 0.72 } else { 0.28 }, "y": 0.42 }]);
            }
            if let Some(b) = big_of(&said) {
                shot["big"] = json!(b);
                shot["fx"] = json!("burst");
            }
            if face == "shock" {
                shot["fx"] = json!("shake");
            } else if face == "happy" && i % 2 == 1 {
                shot["fx"] = json!("sparkle");
            }
        }
        shots.push(shot);
    }
    if let Some(first) = shots.first_mut() {
        if !title.is_empty() {
            first["caption"] = json!(title);
        }
    }
    json!({ "look": look, "title": title, "cast": cast, "shots": shots, "cta": if via == "podcast" { "ติดตามตอนต่อไป" } else { "คิดยังไง? คอมเมนต์เลย" } })
}

/// A scene the AI wrote: checked and kept within bounds before the engine sees it (names, counts, lengths).
/// The animals the film engine draws as themselves (`SPECIES` in anim/engine.js and world3d.js).
pub const SPECIES: [&str; 17] = ["wolf", "dog", "fox", "cat", "bear", "rabbit", "tiger", "turtle", "lion", "elephant", "mouse", "cow", "pig", "deer", "horse", "goat", "monkey"];

/// ISSUE-240: the story read into pictures the same way in every shot. #46 said the finish is the banyan on the hill,
/// yet one shot put the finish flag in a flat forest and another said "next to the flag" with no flag drawn. So:
/// what a shot's `see` names is in its picture, high places are on a hill, and the story's places (top-level
/// `"places"`: name → bg, icon, with) look the same in every shot whose `see` names them.
fn picture_faults(v: &Value) -> Vec<String> {
    const THINGS: &[(&[&str], &[&str], &str)] = &[
        (&["ธง"], &["flag"], "flag"),
        (&["เส้นเริ่ม", "จุดเริ่ม", "ธงเริ่ม", "จุดสตาร์ท"], &["start"], "start"),
        (&["ต้นไทร", "ต้นไม้ใหญ่"], &["tree"], "tree"),
        (&["แครอท"], &["carrot", "carrots"], "carrots"),
        (&["โหล"], &["jar"], "jar"),
        (&["บ้าน"], &["house"], "house"),
        (&["ถ้วยรางวัล"], &["trophy"], "trophy"),
    ];
    const HIGH: &[&str] = &["เนิน", "ยอดเขา", "บนเขา", "ขึ้นเขา"];
    let mut bad = Vec::new();
    for (i, s) in v["shots"].as_array().into_iter().flatten().enumerate() {
        // "ธงเริ่ม" is the start marker, not the finish flag
        let see_all = s["see"].as_str().unwrap_or("");
        let see_owned = see_all.replace("ธงเริ่ม", "เส้นเริ่ม");
        let see = see_owned.as_str();
        let bg = s["bg"].as_str().unwrap_or("");
        let icons: Vec<&str> = s["props"].as_array().into_iter().flatten().filter_map(|p| p["icon"].as_str()).collect();
        for (words, need, name) in THINGS {
            if words.iter().any(|w| see.contains(w)) && !need.iter().any(|n| icons.contains(n)) {
                bad.push(format!("ช็อต {} see บอกว่าเห็น \"{}\" แต่ในภาพไม่มี (ใส่ props icon {name})", i + 1, words[0]));
            }
        }
        if HIGH.iter().any(|w| see.contains(w)) && !["hill", "mountain"].contains(&bg) {
            bad.push(format!("ช็อต {} see อยู่ที่เนิน/เขา แต่ bg เป็น \"{bg}\" (ใช้ hill: เชิงเนิน = x น้อย ยอดเนิน = x 0.8–0.9)", i + 1));
        }
        for (name, pl) in v["places"].as_object().into_iter().flatten() {
            if name.trim().is_empty() || !see.contains(name.as_str()) {
                continue;
            }
            if let Some(pb) = pl["bg"].as_str().filter(|pb| *pb != bg) {
                bad.push(format!("ช็อต {} เห็น \"{name}\" ซึ่งอยู่ที่ bg {pb} (ตาม places) แต่ใช้ \"{bg}\"", i + 1));
            }
            for k in ["icon", "with"] {
                if let Some(ic) = pl[k].as_str().filter(|ic| !icons.contains(ic)) {
                    bad.push(format!("ช็อต {} เห็น \"{name}\" แต่ไม่มี {ic} (ตาม places)", i + 1));
                }
            }
        }
    }
    // ISSUE-243: every thing in a shot is there for a reason the script gives (the field used to grow a house in every
    // shot; a finish flag stood at the start)
    const REASONS: &[(&str, &[&str])] = &[
        ("flag", &["ธง", "เส้นชัย", "ปลายทาง", "เข้าเส้น"]),
        ("start", &["เริ่ม", "สตาร์ท", "ออกตัว", "นกหวีด"]),
        ("tree", &["ต้นไม้", "ต้นไทร", "ร่มไม้", "ใต้ต้น"]),
        ("house", &["บ้าน"]),
        ("jar", &["โหล"]),
        ("stone", &["กรวด", "หิน"]),
        ("carrots", &["แครอท"]),
        ("carrot", &["แครอท"]),
        ("trophy", &["ถ้วย", "รางวัล"]),
    ];
    for (i, s) in v["shots"].as_array().into_iter().flatten().enumerate() {
        let text = ["see", "action", "result", "narrate", "caption"].iter().filter_map(|k| s[*k].as_str()).chain(s["say"]["text"].as_str()).collect::<Vec<_>>().join(" ");
        let named_place = v["places"].as_object().into_iter().flatten().filter(|(n, _)| text.contains(n.as_str())).flat_map(|(_, pl)| [pl["icon"].as_str(), pl["with"].as_str()]).flatten().collect::<Vec<_>>();
        for p in s["props"].as_array().into_iter().flatten() {
            let Some(icon) = p["icon"].as_str() else { continue };
            if named_place.contains(&icon) {
                continue;
            }
            if let Some((_, ws)) = REASONS.iter().find(|(k, _)| *k == icon) {
                if !ws.iter().any(|w| text.contains(w)) {
                    bad.push(format!("ช็อต {} มี {icon} แต่บทไม่ได้พูดถึง (ของในฉากต้องมีเหตุผล: บอกใน see ว่ามันอยู่ตรงนั้นทำไม หรือเอาออก)", i + 1));
                }
            }
        }
    }
    bad
}

/// For the knowledge-pack review (filmcraft.rs, ISSUE-273).
pub fn picture_faults_pub(v: &Value) -> Vec<String> {
    picture_faults(v)
}
pub fn blank_faces_pub(v: &Value) -> Option<String> {
    blank_faces(v)
}

/// ISSUE-243: sound words read by the voice ("ปรี๊ด! ฟึ่บ! กรุบ กรุบ ครอก ฟี้") sound silly; they are sounds (sfx).
fn sound_words(t: &str) -> Option<&'static str> {
    const WORDS: &[&str] = &["ตึกๆ", "ตึก ตึก", "ตึก…", "ครอก", "คร่อก", "คร๊อก", "ฟี้", "กริ๊ง", "กริ้ง", "ปรี๊ด", "ปรี้ด", "ฟึ่บ", "ฟึ้บ", "ฟิ้ว", "กรุบ", "ตูม", "โครม", "เปรี้ยง", "แฮ่ก", "ฮ่าๆ", "ฮ่า ฮ่า", "อึ๊ก", "เอิ้ก"];
    WORDS.iter().find(|w| t.contains(*w)).copied()
}

/// ISSUE-243: a story whose characters keep one blank face. A shot is blank when every character in it has no face
/// or "normal" and none changes face on a word.
fn blank_faces(v: &Value) -> Option<String> {
    let shots: Vec<&Value> = v["shots"].as_array().into_iter().flatten().filter(|s| s["actors"].as_array().is_some_and(|a| !a.is_empty())).collect();
    if shots.len() < 4 {
        return None;
    }
    let blank: Vec<usize> = v["shots"].as_array().into_iter().flatten().enumerate()
        .filter(|(_, s)| s["actors"].as_array().is_some_and(|a| !a.is_empty() && a.iter().all(|x| x["face"].as_str().is_none_or(|f| f.trim().is_empty() || f == "normal") && x.pointer("/then/face").is_none())))
        .map(|(i, _)| i + 1).collect();
    (blank.len() * 2 > shots.len()).then(|| format!(
        "ตัวละครหน้าปกติ/ไม่ใส่หน้า {} จาก {} ช็อต (ช็อต {}) — ใส่ face ให้ตรงกับเหตุการณ์ของแต่ละช็อต (ดีใจ เยาะ ตกใจ เหนื่อย กลัว…) และใช้ then เปลี่ยนหน้าตรงคำ",
        blank.len(), shots.len(), blank.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" ")))
}

/// A line that ends on a polite particle (ISSUE-264): "ตกลงครับ… ทีละก้าว" does not, "มาพักด้วยกันครับ" does.
fn stiff_ending(t: &str) -> bool {
    let end = t.trim_end_matches(|c: char| c.is_whitespace() || "!?.…,\"'”“".contains(c));
    ["ครับ", "ค่ะ", "คะ", "ขอรับ", "จ้ะ"].iter().any(|p| end.ends_with(p))
        || t.split(|c: char| c.is_whitespace() || "!?.…,".contains(c)).any(|part| { let w = part.trim(); w.ends_with("ครับ") || w.ends_with("ค่ะ") })
}

pub fn check_scene(via: &str, v: &Value) -> R<Value> {
    let mut v = v.clone();
    let shots = v.get("shots").and_then(Value::as_array).ok_or("ฉากต้องมี \"shots\": [ … ]")?;
    if shots.is_empty() {
        return Err("\"shots\" ว่าง — ต้องมีอย่างน้อย 1 ช็อต".into());
    }
    if shots.len() > 40 {
        return Err(format!("ช็อตเยอะเกิน ({}) — ไม่เกิน 40", shots.len()));
    }
    const POSES: &[&str] = &["idle", "talk", "wave", "point", "cheer", "shrug", "think", "facepalm", "sad", "shock", "hips", "cross", "walk", "run", "jump", "sit", "eat"];
    // ISSUE-241: what the body shows (a full belly, worn out, scared, proud) and the sign above the head
    const BODIES: &[&str] = &["full", "tired", "scared", "proud"];
    const EMOTES: &[&str] = &["zzz", "sweat", "anger", "!", "?", "heart", "music", "sparkle", "shock", "burp"];
    const FACES: &[&str] = &["normal", "happy", "laugh", "love", "sad", "cry", "shock", "scared", "angry", "smug", "think", "tired", "dizzy"];
    const ICONS: &[&str] = &["coffee", "money", "coin", "phone", "laptop", "heart", "idea", "clock", "house", "car", "book", "question", "exclaim", "chart", "down", "gift", "star", "fire", "food", "trash", "check", "cross", "jar", "stone", "carrot", "flag", "trophy", "box", "key", "letter", "tree", "carrots", "start"];
    // what the prompt says is what is drawn (ISSUE-233): an animal the engine cannot draw used to become a person
    if let Some(cast) = v["cast"].as_object() {
        for (id, c) in cast {
            let sp = c["species"].as_str().or(c["animal"].as_str()).unwrap_or("").trim().to_lowercase();
            if !sp.is_empty() && !SPECIES.contains(&sp.as_str()) && !["human", "person", "คน"].contains(&sp.as_str()) {
                return Err(format!(
                    "ยังวาด species \"{sp}\" ของ \"{id}\" ไม่ได้ — เลือกจาก: {} (หรือไม่ใส่ = คน) · ถ้าไม่มีสัตว์ที่ใกล้เคียงจริงๆ ให้บอกเจ้าของ อย่าวาดเป็นคนแทน",
                    SPECIES.join(" ")
                ));
            }
        }
    }
    // a story film the AI writes needs its point first (ISSUE-223)
    if matches!(via, "stickman" | "blockfilm" | "toon3d" | "rubberhose" | "retrofps" | "obby") && v["message"].as_str().is_none_or(|m| m.trim().chars().count() < 8) {
        return Err("เขียน \"message\" ก่อน: ประโยคเดียวว่าคนดูต้องรู้สึกหรือได้อะไรเมื่อดูจบ แล้วให้ทุกช็อตพาไปหามัน".into());
    }
    let mut bad = Vec::new();
    // every shot is planned as a picture before it is drawn (ISSUE-234): what the viewer sees, who does what, what
    // changes — a film whose words carry the story and whose pictures stand still is what the owner disliked
    let story = matches!(via, "stickman" | "blockfilm" | "toon3d" | "rubberhose" | "retrofps" | "obby");
    if story {
        let short = |s: &Value, k: &str, n: usize| s[k].as_str().is_none_or(|t| t.trim().chars().count() < n);
        if short(&v, "lead", 1) || short(&v, "activity", 4) {
            bad.push("ใส่ \"lead\" (ตัวเอก) และ \"activity\" (สิ่งที่ตัวเอกทำซึ่งพาเรื่องไปทั้งคลิป) ระดับบนสุด".into());
        }
        let unplanned: Vec<String> = shots.iter().enumerate().filter(|(_, s)| short(s, "see", 8) || short(s, "action", 4)).map(|(i, _)| (i + 1).to_string()).collect();
        if !unplanned.is_empty() {
            bad.push(format!("ช็อต {} ยังไม่มี \"see\" (คนดูเห็นอะไร โดยไม่ต้องอ่านตัวหนังสือ) / \"action\" (ใครทำอะไร)", unplanned.join(" ")));
        }
        bad.extend(picture_faults(&v));
        bad.extend(blank_faces(&v));
        // ISSUE-273 (R029): a declared twist has its clue planted before the reveal
        bad.extend(crate::filmcraft::twist_faults(&v));
        // ISSUE-278 (R032): a story frozen in one place on the same marks is restaged before it is drawn
        bad.extend(crate::filmcraft::staging_faults(&v));
        for (i, s) in shots.iter().enumerate() {
            for k in ["narrate", "speak"] {
                if let Some(w) = s[k].as_str().and_then(sound_words) {
                    bad.push(format!("ช็อต {} เสียงพากย์มีคำเลียนเสียง \"{w}\" (อ่านออกเสียงแล้วตลก) — ย้ายไปเป็น sfx ตรงคำ และใส่ show ถ้าอยากเห็นเป็นตัวหนังสือ", i + 1));
                }
            }
            if let Some(w) = s.pointer("/say/text").and_then(Value::as_str).and_then(sound_words) {
                bad.push(format!("ช็อต {} เสียงพากย์มีคำเลียนเสียง \"{w}\" (อ่านออกเสียงแล้วตลก) — ย้ายไปเป็น sfx ตรงคำ และใส่ show ถ้าอยากเห็นเป็นตัวหนังสือ", i + 1));
            }
        }
    }
    const CAMS: &[&str] = &["wide", "med", "close", "two", "ots", "prop", "low", "push"];
    let mut prev_cam = "";
    for (i, s) in shots.iter().enumerate() {
        let cam = s["cam"].as_str().unwrap_or("");
        if !cam.is_empty() && !CAMS.contains(&cam) {
            bad.push(format!("ช็อต {} กล้อง \"{cam}\" (มี: {})", i + 1, CAMS.join(" ")));
        }
        if !cam.is_empty() && cam == prev_cam && cam != "push" {
            bad.push(format!("ช็อต {} ใช้กล้อง {cam} ซ้ำกับช็อตก่อน", i + 1));
        }
        prev_cam = cam;
    }
    let mut total = 0.0;
    for (i, s) in shots.iter().enumerate() {
        total += s.get("dur").and_then(Value::as_f64).unwrap_or(3.0);
        for a in s.get("actors").and_then(Value::as_array).into_iter().flatten() {
            if let Some(p) = a.get("pose").and_then(Value::as_str) {
                if !POSES.contains(&p) {
                    bad.push(format!("ช็อต {} ท่า \"{p}\"", i + 1));
                }
            }
            if let Some(f) = a.get("face").and_then(Value::as_str) {
                if !FACES.contains(&f) {
                    bad.push(format!("ช็อต {} หน้า \"{f}\"", i + 1));
                }
            }
            for at in [a, &a["then"]] {
                if let Some(b) = at.get("body").and_then(Value::as_str).filter(|b| !BODIES.contains(b)) {
                    bad.push(format!("ช็อต {} body \"{b}\" (มี: {})", i + 1, BODIES.join(" ")));
                }
                if let Some(e) = at.get("emote").and_then(Value::as_str).filter(|e| !EMOTES.contains(e)) {
                    bad.push(format!("ช็อต {} emote \"{e}\" (มี: {})", i + 1, EMOTES.join(" ")));
                }
            }
            if let Some(p) = a.pointer("/then/pose").and_then(Value::as_str).filter(|p| !POSES.contains(p)) {
                bad.push(format!("ช็อต {} ท่า \"{p}\"", i + 1));
            }
        }
        for p in s.get("props").and_then(Value::as_array).into_iter().flatten() {
            if let Some(n) = p.get("icon").and_then(Value::as_str) {
                if !ICONS.contains(&n) {
                    bad.push(format!("ช็อต {} ไอคอน \"{n}\"", i + 1));
                }
            }
            if let Some(st) = p.pointer("/then/state").and_then(Value::as_str) {
                if !["break", "open", "gone", "glow"].contains(&st) {
                    bad.push(format!("ช็อต {} ของเปลี่ยนเป็น \"{st}\" (มี: break open gone glow)", i + 1));
                }
            }
        }
        if let Some(t) = s.pointer("/say/text").and_then(Value::as_str) {
            if t.chars().count() > 90 {
                bad.push(format!("ช็อต {} คำพูดยาวเกิน 90 ตัวอักษร", i + 1));
            }
            // ISSUE-264: friends, rivals and animals talk plainly; a "ครับ/ค่ะ" ending sounds stiff unless the cast says polite
            let who = s.pointer("/say/who").and_then(Value::as_str).unwrap_or("");
            let polite = v["cast"].as_object().is_some_and(|c| c.iter().any(|(k, ch)| (k == who || ch["name"].as_str() == Some(who)) && ch["polite"].as_bool() == Some(true)));
            if !polite && stiff_ending(t) {
                bad.push(format!("ช็อต {} พูดลงท้าย ครับ/ค่ะ — เพื่อน คู่แข่ง หรือสัตว์ด้วยกันพูดธรรมดา (ถ้าตัวนี้ต้องสุภาพจริง ใส่ \"polite\": true ใน cast)", i + 1));
            }
            // ISSUE-239: the voice says ONE line a shot; the other would show as words with no voice
            let narrated = s.get("narrate").and_then(Value::as_str).is_some_and(|n| !n.trim().is_empty());
            if !t.trim().is_empty() && narrated && s.get("speak").and_then(Value::as_str).is_none_or(|x| x.trim().is_empty()) {
                bad.push(format!("ช็อต {} มีทั้ง say และ narrate (เสียงพากย์อ่านช็อตละ 1 บรรทัด อีกบรรทัดจะไม่มีเสียง) — แยกเป็น 2 ช็อต", i + 1));
            }
        }
    }
    if total > 90.0 {
        bad.push(format!("ยาวรวม {total:.0} วินาที — ไม่เกิน 90"));
    }
    if !bad.is_empty() {
        return Err(format!("แก้ฉากก่อน: {} · ท่าที่มี: {} · หน้า: {} · ไอคอน: {}", bad.join(", "), POSES.join(" "), FACES.join(" "), ICONS.join(" ")));
    }
    v["look"] = json!(look_of(via).unwrap_or("ink"));
    Ok(v)
}

/// Render a scene with the engine: one browser, every frame in order, the sound made from the scene's cues.
/// A film, and a note when the voice-over could not be made (the film is made without it).
pub fn film(st: &AppState, via: &str, scene: &Value, media: &Path) -> R<(PathBuf, String)> {
    let voice = crate::db::get_setting(&st.db.lock(), "media_voice").unwrap_or_default();
    film_with(&st.root, via, scene, media, crate::voice::first_voice(&voice))
}

pub fn film_with(root: &Path, via: &str, scene: &Value, media: &Path, voice: Option<&str>) -> R<(PathBuf, String)> {
    let (ff, _, _) = crate::video::ffmpeg(root).ok_or("ยังไม่มี ffmpeg — ติดตั้งได้ที่ ตั้งค่า → สร้างภาพและวิดีโอ")?;
    let job = media.parent().unwrap_or(media);
    let work = job.join("src");
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let _ = std::fs::write(work.join("scene.json"), serde_json::to_string_pretty(scene).unwrap_or_default());
    let mut scene = scene.clone();
    // real photos for the shots that ask for one (Top 5, ISSUE-223)
    if scene["shots"].as_array().is_some_and(|l| l.iter().any(|s| !s["photo_q"].is_null())) {
        add_photos(&mut scene, &work);
    }
    // the voice-over (ISSUE-222): every shot that speaks stretches to its line, the words keep their times
    let mut spoken = Vec::new();
    let mut note = String::new();
    if let Some(first) = voice {
        let lines = crate::voice::lines(&scene, first);
        let said = crate::voice::ready().and_then(|py| crate::voice::speak(&py, &ff, &work, &lines));
        match said {
            Ok(s) => spoken = s,
            Err(e) => note = e,
        }
        // ISSUE-239: say so when a line is left without a voice (its words still show)
        if !spoken.is_empty() && spoken.len() < lines.len() {
            note = format!("เสียงพากย์ไม่ครบ {} จาก {} บรรทัด (บริการเสียงไม่ยอมอ่าน)", lines.len() - spoken.len(), lines.len());
        }
        for sp in &spoken {
            if let Some(shot) = scene["shots"].get_mut(sp.shot) {
                shot["voice"] = sp.json();
            }
        }
    }
    let scene = &scene;
    let page = work.join(format!(".film-{}.html", crate::db::now()));
    std::fs::write(&page, film_page(root, via, scene)).map_err(|e| e.to_string())?;
    let wav = work.join(format!(".film-{}.wav", crate::db::now()));
    let out = media.join(format!("{via}-{}.mp4", crate::db::now()));
    let mut check_note = String::new();
    let r = (|| -> R<()> {
        let mut p = crate::cdp::Page::open(&page, 1080, 1920)?;
        let info = p.eval("window.__info ? window.__info() : null")?;
        let Some(dur) = info["dur"].as_f64().filter(|d| *d > 0.5) else {
            // ISSUE-267: say what broke in the page, not only that it broke
            let errs = p.eval("(window.__errs || []).slice(0, 3).join(' | ')").ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            return Err(if errs.is_empty() { "เอนจินไม่บอกความยาวคลิป".into() } else { format!("เอนจินไม่บอกความยาวคลิป: {errs}") });
        };
        let dur = dur.min(95.0);
        let cues: Vec<(f64, String)> = info["cues"].as_array().map(|l| l.iter().filter_map(|c| Some((c[0].as_f64()?, c[1].as_str()?.to_string()))).collect()).unwrap_or_default();
        let events: Vec<(f64, &str)> = cues.iter().map(|(t, k)| (*t, k.as_str())).collect();
        let story = scene["look"].as_str().or(look_of(via)) != Some("top");
        // a story gets music in its own feeling (ISSUE-234) instead of the one upbeat loop
        let mut track = soundtrack_with(dur + 0.1, &events, seed(&scene.to_string()), !story);
        let starts: Vec<f64> = info["starts"].as_array().map(|l| l.iter().filter_map(|v| v.as_f64()).collect()).unwrap_or_default();
        // the world's sounds under a story (ISSUE-232): wind, river, birds, a howl… — not under a Top 5 of real places
        // ISSUE-260: each story sound on the side of the screen it comes from
        let mut side = vec![0.0f64; track.len()];
        if story {
            crate::sfx::score(&mut track, &crate::sfx::feel_of(scene), seed(&scene.to_string()) as u32, dur);
            crate::sfx::lay_pan(&mut track, &mut side, scene, &starts, dur);
            // ISSUE-260: a breath of quiet just before each big hit
            // ISSUE-273 (R036): and before the declared reveal ("hush" cue from the engine)
            let hits: Vec<f64> = cues.iter().filter(|(_, k)| k == "boom" || k == "hush").map(|(t, _)| *t).collect();
            crate::sfx::hush_before(&mut track, &hits);
        }
        for sp in &spoken {
            if let Some(at) = starts.get(sp.shot) {
                crate::voice::mix(&mut track, &sp.samples, at + crate::voice::LEAD);
            }
        }
        // every film comes out as loud as the platforms play (ISSUE-260: -14 LUFS, stereo; was ISSUE-234's level)
        let stereo = crate::sfx::master_stereo(&track, &side);
        std::fs::write(&wav, wav_stereo(&stereo)).map_err(|e| e.to_string())?;
        crate::cdp::record(&mut p, &ff, 30, dur, Some(&wav), &out, &|_, _| {})?;
        // ISSUE-260: does the picture do each thing on the same word the sound does?
        let sync = sync_check(scene, &info, &starts, dur);
        if !sync.is_empty() {
            check_note = sync;
        }
        // the picture check (ISSUE-234): the result of every shot with no words, side by side
        if story {
            let shots_end = dur - if scene["cta"].as_str().is_some_and(|c| !c.trim().is_empty()) { 2.4 } else { 0.0 };
            if let Ok(note2) = picture_check(&mut p, scene, &starts, shots_end, &out) {
                check_note = [note2, check_note.clone()].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" · ");
            }
            if let Ok(still) = still_check(&mut p, shots_end) {
                if !still.is_empty() {
                    check_note = format!("{check_note} · {still}");
                }
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&page);
    let _ = std::fs::remove_file(&wav);
    r?;
    let _ = crate::media::video_poster(&out);
    let note = [note, check_note].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" · ");
    Ok((out, note))
}

/// ISSUE-260: every "on a word" in the film, timed twice — by the picture (the engine) and by the sound (`sfx`); a word
/// the voice never says, or the two more than 0.2 s apart, is named so the next round can fix it.
fn sync_check(scene: &Value, info: &Value, starts: &[f64], dur: f64) -> String {
    let shots = scene["shots"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    let mut bad = Vec::new();
    for e in info["events"].as_array().into_iter().flatten() {
        let (Some(i), Some(word)) = (e[0].as_u64().map(|i| i as usize), e[1].as_str()) else { continue };
        let Some(shot) = shots.get(i) else { continue };
        let len = starts.get(i + 1).copied().unwrap_or(dur) - starts.get(i).copied().unwrap_or(0.0);
        let said = shot["voice"]["words"].as_array().is_some_and(|ws| ws.iter().filter_map(|w| w[2].as_str()).collect::<String>().contains(word.trim()));
        let pic = e[2].as_f64();
        let snd = crate::sfx::word_time(shot, word, len);
        match (pic, snd) {
            (None, _) => bad.push(format!("ช็อต {} \"{word}\" ไม่มีในบท", i + 1)),
            (Some(a), Some(b)) if (a - b).abs() > 0.2 => bad.push(format!("ช็อต {} \"{word}\" ภาพกับเสียงห่าง {:.1} วิ", i + 1, (a - b).abs())),
            _ if shot["voice"].is_object() && !said => bad.push(format!("ช็อต {} \"{word}\" เสียงพากย์ไม่ได้พูดคำนี้", i + 1)),
            _ => {}
        }
    }
    if bad.is_empty() {
        return String::new();
    }
    format!("ภาพไม่ตรงคำ: {}", bad.into_iter().take(4).collect::<Vec<_>>().join(", "))
}

/// ISSUE-260: one picture a second, words off: a black or empty frame in the middle of the film, or 3 s and more where
/// the picture hardly changes (it reads as a still), are named with their time.
fn still_check(p: &mut crate::cdp::Page, end: f64) -> R<String> {
    p.eval("window.NOCAP = true")?;
    let mut small: Vec<(f64, Vec<f64>)> = Vec::new();
    let mut t = 0.5;
    while t < end - 0.2 {
        p.eval(&format!("window.__frame({t:.3})"))?;
        let img = image::load_from_memory(&p.jpeg(60)?).map_err(|e| e.to_string())?;
        small.push((t, image::imageops::resize(&img.to_luma8(), 12, 20, image::imageops::FilterType::Triangle).pixels().map(|p| p.0[0] as f64).collect()));
        t += 1.0;
    }
    let _ = p.eval("window.NOCAP = false");
    let mut out = Vec::new();
    for (t, v) in &small {
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        if mean < 12.0 || sd < 3.0 {
            out.push(format!("ภาพว่าง/ดำที่ {t:.0} วิ"));
        }
    }
    let mut run_from: Option<f64> = None;
    for w in small.windows(2) {
        let d = w[0].1.iter().zip(&w[1].1).map(|(a, b)| (a - b).abs()).sum::<f64>() / w[0].1.len() as f64;
        if d < 1.5 {
            run_from.get_or_insert(w[0].0);
        } else if let Some(a) = run_from.take() {
            if w[0].0 - a >= 3.0 {
                out.push(format!("ภาพนิ่ง {a:.0}–{:.0} วิ", w[0].0));
            }
        }
    }
    if let (Some(a), Some(last)) = (run_from, small.last()) {
        if last.0 - a >= 3.0 {
            out.push(format!("ภาพนิ่ง {a:.0}–{:.0} วิ", last.0));
        }
    }
    Ok(out.join(", "))
}

/// The end of every shot with no words on screen, in one sheet beside the film (`<film>.check.jpg`), plus how much
/// the shots repeat one layout. Read without the script, the sheet should still tell the story (ISSUE-234).
fn picture_check(p: &mut crate::cdp::Page, scene: &Value, starts: &[f64], shots_end: f64, film: &Path) -> R<String> {
    p.eval("window.NOCAP = true")?;
    let (tw, th) = (216u32, 384u32);
    let mut tiles = Vec::new();
    for (i, st) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(shots_end);
        let t = (end - 0.35).max(st + 0.3);
        p.eval(&format!("window.__frame({t:.3})"))?;
        let img = image::load_from_memory(&p.jpeg(70)?).map_err(|e| e.to_string())?;
        tiles.push(img.resize_exact(tw, th, image::imageops::FilterType::Triangle).to_rgb8());
    }
    let _ = p.eval("window.NOCAP = false");
    if tiles.is_empty() {
        return Err("no shots".into());
    }
    let cols = tiles.len().min(5) as u32;
    let rows = (tiles.len() as u32).div_ceil(cols);
    let mut sheet = image::RgbImage::from_pixel(cols * (tw + 8) + 8, rows * (th + 8) + 8, image::Rgb([24, 24, 28]));
    for (k, t) in tiles.iter().enumerate() {
        image::imageops::overlay(&mut sheet, t, (8 + (k as u32 % cols) * (tw + 8)) as i64, (8 + (k as u32 / cols) * (th + 8)) as i64);
    }
    let path = film.with_extension("check.jpg");
    sheet.save(&path).map_err(|e| e.to_string())?;
    // how alike the layouts are: tiny grey versions compared pair by pair
    let small: Vec<Vec<f64>> = tiles
        .iter()
        .map(|t| image::imageops::resize(&image::DynamicImage::ImageRgb8(t.clone()).to_luma8(), 12, 20, image::imageops::FilterType::Triangle).pixels().map(|p| p.0[0] as f64).collect())
        .collect();
    let (mut same, mut pairs) = (0usize, 0usize);
    for a in 0..small.len() {
        for b in a + 1..small.len() {
            pairs += 1;
            let d = small[a].iter().zip(&small[b]).map(|(x, y)| (x - y).abs()).sum::<f64>() / small[a].len() as f64;
            if d < 14.0 {
                same += 1;
            }
        }
    }
    let repeat = if pairs == 0 { 0 } else { same * 100 / pairs };
    let shots = scene["shots"].as_array().cloned().unwrap_or_default();
    let list: Vec<Value> = shots.iter().enumerate().map(|(i, s)| json!({ "shot": i + 1, "see": s["see"], "result": s["result"] })).collect();
    let _ = std::fs::write(film.with_extension("check.json"), serde_json::to_string_pretty(&json!({ "repeat_percent": repeat, "shots": list })).unwrap_or_default());
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    Ok(format!("ตรวจภาพ: media/{name} (ภาพท้ายทุกช็อตแบบไม่มีตัวหนังสือ) · ภาพซ้ำองค์ประกอบเดิม {repeat}%"))
}

/// What a finished story film used (ISSUE-234), one line each in `film-log.jsonl`: the next film's brief lists the last
/// three so it picks another lead, activity and world — films stop looking alike.
pub fn log_film(root: &Path, idea: Option<i64>, via: &str, scene: &Value) {
    let shots = scene["shots"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    if shots.is_empty() || look_of(via).is_none() || via == "top" {
        return;
    }
    let short = |s: &str| s.chars().take(70).collect::<String>();
    let lead_id = scene["lead"].as_str().unwrap_or("");
    let lead = scene["cast"][lead_id]["name"].as_str().or(scene["cast"].as_object().and_then(|m| m.values().next()).and_then(|c| c["name"].as_str())).unwrap_or(lead_id);
    let mut bgs: Vec<(&str, usize)> = Vec::new();
    for s in shots {
        let b = s["bg"].as_str().unwrap_or("plain");
        match bgs.iter_mut().find(|(k, _)| *k == b) {
            Some(e) => e.1 += 1,
            None => bgs.push((b, 1)),
        }
    }
    bgs.sort_by(|a, b| b.1.cmp(&a.1));
    let first = &shots[0];
    let last = &shots[shots.len() - 1];
    let line = json!({
        "at": crate::db::now(), "idea": idea, "via": via, "lead": lead,
        "activity": short(scene["activity"].as_str().unwrap_or("")),
        "world": bgs.iter().take(2).map(|(k, _)| *k).collect::<Vec<_>>().join("+"),
        "opens": short(first["see"].as_str().or(first["caption"].as_str()).unwrap_or("")),
        "ends": short(last["see"].as_str().or(last["narrate"].as_str()).unwrap_or("")),
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(root.join("film-log.jsonl")) {
        let _ = std::io::Write::write_all(&mut f, format!("{line}\n").as_bytes());
    }
}

/// The last three story films, for the brief: "pick something else".
pub fn recent_films(root: &Path, via: &str) -> String {
    if look_of(via).is_none() || via == "top" {
        return String::new();
    }
    let text = std::fs::read_to_string(root.join("film-log.jsonl")).unwrap_or_default();
    let rows: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    if rows.is_empty() {
        return String::new();
    }
    let list: Vec<String> = rows
        .iter()
        .rev()
        .take(3)
        .map(|r| {
            format!(
                "  - {}{}: ตัวเอก {} · กิจกรรม {} · โลก {} · เปิด: {} · ปิด: {}",
                r["via"].as_str().unwrap_or(""),
                r["idea"].as_i64().map(|i| format!(" (ไอเดีย #{i})")).unwrap_or_default(),
                r["lead"].as_str().unwrap_or("-"),
                r["activity"].as_str().filter(|s| !s.is_empty()).unwrap_or("-"),
                r["world"].as_str().unwrap_or("-"),
                r["opens"].as_str().unwrap_or("-"),
                r["ends"].as_str().unwrap_or("-"),
            )
        })
        .collect();
    format!("- คลิปล่าสุดที่ทำไปแล้ว (ISSUE-234) — คลิปนี้ต้องต่างออกไป: ตัวเอก กิจกรรม โลก วิธีเปิด และวิธีปิด อย่าซ้ำกับข้างล่าง (ยกเว้นเจ้าของสั่งให้ทำต่อเรื่องเดิม):\n{}\n", list.join("\n"))
}

/// ISSUE-267: every animal of a film drawn alone, close up, in the film's own look and place: one picture for the AI to
/// look at before the film is made (the owner found a turtle that did not look like a turtle).
pub fn cast_sheet(root: &Path, via: &str, scene: &Value, out: &Path) -> R<PathBuf> {
    let look = scene["look"].as_str().or(look_of(via)).unwrap_or("ink").to_string();
    let cast = scene["cast"].as_object().cloned().unwrap_or_default();
    let ids: Vec<String> = cast.iter().filter(|(_, c)| c["species"].as_str().is_some_and(|s| !s.is_empty())).map(|(k, _)| k.clone()).take(6).collect();
    if ids.is_empty() {
        return Err("ไม่มีสัตว์ในฉาก".into());
    }
    let bg = scene.pointer("/shots/0/bg").cloned().unwrap_or(json!("field"));
    let shots: Vec<Value> = ids.iter().map(|id| json!({ "bg": bg, "time": "day", "cam": "close", "dur": 2, "actors": [{ "id": id, "x": 0.5, "face": "happy" }] })).collect();
    let sheet_scene = json!({ "look": look, "title": "", "cast": cast, "shots": shots });
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let page = out.join("cast-sheet.html");
    std::fs::write(&page, film_page(root, via, &sheet_scene)).map_err(|e| e.to_string())?;
    let mut p = crate::cdp::Page::open(&page, 1080, 1920)?;
    p.eval("window.NOCAP = true")?;
    let (tw, th) = (360u32, 640u32);
    let mut tiles = Vec::new();
    for i in 0..ids.len() {
        p.eval(&format!("window.__frame({:.3})", i as f64 * 2.0 + 1.4))?;
        let img = image::load_from_memory(&p.jpeg(85)?).map_err(|e| e.to_string())?;
        tiles.push(img.resize_exact(tw, th, image::imageops::FilterType::Triangle).to_rgb8());
    }
    let _ = std::fs::remove_file(&page);
    let mut sheet = image::RgbImage::from_pixel(tiles.len() as u32 * (tw + 8) + 8, th + 16, image::Rgb([24, 24, 28]));
    for (k, t) in tiles.iter().enumerate() {
        image::imageops::overlay(&mut sheet, t, (8 + k as u32 * (tw + 8)) as i64, 8);
    }
    let path = out.join(format!("cast-{look}.jpg"));
    sheet.save(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// How alike an animal must look to what it is before a film is made (ISSUE-267, the owner's 80%).
const LIKENESS_PASS: f64 = 80.0;

/// The key of a film's animals in a look: it changes when an animal, its colour or the look changes.
fn likeness_key(via: &str, scene: &Value) -> String {
    let look = scene["look"].as_str().or(look_of(via)).unwrap_or("ink");
    crate::storyflow::scene_key(&json!({ "look": look, "cast": scene["cast"] }).to_string())
}

/// ISSUE-267: before a film with animals is made, the AI looks at them once (one picture, a few tokens) and says they
/// look like what they are. `Some(reply)` = held until it does.
fn likeness_gate(st: &AppState, job: &Path, via: &str, scene: &Value) -> R<Option<Value>> {
    let cast = scene["cast"].as_object().cloned().unwrap_or_default();
    let animals: Vec<(String, String, String)> = cast
        .iter()
        .filter_map(|(k, c)| c["species"].as_str().filter(|s| !s.is_empty()).map(|sp| (k.clone(), c["name"].as_str().unwrap_or(k).to_string(), sp.to_string())))
        .take(6)
        .collect();
    if animals.is_empty() || look_of(via).is_none() || via == "top" {
        return Ok(None);
    }
    let key = likeness_key(via, scene);
    let file = job.join("src").join("likeness.json");
    let mut seen: Value = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
    // the AI scores each animal 0–100; 80 or more passes (the owner: "about 80% alike is enough")
    let scored = animals.iter().all(|(id, _, _)| scene.pointer(&format!("/likeness/{id}")).and_then(Value::as_f64).is_some_and(|x| x >= LIKENESS_PASS));
    if scene["likeness_ok"].as_str() == Some(key.as_str()) && scored {
        seen[&key] = json!(true);
        let _ = std::fs::write(&file, serde_json::to_string_pretty(&seen).unwrap_or_default());
        return Ok(None);
    }
    if seen[&key].as_bool() == Some(true) {
        return Ok(None);
    }
    let sheet = cast_sheet(&st.ws, via, scene, &job.join("media"))?;
    let name = sheet.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let list = animals.iter().enumerate().map(|(i, (_, n, sp))| format!("{}) {n} = {sp}", i + 1)).collect::<Vec<_>>().join(" · ");
    let ids = animals.iter().map(|(id, _, _)| format!("\"{id}\": 85")).collect::<Vec<_>>().join(", ");
    Ok(Some(json!({
        "held": true,
        "message": format!(
            "กฎเหล็ก — ตรวจหน้าตาตัวละครก่อนทำวิดีโอ (ISSUE-267): เปิดดูภาพ media/{name} ภาพเดียว (ภาพละตัว ซ้าย→ขวา: {list})              ให้คะแนนแต่ละตัว 0–100 ว่าเหมือนสัตว์ชนิดนั้นจริงแค่ไหน (เด็ก 7 ขวบดูแวบเดียวบอกได้ไหม: รูปร่าง หัว หู หาง กระดอง จมูก สี และท่ายืน/นั่งแบบสัตว์ชนิดนั้น)              · ทุกตัว ≥ 80: ใส่ \"likeness\": {{{ids}}} (คะแนนจริงที่ให้) และ \"likeness_ok\": \"{key}\" ที่ระดับบนของฉาก แล้วรัน ia style เดิมอีกครั้ง              · ตัวไหน < 80: ยังไม่ผ่าน ห้ามทำวิดีโอ — แก้ก่อน (ลองสไตล์อื่นที่ตัวนั้นเหมือนกว่า หรือสัตว์ชนิดที่ใกล้กว่าและไม่เสียเรื่อง) แล้วรันใหม่ ถ้าแก้เองไม่ได้ เขียนลง REPORT.md ว่าตัวไหนไม่เหมือนเพราะอะไร ให้เจ้าของรู้ แล้วหยุด              (ดูแค่ภาพนี้ภาพเดียว ไม่ต้องเปิดภาพอื่น)"
        ),
        "sheet": sheet.to_string_lossy(),
    })))
}

/// The page that plays a scene: the scene, the 3D libraries when the look needs them, the engine, the app font.
/// ISSUE-279: the storyboard as pictures — one still per shot drawn by the same engine that draws the film (no
/// voice, no sound), taken 70% into the shot so the action has happened. Written to `dir/shot-NN.jpg` with the
/// scene's key in `dir/key.txt` so stale stills are never shown next to a newer scene.
pub fn board_frames(root: &Path, via: &str, scene: &Value, key: &str, dir: &Path) -> R<usize> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let page = dir.join(".board.html");
    std::fs::write(&page, film_page(root, via, scene)).map_err(|e| e.to_string())?;
    let r = (|| -> R<usize> {
        let mut p = crate::cdp::Page::open(&page, 1080, 1920)?;
        let _ = p.eval("document.fonts ? document.fonts.ready.then(() => 1) : 1");
        let info = p.eval("window.__info ? window.__info() : null")?;
        let dur = info["dur"].as_f64().filter(|d| *d > 0.5).ok_or("เอนจินไม่บอกความยาวคลิป")?;
        let starts: Vec<f64> = info["starts"].as_array().map(|l| l.iter().filter_map(|v| v.as_f64()).collect()).unwrap_or_default();
        for (i, s) in starts.iter().enumerate() {
            let end = starts.get(i + 1).copied().unwrap_or(dur);
            let t = s + (end - s) * 0.7;
            p.eval(&format!("window.__frame({t:.3})"))?;
            std::fs::write(dir.join(format!("shot-{:02}.jpg", i + 1)), p.jpeg(62)?).map_err(|e| e.to_string())?;
        }
        Ok(starts.len())
    })();
    let _ = std::fs::remove_file(&page);
    if r.is_ok() {
        let _ = std::fs::write(dir.join("key.txt"), key);
    }
    r
}

pub fn film_page(root: &Path, via: &str, scene: &Value) -> String {
    let html = format!(
        "<!doctype html><html><head><meta charset='utf-8'><style>html,body{{margin:0;background:#000;overflow:hidden}}canvas{{display:block}}</style></head>\
         <body><canvas id='c'></canvas><script>window.__errs=[];addEventListener('error',e=>__errs.push(String(e.message)+' @'+e.lineno+':'+e.colno));window.SCENE={};</script>{}<script>{}</script></body></html>",
        serde_json::to_string(scene).unwrap_or_default().replace("</", "<\\/"),
        libs_for(root, scene["look"].as_str().or(look_of(via)).unwrap_or("ink")),
        engine_js(root)
    );
    crate::media::with_app_font(&html, false)
}

/// A 16-bit stereo WAV of interleaved samples (ISSUE-260).
pub fn wav_stereo(samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&SR.to_le_bytes());
    b.extend_from_slice(&(SR * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

/// What the AI writes for a film: a scene JSON the engine plays (the AI writes data, not drawing code).
fn film_brief(via: &str, ia: &str) -> String {
    let extra = match via {
        "podcast" => "พอดแคสต์: คน 2 คน (พิธีกร + แขก) ทุกช็อตมี say สลับกันพูด ถาม-ตอบเรื่องน่ารู้ที่ถูกต้อง 8–12 ช็อต",
        "chalkboard" => "กระดานดำ: ครู 1 คน ทุกช็อตมี \"board\": [\"บรรทัดบนกระดาน\", …] (สะสมได้ ≤ 3 บรรทัด บรรทัดสุดท้ายถูกวงไว้) และ \"narrate\" คำอธิบาย 6–10 ช็อต",
        "rubberhose" => "การ์ตูนยุค 1930: มุกสั้นแบบหนังเงียบ ตัวละครตกใจสองจังหวะ (shock) ของพัง (fx: puff/shake) บรรยายสั้นด้วย narrate 6–10 ช็อต",
        "blockfilm" => "Blockfilm: เรื่องในโลกบล็อก 3 มิติ ตัวละครทรงกล่อง ฮุกแรง → ผจญภัย/ปัญหา → หักมุม → จบขำ ใช้ฉาก park plain night street room office ให้หลากหลาย 8–12 ช็อต",
        "toon3d" => "การ์ตูน 3D + ฟิสิกส์: ของ (props) ตัวเลข/คำใหญ่ (big) และ fx burst/hearts/sparkle จะหล่นลงมาเด้งจริง ใช้ให้เป็นจังหวะเด็ด (ตัวเลขสำคัญใส่ big) 8–12 ช็อต",
        "retrofps" => "Retro FPS: เล่าแบบมุมมองผู้เล่นในด่านเกมยุค 90 ภารกิจ → เจออุปสรรค (fx: burst = แรงกระแทก/อันตราย ไม่มีอาวุธบนจอ) → เก็บของ (props) → ผ่านด่าน ใช้ caption แบบข้อความในเกม · ไม่มีแถบเลือด/กระสุน (เล่าด้วยภาพและคำพูดแทน) 8–12 ช็อต",
        "obby" => "Obby สไตล์ Roblox: ตัวละครทรงบล็อกพลาสติก (หัว ตัว แขน ขา 6 ชิ้น) ในโลกเกมที่มีพื้นปุ่มสีเทาและด่านกระโดดสีสด เล่าแบบเรื่องผจญภัยในเกม: เป้าหมาย/ด่าน → ล้ม/พลาดแบบตลก (pose shock, fx: puff/shake) → ลองใหม่ → ถึงจุดเช็คพอยต์ ท่าทางเกินจริงแบบเกม (jump, cheer) ใช้ฉาก park plain street field room night ให้หลากหลาย 8–12 ช็อต",
        _ => "เรื่องเล่าไวรัล: ฮุกแรงในช็อตแรก (caption) → ปัญหา → ทวีขึ้น 2–3 จังหวะ → หักมุม/เฉลย → จบอบอุ่นหรือขำ 8–12 ช็อต",
    };
    // the story comes before the scene (ISSUE-223): the owner found a film that "talks along with no point"
    // what makes a 30–45 s story grip (ISSUE-227), in our own words from master-storyteller (CC-BY-4.0),
    // storytelling-skill (MIT) and ai-bedtime-stories (ideas only) — see docs/MEDIA-THEORY.md §12
    let story = "วางเรื่องก่อนเขียนฉาก (สำคัญที่สุด — เรื่องต้องน่าติดตาม ไม่ใช่แค่ฟังรู้เรื่อง):\n\
         \x20 1. logline 1 ประโยค: ตัวเอก + อยากได้อะไรที่จับต้องได้ + อะไรขวาง + ถ้าพลาดจะเสียอะไร · ตัวเอกมีจุดอ่อน 1 อย่างที่ทำให้ปัญหานี้ยากขึ้นสำหรับเขาโดยเฉพาะ · เขียนเป็น \"message\" ด้วยว่าคนดูได้อะไรเมื่อดูจบ\n\
         \x20 2. ช็อต 1 (2 วินาที) เปิดกลางเหตุการณ์ ห้ามแนะนำตัว: ภาพแปลกตา / ตัวเลขหรือเส้นตาย (\"เหลือ 3 นาที\") / เปิดด้วยผลแล้วย้อน / คำพูดผิดคาด — แล้ววางคำถาม 1 ข้อให้คนดูอยากรู้ (จะทันไหม? ทำไม?) อย่าเฉลยจนช็อตท้าย\n\
         \x20 3. ไต่ระดับแบบสามครั้ง: ลองครั้งแรกพลาด ครั้งที่สองแย่ลงเพราะจุดอ่อนของตัวเอง ครั้งที่สามเลือกต่างออกไป · ทุกช็อตต่อกันด้วย \"แต่…\" หรือ \"เพราะฉะนั้น…\" ไม่ใช่ \"แล้วก็…\" และต้องเปลี่ยนอะไรสักอย่าง (สถานการณ์ ความสัมพันธ์ เดิมพัน) ช็อตไหนไม่เปลี่ยนอะไรให้ตัด\n\
         \x20 4. เจาะจง: มีตัวเลขจริงอย่างน้อย 1 (฿37, 11 ปี, 5 กม.) ของ/ที่แบบไทยที่ชัด และเสียงหรือกลิ่น 1 อย่าง · ประโยคที่ย้ายไปใส่เรื่องอื่นได้ทันทีให้เปลี่ยน\n\
         \x20 5. ฝังของไว้ในช็อต 1–3 (สิ่งของ/ประโยค) แล้วให้กลับมาตอนพลิก จนคนดูรู้สึก \"อ๋อ อยู่ตรงนั้นตั้งแต่แรก\" · ทางออกมาจากการเลือกของตัวเอก ไม่ใช่โชค · ตัวเอกต้องยอมเสียอะไรจริงๆ\n\
         \x20 6. ประโยคปิดสะท้อนช็อตแรกแต่ความหมายเปลี่ยน ระหว่างเรื่องห้ามสรุปบทเรียน เลือกโทนเดียวให้ชัด (ซึ้ง / ฮา / ขนลุก) · บทพูดไม่บอกความรู้สึกตรงๆ (พูดเรื่องอื่นแต่คนดูเข้าใจ)\n\
         \x20 7. ตอนจบ (ISSUE-264 — เจ้าของ: ปิดแบบพูดไปเรื่อยไม่ได้สาระ หรือบทชวนกันแบบละคร ฟังไม่เป็นธรรมชาติ): ช็อตปิด 3–4 วินาที ภาพสงบที่บอกความหมาย แล้ววิธีปิดเป็นของผู้เล่า: ข้อคิด \"เรื่องนี้สอนให้รู้ว่า…\" คำคม หรือประโยคธรรมดาที่โดน (\"เต่าไม่ได้เร็วขึ้นเลย… แค่ไม่เคยหยุด\") หรือไม่พูดเลยให้ภาพเล่า · ต้องได้ใจความจากเรื่องจริง สั้น ≤ 70 ตัว ตรงกับ message · ห้ามพูดลอยๆ ไปเรื่อยที่ไม่สรุปอะไร ห้ามคำคมที่ไม่เกี่ยวกับสิ่งที่เกิดในเรื่อง ห้ามบทชวนกัน/ปลอบกันแบบละคร (\"เหนื่อยไหม มาพักด้วยกันสิ\") · ข้อคิดมีได้ที่เดียวตรงนี้\n\
         \x20 8. ห้ามใช้: ทันใดนั้น · เวลาผ่านไป · ผู้เล่าสอนกลางเรื่อง · ฉากแนะนำตัว\n\
         \x20 9. ตรวจเองก่อนส่งเจ้าของ (ต้องใช่ทุกข้อ ถ้าไม่ใช่ให้แก้): ช็อตแรกหยุดนิ้วได้ใน 2 วินาที? ถึงช็อต 3 รู้ว่าตัวเอกอยากได้อะไรและจะเสียอะไร? จุดอ่อนทำให้แย่ลงอย่างน้อยครั้งหนึ่ง? ทุกช็อตเปลี่ยนอะไร? มีตัวเลขและเสียง/กลิ่น? การพลิกใช้ของที่ฝังไว้และเกิดจากการเลือก? ตอนจบสะท้อนตอนเปิด และปิดด้วยใจความที่ได้จากเรื่องจริง (ข้อคิด คำคม ประโยคธรรมดาที่โดน หรือภาพเงียบ) ไม่ใช่พูดไปเรื่อย? คำพูดทุกบรรทัดฟังเหมือนคนพูดจริง? พรุ่งนี้คนดูยังจำภาพหรือประโยคไหนได้?";
    // the pictures carry the story (ISSUE-234), in our own words — see docs/MEDIA-THEORY.md §14
    let picture = "วางภาพทุกช็อตก่อนเขียน (ภาพต้องเล่าเรื่องเอง ตัวหนังสือแค่ช่วย):\n\
         \x20 00. **สตอรี่บอร์ดก่อนเขียนฉาก (ISSUE-243):** เขียน `src/storyboard.md` ตารางช็อตละ 1 แถว: ที่ไหน (places) · ใครอยู่ตรงไหน (x) ทำอะไร · หน้า/อารมณ์ของแต่ละตัว · ของในฉาก **และเหตุผลที่มันอยู่ตรงนั้น** · เสียง — แล้วอ่านทวนทั้งเรื่อง: ของอยู่ในที่ที่ควรอยู่ไหม (ธงเส้นชัยอยู่ปลายทาง ไม่ใช่จุดเริ่ม: จุดเริ่มใช้ไอคอน start) ของที่ไม่มีเหตุผลให้ตัด · หน้าเปลี่ยนตามเรื่อง ไม่ใช่หน้าเดิมทั้งเรื่อง (แอปไม่รับเรื่องที่ตัวละครหน้าปกติเกินครึ่งของช็อต และไม่รับของที่บทไม่ได้พูดถึง)\n\
         \x20 0. แปลบรีฟเป็นภาพก่อน (ISSUE-240 — ตีความผิดที่เดียว เพี้ยนทั้งเรื่อง): จดทุกคำในบรีฟ/บทที่บอกที่และตำแหน่ง (บน ใต้ ข้าง ริม เชิง ยอด ไกล ใกล้) แล้วใส่ `\"places\"` ระดับบนสุด ชื่อที่ → ฉาก ของ ตำแหน่ง เช่น `\"places\":{{\"ต้นไทร\":{{\"bg\":\"hill\",\"icon\":\"tree\",\"with\":\"flag\",\"x\":0.88}},\"เส้นเริ่ม\":{{\"bg\":\"field\",\"icon\":\"start\",\"x\":0.12}}}}` · ทุกช็อตที่ see เอ่ยชื่อที่นั้นต้องใช้ฉากและของเดียวกัน ที่ x เดิม (แอปตรวจ) · see บอกว่าเห็นของอะไร (ธง ต้นไทร โหล แครอท บ้าน) ต้องมีของนั้นใน props · ที่สูง (เนิน ยอดเขา เชิงเนิน) ใช้ bg hill · เส้นชัย/จุดหมายต้องอยู่ที่ที่บรีฟบอก ไม่ใช่ที่ที่วาดง่าย\n\
         \x20 1. ทั้งคลิปมีตัวเอก 1 ตัว (`\"lead\"`) ทำกิจกรรมจริง 1 อย่างที่พาเรื่องไปจนจบ (`\"activity\"` เช่น \"เดินขึ้นเนินไปต้นไทร\") ผ่านจุดต่างๆ ที่แต่ละจุดมีอะไรเปลี่ยนให้เห็น — ไม่ใช่ตัวละครยืนพูดข้างป้าย\n\
         \x20 2. ทุกช็อตเขียน `\"see\"` = คนดูเห็นอะไร 1 ประโยค (ถ้าปิดเสียงและไม่มีตัวหนังสือ คนแปลกหน้ายังเล่าได้ว่าเกิดอะไร) · `\"action\"` = ใครทำอะไร · `\"result\"` = อะไรเปลี่ยนไปหลังช็อตนี้ (ของเพิ่ม/หาย/พัง ตำแหน่ง อารมณ์) · ถ้าต้องพึ่ง caption ถึงจะเข้าใจ แปลว่าช็อตนั้นยังไม่มีภาพ ให้คิดใหม่\n\
         \x20 3. คำกริยาในบทกำหนดท่าและภาพ: \"เพิ่มขึ้น\" = ของกองมากขึ้น · \"หลับ\" = นั่ง/หลับตา · \"ชนะ\" = ไปถึงจุดหมายก่อน · ตัวเลขอยู่บนสิ่งที่มันนับ (big)\n\
         \x20 4. กล้อง `cam`: wide (เห็นทั้งที่) med (ทุกตัวเต็มตัว) close (หน้า/อารมณ์) two (สองตัวคุยกัน) ots (ข้ามไหล่คนฟังไปหาคนพูด) prop (ของหรือมือที่ทำสิ่งสำคัญ ช็อตต้องมี props) low (มุมต่ำ ตัวละครดูยิ่งใหญ่/ฉากเปิด) push (ค่อยๆ เข้าไปหาตัวเอก) · ห้ามมุมเดิมสองช็อตติดกัน · ไม่ใส่ก็ได้ แอปเลือกตามสิ่งที่เกิดในช็อต\n\
         \x20 5. จังหวะลงตรงคำพูด: ใส่ `\"on\": \"คำ\"` แทน `at` แล้วสิ่งนั้นเกิดตอนเสียงพากย์พูดคำนั้นพอดี — `\"then\":{{\"on\":\"หลับ\",\"pose\":\"sit\",\"face\":\"tired\"}}` · `\"props\":[{{\"icon\":\"coin\",\"on\":\"หยอด\"}}]` · `\"sfx\":[{{\"sound\":\"howl\",\"on\":\"หอน\"}}]` · `\"fx_on\": \"ถล่ม\"` · ทุก 1–2 วินาทีต้องมีอะไรใหม่เกิดขึ้นในภาพ (ไม่นับการเปลี่ยนแค่ตัวหนังสือ)\n\
         \x20 6. ของที่เปลี่ยนให้เห็น (ใช้เล่าผลลัพธ์แทนคำพูด): `\"fill\":[0.3,0.9]` (โหลเต็มขึ้น) · `\"count\":[365,366]` (ตัวเลขบนของนับขึ้น) · `\"stack\":[1,6]` (กองสูงขึ้น) · `\"then\":{{\"on\":\"คำ\",\"state\":\"break|open|gone|glow\"}}` (แตก/เปิด/หายไป/เรืองแสง) · `\"then\":{{\"on\":\"หยอด\",\"x\":0.6,\"y\":0.7}}` (ย้ายไปที่ใหม่ เช่น กรวดหล่นลงโหล — ถ้าจุดหมายอยู่ใกล้ของบนพื้นอย่างโหล ของจะลงปากโหลเอง) · ไอคอนเพิ่ม: jar stone carrot carrots(แปลงแครอท: `then` gone = ถูกกินจนเหลือแต่ดิน) flag tree(ต้นไม้ใหญ่/ต้นไทร ใช้เป็นจุดหมาย) trophy box key letter\n\
         \x20 6b. ของบนพื้น (flag house tree carrots carrot jar stone box trophy car gift) **ยืนบนพื้นเองเสมอ** ไม่ต้องใส่ y (y ถูกข้าม) และมีขนาดจริงในตัว (ธงสูงกว่าเต่า กรวดเล็กกว่าโหล) ใช้ `size` ปรับเท่านั้น · ของที่ต้องลอย (ดาว หัวใจ หลอดไฟ หรือกรวดที่กำลังหล่น) ใส่ `\"air\":true` · ฉาก `hill` = เนินที่สูงขึ้นทางขวา ตัวละครและของที่ x มากจะอยู่บนเนิน (จุดหมายบนยอดเนิน: ธง/ต้นไม้ที่ x 0.8–0.9)\n\
         \x20 6c. เล่นให้เห็น ไม่ใช่แค่บอก (ISSUE-241 — หลักขยายให้เกินจริงและการกระทำรองของแอนิเมชัน): เหตุการณ์สำคัญต้องเห็นที่ตัวละคร · `\"body\"` = ร่างกายบอกผลที่เกิด: full (กินจนพุงป่อง เดินช้าเป๋ เรอ) · tired (หอบ หัวตก ช้า เหงื่อตก) · scared (หมอบ สั่น หูลู่) · proud (เชิดหน้า อกผาย) ใส่ที่ตัวละครหรือใน then ตรงคำ เช่น `\"then\":{{\"on\":\"ท้องตึง\",\"body\":\"full\",\"face\":\"tired\"}}` และใส่ต่อในช็อตถัดไปจนกว่าจะหาย (คนดูต้องเห็นว่ายังอิ่ม/ยังเหนื่อย และ to สั้นลงเพราะช้าลง) · ท่า `eat` = กินแบบสัตว์ชนิดนั้นเอง (กระต่ายนั่งชูอาหารด้วยขาหน้าแทะถี่ ลิงนั่งหยิบเข้าปาก ช้างม้วนงวง วัว ม้า แพะ กวาง หมู ก้มเล็มช้าๆ หมา แมว เสือ ก้มงับเร็ว คนยกมือเข้าปาก) ให้ถือของเล็กด้วย `\"hold\"` (แครอท) · `\"emote\"` = สัญลักษณ์เหนือหัวแบบการ์ตูน: zzz (หลับ) sweat (เหงื่อ/กังวล) anger (โกรธ) ! (ตกใจ/นึกออก) ? (งง) heart (รัก) music (อารมณ์ดี) sparkle (ภูมิใจ) shock (ช็อก) burp (เรอ) — ใช้ตรงจุดเปลี่ยนอารมณ์ ตัวละครละ ≤ 1 ต่อช็อต · ทุกเหตุการณ์ที่บทพูดถึงร่างกาย (อิ่ม หอบ หลับ กลัว อวด) ต้องมี body/emote/pose ที่ตรงกัน · ของที่กินด้วย hold จะเล็กลงทีละคำและหายเมื่อเลิกกิน (then เปลี่ยนท่า) แอปทำเอง\n\
         \x20 6d. แข่งและพุ่ง (ISSUE-245): ช็อตออกตัวใส่ของ start และให้ทุกคนที่แข่ง x ใกล้เส้นเริ่ม แอปจัดให้ยืนบนเส้นเดียวกันคนละเลน · พุ่งออกเร็ว = ใส่ `\"dash\":true` (หรือ fx puff + to ไกล) กับ `\"fx_on\"` ตรงคำ (เช่น \"หายไป\") แอปทำให้ย่อตัวก่อน แล้วพุ่งหายในครึ่งวินาที มีเส้นความเร็วและฝุ่นตรงจุดออกตัว ใส่ to ใกล้ขอบจอ (0.95) = ออกนอกจอ · คนช้ายังอยู่ในเฟรม เดินด้วย to สั้นๆ\n\
         \x20 6e. จังหวะภาพ (ISSUE-260): ช็อตที่ยาวเกิน 3 วินาทีต้องมีอย่างน้อย 2 จังหวะ (then / ของโผล่ / sfx / fx ตรงคำ) แอปตรวจภาพทุกวินาทีและเตือนช่วงที่ภาพนิ่งเกิน 3 วินาที · ทุก `on` ต้องเป็นคำที่อยู่ในบรรทัดที่พูดในช็อตนั้นจริง (แอปเทียบเวลาภาพกับเสียงและเตือนคำที่ไม่มี) · ตัวละครเข้า/ออกฉากแบบเบลอ: `\"enter\":true` (โผล่จากภาพเบลอ) `\"exit\":true` หรือ `\"exit\":\"คำ\"` (จางหายตรงคำ) · ระดับบนสุด `\"twos\":true` = ท่าทางขยับ 12 ครั้งต่อวินาทีแบบการ์ตูนวาดมือ (rubberhose เปิดเอง)\n\
         \x20 7. ดนตรีตามอารมณ์เรื่อง: ใส่ `\"mood\"` ระดับบนสุด = warm (อบอุ่น/ซึ้ง) · sad (เศร้า) · tense (ลุ้น/อันตราย) · fun (ขำ/สนุก) · epic (ยิ่งใหญ่/ชัยชนะ) — ไม่ใส่ แอปเดาจากเรื่อง\n\
         \x20 8. แอปจัดให้: ตัวละครไม่ทับกันและไม่หลุดขอบจอ (ย่อให้พอดีเองถ้าเยอะ) · ไม่ต้องใส่ x เองก็ได้";
    // the lines people hear (ISSUE-239): a fable lives in its spoken lines — in our own words from picture-book and
    // read-aloud craft (show don't tell, a voice per character, refrains, sound words, one breath a line)
    let lines = "บทพูดและคำบรรยาย (ให้คนดูรู้สึกเหมือนหลุดเข้าไปอยู่ในเหตุการณ์ — บทดีแต่พูดไม่ดี = พังทั้งเรื่อง):
           1. ทุกบรรทัดต้องมีเสียง: เสียงพากย์อ่านช็อตละ 1 บรรทัด → ช็อตหนึ่งใส่ say **หรือ** narrate อย่างเดียว ถ้าต้องมีทั้งคำบรรยายและคำพูดให้แยกเป็น 2 ช็อต (แอปไม่รับช็อตที่มีทั้งสอง) · caption เป็นป้ายสั้นไม่มีเสียง (ยกเว้นช็อตแรก)
           2. ให้ตัวละครพูดเองตรงจุดเปลี่ยน (ท้า ปฏิเสธ ตกใจ ตัดสินใจ) อย่างน้อย 1 ใน 3 ของช็อต คนเล่าแค่เชื่อมเวลาและที่ — นิทานที่มีแต่คนเล่าฟังเหมือนอ่านสรุป
           3. คำพูดต้องทำอะไรสักอย่างกับอีกฝ่าย: ท้า ขอ ปฏิเสธ หลอก ปลอบ เผยความลับ · ห้ามพูดสิ่งที่ภาพบอกอยู่แล้ว และห้ามบอกความรู้สึกตรงๆ (\"ฉันเสียใจ\") ให้พูดสิ่งที่คนรู้สึกแบบนั้นจะพูด
           4. แต่ละตัวพูดไม่เหมือนกัน นิสัยอยู่ในวิธีพูด: คนอวดพูดเร็ว ห้วน ชอบเยาะ (\"ช้าเป็นเต่าเลยนะ!\") · คนอดทนพูดน้อย ช้า สุภาพ · ให้คำติดปากตัวละ 1 คำ · ใส่ voice male|female และ age child ให้เสียงตรงตัว · ใส่ `\"role\"` ใน cast ให้เสียงบอกนิสัย (ISSUE-243): villain (ตัวร้าย เสียงต่ำ ช้า ดัง) hero (ตัวดี นุ่ม มั่นคง) boaster (ขี้อวด สูง เร็ว) wise (ผู้ใหญ่ ต่ำ ช้า) shy (ขี้อาย เบา) funny (ตัวตลก สูง เร็ว) · หน้า (face) ของคนพูดในช็อตนั้นปรับน้ำเสียงด้วย: happy/laugh สูงเร็วขึ้น · shock/scared สูงเร็ว · angry ดังขึ้น · sad/tired ต่ำ ช้า เบา
           5. คำซ้ำที่เด็กจำได้: ประโยคสั้น 1 ประโยคกลับมา 2–3 ครั้ง (ตอนเปิด กลางเรื่อง ตอนจบ) ครั้งสุดท้ายความหมายเปลี่ยน (\"ทีละก้าว… ทีละก้าว\")
           6. **ห้ามคำเลียนเสียงในเสียงพากย์** (ISSUE-243 — ตึกๆ ปรี๊ด ฟึ่บ กรุบ กริ๊ง ครอก ฟี้ ฮ่าๆ พอเสียงพากย์อ่านแล้วฟังตลก ไม่เข้ากัน แอปไม่รับ): ใช้เสียงจริงด้วย `sfx` ตรงคำ (`on`) และถ้าอยากให้เห็นเป็นตัวหนังสือการ์ตูนใส่ `show` เช่น `{{\"sound\":\"whoosh\",\"on\":\"หายไป\",\"show\":\"ฟึ่บ!\"}}` · บทพูด/บรรยายใช้คำบอกเหตุการณ์แทน (\"เสียงนกหวีดดัง\" \"กระต่ายหัวเราะเยาะ\")
           7. คนเล่าพาเข้าไปในฉาก: ประโยคสั้น เหมือนกำลังเกิดตอนนี้ เห็นภาพ ได้ยินเสียง (\"ฝุ่นตลบ กระต่ายหายลับไป\") ไม่ใช่สรุป (\"กระต่ายวิ่งเร็วมาก\") · ถามคนดูได้บางที (\"จะทันไหมนะ?\")
           8. พูดจบในลมหายใจเดียว: ≤ 12 คำต่อบรรทัด ภาษาพูดไม่ใช่ภาษาเขียน · อ่านออกเสียงทวนทุกบรรทัดก่อนส่ง สะดุดตรงไหนแก้ตรงนั้น
           9. หน้าและท่าตามคำพูด: ท้า = smug + point · ตกใจ = shock · อ้อน = love · และใช้ `on` ให้ท่าเปลี่ยนตรงคำสำคัญ
           10. ฟังครั้งเดียวต้องเข้าใจ พูดแบบคนจริง (ISSUE-245 — \"ร้อยก้าวครับ แล้วก็อีกร้อยก้าว\" \"แน่จริง กินสักแปลงก็ยังนำ!\" \"เนินนี้ ผมเดินทุกเช้าครับ ขอผ่านนะ\" ฟังแล้วงง): ทดสอบทุกบรรทัดว่า (ก) เด็ก 6 ขวบได้ยินโดยไม่เห็นภาพก็รู้ว่าใครพูดกับใคร เรื่องอะไร (ข) พ่อแม่อ่านนิทานก่อนนอนจะพูดแบบนี้จริงไหม · ประโยคครบความ ไม่ตัดเป็นท่อนลอยๆ หรือปริศนา · ใช้สำนวนให้ถูกความหมาย (\"แน่จริง\" = ท้าว่าเก่งจริงก็มาสิ ไม่ใช่ \"แน่นอน\") · คำลงท้ายตามว่าพูดกับใคร: พูดกับตัวเองไม่มี ครับ/นะ · ไม่พูดกับคนที่หลับอยู่ (ถ้าจำเป็นให้กระซิบกับตัวเอง หรือให้คนเล่าบอกแทน) · คนพูดต้องมีเหตุให้พูดตอนนั้น · ตัวอย่างดี: \"ช้าแบบนี้ ถึงพรุ่งนี้ก็ไม่ถึงหรอก!\" \"ไม่ต้องรีบ เดินไปเรื่อยๆ ก็ถึงเอง\" \"ขอกินแครอทก่อนสักหน่อย ยังไงข้าก็ชนะ\" · เขียนเสร็จให้อ่านเรียงเฉพาะบทพูดทั้งเรื่องรวดเดียว บรรทัดไหนต้องดูภาพถึงจะเข้าใจ เขียนใหม่
           11. ตอนจบต้องเห็นอารมณ์ของคนแพ้/คนพลาดชัดๆ (ISSUE-245): ช็อตปฏิกิริยาของเขาเอง กล้อง close · ตกใจก่อน (shock + emote ! + pose shock) แล้ว then เปลี่ยนเป็นผิดหวัง (face sad หรือ cry) ตรงคำ · คนชนะหน้าดีใจแบบถ่อมตัว (happy ไม่ใช่ smug)
           12. มีอรรถรส ลุ้น และอยากดูต่อ (ISSUE-261 — เจ้าของ: บทเดิมเหมือนสรุปเรื่อง ไม่ตื่นเต้น):          ผู้เล่าเป็นนักเล่านิทาน ไม่ใช่คนสรุป: บรรยายละ 1 เหตุการณ์ พร้อมภาพหรือเสียงที่จับต้องได้ 1 อย่าง (\"ฝุ่นยังไม่ทันจาง กระต่ายก็หายลับไปแล้ว\")          ห้ามบรรยายแบบรายการ \"A แล้ว B แล้ว C\" · ทุก 2–3 ช็อตทิ้งคำถามหรือพลิกให้อยากรู้ต่อ (\"แต่ใครจะรู้ว่า…\" \"เหลืออีกแค่ร้อยก้าว…\")          · มีเดิมพันชัดตั้งแต่ต้น (แพ้แล้วเสียอะไร) และนาฬิกาเดิน (เส้นชัยใกล้เข้ามา ใครจะตื่นก่อน) · จังหวะลุ้นก่อนจุดพีค: ประโยคสั้นลง ช็อตสั้นลง เงียบแป๊บหนึ่งก่อนเฉลย          · มีมุกหรือความน่ารัก 1 จังหวะ และจังหวะซึ้ง 1 จังหวะ · ตัวละครพูดตามนิสัย: ขี้อวดพูดยาว โอ้อวด ใช้คำโต ตัวสงบพูดสั้น ช้า มั่นคง          · แยกหน้าที่ให้ขาด: ผู้เล่าเล่าสิ่งที่เกิดและความรู้สึก ห้ามพูดแทนตัวละครหรือทวนสิ่งที่ตัวละครเพิ่งพูด · ตัวละครพูดกับกันเอง ไม่เล่าเรื่องให้คนดูฟัง          ช็อตเดียวมีได้แค่ผู้เล่าหรือตัวละครคนเดียว · ตรวจเอง: อ่านบทเรียงทั้งเรื่องออกเสียง จบทุกช็อตเด็ก 7 ขวบต้องอยากถามว่า \"แล้วไงต่อ?\" ช็อตไหนไม่ทำให้อยากรู้ต่อให้เขียนใหม่
           13. คำพูดเหมือนคนพูดจริง (ISSUE-264 — เจ้าของ: เต่าพูด \"ครับ\" และบทชวนพักตอนจบฟังไม่เป็นธรรมชาติ): พูดธรรมดาแต่มีความหมาย สั้น ตรง มีอารมณ์อยู่ข้างใน          · ตัวละครที่เป็นเพื่อน คู่แข่ง หรือสัตว์ด้วยกัน ไม่ลงท้าย \"ครับ/ค่ะ/คะ\" (ใช้ได้เฉพาะพูดกับผู้ใหญ่ ลูกค้า หรือคนแปลกหน้า และต้องใส่ \"polite\": true ที่ตัวละครนั้นใน cast) · ไม่พูดแบบหนังสือเรียนหรือละครคุณธรรม ไม่ถามไถ่ปลอบใจเพื่อปิดเรื่อง          · ให้การกระทำและสีหน้าเล่าความรู้สึก คำพูดน้อยแต่โดน ดีกว่าพูดอธิบายเยอะ";
    let extra = format!("{extra}
- {story}
- {lines}
- {picture}");
    format!(
        "- **ขั้น 1 — ตกลงบทกับเจ้าของก่อน (ห้ามข้าม, ISSUE-224):** ถ้าใน DIRECTIVES.md / ANSWERS.md ยังไม่มีคำตอบว่าเจ้าของให้ทำตามบท: \
           เขียน `src/story.md` = message 1 ประโยค · ฮุก 2 วินาทีแรก · ตัวละคร (ใคร เป็นอะไร — ถ้าเป็นสัตว์ให้บอกชนิด) · สถานที่สำคัญ (ที่ไหน อยู่บน/ใต้/ข้างอะไร เช่น เส้นชัย = ต้นไทรบนยอดเนิน) · ช็อตละ 1 บรรทัด (เห็นอะไร ใครพูดอะไร) · ตอนจบ · วิธีปิดท้าย (ข้อคิด \"เรื่องนี้สอนให้รู้ว่า…\" คำคม ประโยคธรรมดาที่มีความหมาย หรือไม่พูด) ที่ได้ใจความจากเรื่อง \
           แล้วใส่บทย่อเดียวกันไว้บนสุดของ REPORT.md (เจ้าของอ่านในแอป) · ถาม `\"{ia}\" question <ID> \"อ่านบทใน REPORT.md แล้ว ทำวิดีโอตามบทนี้เลยไหม?\" \"ทำเลย|ขอแก้ (พิมพ์บอกในแชต)\"` \
           ถามเพิ่มได้อีกไม่เกิน 2 ข้อ เฉพาะเรื่องที่เปลี่ยนเรื่องจริงๆ (มีตัวเลือกให้แตะ) รวมทุกรอบไม่เกิน 5 ข้อ เรื่องเล็กให้เดาเอง · \
           แล้วหยุด ยังไม่ทำวิดีโอ (STATUS.json summary = \"รอเจ้าของคอนเฟิร์มบท\")\n\
         - **ขั้น 2 — เมื่อเจ้าของตอบ \"ทำเลย\" หรือสั่งแก้:** ปรับ `src/story.md` ตามนั้นก่อน แล้วทำตามด้านล่าง\n\
         - งานนี้แอปทำวิดีโอเองด้วยเอนจินแอนิเมชัน — เขียนแค่ฉากเป็น JSON (ไม่ต้องเขียนโค้ดวาด) ลง `src/scene.json` แล้วรัน `\"{ia}\" style {via} src/scene.json` (แอปตรวจชื่อท่า/หน้า/ไอคอนให้ ถ้า error แก้แล้วรันได้อีก 1 ครั้ง)\n\
         - {extra}\n\
         - รูปแบบ: `{{\"message\":\"คนดูได้อะไร 1 ประโยค\",\"title\":\"ฮุกสั้น\",\"cast\":{{\"a\":{{\"name\":\"ต้น\",\"color\":\"red\",\"hair\":\"tuft\"}},\"b\":{{\"name\":\"เจ้านาย\",\"color\":\"navy\",\"tie\":true}}}},\"lead\":\"a\",\"activity\":\"ต้นพยายามเก็บเงินให้ถึง 3,000 ภายในเดือนนี้\",\"shots\":[{{\"see\":\"ต้นยืนหน้าตู้ ATM ตัวเลขยอดเงินโชว์ ฿18,250\",\"action\":\"ต้นกดดูยอดเงินแล้วยิ้มกว้าง\",\"result\":\"ต้นรู้สึกรวยและเริ่มใช้เงินมือเติบ\",\"dur\":3,\"bg\":\"office\",\"cam\":\"wide|med|close|two|ots|prop|low|push\",\"caption\":\"ข้อความใหญ่ด้านบน\",\"say\":{{\"who\":\"a\",\"text\":\"คำพูด ≤ 60 ตัว\"}},\"narrate\":\"คำบรรยายล่าง\",\"actors\":[{{\"id\":\"a\",\"x\":0.3,\"to\":0.5,\"pose\":\"wave\",\"face\":\"happy\",\"then\":{{\"at\":1.5,\"pose\":\"shock\",\"face\":\"shock\"}}}}],\"props\":[{{\"icon\":\"money\",\"x\":0.7,\"y\":0.4}},{{\"icon\":\"phone\",\"hold\":\"a\"}}],\"big\":\"฿18,250\",\"fx\":\"burst|shake|sparkle|hearts|puff\"}}],\"cta\":\"คำชวนคอมเมนต์ตอนจบ\"}}`\n\
         - ตัวละครเป็นสัตว์: ใส่ `\"species\"` ใน cast (wolf dog fox cat bear rabbit tiger turtle lion elephant mouse cow pig deer horse goat monkey) → แอปวาดเป็นสัตว์จริง ไม่ใช่คน: ขนาดเทียบกันตามจริง (แมวเล็กกว่าหมา หนูจิ๋วข้างสิงโต) เดินแบบสัตว์ชนิดนั้น (กระต่ายกระโดด ลิงยืนสองขา ช้างขาตรง) ท่า sit jump sad walk ใช้ได้ หางกระดิกตามอารมณ์ · **ไม่ต้องใส่ color ให้สัตว์** แอปใช้สีที่คนคุ้น (กระต่ายขาว แมวเทา หมูชมพู วัวขาวลายดำ ควายเทาเข้ม — ควายใส่ species cow ชื่อ ควาย) ใส่เฉพาะเมื่อเรื่องบอกสี: gray white brown black orange golden · คนธรรมดาไม่ต้องใส่ · ใส่ `\"voice\": \"male|female\"` ให้ทุกคนที่พูด → คนนั้นพากย์เสียงเดียวตลอดเรื่อง (ผู้บรรยายใช้อีกเสียง) · เด็กหรือลูกสัตว์ใส่ `\"age\": \"child\"` → ได้เสียงเด็ก\n\
         - เสียงเอฟเฟกต์ (ISSUE-232): แอปใส่เสียงบรรยากาศตาม bg + time ให้เอง (ลมบนหิมะ/ภูเขา ลำธาร คลื่น นกกลางวัน จิ้งหรีดกลางคืน น้ำหยดในถ้ำ ถนน) · เสียงที่เกิดในเรื่องให้ใส่ `\"sfx\"` ในช็อต เช่น `\"sfx\":[\"howl\",{{\"sound\":\"rumble\",\"at\":1.2}}]` (at = วินาทีในช็อต) เลือกได้: howl growl bark whimper rumble thunder rain gust snap splash steps heartbeat knock bell phone horn birds fire drip door whistle (นกหวีด) whoosh (พุ่ง/หายวับ) crunch (แทะ/เคี้ยว) clink (ของหล่นลงโหล) snore (กรน) burp (เรอ) pant (หอบ) — emote zzz/burp และ body tired มีเสียงของมันเอง · ใส่ทุกจุดที่บทพูดถึงเสียง (หอน หิมะถล่ม เชือกขาด ฝีเท้า หัวใจเต้น) ให้คนดูอินตาม ช็อตละไม่เกิน 2 เสียง\n\
         - ท่า: idle talk wave point cheer shrug think facepalm sad shock hips cross jump sit eat (เดิน = ใส่ to) · body: full tired scared proud · emote: zzz sweat anger ! ? heart music sparkle shock burp · หน้า: normal happy laugh love sad cry shock scared angry smug think tired dizzy · ไอคอน: coffee money coin phone laptop heart idea clock house car book question exclaim chart down gift star fire food trash check cross jar stone carrot carrots flag (ธงเส้นชัย) start (เส้นเริ่ม) tree trophy box key letter · ฉาก (bg): plain room office street park night forest snow mountain river cave beach field hill + เวลา (time): day sunset night — **ทุกช็อตเลือก bg + time ให้ตรงกับที่บทบอก** (บทว่าริมลำธารตอนเช้า = river + day) · สี: red blue yellow green navy purple orange pink gray · หมวก/ผม: hat cap|beret|top, hair tuft|bun|long, tie, glasses\n\
         - **ตรวจภาพหลังทำ (ISSUE-234):** `ia style` บอกไฟล์ `media/<ชื่อ>.check.jpg` = ภาพท้ายทุกช็อตแบบไม่มีตัวหนังสือ — เปิดดู**ก่อน**กลับไปอ่านบท เขียนว่าแต่ละช่องเห็นอะไร 1 บรรทัด แล้วเทียบกับ `see` ของช็อตนั้น และกับ places/บรีฟ (จุดหมายอยู่ตรงที่บรีฟบอกไหม เช่น บนยอดเนิน) · ช่องไหนเล่าไม่ได้หรือไม่ตรง หรือ \"ภาพซ้ำ\" เกิน 40% ให้แก้ที่ภาพ (ท่า ของ มุมกล้อง ฉาก) ไม่ใช่เติมตัวหนังสือ แล้วทำใหม่ได้ 1 ครั้ง · ใส่ผลตรวจสั้นๆ ใน REPORT.md\n\
         - **คลังความรู้แอนิเมชัน (ISSUE-273, docs/animation_pack — อ้างรหัสกฎ R0xx ได้):** \
           (ก) เลือกโครง `\"pattern\"` ระดับบนสุด 1 แบบ แล้วติด `\"beat\"` ทุกช็อตตามลำดับ: hidden_truth = hook → goal → audience_assumption → fair_clue → escalation → reveal → payoff · physical_comedy = goal → attempt → failure → escalated_attempt → variation → payoff (ทำซ้ำแบบเดิมที่ยากขึ้น แล้วครั้งที่สามต่างออกไป R030) · emotional = need → obstacle → decision → consequence → resolution · educational = question → demonstration → contrast → explanation → takeaway \
           (ข) ใส่ `\"goal\"` (ตัวเอกอยากได้อะไรที่จับต้องได้) และ `\"obstacle\"` (อะไรขวาง) ระดับบนสุด R026 · ทุกช็อตมี result ที่เกิดเพราะช็อตก่อน R027 \
           (ค) หักมุม (R029): ประกาศ `\"twist\":{{\"belief\":\"คนดูเชื่อว่า…\",\"truth\":\"ความจริงคือ…\",\"clue\":[ช็อตเบาะแส],\"reveal\":ช็อตเฉลย}}` ก่อนเขียนช็อต · ช็อตเบาะแสต้องมาก่อนเฉลยและมีของ/คำที่ช็อตเฉลยใช้ซ้ำ (คนดูย้อนนึกได้ว่า \"อยู่ตรงนั้นตั้งแต่แรก\") — แอปไม่รับ twist ที่เบาะแสมาหลังเฉลย · แอปทำให้เอง: ช็อตเฉลยค้างนานขึ้น 0.6 วิ ดนตรีเงียบแป๊บก่อนเฉลย กล้องดันเข้าตอนเฉลย \
           (ง) ความต่อเนื่อง R024/R038: ร่างกาย (body tired/full/scared) ที่เกิดแล้วต้องใส่ต่อในช็อตถัดไปจนกว่าบทบอกว่าหาย · ของที่ gone/break แล้วห้ามกลับมาครบโดยไม่มีเหตุ · สองคนในที่เดิมอยู่ซ้าย-ขวาเหมือนเดิมจนกว่าจะมีใครเดิน (ไม่ข้ามแกน R022) \
           (จ) กล้อง R021/R023: ย้ายไปที่ใหม่ให้เปิดด้วย wide หรือ low (หรือไม่ใส่ cam แอปเลือก wide ให้) · ใช้ push เฉพาะตอนมีเหตุ (รู้ตัว/เฉลย) · ปฏิกิริยาตกใจตรงคำเดียวกับสิ่งที่ทำให้ตกใจ แอปหน่วงหน้าให้ช้ากว่า 0.12 วิเอง (เห็นเหตุก่อนแล้วค่อยตกใจ R016) \
           (ฉ) หลังเรนเดอร์ แอปเขียน `src/review.json` = คะแนนตาม rubric ของคลัง (10 ด้าน 0–4 + hard gates) และบอกจุดอ่อนในผลของ `ia style` — ถ้ามีด้านที่ได้ < 3 ให้แก้ตามนั้นในรอบแก้ และบันทึกคะแนนใน REPORT.md \
           (ช) เรื่องต้องร้อยต่อกันด้วยการกระทำ ไม่ใช่ผลัดกันพูด (ISSUE-274, R032): อย่าสลับ narrate กับ say ทีละช็อตตลอดเรื่อง · ผู้บรรยายไม่เกิน 4 ใน 10 ช็อต ใช้แค่เปิดเรื่อง ข้ามเวลา และปิด · ช็อตที่การกระทำเล่าเรื่องได้เองให้เงียบ (ไม่มี say/narrate ใส่แค่ see/action/sfx) · คำพูดของตัวละครต้องเป็นปฏิกิริยาต่อสิ่งที่เพิ่งเกิดในช็อตก่อน · ไฟล์ scene เป็น JSON ล้วน UTF-8 ไม่มี BOM (PowerShell ใช้ `[IO.File]::WriteAllText(path, text)` ไม่ใช่ Out-File หรือ Set-Content) \
           (ซ) ภาพต้องเปลี่ยนตามเรื่อง (ISSUE-278, R032 — เจ้าของ: \"แทบไม่มีฉากอื่นเลย วิดีโอไม่น่าสนใจ\"): เรื่อง 8 ช็อตขึ้นไปใช้อย่างน้อย 2–3 ฉาก (bg: room office street park night beach cave field forest hill mountain river snow) เช่น ฉากย้อนอดีต/ความสำเร็จที่ผ่านมา · ที่ที่ตัวเอกอยากไป (เส้นชัย/ลานชิงถ้วย) · ช็อตแทรกระยะใกล้ของของสำคัญ (cam prop) · ตัวละครเดินจริง (`\"to\"`) อย่างน้อย 3 ใน 10 ช็อต และย้ายตำแหน่ง x ตามเหตุการณ์ (เข้าใกล้ เดินหนี คุกเข่าข้างกัน) ไม่ยืนจุดเดิมทุกช็อต · ฉากเดิมติดกันไม่เกิน 6–8 ช็อต · แอปไม่รับเรื่อง 6 ช็อตขึ้นไปที่อยู่ฉากเดียว ยืนจุดเดิม และไม่มีใครเดินเลย\n\
         - ตัวหนังสือไม่แย่งกัน: ช็อตหนึ่งมีข้อความเด่นไม่เกิน 2 อย่างจาก caption / big / say / narrate (แอปจัดตำแหน่งไม่ให้ทับกัน แต่ข้อความน้อยอ่านง่ายกว่า) · ของประกอบ (props) ไม่เกิน 3 ชิ้นต่อช็อต (ของที่เป็นตัวเรื่องมาก่อน)\n\
         - หลักการ: ช็อตละ 2–4 วินาที ความยาวรวม 25–45 วินาที · 1 ช็อต = 1 ไอเดีย · ฮุกตั้งแต่ช็อตแรก · กล้องไม่ซ้ำติดกัน · ข้อมูลจริงและถูกต้อง · คำพูดสั้นเหมือนคนพูดจริง\n"
    )
}

/// Whether the words typed are enough for the style, or only a topic ("5 ที่เที่ยวเชียงใหม่") that someone has to
/// fill in first.
pub fn enough(via: &str, text: &str) -> bool {
    let (_, lines) = content(text);
    match via {
        "top" => lines.iter().filter(|l| !strip_number(l).is_empty()).count() >= 3,
        "quiz" => quiz_items(&lines).iter().any(|q| q.1.len() >= 2),
        "carousel" => lines.len() >= 3,
        "chat" => lines.len() >= 3,
        "meme" => lines.len() >= 2 || lines.first().is_some_and(|l| l.contains(" / ") || l.contains(" | ")),
        "comic" => sentences(&lines).len() >= 2,
        // a film needs a few lines to tell; a podcast needs people talking
        "stickman" | "rubberhose" | "blockfilm" | "toon3d" | "retrofps" | "obby" => lines.len() >= 3,
        "podcast" => lines.iter().filter(|l| speaker(l).0.is_some()).count() >= 3,
        "chalkboard" => lines.len() >= 2,
        // kinetic: one line is only a topic
        _ => lines.len() >= 2,
    }
}

/// What the AI is told to write for a style: the exact lines the app reads, then `ia style`.
pub fn brief(via: &str, ia: &str) -> String {
    if look_of(via).is_some() && via != "top" {
        return film_brief(via, ia);
    }
    let (head, shape) = match via {
        "top" => ("ทำคลิป top 5 <หัวข้อสั้น>", "5 บรรทัด อันดับ 1 ก่อน รูปแบบ `ชื่อไทย (English name) — 1 ประโยคที่ทำให้อยากไป: บรรยากาศ ของเด่น ช่วงเวลาที่ดี` (ไม่เกิน 70 ตัวอักษร) ชื่อเป็นชื่อจริงของสถานที่ ข้อมูลจริงและถูกต้อง เรียงจากเด็ดที่สุด · **รูปจริง:** หารูปถ่ายของสถานที่นั้นจริงๆ ทีละอันดับ (Wikimedia Commons ก่อน แล้วเว็บการท่องเที่ยว/เว็บทางการ) บันทึกเป็น `src/photos/<อันดับ>.jpg` (กว้าง ≥ 800 px) และเขียนเครดิตใน `src/photos/credits.txt` บรรทัดละ `<อันดับ>: <ผู้ถ่าย/เว็บ · สัญญาอนุญาต>` — ถ้าไม่แน่ใจว่าเป็นที่นั้นจริง ไม่ต้องใส่ (แอปใช้รูปบรรยากาศเมืองแทน) ห้ามใช้รูปที่ไม่เกี่ยว"),
        "quiz" => ("ทำคลิปควิซ <หัวข้อสั้น>", "3–5 ข้อ แต่ละข้อ: บรรทัดคำถาม (ลงท้าย ?) ตามด้วย `A. …` `B. …` `C. …` แล้ว `เฉลย: <ตัวอักษร>` คำตอบถูกต้องจริง ตัวเลือกสั้น"),
        "carousel" => ("ทำภาพ <หัวข้อปกที่ชวนปัด ≤ 30 ตัวอักษร>", "5–7 บรรทัด บรรทัดละ 1 หน้า รูปแบบ `หัวข้อ — รายละเอียด ≤ 60 ตัวอักษร` เนื้อหามีประโยชน์ น่าบันทึก"),
        "chat" => ("ทำคลิปแชท", "8–12 บรรทัด `ชื่อ: ข้อความ` คน 2 คน (คนแรกคืออีกฝั่ง) ข้อความสั้นเหมือนแชทจริง เปิดด้วยประโยคที่ชวนอ่านต่อ จบแบบหักมุมหรือขำ"),
        "meme" => ("ทำมีม", "2 บรรทัด `ตอนคิด: …` และ `ตอนทำจริง: …` สั้น ขำ คนอ่านแล้วรู้สึก “นี่มันเราเลย”"),
        "comic" => ("ทำการ์ตูน <หัวเรื่องสั้น>", "4 บรรทัด `ชื่อ: คำพูด` ตัวละคร 2 ตัว เรื่องสั้นจบในช่อง 4 มีมุกหรือหักมุม"),
        _ => ("ทำคลิปตัวหนังสือ", "3–6 บรรทัดสั้น ฮุกแรงตั้งแต่บรรทัดแรก ใส่ตัวเลขชัดๆ ปิดท้ายด้วยคำชวนคอมเมนต์"),
    };
    format!(
        "- งานนี้แอปทำ{what}เองจากบท — เขียนแค่บท (ไม่ต้องเขียนโค้ด ไม่ต้องค้นเว็บยาว) ลง `src/script.txt`:\n  บรรทัดแรก: `{head}`\n  ต่อด้วย {shape}\n\
         - แล้วรัน `\"{ia}\" style {via} src/script.txt` (แอปทำไฟล์ลง media/ ให้เอง) · ถ้า error แก้บทแล้วรันได้อีก 1 ครั้ง\n",
        what = if matches!(via, "carousel" | "meme" | "comic") { "ภาพ" } else { "วิดีโอ" }
    )
}

/// `ia style <via> <script>`: the AI wrote the lines, the app makes the file into the job's media/.
pub fn make_file(st: &AppState, a: &Value) -> R<Value> {
    let via = a.get("via").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if !is_style(&via) {
        return Err(format!("ไม่รู้จักแบบ {via} — มี: {}", STYLES.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")));
    }
    let src = PathBuf::from(a.get("src").and_then(Value::as_str).unwrap_or(""));
    if !src.is_absolute() || src.components().any(|c| matches!(c, std::path::Component::ParentDir)) || !src.starts_with(&st.ws) || !src.is_file() {
        return Err("ไฟล์บทต้องอยู่ในโฟลเดอร์งาน".into());
    }
    let text = std::fs::read_to_string(&src).map_err(|e| e.to_string())?;
    // ISSUE-274: a file written by PowerShell starts with a BOM — without this the scene was not seen as JSON and its
    // raw lines were read aloud as dialogue
    let text = text.trim_start_matches('\u{feff}').to_string();
    // a film's scene as JSON: checked before anything is drawn
    if look_of(&via).is_some() && text.trim_start().starts_with('{') {
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("scene.json อ่านไม่ได้: {e}"))?;
        check_scene(&via, &v)?;
    }
    let parent = src.parent().unwrap_or(&st.ws);
    let job = if parent.file_name().is_some_and(|n| n == "src") { parent.parent().unwrap_or(parent) } else { parent };
    // ISSUE-267: the animals are looked at once before anything else
    if look_of(&via).is_some() && text.trim_start().starts_with('{') {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if let Some(held) = likeness_gate(st, job, &via, &v)? {
                return Ok(held);
            }
        }
    }
    // ISSUE-262: a story film waits for the owner to approve its storyboard before it is drawn
    if let Some(held) = crate::storyflow::gate(st, job, &via, &text)? {
        return Ok(held);
    }
    let idea = crate::media::idea_of_dir(st, job);
    make(st, idea, &via, &text, &job.join("media"))
}

/// A script that is really scene JSON gone wrong (stray characters before `{`, or JSON keys on many lines).
fn looks_like_scene(text: &str) -> bool {
    let t = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    t.starts_with('{') || (t.contains("\"shots\"") && t.contains("\"cast\"")) || t.lines().filter(|l| l.trim_start().starts_with('"') && l.contains("\":")).count() >= 3
}

/// Make the picture or video for `via` into `media` (the job's media/ folder) and note it in the job's history.
pub fn make(st: &AppState, idea: Option<i64>, via: &str, text: &str, media: &Path) -> R<Value> {
    let started = std::time::Instant::now();
    std::fs::create_dir_all(media).map_err(|e| e.to_string())?;
    let text = text.trim_start_matches('\u{feff}');
    if look_of(via).is_some() {
        let scene = if text.trim_start().starts_with('{') {
            check_scene(via, &serde_json::from_str(text).map_err(|e| format!("scene.json อ่านไม่ได้: {e}"))?)?
        } else {
            // ISSUE-274: text that is really a scene file must never become lines of dialogue
            if looks_like_scene(text) {
                return Err("บทนี้หน้าตาเป็น scene JSON แต่อ่านเป็น JSON ไม่ได้ — แก้ไฟล์ให้เป็น JSON ล้วน (UTF-8 ไม่มี BOM) แล้วส่งใหม่".into());
            }
            let (title, lines) = content(text);
            if lines.is_empty() && title.is_empty() {
                return Err("ไม่มีข้อความให้ทำ — พิมพ์ประโยคที่อยากให้อยู่ในงาน".into());
            }
            scene_from_text(via, &title, &lines)
        };
        let (file, mut note) = film(st, via, &scene, media)?;
        log_film(&st.root, idea, via, &scene);
        // ISSUE-273: the scene scored on the animation knowledge pack's rubric — kept next to the scene, and the weakest
        // points told to the AI so the next round fixes them
        if crate::filmcraft::is_story(via) {
            let r = crate::filmcraft::review(via, &scene, Ok(()));
            let _ = std::fs::write(media.parent().unwrap_or(media).join("src").join("review.json"), serde_json::to_string_pretty(&r).unwrap_or_default());
            note = [note, crate::filmcraft::summary(&r)].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" · ");
        }
        let mut v = finish(st, idea, via, text, vec![file], "video", started)?;
        if !note.is_empty() {
            v["note"] = json!(note);
        }
        return Ok(v);
    }
    let (title, lines) = content(text);
    let said = sentences(&lines);
    if said.is_empty() && title.is_empty() {
        return Err("ไม่มีข้อความให้ทำ — พิมพ์ประโยคที่อยากให้อยู่ในงาน".into());
    }
    let one = |f: PathBuf, k: &'static str| (vec![f], k);
    let (files, kind) = match via {
        "comic" => {
            let out = media.join(format!("comic-{}.png", crate::db::now()));
            let work = media.parent().unwrap_or(media).join("src");
            std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
            let html = comic_html(&title, &said, 1080);
            let _ = std::fs::write(work.join("comic.html"), &html);
            shoot(&st.ws, &html, &work, &out, 1080, 1080)?;
            one(out, "image")
        }
        "meme" => {
            let out = media.join(format!("meme-{}.png", crate::db::now()));
            let work = media.parent().unwrap_or(media).join("src");
            std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
            let html = meme_html(&title, &lines);
            let _ = std::fs::write(work.join("meme.html"), &html);
            shoot(&st.ws, &html, &work, &out, 1080, 1080)?;
            one(out, "image")
        }
        "carousel" => {
            let work = media.parent().unwrap_or(media).join("src");
            std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
            let pages = carousel_pages(&title, &lines);
            (draw_frames(&st.ws, &pages, PW, PH, &work, media, &format!("carousel-{}-", crate::db::now()))?, "image")
        }
        "top" => one(video(&st.ws, &st.root, top_frames(&title, &lines), media, "top")?, "video"),
        "quiz" => one(video(&st.ws, &st.root, quiz_frames(&title, &lines), media, "quiz")?, "video"),
        "kinetic" => one(video(&st.ws, &st.root, kinetic_frames(&title, &said), media, "kinetic")?, "video"),
        // a chat keeps every line as a message, even "a. b." on one line
        "chat" => one(video(&st.ws, &st.root, chat_frames(&title, &lines), media, "chat")?, "video"),
        _ => return Err(format!("ไม่รู้จักแบบ {via}")),
    };
    finish(st, idea, via, text, files, kind, started)
}

fn finish(st: &AppState, idea: Option<i64>, via: &str, text: &str, files: Vec<PathBuf>, kind: &str, started: std::time::Instant) -> R<Value> {
    let secs = started.elapsed().as_secs_f64();
    for file in &files {
        let meta = json!({ "prompt": text, "provider": "style", "model": via, "made": crate::db::now(), "cost_usd": 0.0 });
        let _ = std::fs::write(file.with_extension("json"), serde_json::to_string_pretty(&meta).unwrap_or_default());
        let _ = st.db.lock().execute(
            "INSERT INTO media_jobs(ts,idea_id,kind,provider,prompt,path,cost_usd,status,model,tokens) VALUES(?1,?2,?3,'style',?4,?5,0,'ok',?6,-2)",
            rusqlite::params![crate::db::now(), idea, kind, text, file.to_string_lossy(), via],
        );
    }
    let file = files.first().cloned().ok_or("ไม่ได้ไฟล์")?;
    Ok(json!({ "file": file, "files": files, "provider": "style", "seconds": secs, "kind": kind }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // ISSUE-274: idea #49's scene came from PowerShell with a BOM and was read as plain lines of dialogue
    // ISSUE-279: one still per shot for the storyboard (needs Edge/Chrome): SCENE=<scene.json> OUT=<folder>
    #[test]
    #[ignore]
    fn storyboard_stills_are_drawn() {
        let scene: Value = serde_json::from_str(std::fs::read_to_string(std::env::var("SCENE").unwrap()).unwrap().trim_start_matches('\u{feff}')).unwrap();
        let out = PathBuf::from(std::env::var("OUT").unwrap());
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let via = std::env::var("VIA").unwrap_or_else(|_| "stickman".into());
        let n = board_frames(&root, &via, &scene, "k", &out).unwrap();
        assert_eq!(n, scene["shots"].as_array().unwrap().len());
        assert!(out.join("shot-01.jpg").is_file() && out.join("key.txt").is_file());
    }

    #[test]
    fn a_scene_with_a_bom_or_broken_json_is_never_read_as_dialogue() {
        let raw = "\u{feff}{\r\n    \"title\":  \"won 99 times\",\r\n    \"cast\":  {},\r\n    \"shots\":  []\r\n}";
        assert!(serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')).is_ok());
        assert!(looks_like_scene(raw));
        assert!(looks_like_scene("x{\n \"title\": \"a\",\n \"message\": \"b\",\n \"pattern\": \"c\"\n}"));
        assert!(!looks_like_scene("make a text clip: 50% off\ntoday only"));
    }

    #[test]
    fn the_ask_line_becomes_the_title_and_the_rest_is_shown() {
        let (t, b) = content("ทำคลิปตัวหนังสือ: ลดราคา 50% วันนี้เท่านั้น!");
        assert_eq!(t, "");
        assert_eq!(b, vec!["ลดราคา 50% วันนี้เท่านั้น!".to_string()]);
        let (t, b) = content("ทำการ์ตูนเรื่องกาแฟ\nแม่: ตื่นได้แล้ว\nลูก: ขออีก 5 นาที");
        assert_eq!(t, "กาแฟ");
        assert_eq!(b.len(), 2);
        let (t, b) = content("ร้านเปิดใหม่ ลด 20%");
        assert!(t.is_empty() && b.len() == 1);
    }

    #[test]
    fn words_pick_the_pose_and_the_loud_words() {
        assert_eq!(pose("ทำไมยอดขายตก?"), "think");
        assert_eq!(pose("เย้ สำเร็จแล้ว"), "up");
        assert_eq!(pose("เหนื่อยมาก"), "down");
        assert_eq!(pose("ไปกินข้าวกัน"), "talk");
        assert!(loud("50%") && loud("ด่วน!") && !loud("ร้าน"));
        assert_eq!(speaker("แม่: ตื่นได้แล้ว"), (Some("แม่".into()), "ตื่นได้แล้ว".into()));
        assert_eq!(speaker("ไม่มีชื่อ").0, None);
    }

    #[test]
    fn one_long_line_breaks_into_phrases_and_frames_add_up() {
        let s = sentences(&["ร้าน กาแฟ เปิด ใหม่ ลด 50% ทุก แก้ว วันนี้".to_string()]);
        assert!(s.len() >= 2);
        let f = kinetic_frames("", &s);
        assert_eq!(f.len(), 9); // one frame per word
        let c = chat_frames("", &["A: hi".into(), "B: hello".into(), "A: bye".into()]);
        // start + (dots + message) for A twice + message for B
        assert_eq!(c.len(), 1 + 2 + 1 + 2);
        assert!(comic_html("t", &s, 1080).contains("class='p'"));
    }
    #[test]
    fn popular_formats_read_their_lines() {
        assert_eq!(strip_number("1. ดอยสุเทพ"), "ดอยสุเทพ");
        assert_eq!(strip_number("อันดับ 2 ม่อนแจ่ม"), "ม่อนแจ่ม");
        assert_eq!(strip_number("7-Eleven"), "7-Eleven");
        assert_eq!(head_sub("ดอยสุเทพ — วิวเมืองทั้งเมือง"), ("ดอยสุเทพ".into(), "วิวเมืองทั้งเมือง".into()));
        assert_eq!(topic("ทำคลิป top 5 ที่เที่ยวเชียงใหม่"), "ที่เที่ยวเชียงใหม่");
        let l: Vec<String> = ["1. ก", "2. ข", "3. ค"].iter().map(|s| s.to_string()).collect();
        let f = top_frames("top 3 ร้าน", &l);
        assert_eq!(f.len(), 1 + 3 * 2 + 1);
        assert!(f[f.len() - 3].0.contains("#1") || f[f.len() - 2].0.contains("#1"));
        let q: Vec<String> = ["เมืองหลวงของไทย?", "A. เชียงใหม่", "B. กรุงเทพ", "เฉลย: B", "1+1=?", "ก. 2 ✓", "ข. 3"].iter().map(|s| s.to_string()).collect();
        let items = quiz_items(&q);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].2, Some(1));
        assert_eq!(items[1].1, vec!["2".to_string(), "3".to_string()]);
        assert_eq!(items[1].2, Some(0));
        assert!(quiz_frames("", &q).iter().any(|f| f.0.contains("o ok")));
        let pages = carousel_pages("5 นิสัยคนรวย", &l);
        assert_eq!(pages.len(), 1 + 3 + 1);
        assert!(meme_html("", &["ตอนคิด: ปีนี้ออมเงินแน่ / ตอนทำจริง: ช้อปปิ้งต่อ".to_string()]).matches("class='mr'").count() == 2);
    }

    #[test]
    fn a_topic_alone_asks_for_a_script_and_frames_get_sound() {
        assert!(!enough("top", "5 สถานที่ท่องเที่ยว ที่มาเชียงใหม่แล้วห้ามพลาดเด็ดขาด"));
        assert!(enough("top", "ทำคลิป top 3 ร้าน
1. ก
2. ข
3. ค"));
        assert!(!enough("quiz", "ควิซความรู้รอบตัว"));
        assert!(enough("meme", "ตอนคิด: ออมเงิน / ตอนทำจริง: ช้อป"));
        assert!(brief("top", "ia").contains("ia\" style top src/script.txt"));
        let f = top_frames("top 2 ร้าน", &["1. ก".to_string(), "2. ข".to_string()]);
        let kinds: Vec<&str> = f.iter().enumerate().map(|(i, x)| sfx_of(i, &x.0, if i > 0 { Some(f[i - 1].0.as_str()) } else { None })).collect();
        assert_eq!(kinds[0], "whoosh");
        assert!(kinds.contains(&"boom"));
        let s = soundtrack(1.0, &[(0.0, "pop"), (0.5, "ding")], 1);
        assert_eq!(s.len(), SR as usize);
        assert!(s.iter().any(|x| x.unsigned_abs() > 1000));
        assert_eq!(&wav(&s)[..4], b"RIFF");
        assert!(motion_filter(&[1.0, 2.0], &[0.1, 0.0], 3.0).contains("concat=n=2"));
    }

    #[test]
    fn top_five_is_a_film_with_a_line_and_a_photo_per_place() {
        let (t, l) = content("ทำคลิป top 5 ที่เที่ยวเชียงใหม่ ห้ามพลาด
1. ตลาดน้ำคลองแห (Khlong Hae Floating Market) — ตลาดน้ำยามเย็น ของกินเพียบ
2. สวนสาธารณะเชียงใหม่ — นั่งกระเช้าชมวิวทั้งเมือง
3. ตลาดกิมหยง — ของฝากและขนมนำเข้า");
        let v = top_scene(&t, &l);
        let shots = v["shots"].as_array().unwrap();
        assert_eq!(v["look"], "top");
        assert_eq!(shots.len(), 5);
        assert_eq!(shots[1]["rank"], 3);
        assert_eq!(shots[3]["rank"], 1);
        assert_eq!(shots[3]["name"], "ตลาดน้ำคลองแห");
        assert_eq!(shots[3]["photo_q"]["en"], "Khlong Hae Floating Market");
        assert_eq!(shots[3]["photo_q"]["near"], "เชียงใหม่");
        assert!(shots[3]["speak"].as_str().unwrap().starts_with("อันดับ 1 ตลาดน้ำคลองแห"));
        assert!(shots[1]["dur"].as_f64().unwrap() >= 4.0);
        assert_eq!(look_of("top"), Some("top"));
        assert!(brief("top", "ia").contains("English name") && brief("top", "ia").contains("src/photos/"));
        let film = brief("stickman", "ia");
        assert!(film.contains("ขั้น 1") && film.contains("question <ID>") && film.contains("species"));
        println!("{film}");
        assert!(film.contains("logline") && film.contains("ตรวจเองก่อนส่งเจ้าของ") && !film.contains("\\n") && film.contains("river"));
        let work = std::env::temp_dir().join(format!("ia-top-photos-{}", std::process::id()));
        std::fs::create_dir_all(work.join("photos")).unwrap();
        std::fs::write(work.join("photos").join("2.jpg"), vec![1u8; 6000]).unwrap();
        std::fs::write(work.join("photos").join("credits.txt"), "2: Fisher · CC BY-SA 3.0
").unwrap();
        let (url, credit) = ai_photo(&work, 2).unwrap();
        assert!(url.ends_with("2.jpg") && credit == "ภาพ: Fisher · CC BY-SA 3.0");
        assert!(ai_photo(&work, 3).is_none());
        let _ = std::fs::remove_dir_all(&work);
        let mut bad = json!({ "shots": [{ "caption": "x" }] });
        assert!(check_scene("stickman", &bad).is_err());
        bad["message"] = json!("เงินรั่วจากของเล็กๆ ทุกวัน");
        // ISSUE-234: a story shot is planned as a picture first
        let e = check_scene("stickman", &bad).unwrap_err();
        assert!(e.contains("lead") && e.contains("see"), "{e}");
        bad["lead"] = json!("a");
        bad["activity"] = json!("ต้นเก็บเงินทีละเหรียญ");
        bad["shots"][0]["see"] = json!("ต้นหยอดเหรียญลงกระปุกหมู");
        bad["shots"][0]["action"] = json!("ต้นหยอดเหรียญ");
        assert!(check_scene("stickman", &bad).is_ok());
        bad["shots"] = json!([{ "see": "ต้นหยอดเหรียญลงกระปุก", "action": "หยอด", "cam": "close" }, { "see": "กระปุกเต็มจนล้นออกมา", "action": "ล้น", "cam": "close" }]);
        assert!(check_scene("stickman", &bad).unwrap_err().contains("ซ้ำ"));
        bad["shots"][1]["cam"] = json!("selfie");
        assert!(check_scene("stickman", &bad).unwrap_err().contains("selfie"));
    }

    /// One crowded shot (caption + big + speech + narration + stats) per look, to check nothing covers anything:
    /// `cargo test --lib crowded -- --ignored`, then open target/style-demo/film/media/crowded-*.html#1.5
    #[test]
    #[ignore]
    fn crowded_stills() {
        let media = std::env::current_dir().unwrap().join("target").join("style-demo").join("film").join("media");
        std::fs::create_dir_all(&media).unwrap();
        for via in ["retrofps", "stickman"] {
            let scene = json!({ "look": look_of(via), "message": "ไม่ยอมแพ้ต่อโชคชะตา", "cast": { "w": { "name": "หมาป่าเทา", "species": "wolf" } },
                "shots": [{ "dur": 5, "bg": "night", "cam": "med", "caption": "ภารกิจ 01 : กลับไปให้ถึงฝูง ก่อนพายุหิมะจะมา", "big": "HP 1",
                    "say": { "who": "w", "text": "ยังหายใจ ข้าก็ยังเดินได้ ต่อให้ทางข้างหน้ามืดแค่ไหน" }, "narrate": "คุณคือหมาป่าเทา ผู้ถูกฝูงทิ้งไว้ในคืนหนาว ไม่มีใครรอ",
                    "actors": [{ "id": "w", "x": 0.5, "pose": "idle", "face": "tired" }] }] });
            let page = film_page(&media, via, &scene).replace("</body>", "<script>(window.__setup ? window.__setup() : Promise.resolve()).then(() => window.__frame(+(location.hash.slice(1)||1)))</script></body>");
            std::fs::write(media.join(format!("crowded-{via}.html")), page).unwrap();
        }
    }

    /// Every place and time of day in each look: `cargo test --lib places -- --ignored`, then open
    /// target/style-demo/film/media/places-<look>.html#<seconds> (shot n starts at 2n seconds)
    #[test]
    #[ignore]
    fn places_stills() {
        let media = std::env::current_dir().unwrap().join("target").join("style-demo").join("film").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let places = [("forest", "day"), ("snow", "night"), ("mountain", "sunset"), ("river", "day"), ("cave", "day"), ("beach", "sunset"), ("field", "day")];
        for via in ["stickman", "blockfilm", "retrofps", "toon3d"] {
            let shots: Vec<Value> = places.iter().map(|(bg, tm)| json!({ "dur": 2, "bg": bg, "time": tm, "cam": "wide", "actors": [{ "id": "w", "x": 0.5, "pose": "idle", "face": "normal" }] })).collect();
            let scene = json!({ "look": look_of(via), "message": "ทดสอบฉาก", "cast": { "w": { "name": "หมาป่า", "species": "wolf" } }, "shots": shots });
            let page = film_page(&media, via, &scene).replace("</body>", "<script>(window.__setup ? window.__setup() : Promise.resolve()).then(() => window.__frame(+(location.hash.slice(1)||1)))</script></body>");
            std::fs::write(media.join(format!("places-{via}.html")), page).unwrap();
        }
    }

    /// Still pages of a real scene file: `SCENE=<path> VIA=stickman cargo test --lib scene_stills -- --ignored`, then
    /// target/style-demo/film/media/scene-<via>.html#<seconds>; `starts.txt` beside it lists where each shot begins.
    #[test]
    #[ignore]
    fn scene_stills() {
        let Ok(path) = std::env::var("SCENE") else { return };
        let via = std::env::var("VIA").unwrap_or_else(|_| "stickman".into());
        let media = std::env::current_dir().unwrap().join("target").join("style-demo").join("film").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let mut scene: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        scene["look"] = json!(look_of(&via));
        let page = film_page(&media, &via, &scene).replace("</body>", "<script>(window.__setup ? window.__setup() : Promise.resolve()).then(() => window.__frame(+(location.hash.slice(1)||1)))</script></body>");
        std::fs::write(media.join(format!("scene-{via}.html")), page).unwrap();
        // RENDER=1 also makes the film (VOICE=female|male for a voice-over), with its picture check
        if std::env::var("RENDER").is_ok() {
            let voice = std::env::var("VOICE").ok();
            let (out, note) = film_with(&media, &via, &scene, &media, voice.as_deref().and_then(crate::voice::first_voice)).unwrap();
            println!("film: {} {note}", out.display());
        }
    }

    /// SCENE=<path> cargo test --lib check_scene_file -- --ignored --nocapture: what the check says about a scene
    #[test]
    #[ignore]
    fn check_scene_file() {
        let Ok(path) = std::env::var("SCENE") else { return };
        let scene: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        match check_scene("stickman", &scene) {
            Ok(_) => println!("CHECK OK"),
            Err(e) => println!("CHECK: {e}"),
        }
    }

    /// Every animal in each look: target/style-demo/film/media/animals-<look>.html#<seconds> (9 shots of 2 s, 2 each)
    #[test]
    #[ignore]
    fn animals_stills() {
        let media = std::env::current_dir().unwrap().join("target").join("style-demo").join("film").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let mut cast = serde_json::Map::new();
        for sp in SPECIES {
            cast.insert(sp.to_string(), json!({ "name": sp, "species": sp }));
        }
        let shots: Vec<Value> = SPECIES
            .chunks(2)
            .map(|g| {
                let n = g.len() as f64;
                json!({ "dur": 2, "bg": "field", "time": "day", "cam": "wide", "caption": g.join(" · "),
                    "actors": g.iter().enumerate().map(|(i, sp)| json!({ "id": sp, "x": (i as f64 + 0.5) / n, "pose": "idle", "face": "happy" })).collect::<Vec<_>>() })
            })
            .collect();
        for via in ["stickman", "blockfilm", "toon3d", "retrofps"] {
            let scene = json!({ "look": look_of(via), "message": "ทดสอบสัตว์ทุกชนิด", "cast": cast, "shots": shots });
            let page = film_page(&media, via, &scene).replace("</body>", "<script>(window.__setup ? window.__setup() : Promise.resolve()).then(() => window.__frame(+(location.hash.slice(1)||1)))</script></body>");
            std::fs::write(media.join(format!("animals-{via}.html")), page).unwrap();
        }
    }

    #[test]
    fn friends_talk_plainly() {
        // ISSUE-264: the owner found a turtle saying "ครับ" to a rabbit unnatural; a closing lesson is the teller's choice
        assert!(stiff_ending("เหนื่อยไหมครับ มานั่งพักใต้ต้นไทรด้วยกันสิ"));
        assert!(stiff_ending("ตกลงครับ… ทีละก้าว"));
        assert!(stiff_ending("ได้ค่ะ!"));
        assert!(!stiff_ending("ตกลง… ทีละก้าว"));
        let scene = |polite: bool, narrate: &str| json!({ "message": "ช้าแต่ไม่หยุดก็ถึง", "lead": "t", "activity": "เต่าเดินขึ้นเนิน",
            "cast": { "t": { "name": "เต่า", "species": "turtle", "polite": polite } },
            "shots": [{ "see": "เต่ายืนที่เส้นเริ่มเชิงเนิน", "action": "เต่ารับคำท้า", "actors": [{ "id": "t", "x": 0.5 }], "say": { "who": "t", "text": "ตกลงครับ" } },
                      { "see": "เต่านั่งบนยอดเนินตอนเย็น", "action": "เต่าพัก", "actors": [{ "id": "t", "x": 0.5 }], "narrate": narrate }] });
        let e = check_scene("stickman", &scene(false, "เต่าไม่ได้เร็วขึ้นเลย แค่ไม่เคยหยุด")).unwrap_err();
        assert!(e.contains("ครับ/ค่ะ"), "{e}");
        let ok = check_scene("stickman", &scene(true, "เรื่องนี้สอนให้รู้ว่า ช้าแต่ไม่หยุดก็ถึง"));
        assert!(ok.as_ref().err().is_none_or(|e| !e.contains("ครับ/ค่ะ") && !e.contains("สอนให้รู้")), "a polite character and a closing lesson are both fine: {ok:?}");
    }

    #[test]
    fn the_next_film_hears_what_the_last_ones_used() {
        // ISSUE-234: films stop looking alike
        let root = std::env::temp_dir().join(format!("ia-film-log-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(recent_films(&root, "stickman"), "");
        let scene = json!({ "lead": "t", "activity": "เต่าเดินขึ้นเนินทุกเช้า", "cast": { "t": { "name": "เต่า", "species": "turtle" } },
            "shots": [{ "bg": "field", "see": "เต่าหยอดกรวดลงโหล" }, { "bg": "mountain" }, { "bg": "field", "narrate": "เรื่องนี้สอนให้รู้ว่า…" }] });
        log_film(&root, Some(46), "stickman", &scene);
        let r = recent_films(&root, "toon3d");
        assert!(r.contains("เต่า") && r.contains("ไอเดีย #46") && r.contains("field+mountain") && r.contains("เต่าหยอดกรวดลงโหล"), "{r}");
        assert_eq!(recent_films(&root, "top"), "", "a Top 5 is not a story");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_story_is_read_into_the_same_pictures_in_every_shot() {
        // ISSUE-240: #46's finish is the banyan on the hill; a shot put the finish flag in a flat forest, another said
        // "next to the flag" and drew none
        let mut scene = json!({ "places": { "ต้นไทร": { "bg": "hill", "icon": "tree", "with": "flag" } }, "shots": [
            { "bg": "forest", "see": "เต่าเดินเข้าหาธงเชิงเนิน", "props": [{ "icon": "flag" }] },
            { "bg": "hill", "see": "เต่าอยู่ข้างธงใต้ต้นไทร", "props": [{ "icon": "tree" }] },
            { "bg": "field", "see": "เต่าอยู่ข้างโหล", "props": [{ "icon": "jar" }] } ] });
        let bad = picture_faults(&scene).join(" | ");
        assert!(bad.contains("ช็อต 1") && bad.contains("hill"), "{bad}");
        assert!(bad.contains("ช็อต 2") && bad.contains("flag"), "{bad}");
        assert!(!bad.contains("ช็อต 3"), "{bad}");
        scene["shots"][0]["bg"] = json!("hill");
        scene["shots"][1]["props"] = json!([{ "icon": "tree" }, { "icon": "flag" }]);
        assert!(picture_faults(&scene).is_empty(), "{:?}", picture_faults(&scene));
    }

    #[test]
    fn sound_words_faces_and_things_are_planned() {
        // ISSUE-243: "ปรี๊ด! ฟึ่บ!" read by the voice, one blank face all film, a finish flag at the start
        assert_eq!(sound_words("ปรี๊ด! ฟึ่บ! กระต่ายหายไป"), Some("ปรี๊ด"));
        assert_eq!(sound_words("เสียงนกหวีดดัง กระต่ายหายไปในฝุ่น"), None);
        let shot = |face: &str| json!({ "see": "เต่าเดิน", "actors": [{ "id": "t", "face": face }] });
        let flat = json!({ "shots": [shot("normal"), shot("normal"), shot(""), shot("happy")] });
        assert!(blank_faces(&flat).is_some_and(|e| e.contains("3 จาก 4")));
        let lively = json!({ "shots": [shot("smug"), shot("normal"), shot("tired"), shot("happy")] });
        assert!(blank_faces(&lively).is_none());
        let start = json!({ "shots": [{ "bg": "field", "see": "กระต่ายพุ่งออกจากเส้นเริ่ม", "props": [{ "icon": "flag" }] }] });
        let bad = picture_faults(&start).join(" | ");
        assert!(bad.contains("start") && bad.contains("มี flag แต่บทไม่ได้พูดถึง"), "{bad}");
        let good = json!({ "shots": [{ "bg": "field", "see": "กระต่ายพุ่งออกจากเส้นเริ่ม", "props": [{ "icon": "start" }] }] });
        assert!(picture_faults(&good).is_empty(), "{:?}", picture_faults(&good));
    }

    #[test]
    fn bodies_and_signs_are_known_words() {
        // ISSUE-241: a full belly, eating, a sign above the head — and nothing the engine cannot draw
        let scene = |body: &str, emote: &str| json!({ "look": "ink", "message": "ช้าๆ แต่ไม่หยุดก็ถึงเส้นชัย", "lead": "r", "activity": "กระต่ายกินแครอท", "cast": { "r": { "name": "กระต่าย", "species": "rabbit" } }, "shots": [{ "see": "กระต่ายนั่งกินแครอท", "action": "กระต่ายกิน", "props": [{ "icon": "carrot", "hold": "r" }], "actors": [{ "id": "r", "x": 0.5, "pose": "eat", "then": { "on": "อิ่ม", "body": body, "emote": emote } }] }] });
        assert!(check_scene("stickman", &scene("full", "burp")).is_ok());
        let e = check_scene("stickman", &scene("fat", "burp")).unwrap_err();
        assert!(e.contains("body \"fat\""), "{e}");
        let e = check_scene("stickman", &scene("full", "smoke")).unwrap_err();
        assert!(e.contains("emote \"smoke\""), "{e}");
        let engine = include_str!("anim/engine.js");
        for k in ["'zzz'", "'sweat'", "'anger'", "'heart'", "'music'", "'sparkle'", "'shock'", "'burp'", "eat: {"] {
            assert!(engine.contains(k), "{k} missing from engine.js");
        }
    }

    #[test]
    fn a_shot_speaks_one_line_so_no_words_go_unsaid() {
        // ISSUE-239: say + narrate in one shot = one of them shows with no voice
        let scene = |narrate: &str| json!({ "look": "ink", "message": "ช้าๆ แต่ไม่หยุดก็ถึงเส้นชัย", "lead": "t", "activity": "เต่าเดินไปเส้นชัย", "cast": { "t": { "name": "เต่า", "species": "turtle" } }, "shots": [{ "see": "เต่ายืนพร้อมออกเดิน", "action": "เต่าก้าวออกไป", "say": { "who": "t", "text": "ทีละก้าว" }, "narrate": narrate, "actors": [{ "id": "t", "x": 0.5 }] }] });
        let e = check_scene("stickman", &scene("เต่าออกเดิน")).unwrap_err();
        assert!(e.contains("แยกเป็น 2 ช็อต"), "{e}");
        assert!(check_scene("stickman", &scene("")).is_ok());
    }

    #[test]
    fn an_animal_is_drawn_as_itself_or_refused() {
        // ISSUE-233: #46's tortoise ("turtle") was drawn as a person
        let scene = |sp: &str| json!({ "look": "ink", "message": "ช้าๆ แต่ไม่หยุดก็ถึงเส้นชัย", "lead": "t", "activity": "เต่าเดินไปเส้นชัย", "cast": { "t": { "name": "เต่า", "species": sp } }, "shots": [{ "caption": "เริ่ม", "see": "เต่ายืนพร้อมออกเดิน", "action": "เต่าก้าวออกไป", "actors": [{ "id": "t", "x": 0.5 }] }] });
        assert!(check_scene("stickman", &scene("turtle")).is_ok());
        assert!(check_scene("stickman", &scene("Elephant")).is_ok());
        let e = check_scene("stickman", &scene("penguin")).unwrap_err();
        assert!(e.contains("penguin") && e.contains("turtle"), "{e}");
        // the engine's table has every animal the check lets through
        let engine = include_str!("anim/engine.js");
        for sp in SPECIES {
            assert!(engine.contains(&format!("\n    {sp}: {{")), "{sp} missing from engine.js");
        }
    }

    #[test]
    fn three_d_looks_load_their_libraries() {
        let root = std::env::temp_dir().join("ia-no-style-pack");
        assert!(libs_for(&root, "ink").is_empty());
        let block = libs_for(&root, "block");
        assert!(block.contains("WORLD3D") && !block.contains("brm.io"));
        assert!(libs_for(&root, "toon").contains("brm.io"));
        for v in ["blockfilm", "toon3d", "retrofps", "obby"] {
            assert!(is_style(v) && look_of(v).is_some() && label(v) != v);
        }
        assert_eq!(clean_title("ทำการ์ตูน 3d"), "");
        assert_eq!(clean_title("ทำคลิปเกม ส่งงานก่อนเที่ยงคืน"), "ส่งงานก่อนเที่ยงคืน");
    }

    /// One scene file made into a whole film with its voice (ISSUE-260): `SCENE=path/scene.json VIA=stickman cargo test
    /// --lib scene_film -- --ignored`, then look in target/style-demo/scene-film/media.
    #[test]
    #[ignore]
    fn scene_film() {
        let Ok(path) = std::env::var("SCENE") else { return };
        let via = std::env::var("VIA").unwrap_or_else(|_| "stickman".into());
        let scene: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let media = std::env::current_dir().unwrap().join("target").join("style-demo").join("scene-film").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let t = std::time::Instant::now();
        let (out, note) = film_with(&media, &via, &scene, &media, crate::voice::first_voice("")).unwrap();
        println!("{} in {:.0} s · {note}", out.display(), t.elapsed().as_secs_f64());
    }

    /// The animals of a scene alone in its look (ISSUE-267): `SCENE=path VIA=obby cargo test --lib cast_sheet_file --
    /// --ignored`, then look at target/style-demo/cast/cast-<look>.jpg
    #[test]
    #[ignore]
    fn cast_sheet_file() {
        let Ok(path) = std::env::var("SCENE") else { return };
        let via = std::env::var("VIA").unwrap_or_else(|_| "stickman".into());
        let mut scene: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        if let Ok(l) = std::env::var("LOOK") {
            scene["look"] = json!(l);
        }
        let out = std::env::current_dir().unwrap().join("target").join("style-demo").join("cast");
        println!("{}", cast_sheet(&out, &via, &scene, &out).unwrap().display());
    }

    #[test]
    fn the_animals_key_follows_the_look_and_the_cast() {
        let a = json!({ "look": "obby", "cast": { "t": { "name": "เต่า", "species": "turtle" } }, "shots": [] });
        let mut b = a.clone();
        b["shots"] = json!([{ "narrate": "อื่น" }]);
        assert_eq!(likeness_key("obby", &a), likeness_key("obby", &b), "the words do not matter");
        b["look"] = json!("block");
        assert_ne!(likeness_key("obby", &a), likeness_key("obby", &b));
    }

    /// Where the time of a film goes (ISSUE-260): drawing a frame (with and without motion blur) and taking its picture.
    #[test]
    #[ignore]
    fn frame_timing() {
        let Ok(path) = std::env::var("SCENE") else { return };
        let scene: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let dir = std::env::current_dir().unwrap().join("target").join("style-demo").join("timing");
        std::fs::create_dir_all(&dir).unwrap();
        let page = dir.join("film.html");
        std::fs::write(&page, film_page(&dir, "stickman", &scene)).unwrap();
        let mut p = crate::cdp::Page::open(&page, 1080, 1920).unwrap();
        let dur = p.eval("window.__info().dur").unwrap().as_f64().unwrap();
        let ms = |p: &mut crate::cdp::Page, js: &str| p.eval(&format!("(()=>{{const a=performance.now();{js};return performance.now()-a}})()")).unwrap().as_f64().unwrap();
        let n = 60.0;
        let blur = ms(&mut p, &format!("for(let i=0;i<{n};i++)window.__frame(i*{dur}/{n})")) / n;
        let plain = ms(&mut p, &format!("for(let i=0;i<{n};i++)window.__frame(i*{dur}/{n}+1e-3)")) / n;
        let t = std::time::Instant::now();
        for _ in 0..20 {
            p.jpeg(95).unwrap();
        }
        let shot = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
        let t = std::time::Instant::now();
        for i in 0..20 {
            p.eval(&format!("window.__frame({})", i as f64 * 0.5)).unwrap();
        }
        let eval = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
        println!("frame (as rendered) {blur:.0} ms · again {plain:.0} ms · eval round trip {eval:.0} ms · jpeg {shot:.0} ms");
    }

    /// The four films on the engine, from plain lines: `cargo test --lib films -- --ignored`, then look in target/style-demo.
    #[test]
    #[ignore]
    fn films_render() {
        let media = std::env::current_dir().unwrap().join("target").join("style-demo").join("film").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let root = media.clone();
        let cases = [
            ("stickman", "ทำคลิปเรื่องเงินเดือนหมดไว
ต้น: เงินเดือนออกแล้ว! รวยแล้วเรา
ต้น: ซื้อกาแฟแก้วละ 120 บาททุกวันเลย
เจ้านาย: เดือนนี้หมดไปเท่าไหร่?
ต้น: เอ๊ะ... เหลือ 50 บาท ตกใจ
เจ้านาย: ลองจดรายจ่ายดูไหม
ต้น: เย้ เดือนนี้เก็บได้ 3,000 บาท!"),
            ("podcast", "ทำพอดแคสต์
แพรว: ทำไมเราชอบหิวตอนดึก?
อวิ: เพราะฮอร์โมนความหิวขึ้นตอนเราอดนอน
แพรว: แปลว่านอนเร็วช่วยลดหิวได้ไหม
อวิ: ใช่ นอนพอช่วยได้เยอะเลย"),
            ("chalkboard", "ทำคลิปกระดาน บวก 1 ถึง 100 ใน 5 วินาที
1 + 100 = 101
มีคู่แบบนี้ 50 คู่
50 × 101 = 5,050"),
            ("rubberhose", "ทำการ์ตูน
ตีสาม ชายใส่หมวกนอนไม่หลับ
ยุงบินมา หึ่งๆ ตกใจ
ตีพลาด! โคมไฟพัง
สุดท้ายยุงชนะ ร้องไห้"),
            ("top", "ทำคลิป top 5 ที่เที่ยวเชียงใหม่ ห้ามพลาด
1. ตลาดน้ำคลองแห (Khlong Hae Floating Market) — ตลาดน้ำยามเย็น ของกินเพียบ นั่งเรือชมแสงไฟ
2. ควนเสาธง (Chiang Mai Municipal Park) — นั่งกระเช้าชมวิวทั้งเมืองตอนพระอาทิตย์ตก
3. วัดเชียงใหม่ใน (Wat Chiang Mai Nai) — พระนอนองค์ใหญ่ สายบุญต้องมา
4. ถนนคนเดินลีการ์เด้นส์ (Lee Gardens Plaza) — สตรีทฟู้ดยามค่ำคืน
5. ตลาดกิมหยง (Kim Yong Market) — แหล่งของฝากและขนมนำเข้า"),
            ("blockfilm", "ทำ blockfilm
ต้น: วันนี้จะสร้างบ้านให้เสร็จ!
ฝนตกหนัก บ้านพัง ตกใจ
เจ้านาย: ไม่เป็นไร ช่วยกันสร้างใหม่
ต้น: เย้ บ้านใหม่ใหญ่กว่าเดิม!"),
            ("toon3d", "ทำการ์ตูน 3d
ต้น: เดือนนี้เงินหายไปไหนหมด
จดรายจ่ายทุกวัน 30 วัน
ต้น: เก็บได้ 3,000 บาท!
แชร์ให้เพื่อนที่เงินหายทุกเดือน"),
            ("retrofps", "ทำคลิปเกม
ภารกิจ: ส่งงานก่อนเที่ยงคืน
ต้น: บั๊กเต็มไปหมด ตกใจ
ยิงบั๊กทีละตัว!
ต้น: ผ่านด่าน! ส่งงานทัน"),
        ];
        let mut cases = cases.to_vec();
        // animals are animals (ISSUE-224): the same wolf story in three looks
        let wolf = "ทำการ์ตูน
หมาป่า: คืนนี้หนาวจัง แต่ข้าจะไม่ยอมแพ้
จิ้งจอก: ป่านี้ไม่มีอะไรกินแล้ว กลับไปเถอะ ตกใจ
หมาป่า: ข้าจะเดินต่อ จนกว่าจะเจอทางใหม่
รุ่งเช้า หมาป่าเจอลำธาร ดีใจ";
        for v in ["wolf-stickman", "wolf-blockfilm", "wolf-toon3d", "wolf-retrofps"] {
            cases.push((v, wolf));
        }
        let only = std::env::var("FILM").unwrap_or_default();
        for (via, text) in cases {
            if !only.is_empty() && !only.split(',').any(|o| o == via) {
                continue;
            }
            let (t, l) = content(text);
            let via = via.strip_prefix("wolf-").unwrap_or(via);
            let scene = scene_from_text(via, &t, &l);
            // a page to look at single frames: open it with #seconds
            let still = film_page(&root, via, &scene).replace("</body>", "<script>(window.__setup ? window.__setup() : Promise.resolve()).then(() => window.__frame(+(location.hash.slice(1)||1)))</script></body>");
            let _ = std::fs::write(media.join(format!("{via}.html")), still);
            if std::env::var("STILLS").is_ok() {
                continue;
            }
            let voice = std::env::var("VOICE").ok();
            let (out, note) = film_with(&root, via, &scene, &media, voice.as_deref().and_then(crate::voice::first_voice)).unwrap();
            println!("{via}: {} {note}", out.display());
            assert!(out.is_file());
        }
    }

    /// Real files from the browser and ffmpeg: `cargo test --lib styles -- --ignored`, then look in target/style-demo.
    #[test]
    #[ignore]
    fn makes_real_files() {
        let ws = std::env::current_dir().unwrap().join("target").join("style-demo");
        let media = ws.join("job").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let root = ws.clone(); // no tools/ffmpeg there: the one on PATH
        let (t, l) = content("ทำการ์ตูนเรื่องกาแฟ
แม่: ตื่นได้แล้ว สายแล้วนะ
ลูก: ขออีก 5 นาที
แม่: กาแฟเย็นหมดแล้ว!
ลูก: ทำไมไม่ปลุกตั้งแต่แรก?");
        let work = ws.join("job").join("src");
        std::fs::create_dir_all(&work).unwrap();
        shoot(&ws, &comic_html(&t, &sentences(&l), 1080), &work, &media.join("comic.png"), 1080, 1080).unwrap();
        let (t, l) = content("ทำคลิปตัวหนังสือ: ร้านกาแฟเปิดใหม่ ลด 50% ทุกแก้ว
วันนี้ วันเดียว เท่านั้น!");
        video(&ws, &root, kinetic_frames(&t, &sentences(&l)), &media, "kinetic").unwrap();
        let (t, l) = content("ทำคลิปแชท
แฟน: ถึงไหนแล้ว
ฉัน: ใกล้แล้ว อีก 5 นาที
แฟน: บอกแบบนี้มา 3 รอบแล้วนะ
ฉัน: รอบนี้จริง!");
        video(&ws, &root, chat_frames(&t, &l), &media, "chat").unwrap();
        let (t, l) = content("ทำคลิป top 5 ที่เที่ยวเชียงใหม่\n1. ดอยสุเทพ — วิวเมืองทั้งเมือง\n2. ม่อนแจ่ม — ทะเลหมอกตอนเช้า\n3. นิมมาน — คาเฟ่เดินได้ทั้งวัน\n4. แม่กำปอง — หมู่บ้านกลางป่า\n5. ถนนคนเดินวัวลาย — ของกินเพียบ");
        video(&ws, &root, top_frames(&t, &l), &media, "top").unwrap();
        let (t, l) = content("ทำคลิปควิซ ความรู้รอบตัว\nเมืองหลวงของออสเตรเลียคือ?\nA. ซิดนีย์\nB. แคนเบอร์รา\nC. เมลเบิร์น\nเฉลย: B\nสัตว์ที่ใหญ่ที่สุดในโลก?\nA. ช้าง\nB. วาฬสีน้ำเงิน ✓\nC. ฉลามวาฬ");
        video(&ws, &root, quiz_frames(&t, &l), &media, "quiz").unwrap();
        let (t, l) = content("ทำภาพ carousel 5 นิสัยคนออมเงินเก่ง\nจดทุกบาท — รู้ว่าเงินรั่วตรงไหน\nออมก่อนใช้ — โอนเข้าบัญชีออมวันเงินเดือนออก\nรอ 24 ชั่วโมง — ก่อนซื้อของที่อยากได้\nตั้งเป้าชัด — เก็บเพื่ออะไร เท่าไร เมื่อไร\nลงทุนเรื่อยๆ — DCA ทุกเดือน");
        draw_frames(&ws, &carousel_pages(&t, &l), PW, PH, &work, &media, "carousel-").unwrap();
        let (t, l) = content("ทำมีม\nตอนคิด: ปีนี้จะออมเงินเดือนละครึ่ง\nตอนทำจริง: ช้อปกลางเดือนจนหมดตัว");
        shoot(&ws, &meme_html(&t, &l), &work, &media.join("meme.png"), 1080, 1080).unwrap();
    }
}
