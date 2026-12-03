//! ISSUE-273: the animation knowledge pack (docs/animation_pack) applied to a scene the AI wrote.
//! `review` scores a scene on the pack's rubric (evaluation/rubric.json: 10 dimensions 0–4 and the hard gates), each
//! point tied to a rule ID (rules/all-rules.json), and names what to fix. It reads the scene JSON only — the motion the
//! engine draws is measured by scripts/film-bench.mjs. The scores are the pack's proposed rubric made mechanical:
//! a guide for the next round and for before/after comparison, not a validated measure of how good a film is.
use serde_json::{json, Value};

/// The story films (the ones the AI plans shot by shot).
pub fn is_story(via: &str) -> bool {
    matches!(via, "stickman" | "blockfilm" | "toon3d" | "rubberhose" | "retrofps" | "obby")
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}

/// Everything a shot says or shows in words.
fn words_of(shot: &Value) -> String {
    ["see", "action", "result", "narrate", "caption", "big"].iter().map(|k| s(shot, k)).chain([shot.pointer("/say/text").and_then(Value::as_str).unwrap_or("")]).collect::<Vec<_>>().join(" ")
}

/// The line the voice says in the shot.
fn spoken(shot: &Value) -> String {
    let say = shot.pointer("/say/text").and_then(Value::as_str).unwrap_or("");
    let line = if !say.trim().is_empty() { say } else if !s(shot, "speak").is_empty() { s(shot, "speak") } else { s(shot, "narrate") };
    if line.is_empty() && shot["voice"].is_null() { s(shot, "caption").to_string() } else { line.to_string() }
}

/// How long the engine will make the shot (its own rule: a given dur, else the line read at ~11 characters a second).
pub fn est_dur(shot: &Value) -> f64 {
    if let Some(d) = shot["voice"]["dur"].as_f64().filter(|d| *d > 0.0) {
        return (d + 0.55).max(shot["dur"].as_f64().unwrap_or(0.0)).clamp(1.2, 16.0);
    }
    if let Some(d) = shot["dur"].as_f64() {
        return d.clamp(1.2, 12.0);
    }
    let n = |k: &str| s(shot, k).chars().count() as f64;
    let say = shot.pointer("/say/text").and_then(Value::as_str).unwrap_or("").chars().count() as f64;
    let longest = say.max(n("caption") * 0.6).max(n("narrate"));
    (1.0 + longest / 11.0).clamp(2.0, 12.0)
}

fn icons(shot: &Value) -> Vec<String> {
    shot["props"].as_array().into_iter().flatten().filter_map(|p| p["icon"].as_str().map(String::from)).collect()
}

/// Thai has no spaces between words: shared runs of 3+ characters stand in for shared words.
fn shares_words(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().filter(|c| !c.is_whitespace()).collect();
    let b: String = b.chars().filter(|c| !c.is_whitespace()).collect();
    a.windows(3).any(|w| { let k: String = w.iter().collect(); k.chars().all(char::is_alphanumeric) && b.contains(&k) })
}

/// Something in the shot happens at a moment (a word, a time): a beat that keeps the picture alive.
fn beats(shot: &Value) -> usize {
    let mut n = 0;
    n += shot["actors"].as_array().into_iter().flatten().filter(|a| a["then"].is_object() || a["to"].is_number() || a["exit"].as_bool() == Some(true) || a["exit"].is_string()).count();
    n += shot["props"].as_array().into_iter().flatten().filter(|p| p["then"].is_object() || p["on"].is_string() || p["fill"].is_array() || p["stack"].is_array() || p["count"].is_array()).count();
    n += shot["sfx"].as_array().map_or(0, |l| l.len());
    n += usize::from(!s(shot, "fx_on").is_empty() || !s(shot, "fx").is_empty());
    n
}

const POSITIVE: &[&str] = &["happy", "laugh", "love", "smug"];
const NEGATIVE: &[&str] = &["sad", "cry", "shock", "scared", "angry", "tired", "dizzy"];
const CAUSE_WORDS: &[&str] = &["แต่", "เพราะ", "จึง", "เลย", "ทำให้", "จน", "ทันที", "พอ", "but", "so ", "because"];

struct Dim {
    name: &'static str,
    rules: &'static [&'static str],
    score: Option<u8>,
    notes: Vec<String>,
}

/// How much the picture changes across the story (ISSUE-278): shots where someone moves (walks to a new x, runs,
/// jumps), distinct line-ups of who stands where, distinct places — a story told in one place with everybody frozen on
/// the same marks plays as people taking turns to talk however often the camera cuts.
pub struct Staging {
    pub shots: usize,
    pub moving: usize,
    pub layouts: usize,
    pub places: usize,
    pub longest_same_place: usize,
}

pub fn staging(v: &Value) -> Staging {
    let shots: Vec<&Value> = v["shots"].as_array().into_iter().flatten().collect();
    let moves = |a: &Value| !a["to"].is_null() || !a["then"]["to"].is_null() || matches!(a["pose"].as_str().unwrap_or(""), "walk" | "run" | "jump");
    let moving = shots.iter().filter(|s| s["actors"].as_array().into_iter().flatten().any(moves)).count();
    let layout = |s: &Value| {
        let mut l: Vec<String> = s["actors"].as_array().into_iter().flatten().map(|a| format!("{}@{:.0}", a["id"].as_str().unwrap_or(""), a["x"].as_f64().unwrap_or(-1.0) * 20.0)).collect();
        l.sort();
        format!("{}|{}", s["bg"].as_str().unwrap_or(""), l.join(","))
    };
    let layouts = shots.iter().map(|s| layout(s)).collect::<std::collections::HashSet<_>>().len();
    let bgs: Vec<&str> = shots.iter().map(|s| s["bg"].as_str().unwrap_or("")).collect();
    let places = bgs.iter().collect::<std::collections::HashSet<_>>().len();
    let (mut run, mut longest) = (0usize, 0usize);
    for (i, b) in bgs.iter().enumerate() {
        run = if i > 0 && bgs[i - 1] == *b { run + 1 } else { 1 };
        longest = longest.max(run);
    }
    Staging { shots: shots.len(), moving, layouts, places, longest_same_place: longest }
}

/// A story frozen in one place — a hard error so the AI restages it (ISSUE-278, idea #49: 11 shots on one street,
/// nobody moved, the same two marks in every shot).
pub fn staging_faults(v: &Value) -> Vec<String> {
    let st = staging(v);
    if st.shots >= 6 && st.moving == 0 && st.places == 1 && st.layouts <= 2 {
        return vec![format!(
            "ทั้ง {} ช็อตอยู่ที่ bg เดียว ตัวละครยืนจุดเดิมและไม่มีใครเดินเลย — ภาพแทบไม่เปลี่ยน ดูเหมือนผลัดกันพูด: ให้ตัวละครเดิน (\"to\") อย่างน้อยทุก 3 ช็อต ย้ายตำแหน่ง x และเพิ่มฉากอื่น/ช็อตแทรก (ย้อนอดีต, ที่ที่ตัวเอกอยากไป, ของสำคัญระยะใกล้) R032",
            st.shots
        )];
    }
    Vec::new()
}

/// The second check of the declared twist (R029) — a hard error, only when the scene declares one.
pub fn twist_faults(v: &Value) -> Vec<String> {
    let tw = &v["twist"];
    if !tw.is_object() {
        return Vec::new();
    }
    let n = v["shots"].as_array().map_or(0, |l| l.len()) as i64;
    let mut bad = Vec::new();
    if s(tw, "belief").chars().count() < 4 || s(tw, "truth").chars().count() < 4 {
        bad.push("twist ต้องมี \"belief\" (คนดูเชื่ออะไร) และ \"truth\" (ความจริงคืออะไร) (R029)".to_string());
    }
    let reveal = tw["reveal"].as_i64().unwrap_or(0);
    if reveal < 2 || reveal > n {
        bad.push(format!("twist.reveal = ช็อตที่เฉลย (2–{n})"));
    }
    let clues: Vec<i64> = tw["clue"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    if clues.is_empty() {
        bad.push("twist.clue = ช็อตที่ฝังเบาะแสให้เห็นก่อนเฉลย อย่างน้อย 1 ช็อต (หักมุมที่ยุติธรรม R029)".into());
    }
    for c in &clues {
        if *c < 1 || *c >= reveal {
            bad.push(format!("twist.clue ช็อต {c} ต้องมาก่อนช็อตเฉลย {reveal}"));
        }
    }
    bad
}

/// Score a scene on the pack's rubric. `valid` = whether check_scene accepted it (the schema / asset-ID gate).
pub fn review(via: &str, v: &Value, valid: Result<(), String>) -> Value {
    let shots: Vec<&Value> = v["shots"].as_array().into_iter().flatten().collect();
    let n = shots.len().max(1);
    let cast = v["cast"].as_object();
    let in_cast = |id: &str| cast.is_some_and(|c| c.contains_key(id));
    let mut findings: Vec<Value> = Vec::new();
    let mut find = |rule: &str, shot: Option<usize>, msg: String| findings.push(json!({ "rule": rule, "shot": shot.map(|i| i + 1), "msg": msg }));
    let story = is_story(via);
    let durs: Vec<f64> = shots.iter().map(|x| est_dur(x)).collect();
    let total: f64 = durs.iter().sum();

    // ---- hard gates (rubric.json) ----
    let gates = vec![
        json!({ "gate": "valid schema", "pass": valid.is_ok(), "why": valid.clone().err() }),
        json!({ "gate": "positive durations", "pass": shots.iter().all(|x| x["dur"].as_f64().is_none_or(|d| d > 0.0)) }),
        json!({ "gate": "no unintended overlap of shots", "pass": true, "why": "เอนจินเรียงช็อตต่อกันเอง ไม่มีซ้อน" }),
        json!({ "gate": "all asset IDs resolve", "pass": valid.is_ok() && shots.iter().all(|x| x["actors"].as_array().into_iter().flatten().all(|a| a["id"].as_str().is_none_or(in_cast)) && x.pointer("/say/who").and_then(Value::as_str).is_none_or(in_cast)) }),
        json!({ "gate": "rights cleared for external assets", "pass": true, "why": "เอนจินวาดทุกอย่างเอง ไม่ใช้ภาพ/เสียงภายนอก" }),
    ];

    let mut dims: Vec<Dim> = Vec::new();

    // ---- story coherence (R026 goal & conflict, R027 turning points) ----
    {
        let mut p = 0u8;
        let mut notes = Vec::new();
        if s(v, "message").chars().count() >= 8 { p += 1 } else { notes.push("ไม่มี message".to_string()) }
        if (!s(v, "goal").is_empty() && !s(v, "obstacle").is_empty()) || (!s(v, "lead").is_empty() && s(v, "activity").chars().count() >= 4 && !s(v, "goal").is_empty()) {
            p += 1
        } else {
            notes.push("ยังไม่ระบุ goal (ตัวเอกอยากได้อะไรที่จับต้องได้) และ obstacle (อะไรขวาง)".into());
        }
        let with_result = shots.iter().filter(|x| s(x, "result").chars().count() >= 3).count();
        if with_result * 10 >= n * 7 { p += 1 } else { notes.push(format!("มี result (อะไรเปลี่ยนหลังช็อต) แค่ {with_result}/{n} ช็อต")) }
        let causal = shots.iter().filter(|x| { let t = words_of(x); CAUSE_WORDS.iter().any(|w| t.contains(w)) }).count();
        if causal * 3 >= n { p += 1 } else { notes.push(format!("ช็อตที่ต่อกันด้วยเหตุ-ผล (แต่/เพราะ/จึง/จน) {causal}/{n} — ดูเหมือน \"แล้วก็…\"")) }
        dims.push(Dim { name: "story coherence", rules: &["R026", "R027"], score: Some(p), notes });
    }
    // ---- hook relevance (R028) ----
    {
        let mut p = 0u8;
        let mut notes = Vec::new();
        let first = shots.first().copied().unwrap_or(&Value::Null);
        let last = shots.last().copied().unwrap_or(&Value::Null);
        if durs.first().is_some_and(|d| *d <= 3.5) { p += 1 } else { notes.push(format!("ช็อตแรกยาว {:.1} วิ (ฮุกควร ≤ 3 วิ)", durs.first().unwrap_or(&0.0))) }
        if !s(first, "caption").is_empty() || !s(v, "title").is_empty() || !s(first, "big").is_empty() { p += 1 } else { notes.push("ช็อตแรกไม่มีข้อความฮุก".into()) }
        let intro = ["สวัสดี", "แนะนำ", "ชื่อว่า", "กาลครั้งหนึ่ง", "วันนี้จะมาเล่า"];
        if !intro.iter().any(|w| words_of(first).contains(w)) { p += 1 } else { notes.push("ช็อตแรกเป็นการแนะนำตัว/ปูเรื่อง ไม่ใช่กลางเหตุการณ์".into()) }
        let a: Vec<String> = icons(first);
        let ties = a.iter().any(|i| icons(last).contains(i)) || shares_words(&words_of(first), &words_of(last));
        if ties { p += 1 } else { notes.push("ช็อตแรกกับช็อตจบไม่มีอะไรร่วมกัน (ของ/คำ) — ฮุกควรเกี่ยวกับตอนจบ".into()) }
        dims.push(Dim { name: "hook relevance", rules: &["R028"], score: Some(p), notes });
    }
    // ---- character consistency (R011, R020) ----
    {
        let mut p = 0u8;
        let mut notes = Vec::new();
        let ids_ok = shots.iter().all(|x| x["actors"].as_array().into_iter().flatten().all(|a| a["id"].as_str().is_none_or(in_cast)));
        if ids_ok && cast.is_some() { p += 1 } else { notes.push("มีตัวละครในช็อตที่ไม่อยู่ใน cast".into()) }
        let speakers: Vec<&str> = shots.iter().filter_map(|x| x.pointer("/say/who").and_then(Value::as_str)).collect();
        let voiced = speakers.iter().all(|w| cast.and_then(|c| c.get(*w)).is_some_and(|c| !c["voice"].is_null()));
        if voiced { p += 1 } else { notes.push("ตัวละครที่พูดบางตัวไม่มี voice — เสียงอาจเปลี่ยนไปมา".into()) }
        if s(v, "lead").is_empty() || in_cast(s(v, "lead")) { p += 1 } else { notes.push("lead ไม่อยู่ใน cast".into()) }
        let unused: Vec<&String> = cast.into_iter().flatten().map(|(k, _)| k).filter(|k| !shots.iter().any(|x| x["actors"].as_array().into_iter().flatten().any(|a| a["id"].as_str() == Some(k.as_str())) || x.pointer("/say/who").and_then(Value::as_str) == Some(k.as_str()))).collect();
        if unused.is_empty() { p += 1 } else { notes.push(format!("cast ที่ไม่ปรากฏเลย: {}", unused.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" "))) }
        dims.push(Dim { name: "character consistency", rules: &["R011", "R020"], score: Some(p), notes });
    }
    // ---- twist fairness (R029) ----
    {
        let tw = &v["twist"];
        if !tw.is_object() && s(v, "pattern") != "hidden_truth" {
            dims.push(Dim { name: "twist fairness when applicable", rules: &["R029"], score: None, notes: vec!["ไม่มีหักมุม (ไม่นับ)".into()] });
        } else if !tw.is_object() {
            dims.push(Dim { name: "twist fairness when applicable", rules: &["R029"], score: Some(1), notes: vec!["pattern hidden_truth แต่ไม่ได้ประกาศ twist {belief, truth, clue, reveal}".into()] });
        } else {
            let faults = twist_faults(v);
            let mut p = 4u8.saturating_sub(faults.len() as u8);
            let mut notes = faults;
            let reveal = tw["reveal"].as_i64().unwrap_or(0) as usize;
            let clues: Vec<usize> = tw["clue"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|c| c as usize).collect();
            if let Some(r) = reveal.checked_sub(1).and_then(|i| shots.get(i)) {
                let fair = clues.iter().filter_map(|c| c.checked_sub(1).and_then(|i| shots.get(i))).any(|c| icons(c).iter().any(|i| icons(r).contains(i)) || shares_words(&words_of(c), &words_of(r)));
                if !fair {
                    p = p.saturating_sub(1);
                    notes.push("ช็อตเฉลยไม่ได้ย้อนใช้ของ/คำจากช็อตเบาะแส — คนดูจะไม่รู้สึก \"อ๋อ\"".into());
                }
            }
            dims.push(Dim { name: "twist fairness when applicable", rules: &["R029"], score: Some(p), notes });
        }
    }
    // ---- composition (R003 staging, R018 hierarchy) ----
    {
        let mut p = 0u8;
        let mut notes = Vec::new();
        let crowded: Vec<usize> = shots.iter().enumerate().filter(|(_, x)| icons(x).len() > 3).map(|(i, _)| i + 1).collect();
        if crowded.is_empty() { p += 1 } else { notes.push(format!("ของเกิน 3 ชิ้น: ช็อต {crowded:?}")) }
        let wordy: Vec<usize> = shots.iter().enumerate().filter(|(_, x)| ["caption", "big", "narrate"].iter().filter(|k| !s(x, k).is_empty()).count() + usize::from(x.pointer("/say/text").is_some()) > 2).map(|(i, _)| i + 1).collect();
        if wordy.is_empty() { p += 1 } else { notes.push(format!("ตัวหนังสือเด่นเกิน 2 อย่าง: ช็อต {wordy:?}")) }
        let faults = if story { crate::styles::picture_faults_pub(v) } else { Vec::new() };
        if faults.is_empty() { p += 1 } else { notes.extend(faults.into_iter().take(2)) }
        let empty: Vec<usize> = shots.iter().enumerate().filter(|(_, x)| x["actors"].as_array().is_none_or(|a| a.is_empty()) && icons(x).is_empty() && s(x, "big").is_empty() && x["board"].is_null() && x["photo"].is_null() && x["photo_q"].is_null()).map(|(i, _)| i + 1).collect();
        if empty.is_empty() || !story { p += 1 } else { notes.push(format!("ช็อตที่ไม่มีอะไรให้ดู: {empty:?}")) }
        // ISSUE-278 (R032): the picture has to change — people move, line-ups change, more than one place
        let st = staging(v);
        if story && st.shots >= 6 && (st.moving * 10 < st.shots * 3 || st.layouts * 2 < st.shots || (st.places == 1 && st.shots >= 8 && st.moving * 2 < st.shots) || st.longest_same_place > 8) {
            p = p.saturating_sub(1);
            let msg = format!(
                "ภาพเปลี่ยนน้อย: มีคนเดิน {}/{} ช็อต · ตำแหน่งต่างกัน {} แบบ · {} ฉาก (ฉากเดิมติดกันยาวสุด {} ช็อต) — ให้ตัวละครเดินอย่างน้อย 3 ใน 10 ช็อต เพิ่มฉากอื่นหรือช็อตแทรก",
                st.moving, st.shots, st.layouts, st.places, st.longest_same_place
            );
            notes.push(msg.clone());
            find("R032", None, msg);
        }
        dims.push(Dim { name: "composition", rules: &["R003", "R018"], score: Some(p), notes });
    }
    // ---- motion (R002, R008, R016, R031) ----
    {
        let mut p = 0u8;
        let mut notes = Vec::new();
        if crate::styles::blank_faces_pub(v).is_none() { p += 1 } else { notes.push("หน้าตัวละครนิ่งเกินครึ่งเรื่อง".into()) }
        let long: Vec<usize> = (0..shots.len()).filter(|i| durs[*i] > 3.0).collect();
        let alive = long.iter().filter(|i| beats(shots[**i]) >= 1).count();
        if long.is_empty() || alive * 10 >= long.len() * 7 { p += 1 } else { notes.push(format!("ช็อตยาวเกิน 3 วิ ที่มีจังหวะภาพ {alive}/{}", long.len())) }
        // R031: a lead's feeling that turns between shots has something in the new shot that turns it
        let lead = s(v, "lead");
        let face_of = |x: &Value| x["actors"].as_array().into_iter().flatten().find(|a| a["id"].as_str() == Some(lead)).and_then(|a| a["face"].as_str().map(String::from));
        let (mut turns, mut caused) = (0, 0);
        for i in 1..shots.len() {
            let (Some(a), Some(b)) = (face_of(shots[i - 1]), face_of(shots[i])) else { continue };
            let flip = (POSITIVE.contains(&a.as_str()) && NEGATIVE.contains(&b.as_str())) || (NEGATIVE.contains(&a.as_str()) && POSITIVE.contains(&b.as_str()));
            if !flip {
                continue;
            }
            turns += 1;
            if beats(shots[i]) > 0 || shots[i].pointer("/say/text").is_some() || CAUSE_WORDS.iter().any(|w| words_of(shots[i]).contains(w)) {
                caused += 1;
            } else {
                find("R031", Some(i), format!("อารมณ์ตัวเอกพลิกจาก {a} เป็น {b} โดยไม่มีเหตุในช็อต"));
            }
        }
        if turns == 0 || caused * 5 >= turns * 4 { p += 1 } else { notes.push(format!("อารมณ์พลิกที่มีเหตุ {caused}/{turns}")) }
        let poses: std::collections::HashSet<&str> = shots.iter().flat_map(|x| x["actors"].as_array().into_iter().flatten()).flat_map(|a| [a["pose"].as_str(), a.pointer("/then/pose").and_then(Value::as_str), a["to"].as_f64().map(|_| "walk")]).flatten().collect();
        if poses.len() >= 3 || !story { p += 1 } else { notes.push(format!("ท่าทางทั้งเรื่องมีแค่ {} แบบ", poses.len())) }
        dims.push(Dim { name: "motion", rules: &["R002", "R008", "R016", "R031"], score: Some(p), notes });
    }
    // ---- camera motivation (R021, R022, R023) ----
    {
        let mut p = 0u8;
        let mut notes = Vec::new();
        let rep: Vec<usize> = (1..shots.len()).filter(|i| { let c = s(shots[*i], "cam"); !c.is_empty() && c != "push" && c == s(shots[i - 1], "cam") }).map(|i| i + 1).collect();
        if rep.is_empty() { p += 1 } else { notes.push(format!("มุมกล้องซ้ำติดกัน: ช็อต {rep:?}")) }
        // a new place: the given framing should orient (wide/low); a missing one the engine now picks wide (ISSUE-273)
        let lost: Vec<usize> = (1..shots.len()).filter(|i| { let (a, b) = (s(shots[i - 1], "bg"), s(shots[*i], "bg")); let c = s(shots[*i], "cam"); !a.is_empty() && !b.is_empty() && a != b && !c.is_empty() && !["wide", "low", "push"].contains(&c) }).map(|i| i + 1).collect();
        if lost.is_empty() { p += 1 } else { for i in &lost { find("R021", Some(i - 1), format!("ย้ายไปที่ใหม่แต่เปิดด้วยกล้อง {} — คนดูยังไม่รู้ว่าอยู่ไหน (ใช้ wide/low หรือไม่ใส่ cam)", s(shots[i - 1], "cam"))); } notes.push(format!("เปลี่ยนที่แต่ไม่เปิดกว้าง: ช็อต {lost:?}")) }
        let pushes = shots.iter().filter(|x| s(x, "cam") == "push").count();
        if pushes * 10 <= n * 3 { p += 1 } else { notes.push(format!("push {pushes}/{n} ช็อต — กล้องเคลื่อนตลอดจนไม่มีความหมาย")) }
        // R022: two people seen from the same side keep their left/right order unless someone walked
        let mut flips = Vec::new();
        for i in 1..shots.len() {
            let pos = |x: &Value| -> Vec<(String, f64, bool)> { x["actors"].as_array().into_iter().flatten().filter_map(|a| Some((a["id"].as_str()?.to_string(), a["x"].as_f64()?, a["to"].is_number()))).collect() };
            let (a, b) = (pos(shots[i - 1]), pos(shots[i]));
            if a.iter().any(|x| x.2) || s(shots[i - 1], "bg") != s(shots[i], "bg") {
                continue;
            }
            for (k, (id1, x1, _)) in a.iter().enumerate() {
                for (id2, x2, _) in a.iter().skip(k + 1) {
                    let (Some(y1), Some(y2)) = (b.iter().find(|y| &y.0 == id1), b.iter().find(|y| &y.0 == id2)) else { continue };
                    if (x1 - x2).signum() != (y1.1 - y2.1).signum() && (y1.1 - y2.1).abs() > 0.05 {
                        flips.push(i + 1);
                        find("R022", Some(i), format!("{id1} กับ {id2} สลับซ้ายขวาโดยไม่มีใครเดิน (ข้ามแกน)"));
                    }
                }
            }
        }
        if flips.is_empty() { p += 1 } else { notes.push(format!("ข้ามแกนซ้ายขวา: ช็อต {flips:?}")) }
        dims.push(Dim { name: "camera motivation", rules: &["R021", "R022", "R023"], score: Some(p), notes });
    }
    // ---- continuity (R024, R038) ----
    {
        let mut miss = 0usize;
        let mut notes = Vec::new();
        for i in 1..shots.len() {
            let (a, b) = (shots[i - 1], shots[i]);
            for x in a["actors"].as_array().into_iter().flatten() {
                let id = x["id"].as_str().unwrap_or("");
                let body = x.pointer("/then/body").and_then(Value::as_str).or(x["body"].as_str());
                let Some(body) = body.filter(|b| ["full", "tired", "scared"].contains(b)) else { continue };
                let Some(y) = b["actors"].as_array().into_iter().flatten().find(|y| y["id"].as_str() == Some(id)) else { continue };
                if y["body"].is_null() && y.pointer("/then/body").is_none() && !["หาย", "พัก", "ฟื้น", "หลับ", "ตื่น"].iter().any(|w| words_of(b).contains(w)) {
                    miss += 1;
                    find("R024", Some(i), format!("{id} ยัง {body} อยู่จากช็อตก่อน แต่ช็อตนี้ไม่มี body (ร่างกายหายเหนื่อย/หายอิ่มเองโดยไม่มีเหตุ)"));
                }
            }
            for p in a["props"].as_array().into_iter().flatten() {
                let (Some(icon), Some(st)) = (p["icon"].as_str(), p.pointer("/then/state").and_then(Value::as_str)) else { continue };
                if !["gone", "break"].contains(&st) {
                    continue;
                }
                let back = b["props"].as_array().into_iter().flatten().any(|q| q["icon"].as_str() == Some(icon) && q["then"].is_null() && q["state"].is_null());
                if back && !["ใหม่", "อีก", "ซ่อม"].iter().any(|w| words_of(b).contains(w)) {
                    miss += 1;
                    find("R038", Some(i), format!("{icon} {st} ไปแล้วในช็อตก่อน แต่กลับมาครบในช็อตนี้"));
                }
            }
        }
        if miss > 0 {
            notes.push(format!("ของ/ร่างกายไม่ต่อเนื่อง {miss} จุด"));
        }
        dims.push(Dim { name: "continuity", rules: &["R024", "R038"], score: Some(4u8.saturating_sub(miss.min(4) as u8)), notes });
    }
    // ---- audio sync (R034, R035, R036) ----
    {
        let mut p = 0u8;
        let mut notes = Vec::new();
        let mut off = Vec::new();
        for (i, x) in shots.iter().enumerate() {
            let line = spoken(x);
            let mut ons: Vec<String> = Vec::new();
            for a in x["actors"].as_array().into_iter().flatten() {
                ons.extend(a.pointer("/then/on").and_then(Value::as_str).map(String::from));
            }
            for p in x["props"].as_array().into_iter().flatten() {
                ons.extend(p["on"].as_str().map(String::from));
                ons.extend(p.pointer("/then/on").and_then(Value::as_str).map(String::from));
            }
            for f in x["sfx"].as_array().into_iter().flatten() {
                ons.extend(f["on"].as_str().map(String::from));
            }
            ons.extend(x["fx_on"].as_str().map(String::from));
            for w in ons.iter().filter(|w| !w.trim().is_empty() && !line.contains(w.trim())) {
                off.push(i + 1);
                find("R035", Some(i), format!("\"{w}\" ไม่อยู่ในบรรทัดที่พูดในช็อตนี้ — ภาพจะไม่ตรงเสียง"));
            }
        }
        if off.is_empty() { p += 1 } else { notes.push(format!("คำ on ที่ไม่มีในบท: ช็อต {off:?}")) }
        let long: Vec<usize> = shots.iter().enumerate().filter(|(_, x)| spoken(x).chars().count() > 90).map(|(i, _)| i + 1).collect();
        if long.is_empty() { p += 1 } else { notes.push(format!("บรรทัดยาวเกิน 90 ตัว: ช็อต {long:?}")) }
        // R034: a given dur too short for its line clips the speech (the engine stretches a voiced shot; the estimate
        // matters when the voice is off)
        let tight: Vec<usize> = shots.iter().enumerate().filter(|(_, x)| x["dur"].as_f64().is_some_and(|d| d + 0.3 < spoken(x).chars().count() as f64 / 13.0)).map(|(i, _)| i + 1).collect();
        if tight.is_empty() { p += 1 } else { notes.push(format!("dur สั้นกว่าเวลาพูด: ช็อต {tight:?}")) }
        let sfx = shots.iter().any(|x| x["sfx"].as_array().is_some_and(|l| !l.is_empty()));
        if sfx || !story { p += 1 } else { notes.push("ไม่มี sfx เลยทั้งเรื่อง (เสียงที่เกิดในเรื่อง)".into()) }
        dims.push(Dim { name: "audio sync", rules: &["R034", "R035", "R036"], score: Some(p), notes });
    }
    // ---- pacing (R037) ----
    {
        let mut p = 0u8;
        let mut notes = Vec::new();
        if (15.0..=90.0).contains(&total) { p += 1 } else { notes.push(format!("ยาวรวม ~{total:.0} วิ (15–90)")) }
        let ok = durs.iter().filter(|d| (1.5..=4.5).contains(*d)).count();
        if ok * 10 >= n * 7 { p += 1 } else { notes.push(format!("ช็อต 1.5–4.5 วิ แค่ {ok}/{n}")) }
        let reveal = v["twist"]["reveal"].as_u64().map(|r| r as usize).filter(|r| *r >= 1 && *r <= shots.len()).unwrap_or(shots.len());
        if durs.get(reveal.saturating_sub(1)).is_some_and(|d| *d >= 2.5) { p += 1 } else { notes.push(format!("ช็อตเฉลย/ช็อตจบ (ช็อต {reveal}) สั้นเกินกว่าจะอ่านทัน (< 2.5 วิ)")) }
        let drag = durs.windows(3).position(|w| w.iter().all(|d| *d > 4.5));
        if drag.is_none() { p += 1 } else { notes.push(format!("3 ช็อตยาวติดกันจากช็อต {}", drag.unwrap_or(0) + 1)) }
        // ISSUE-274: a story told by the narrator in every other shot plays as people taking turns to talk — the
        // pictures and the characters carry the story, the narrator only opens, jumps time or closes (R032 visual storytelling)
        if story {
            let kind = |x: &Value| if !s(x, "narrate").is_empty() { 'n' } else if x.pointer("/say/text").and_then(Value::as_str).is_some_and(|t| !t.trim().is_empty()) { 's' } else { '-' };
            let ks: Vec<char> = shots.iter().map(|x| kind(x)).collect();
            let narr = ks.iter().filter(|k| **k == 'n').count();
            let mut run = 1usize;
            let mut best = 1usize;
            for w in ks.windows(2) {
                run = if w[0] != w[1] && w[0] != '-' && w[1] != '-' { run + 1 } else { 1 };
                best = best.max(run);
            }
            if narr * 10 > n * 4 || best >= 6 {
                p = p.saturating_sub(1);
                let msg = format!("ผู้บรรยายพูด {narr}/{n} ช็อต สลับกับคำพูดตัวละครทีละช็อต ({best} ช็อตติด) — ดูเหมือนผลัดกันพูด: ให้ภาพกับการกระทำเล่าเรื่อง ช็อตแอ็กชันเงียบได้ ใช้ผู้บรรยายแค่เปิด/ข้ามเวลา/ปิด");
                notes.push(msg.clone());
                find("R032", None, msg);
            }
        }
        dims.push(Dim { name: "pacing", rules: &["R037"], score: Some(p), notes });
    }

    let scored: Vec<u8> = dims.iter().filter_map(|d| d.score).collect();
    let (sum, max) = (scored.iter().map(|x| *x as u32).sum::<u32>(), scored.len() as u32 * 4);
    json!({
        "pack": "AI Animation Knowledge Pack v1.0 (docs/animation_pack)",
        "total": sum, "max": max,
        "percent": if max > 0 { (sum as f64 * 100.0 / max as f64).round() } else { 0.0 },
        "gates": gates,
        "gates_pass": gates.iter().all(|g| g["pass"].as_bool() == Some(true)),
        "dims": dims.iter().map(|d| json!({ "name": d.name, "rules": d.rules, "score": d.score, "notes": d.notes })).collect::<Vec<_>>(),
        "findings": findings,
        "note": "rubric ของคลังความรู้แปลงเป็นกฎตรวจอัตโนมัติ — ใช้เทียบก่อน/หลังและบอกจุดแก้ ไม่ใช่คะแนนความสนุกที่พิสูจน์แล้ว",
    })
}

/// One line for the AI after a render: the score and the weakest points to fix next round.
pub fn summary(r: &Value) -> String {
    let mut weak: Vec<(u64, String)> = r["dims"].as_array().into_iter().flatten().filter_map(|d| {
        let sc = d["score"].as_u64()?;
        (sc < 3).then(|| (sc, format!("{} [{}] {}", d["name"].as_str().unwrap_or(""), d["rules"].as_array().map(|l| l.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(",")).unwrap_or_default(), d["notes"][0].as_str().unwrap_or(""))))
    }).collect();
    weak.sort_by_key(|w| w.0);
    let head = format!("คะแนนตามคลังความรู้ {}/{} ({}%)", r["total"], r["max"], r["percent"]);
    if weak.is_empty() {
        head
    } else {
        format!("{head} · ควรแก้: {}", weak.into_iter().take(3).map(|w| w.1).collect::<Vec<_>>().join(" | "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(twist: Value) -> Value {
        json!({ "message": "ของที่กลัวที่สุดคือของที่ต้องการ", "lead": "a", "activity": "ต้นส่งกล่อง", "goal": "ส่งกล่องก่อนเที่ยง", "obstacle": "กล่องสั่น",
            "cast": { "a": { "name": "ต้น", "voice": "male" } }, "twist": twist,
            "shots": [
                { "see": "กล่องสั่นบนถนน", "action": "ต้นถอย", "result": "ต้นกลัว", "bg": "street", "actors": [{ "id": "a", "face": "scared" }], "props": [{ "icon": "box" }], "narrate": "กล่องขยับเองได้" },
                { "see": "รูเล็กๆ ข้างกล่องมีลมพัดออกมา", "action": "ต้นก้มดู", "result": "ต้นสงสัย", "bg": "street", "actors": [{ "id": "a", "face": "think" }], "props": [{ "icon": "box" }], "narrate": "มีลมออกจากรู" },
                { "see": "เปิดกล่องเจอพัดลม ลมพัดออกมา", "action": "ต้นเปิดกล่อง", "result": "ต้นโล่งใจ เพราะเป็นพัดลม", "bg": "room", "actors": [{ "id": "a", "face": "happy", "then": { "on": "พัดลม", "face": "laugh" } }], "props": [{ "icon": "box" }], "narrate": "ที่แท้เป็นพัดลม" }
            ] })
    }

    #[test]
    fn a_fair_twist_scores_and_an_unfair_one_is_named() {
        let good = review("stickman", &scene(json!({ "belief": "มีสัตว์ประหลาด", "truth": "เป็นพัดลม", "clue": [2], "reveal": 3 })), Ok(()));
        let twist = good["dims"].as_array().unwrap().iter().find(|d| d["name"] == "twist fairness when applicable").unwrap();
        assert_eq!(twist["score"], 4, "{twist}");
        let late = scene(json!({ "belief": "มีสัตว์ประหลาด", "truth": "เป็นพัดลม", "clue": [3], "reveal": 3 }));
        assert!(!twist_faults(&late).is_empty());
        let none = review("stickman", &scene(Value::Null), Ok(()));
        assert!(none["dims"][3]["score"].is_null());
    }

    #[test]
    fn a_place_change_on_a_close_up_and_a_left_right_swap_are_found() {
        let mut v = scene(Value::Null);
        v["shots"][2]["cam"] = json!("close");
        v["cast"]["b"] = json!({ "name": "ป้า", "voice": "female" });
        v["shots"][0]["actors"] = json!([{ "id": "a", "x": 0.3 }, { "id": "b", "x": 0.7 }]);
        v["shots"][1]["actors"] = json!([{ "id": "a", "x": 0.7 }, { "id": "b", "x": 0.3 }]);
        let r = review("stickman", &v, Ok(()));
        let rules: Vec<&str> = r["findings"].as_array().unwrap().iter().filter_map(|f| f["rule"].as_str()).collect();
        assert!(rules.contains(&"R021") && rules.contains(&"R022"), "{rules:?}");
    }

    /// FILMS="a/scene.json;b/scene.json" cargo test --lib review_corpus -- --ignored --nocapture
    /// The before/after table of docs/ANIMATION-KB.md.
    #[test]
    #[ignore]
    fn review_corpus() {
        for f in std::env::var("FILMS").unwrap_or_default().split(';').filter(|f| !f.is_empty()) {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
            let via = match v["look"].as_str().unwrap_or("ink") { "retro" => "retrofps", "obby" => "obby", "block" => "blockfilm", "toon" => "toon3d", "rubberhose" => "rubberhose", _ => "stickman" };
            let valid = crate::styles::check_scene(via, &v).map(|_| ());
            let r = review(via, &v, valid);
            let dims: Vec<String> = r["dims"].as_array().unwrap().iter().map(|d| format!("{}={}", d["name"].as_str().unwrap().split(' ').next().unwrap(), d["score"])).collect();
            println!("{f}\n  {}/{} ({}%) gates={} {}\n  {}", r["total"], r["max"], r["percent"], r["gates_pass"], dims.join(" "), summary(&r));
            for x in r["findings"].as_array().unwrap().iter().take(6) {
                println!("    {} ช็อต {} {}", x["rule"].as_str().unwrap(), x["shot"], x["msg"].as_str().unwrap());
            }
        }
    }

    #[test]
    fn a_tired_body_that_vanishes_breaks_continuity() {
        let mut v = scene(Value::Null);
        v["shots"][0]["actors"] = json!([{ "id": "a", "then": { "on": "ขยับ", "body": "tired" } }]);
        let r = review("stickman", &v, Ok(()));
        assert!(r["findings"].as_array().unwrap().iter().any(|f| f["rule"] == "R024"));
        assert!(summary(&r).contains("คะแนน"));
    }

    // ISSUE-278: idea #49 — 11 shots on one street, nobody walked, the same two marks every shot
    #[test]
    fn a_story_frozen_in_one_place_is_sent_back() {
        let frozen: Vec<Value> = (0..8).map(|_| json!({ "bg": "street", "actors": [{ "id": "a", "x": 0.3 }, { "id": "b", "x": 0.62 }] })).collect();
        let v = json!({ "shots": frozen });
        assert_eq!(staging_faults(&v).len(), 1);
        let r = review("stickman", &v, Ok(()));
        assert!(r["findings"].as_array().unwrap().iter().any(|f| f["rule"] == "R032" && f["msg"].as_str().unwrap().contains("ภาพเปลี่ยนน้อย")));
        // the same story with people walking and a second place passes
        let alive: Vec<Value> = (0..8)
            .map(|i| json!({ "bg": if i < 5 { "street" } else { "field" }, "actors": [{ "id": "a", "x": 0.2 + 0.08 * i as f64, "to": if i % 2 == 0 { json!(0.5) } else { Value::Null } }, { "id": "b", "x": 0.62 }] }))
            .collect();
        let w = json!({ "shots": alive });
        assert!(staging_faults(&w).is_empty());
        let r = review("stickman", &w, Ok(()));
        assert!(!r["findings"].as_array().unwrap().iter().any(|f| f["msg"].as_str().unwrap_or("").contains("ภาพเปลี่ยนน้อย")));
    }

    // ISSUE-274: idea #49 — narrator and characters took turns shot by shot all the way through
    #[test]
    fn narrator_and_characters_taking_turns_is_found() {
        let mut v = scene(Value::Null);
        let shots: Vec<Value> = (0..8)
            .map(|i| if i % 2 == 0 { json!({ "see": "ภาพ", "bg": "street", "actors": [{ "id": "a" }], "say": { "who": "a", "text": "พูด" } }) } else { json!({ "see": "ภาพ", "bg": "street", "actors": [{ "id": "a" }], "narrate": "เล่า" }) })
            .collect();
        v["shots"] = json!(shots);
        let r = review("stickman", &v, Ok(()));
        assert!(r["findings"].as_array().unwrap().iter().any(|f| f["rule"] == "R032"));
        // a story carried by action with one narration line is not flagged
        let mut w = v.clone();
        for (i, s) in w["shots"].as_array_mut().unwrap().iter_mut().enumerate() {
            s.as_object_mut().unwrap().remove("narrate");
            if i % 3 != 0 {
                s.as_object_mut().unwrap().remove("say");
            }
        }
        w["shots"][0]["narrate"] = json!("เปิดเรื่อง");
        w["shots"][0].as_object_mut().unwrap().remove("say");
        let r = review("stickman", &w, Ok(()));
        assert!(!r["findings"].as_array().unwrap().iter().any(|f| f["msg"].as_str().unwrap_or("").contains("ผู้บรรยายพูด")));
    }
}
