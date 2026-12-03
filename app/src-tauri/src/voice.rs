//! Thai voice-over for the films (ISSUE-222). Every spoken line goes through the owner's own Python + edge-tts
//! (`pip install edge-tts`, free, needs the internet: the text goes to Microsoft's read-aloud service), with word
//! timings, so the shots stretch to fit the voice, the bubbles type along with it and the narration lights up word by
//! word. The app ships only a small runner script (`anim/voice.py`); edge-tts stays an outside tool.
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

type R<T> = Result<T, String>;

pub const FEMALE: &str = "th-TH-PremwadeeNeural";
pub const MALE: &str = "th-TH-NiwatNeural";
const RUNNER: &str = include_str!("anim/voice.py");
const SR: u32 = 44100;
/// The voice starts this long after the cut (the bubble starts typing then too).
/// ISSUE-260: the cut lands in the pause just before the first word (was 0.2 s)
pub const LEAD: f64 = 0.12;

fn hidden(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let _ = c;
}

/// The Python that has edge-tts, or what to install.
pub fn ready() -> R<PathBuf> {
    for exe in ["python", "py", "python3"] {
        let mut c = Command::new(exe);
        c.args(["-c", "import edge_tts,sys;print(sys.executable)"]).stdin(Stdio::null()).stderr(Stdio::null());
        hidden(&mut c);
        if let Ok(o) = c.output() {
            let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if o.status.success() && !p.is_empty() {
                return Ok(PathBuf::from(p));
            }
        }
    }
    Err("ยังไม่มีเสียงพากย์ — ติดตั้ง Python แล้วรัน pip install edge-tts (ฟรี)".into())
}

/// What the settings show (looked up at most once a minute: it starts Python).
pub fn status() -> Value {
    static LAST: std::sync::Mutex<Option<(Instant, Value)>> = std::sync::Mutex::new(None);
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = g.as_ref() {
        if at.elapsed() < Duration::from_secs(60) {
            return v.clone();
        }
    }
    let v = match ready() {
        Ok(p) => json!({ "ready": true, "python": p }),
        Err(e) => json!({ "ready": false, "why": e }),
    };
    *g = Some((Instant::now(), v.clone()));
    v
}

/// The voice a setting asks for: "off", a voice name, or empty (the woman's voice).
pub fn first_voice(setting: &str) -> Option<&str> {
    match setting.trim() {
        "off" => None,
        "" | "female" => Some(FEMALE),
        "male" => Some(MALE),
        v => Some(v),
    }
}

/// One spoken line: which shot, what was spoken ("say" | "narrate" | "caption"), the text, and the voice it is said in.
pub struct Line {
    pub shot: usize,
    pub kind: &'static str,
    pub text: String,
    pub voice: String,
    /// edge-tts pitch ("+0Hz"): two people of the same sex still sound apart
    pub pitch: String,
    /// edge-tts speed ("+8%"): a child talks a little quicker
    pub rate: String,
    /// edge-tts loudness ("+0%"): an angry villain is louder, a shy one softer (ISSUE-243)
    pub volume: String,
    /// ISSUE-245: the size of the voice (1.0 as it is; .9 a bigger, deeper person; 1.12 a smaller one): the pitch and
    /// the formants move together (ffmpeg asetrate + atempo, same length), so two people on one base voice sound like
    /// two different people and not one person a little higher
    pub timbre: f64,
    /// who says it (the cast key, or "narrator"): when the service drops a voice for all of one person's lines, that
    /// person moves to the other voice as a whole (ISSUE-234)
    pub who: String,
}

/// How fast lines are read.
pub const RATE: &str = "+8%";
/// A child's voice (ISSUE-233): the woman's voice raised and quicker — a cub or a kid no longer speaks as a grown man.
const CHILD_PITCHES: [&str; 3] = ["+38Hz", "+26Hz", "+50Hz"];
const CHILD_RATE: &str = "+16%";

/// A child or a young animal: `"age": "child"` (or `"voice": "child"`, `"child": true`) in the cast, else a word in the
/// name (ลูกหมา, เด็กชาย, หนูน้อย, cub …).
fn is_child(cast: &Value) -> bool {
    let given = format!("{} {}", cast["age"].as_str().unwrap_or(""), cast["voice"].as_str().unwrap_or("")).to_lowercase();
    if cast["child"].as_bool() == Some(true) || ["child", "kid", "young", "baby", "cub", "pup", "เด็ก", "ลูก"].iter().any(|w| given.contains(w)) {
        return true;
    }
    let name = cast["name"].as_str().unwrap_or("").to_lowercase();
    ["ลูก", "เด็ก", "หนูน้อย", "ทารก", "cub", "pup", "kid", "baby"].iter().any(|w| name.contains(w))
}

/// ISSUE-243: how a character sounds and how a line feels, as changes of (pitch Hz, speed %, loudness %), from the
/// research on the voice of emotion (Banse & Scherer 1996; Juslin & Laukka 2003: joy and fear raise the pitch and the
/// speed, anger raises the loudness, sadness and tiredness lower all three) and of dominance (a lower voice sounds more
/// threatening: Puts et al. 2006). edge-tts's Thai voices have no acted styles, so this is done with pitch, rate, volume.
/// The role is `"role"` in the cast: villain hero boaster wise shy funny (or Thai: ตัวร้าย ตัวโกง พระเอก ขี้อวด …).
fn role_of(cast: &Value) -> &'static str {
    let r = format!("{} {}", cast["role"].as_str().unwrap_or(""), cast["tone"].as_str().unwrap_or("")).to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| r.contains(w));
    if has(&["villain", "ตัวร้าย", "ตัวโกง", "วายร้าย", "bad"]) {
        "villain"
    } else if has(&["boast", "ขี้อวด", "อวด", "brag", "cocky"]) {
        "boaster"
    } else if has(&["wise", "elder", "ผู้ใหญ่", "แก่", "ผู้เฒ่า", "ฤๅษี", "old"]) {
        "wise"
    } else if has(&["shy", "ขี้อาย", "timid", "ขี้กลัว"]) {
        "shy"
    } else if has(&["funny", "ตัวตลก", "comic", "ขี้เล่น"]) {
        "funny"
    } else if has(&["hero", "พระเอก", "นางเอก", "ตัวดี", "good", "calm", "ใจดี"]) {
        "hero"
    } else {
        ""
    }
}

fn role_tone(cast: &Value) -> (i32, i32, i32) {
    match role_of(cast) {
        "villain" => (-24, -8, 10),
        "boaster" => (14, 14, 8),
        "wise" => (-16, -14, 0),
        "shy" => (10, -8, -20),
        "funny" => (22, 10, 5),
        "hero" => (-4, -4, 0),
        _ => (0, 0, 0),
    }
}

/// ISSUE-245: the size of a character's voice by their role: the big, slow, sure ones deeper, the quick, cocky, small
/// ones lighter (Puts et al. 2006: a lower, bigger voice sounds dominant and older).
fn role_timbre(cast: &Value) -> f64 {
    match role_of(cast) {
        "villain" => 0.86,
        "wise" => 0.87,
        "hero" => 0.9,
        "boaster" => 1.12,
        "funny" => 1.14,
        "shy" => 1.1,
        _ => 1.0,
    }
}

/// How the line feels, from the speaker's face in that shot.
fn feel_tone(face: &str) -> (i32, i32, i32) {
    match face {
        "happy" | "love" => (14, 8, 5),
        "laugh" => (18, 10, 8),
        "shock" | "scared" => (24, 14, 5),
        "angry" => (-6, 8, 18),
        "sad" | "cry" => (-16, -16, -12),
        "tired" => (-12, -18, -15),
        "smug" => (-8, -6, 0),
        "think" => (0, -10, -5),
        _ => (0, 0, 0),
    }
}

/// "+8%" + 6 = "+14%" (and "Hz" the same way)
fn shift(base: &str, by: i32, unit: &str) -> String {
    let n: i32 = base.trim_end_matches(unit).trim_start_matches('+').parse().unwrap_or(0);
    format!("{:+}{unit}", n + by)
}

/// Pitches handed out to people who share a base voice (the first one keeps it as it is).
const PITCHES: [&str; 5] = ["+0Hz", "-14Hz", "+14Hz", "-26Hz", "+26Hz"];
/// ISSUE-270 (owner's rule for the free voices, Niwat and Premwadee): the narrator keeps one voice for the whole film;
/// each character takes whichever voice fits them, but never sounds like the narrator nor like another character.
/// On one base voice two people stay this far apart in pitch and in voice size.
const VOICE_GAP_HZ: i32 = 20;
const TIMBRE_GAP: f64 = 0.1;
/// Pitch offsets tried, in order, for someone sharing a base voice.
const SPREAD: [i32; 9] = [0, -14, 14, -26, 26, -38, 38, -50, 50];

/// The sex a person in the cast speaks with: `"voice": "male" | "female"` (or ชาย/หญิง) in the cast, else a word in
/// their name that says so (พ่อ, ป้า, เจ้าหญิง …), else unknown.
fn sex_of(cast: &Value) -> Option<&'static str> {
    let given = format!("{} {}", cast["voice"].as_str().unwrap_or(""), cast["gender"].as_str().unwrap_or("")).to_lowercase();
    let given = given.trim();
    if given.contains("female") || given.contains("หญิง") || given.contains("woman") || given.contains("girl") {
        return Some(FEMALE);
    }
    if given.contains("male") || given.contains("ชาย") || given.contains("man") || given.contains("boy") {
        return Some(MALE);
    }
    let name = cast["name"].as_str().unwrap_or("");
    const SHE: [&str; 13] = ["แม่", "ป้า", "ยาย", "ย่า", "นาง", "สาว", "หญิง", "ราชินี", "คุณนาย", "เจ๊", "ภรรยา", "เมีย", "ยัย"];
    const HE: [&str; 11] = ["พ่อ", "ลุง", "ปู่", "นาย", "ชาย", "ราชา", "เจ้าชาย", "สามี", "หนุ่ม", "เฮีย", "ไอ้"];
    // her words first: "คุณนาย" is a woman though it holds "นาย"
    if SHE.iter().any(|w| name.contains(w)) {
        return Some(FEMALE);
    }
    if HE.iter().any(|w| name.contains(w)) {
        return Some(MALE);
    }
    None
}

/// The lines a scene speaks, one per shot: what someone says, else the narration, else the hook on the first shot.
/// Each person keeps ONE voice for the whole film (ISSUE-230): their sex from the cast (else the voice the narrator is
/// not using, then turns), and a pitch of their own when two people share a base voice — the narrator keeps the plain
/// first voice. `who` may be the cast key or the person's name; both are the same person.
pub fn lines(scene: &Value, first: &str) -> Vec<Line> {
    let cast = &scene["cast"];
    let shots = scene["shots"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    let has_narrator = shots.iter().any(|s| {
        s["say"]["text"].as_str().map_or(true, |t| t.trim().is_empty())
            && ["speak", "narrate"].iter().any(|k| s[*k].as_str().is_some_and(|t| !t.trim().is_empty()))
    });
    // ISSUE-245: the storyteller is not one of the characters: when every character who speaks has the narrator's
    // voice (the rabbit and the turtle both men, the narrator a man too), the narrator takes the other voice
    let first = {
        let other = if first == MALE { FEMALE } else { MALE };
        let find = |w: &str| -> Value {
            let w = w.trim();
            cast.get(w)
                .or_else(|| cast.as_object().and_then(|m| m.values().find(|c| c["name"].as_str().is_some_and(|n| n.trim() == w))))
                .cloned()
                .unwrap_or(Value::Null)
        };
        let speakers: Vec<Value> = shots
            .iter()
            .filter(|s| s["say"]["text"].as_str().is_some_and(|t| !t.trim().is_empty()))
            .filter_map(|s| s["say"]["who"].as_str().map(find))
            .collect();
        let theirs = |c: &Value| if is_child(c) { Some(FEMALE) } else { sex_of(c) };
        if has_narrator && (first == MALE || first == FEMALE) && !speakers.is_empty() && speakers.iter().all(|c| theirs(c) == Some(first)) {
            other
        } else {
            first
        }
    };
    let second = if first == MALE { FEMALE } else { MALE };
    // who → the cast key, so "a" and "เถ้า" are one person
    let key_of = |who: &str| -> String {
        let who = who.trim();
        if cast.get(who).is_some() {
            return who.to_string();
        }
        cast.as_object()
            .and_then(|m| m.iter().find(|(_, c)| c["name"].as_str().is_some_and(|n| n.trim() == who)).map(|(k, _)| k.clone()))
            .unwrap_or_else(|| who.to_string())
    };
    // how many people already use each base voice (the narrator takes the plain first voice)
    let mut used: Vec<(String, usize)> = vec![(first.to_string(), usize::from(has_narrator)), (second.to_string(), 0)];
    let mut people: Vec<(String, (String, String, String, f64))> = Vec::new();
    let mut unknown = 0usize;
    let mut children = 0usize;
    let mut heard: Vec<(String, i32)> = Vec::new();
    let mut person = |key: &str| -> (String, String, String, f64) {
        if let Some((_, v)) = people.iter().find(|(k, _)| k == key) {
            return v.clone();
        }
        if is_child(&cast[key]) {
            let v = (FEMALE.to_string(), CHILD_PITCHES[children % CHILD_PITCHES.len()].to_string(), CHILD_RATE.to_string(), 1.0);
            children += 1;
            people.push((key.to_string(), v.clone()));
            return v;
        }
        let voice = sex_of(&cast[key]).map(str::to_string).unwrap_or_else(|| {
            // nobody said: the voice the narrator does not use first, then take turns
            let v = if (unknown % 2 == 0) == has_narrator { second } else { first };
            unknown += 1;
            v.to_string()
        });
        let slot = used.iter_mut().find(|(v, _)| *v == voice).map(|(_, n)| {
            *n += 1;
            *n - 1
        });
        // ISSUE-270: no two people sound alike — on the same base voice, a person's own pitch (with their role) stays
        // at least VOICE_GAP_HZ from everyone else's, the narrator counting at +0 Hz on the narrator's voice
        let (rp, _, _) = role_tone(&cast[key]);
        let cap = |hz: i32| if has_narrator && voice != first { if voice == MALE { hz.min(8) } else if voice == FEMALE { hz.max(-8) } else { hz } } else { hz };
        let mut others: Vec<i32> = heard.iter().filter(|(v, _)| *v == voice).map(|(_, p)| *p).collect();
        if has_narrator && voice == first {
            others.push(0);
        }
        let start = slot.unwrap_or(0);
        let offset = (0..SPREAD.len())
            .map(|i| SPREAD[(start + i) % SPREAD.len()])
            .find(|o| others.iter().all(|p| (cap(o + rp) - p).abs() >= VOICE_GAP_HZ))
            .unwrap_or(SPREAD[start % SPREAD.len()]);
        heard.push((voice.clone(), cap(offset + rp)));
        let pitch = format!("{offset:+}Hz");
        // a voice size of their own: by role, and never too close to someone else on the same base voice (the
        // narrator counts, at 1.0)
        let mut timbre = role_timbre(&cast[key]);
        // ISSUE-261: a character on the other voice from the narrator is never pushed toward the narrator (a man made
        // lighter next to a woman storyteller sounded like her: the rabbit and the narrator ran together)
        let away = |t: f64| if !has_narrator || voice == first { t } else if voice == MALE { t.min(1.0) } else if voice == FEMALE { t.max(1.0) } else { t };
        timbre = away(timbre);
        let mut near: Vec<f64> = people.iter().filter(|(_, p)| p.0 == voice).map(|(_, p)| p.3).collect();
        if has_narrator && voice == first {
            near.push(1.0);
        }
        // ISSUE-270: the size nearest the role's that is TIMBRE_GAP from everyone on this base voice (in hundredths,
        // 0.80–1.20, never toward the narrator); before, two nudges could undo each other and leave two the same size
        let want = (timbre * 100.0).round() as i32;
        let gap = (TIMBRE_GAP * 100.0).round() as i32;
        let near: Vec<i32> = near.iter().map(|n| (n * 100.0).round() as i32).collect();
        if let Some(c) = (80..=120)
            .filter(|c| (away(*c as f64 / 100.0) - *c as f64 / 100.0).abs() < 1e-9)
            .filter(|c| near.iter().all(|n| (c - n).abs() >= gap))
            .min_by_key(|c| ((c - want).abs(), *c))
        {
            timbre = c as f64 / 100.0;
        }
        let timbre = away(timbre);
        let v = (voice, pitch, RATE.to_string(), (timbre * 100.0).round() / 100.0);
        people.push((key.to_string(), v.clone()));
        v
    };
    let mut out = Vec::new();
    for (i, s) in shots.iter().enumerate() {
        let say = s["say"]["text"].as_str().map(str::trim).filter(|t| !t.is_empty());
        let speak = s["speak"].as_str().map(str::trim).filter(|t| !t.is_empty());
        let plain = (first.to_string(), PITCHES[0].to_string(), RATE.to_string(), 1.0);
        let speaker = s["say"]["who"].as_str().filter(|_| say.is_some() && speak.is_none()).map(|w| key_of(w)).unwrap_or_else(|| "narrator".into());
        let (kind, text, (voice, mut pitch, mut rate, timbre)) = if let Some(t) = speak {
            // a line written for the voice (Top 5: "อันดับ 3 … …"); the narration on screen lights up with it
            (if s["narrate"].as_str().is_some_and(|n| !n.trim().is_empty()) { "narrate" } else { "caption" }, t.to_string(), plain)
        } else if let Some(t) = say {
            ("say", t.to_string(), person(&key_of(s["say"]["who"].as_str().unwrap_or(""))))
        } else if let Some(t) = s["narrate"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
            ("narrate", t.to_string(), plain)
        } else if let Some(t) = s["caption"].as_str().map(str::trim).filter(|t| !t.is_empty() && i == 0) {
            ("caption", t.to_string(), plain)
        } else {
            continue;
        };
        // the character's own voice and how this line feels (ISSUE-243); the narrator stays steady
        let mut volume = 0;
        if kind == "say" {
            let key = key_of(s["say"]["who"].as_str().unwrap_or(""));
            let face = s["actors"].as_array().into_iter().flatten().find(|a| a["id"].as_str().map(|id| key_of(id)) == Some(key.clone())).and_then(|a| a["face"].as_str()).unwrap_or("");
            let (rp, rr, rv) = role_tone(&cast[key.as_str()]);
            let (fp, fr, fv) = feel_tone(face);
            let bang = if text.contains('!') { 4 } else { 0 };
            pitch = shift(&pitch, rp + fp, "Hz");
            // ISSUE-261: the same for the feeling of a line: a man next to a woman narrator goes up at most a little
            if has_narrator && voice != first && !is_child(&cast[key.as_str()]) {
                let hz: i32 = pitch.trim_end_matches("Hz").parse().unwrap_or(0);
                let capped = if voice == MALE { hz.min(8) } else if voice == FEMALE { hz.max(-8) } else { hz };
                pitch = format!("{capped:+}Hz");
            }
            rate = shift(&rate, rr + fr + bang, "%");
            volume = (rv + fv).clamp(-40, 40);
        }
        out.push(Line { shot: i, kind, text: speakable(&text), voice, pitch, rate, volume: format!("{volume:+}%"), who: speaker, timbre });
    }
    out.retain(|l| !l.text.is_empty());
    out
}

/// Text a voice can read: no emoji or pictures, "฿" read as baht.
fn speakable(t: &str) -> String {
    let mut s = String::new();
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            // "฿50" is said "50 บาท"
            '฿' => {
                let mut n = String::new();
                while let Some(d) = it.peek().copied().filter(|d| d.is_ascii_digit() || *d == ',' || *d == '.') {
                    n.push(d);
                    it.next();
                }
                s.push_str(&format!(" {n} บาท "));
            }
            c if (c as u32) >= 0x1F000 || ('\u{2600}'..='\u{27BF}').contains(&c) => {}
            c => s.push(c),
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub struct Spoken {
    pub shot: usize,
    pub kind: &'static str,
    pub samples: Vec<i16>,
    pub words: Vec<(f64, f64, String)>,
}

impl Spoken {
    pub fn dur(&self) -> f64 {
        self.samples.len() as f64 / SR as f64
    }
    pub fn json(&self) -> Value {
        json!({ "of": self.kind, "dur": (self.dur() * 1000.0).round() / 1000.0, "words": self.words.iter().map(|(t, d, w)| json!([t, d, w])).collect::<Vec<_>>(), "env": envelope(&self.samples) })
    }
}

/// Speak every line; lines the service would not say are left out (the film still works without them).
pub fn speak(python: &Path, ff: &Path, work: &Path, lines: &[Line]) -> R<Vec<Spoken>> {
    if lines.is_empty() {
        return Ok(vec![]);
    }
    let stamp = crate::db::now();
    let runner = work.join(format!(".voice-{stamp}.py"));
    let jobf = work.join(format!(".voice-{stamp}.json"));
    std::fs::write(&runner, RUNNER).map_err(|e| e.to_string())?;
    let items: Vec<Value> = lines
        .iter()
        .enumerate()
        // only the person's own voice: a line the service will not say stays silent (its words still show) rather
        // than switching the person to the other sex mid-film (ISSUE-230)
        .map(|(k, l)| {
            let alt = if l.voice == FEMALE { MALE } else if l.voice == MALE { FEMALE } else { "" };
            json!({ "text": l.text, "voices": [l.voice], "alt": alt, "who": l.who, "pitch": l.pitch, "rate": l.rate, "volume": l.volume, "out": work.join(format!(".voice-{stamp}-{k}.mp3")) })
        })
        .collect();
    // ISSUE-271: the runner never moves anyone as a whole onto the storyteller's voice
    let narrator_voice = lines.iter().find(|l| l.who == "narrator").map(|l| l.voice.as_str()).unwrap_or("");
    std::fs::write(&jobf, json!({ "rate": RATE, "narrator_voice": narrator_voice, "items": items }).to_string()).map_err(|e| e.to_string())?;
    let r = (|| -> R<Vec<Spoken>> {
        let mut c = Command::new(python);
        c.arg(&runner).arg(&jobf).env("PYTHONIOENCODING", "utf-8").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        hidden(&mut c);
        let mut child = c.spawn().map_err(|e| format!("เปิด Python ไม่ได้: {e}"))?;
        let mut so = child.stdout.take().ok_or("no stdout")?;
        let mut se = child.stderr.take().ok_or("no stderr")?;
        let reader = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = so.read_to_end(&mut b);
            b
        });
        let ereader = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = se.read_to_end(&mut b);
            b
        });
        // up to ~30 s a line with retries; the service usually answers in 1–3 s
        // (ISSUE-239: pauses between tries and a second voice for lines the first will not say)
        let deadline = Instant::now() + Duration::from_secs(90 + 60 * lines.len() as u64);
        loop {
            if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                break;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                return Err("บริการเสียงพากย์ไม่ตอบ (เน็ตช้าหรือหลุด)".into());
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        let out = reader.join().unwrap_or_default();
        let err = ereader.join().unwrap_or_default();
        let v: Value = serde_json::from_slice(&out).map_err(|_| {
            let e = String::from_utf8_lossy(&err);
            format!("เสียงพากย์ไม่สำเร็จ: {}", e.lines().last().unwrap_or("").chars().take(200).collect::<String>())
        })?;
        let mut got = Vec::new();
        let mut first_err = String::new();
        for (Line { shot, kind, voice, timbre, who, .. }, r) in lines.iter().zip(v.as_array().cloned().unwrap_or_default()) {
            let Some(words) = r["words"].as_array() else {
                if first_err.is_empty() {
                    first_err = r["error"].as_str().unwrap_or("").to_string();
                }
                continue;
            };
            let mp3 = PathBuf::from(r["out"].as_str().unwrap_or(""));
            // ISSUE-245: the service sometimes moves a person to the other voice (ISSUE-239); the storyteller moved
            // onto the characters' voice gets a deeper size of its own so it still is not one of them
            let moved = r["voice"].as_str().is_some_and(|u| !u.is_empty() && u != voice);
            let t = if moved && who == "narrator" && (*timbre - 1.0).abs() < 0.01 { 0.8 } else { *timbre };
            let samples = decode(ff, &mp3, t)?;
            let words = words.iter().filter_map(|w| Some((w[0].as_f64()?, w[1].as_f64()?, w[2].as_str()?.to_string()))).collect();
            let (samples, words) = tidy(samples, words);
            got.push(Spoken { shot: *shot, kind, samples, words });
        }
        if got.is_empty() {
            return Err(format!("บริการเสียงพากย์ไม่ส่งเสียงกลับ {first_err}").trim().to_string());
        }
        Ok(got)
    })();
    let _ = std::fs::remove_file(&runner);
    let _ = std::fs::remove_file(&jobf);
    for k in 0..lines.len() {
        let _ = std::fs::remove_file(work.join(format!(".voice-{stamp}-{k}.mp3")));
    }
    r
}

/// ISSUE-260: a line without dead air: the silence before the first word and after the last is cut to a breath, and a
/// pause inside the line longer than 0.25 s is cut to 0.15 s. Cuts are made only where it is quiet (10 ms windows well
/// under the loudest), never inside a word; the word times move with the sound.
pub fn tidy(samples: Vec<i16>, words: Vec<(f64, f64, String)>) -> (Vec<i16>, Vec<(f64, f64, String)>) {
    let win = SR as usize / 100;
    let n = samples.len() / win;
    if n < 10 {
        return (samples, words);
    }
    let rms: Vec<f64> = (0..n).map(|k| (samples[k * win..(k + 1) * win].iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / win as f64).sqrt()).collect();
    let peak = rms.iter().cloned().fold(0.0, f64::max);
    if peak <= 0.0 {
        return (samples, words);
    }
    let quiet = |k: usize| rms[k] < peak * 0.03;
    let Some(first) = (0..n).find(|&k| !quiet(k)) else { return (samples, words) };
    let last = (0..n).rev().find(|&k| !quiet(k)).unwrap_or(n - 1);
    // the parts kept, in windows: [from, to)
    let mut keep: Vec<(usize, usize)> = Vec::new();
    let mut from = first.saturating_sub(3);
    let mut k = first;
    while k <= last {
        if quiet(k) {
            let mut j = k;
            while j <= last && quiet(j) {
                j += 1;
            }
            if j - k > 25 {
                keep.push((from, k + 7));
                from = j - 8;
            }
            k = j;
        } else {
            k += 1;
        }
    }
    keep.push((from, (last + 9).min(n)));
    // the whole tail window when the kept part reaches the end
    let to_sample = |w: usize| if w >= n { samples.len() } else { w * win };
    let mut out = Vec::with_capacity(samples.len());
    let mut map: Vec<(f64, f64, f64)> = Vec::new(); // (source from, source to, where it lands) in seconds
    for (a, b) in &keep {
        let (sa, sb) = (a * win, to_sample(*b));
        map.push((sa as f64 / SR as f64, sb as f64 / SR as f64, out.len() as f64 / SR as f64));
        let start = out.len();
        out.extend_from_slice(&samples[sa..sb]);
        // a 3 ms fade on both sides of every join
        let f = (SR as usize * 3 / 1000).min((sb - sa) / 2);
        for i in 0..f {
            let g = i as f64 / f as f64;
            out[start + i] = (out[start + i] as f64 * g) as i16;
            let e = out.len() - 1 - i;
            out[e] = (out[e] as f64 * g) as i16;
        }
    }
    let at = |t: f64| -> f64 {
        for (a, b, d) in &map {
            if t < *a {
                return *d;
            }
            if t <= *b {
                return d + (t - a);
            }
        }
        out.len() as f64 / SR as f64
    };
    let words = words.into_iter().map(|(t, d, w)| { let s = at(t); (s, (at(t + d) - s).max(0.0), w) }).collect();
    (out, words)
}

/// ISSUE-260: how loud the voice is, 12 times a second (0..1, against the line's own loud parts) — the mouth opens with it.
pub fn envelope(samples: &[i16]) -> Vec<f64> {
    let step = SR as usize / 12;
    let v: Vec<f64> = samples.chunks(step).map(|c| (c.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / c.len().max(1) as f64).sqrt()).collect();
    let mut sorted = v.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let top = sorted.get(sorted.len() * 95 / 100).copied().unwrap_or(0.0).max(1.0);
    v.iter().map(|x| ((x / top).min(1.0) * 100.0).round() / 100.0).collect()
}

/// An mp3 as 44.1 kHz mono samples, its voice made bigger or smaller by `timbre` (same length, so the word timings hold).
fn decode(ff: &Path, mp3: &Path, timbre: f64) -> R<Vec<i16>> {
    let mut c = Command::new(ff);
    c.args(["-v", "error", "-i"]).arg(mp3);
    if (timbre - 1.0).abs() > 0.005 {
        c.args(["-af", &format!("aresample={SR},asetrate={},aresample={SR},atempo={:.4}", (SR as f64 * timbre).round(), 1.0 / timbre)]);
    }
    c.args(["-ac", "1", "-ar", &SR.to_string(), "-f", "s16le", "-"]).stdin(Stdio::null()).stderr(Stdio::null());
    hidden(&mut c);
    let o = c.output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err("อ่านไฟล์เสียงพากย์ไม่ได้".into());
    }
    Ok(o.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

/// Lay a line over the sound track: the music and effects dip ~9 dB while the voice talks.
pub fn mix(bed: &mut [i16], voice: &[i16], at: f64) {
    let sr = SR as f64;
    let start = (at * sr) as isize;
    let end = start + voice.len() as isize;
    let ramp = 0.15 * sr;
    let (from, to) = ((start as f64 - ramp) as isize, (end as f64 + ramp * 1.5) as isize);
    for i in from.max(0)..to.min(bed.len() as isize) {
        let d = if i < start { (start - i) as f64 / ramp } else if i > end { (i - end) as f64 / (ramp * 1.5) } else { 0.0 };
        let g = 0.35 + 0.65 * d.clamp(0.0, 1.0);
        let k = i as usize;
        let mut v = bed[k] as f64 * g;
        if i >= start && i < end {
            v += voice[(i - start) as usize] as f64 * 0.95;
        }
        bed[k] = v.clamp(-32767.0, 32767.0) as i16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_person_keeps_a_voice_and_narration_is_spoken() {
        let scene = json!({ "shots": [
            { "caption": "เงินหายไปไหน 😱" },
            { "say": { "who": "a", "text": "เงินเดือนออกแล้ว!" } },
            { "say": { "who": "b", "text": "เหลือเท่าไหร่" } },
            { "say": { "who": "a", "text": "เหลือ ฿50" } },
            { "narrate": "จดรายจ่ายทุกวัน" },
            { "caption": "ไม่พูดตรงนี้" },
        ]});
        let l = lines(&scene, FEMALE);
        assert_eq!(l.len(), 5);
        assert_eq!((l[0].kind, l[0].text.as_str()), ("caption", "เงินหายไปไหน"));
        // a narrator speaks (female): the first unknown person gets the other voice, the next one turns back
        assert_eq!(l[1].voice, MALE);
        assert_eq!(l[2].voice, FEMALE);
        assert_ne!(l[2].pitch, "+0Hz", "sounds apart from the narrator");
        assert_eq!((l[3].voice.as_str(), l[3].pitch.as_str()), (l[1].voice.as_str(), l[1].pitch.as_str()));
        assert_eq!(l[3].text, "เหลือ 50 บาท");
        assert_eq!((l[4].kind, l[4].voice.as_str(), l[4].pitch.as_str()), ("narrate", FEMALE, "+0Hz"));
        assert_eq!(first_voice("off"), None);
        assert_eq!(first_voice(""), Some(FEMALE));
    }

    /// ISSUE-230: the grey wolf (male) spoke in a woman's voice, his friend in a man's — one person, one voice.
    #[test]
    fn a_person_keeps_one_voice_by_their_sex() {
        let scene = json!({ "cast": {
                "a": { "name": "เถ้า", "species": "wolf", "voice": "male" },
                "b": { "name": "หมอก", "species": "wolf", "voice": "male" },
                "c": { "name": "แม่หมาป่า", "species": "wolf" },
            }, "shots": [
            { "say": { "who": "a", "text": "ทางออกปิดแล้ว" } },
            { "say": { "who": "เถ้า", "text": "ตามข้ามา" } },
            { "say": { "who": "b", "text": "พ่อ รอด้วย" } },
            { "say": { "who": "c", "text": "ระวังขานะ" } },
            { "narrate": "เรื่องนี้สอนให้รู้ว่า…" },
        ]});
        let l = lines(&scene, FEMALE);
        // the cast key and the name are the same wolf: same voice, same pitch
        assert_eq!((l[0].voice.as_str(), l[0].pitch.as_str()), (MALE, "+0Hz"));
        assert_eq!((l[1].voice.as_str(), l[1].pitch.as_str()), (MALE, "+0Hz"));
        // a second man sounds apart, the mother is a woman by her name and apart from the narrator
        assert_eq!(l[2].voice, MALE);
        assert_ne!(l[2].pitch, l[0].pitch);
        assert_eq!(l[3].voice, FEMALE);
        assert_ne!(l[3].pitch, "+0Hz");
        assert_eq!((l[4].voice.as_str(), l[4].pitch.as_str()), (FEMALE, "+0Hz"));
        assert_eq!(sex_of(&json!({ "name": "เจ้าหญิง" })), Some(FEMALE));
        assert_eq!(sex_of(&json!({ "name": "คุณนายแดง" })), Some(FEMALE));
        assert_eq!(sex_of(&json!({ "name": "ลุงสม" })), Some(MALE));
        assert_eq!(sex_of(&json!({ "name": "ต้น" })), None);
    }

    /// ISSUE-233: จิ๋ว, a wolf cub, spoke in a grown man's voice.
    #[test]
    fn a_child_sounds_like_a_child() {
        let scene = json!({ "cast": {
                "a": { "name": "เถ้า", "voice": "male" },
                "b": { "name": "จิ๋ว", "voice": "male", "age": "child" },
                "c": { "name": "ลูกเต่า" },
            }, "shots": [
            { "say": { "who": "a", "text": "ตามข้ามา" } },
            { "say": { "who": "b", "text": "รอด้วย" } },
            { "say": { "who": "c", "text": "ช้าๆ ก็ถึง" } },
            { "say": { "who": "จิ๋ว", "text": "ทางนี้!" } },
        ]});
        let l = lines(&scene, FEMALE);
        assert_eq!((l[0].voice.as_str(), l[0].rate.as_str()), (MALE, RATE));
        assert_eq!(l[1].voice, FEMALE);
        assert!(l[1].pitch.starts_with('+') && l[1].pitch != "+0Hz" && l[1].rate != RATE, "high and quick");
        assert!(l[2].pitch != l[1].pitch, "two children sound apart");
        // the same child; "!" only makes the line a little quicker (ISSUE-243)
        assert_eq!((l[3].pitch.as_str(), l[3].rate.clone()), (l[1].pitch.as_str(), shift(&l[1].rate, 4, "%")));
    }

    #[test]
    fn a_villain_sounds_like_one_and_a_line_sounds_like_its_feeling() {
        // ISSUE-243: the owner could not tell the good one from the bad one by their voices
        let scene = json!({ "cast": {
                "w": { "name": "หมาป่า", "voice": "male", "role": "villain" },
                "g": { "name": "แพะ", "voice": "male", "role": "hero" },
            }, "shots": [
            { "say": { "who": "w", "text": "ข้าจะกินเจ้า" }, "actors": [{ "id": "w", "face": "angry" }] },
            { "say": { "who": "g", "text": "เรามาตกลงกันดีๆ" }, "actors": [{ "id": "g", "face": "normal" }] },
            { "say": { "who": "g", "text": "ไม่นะ" }, "actors": [{ "id": "g", "face": "sad" }] },
            { "narrate": "แล้วฝนก็ตก" },
        ]});
        let l = lines(&scene, FEMALE);
        let hz = |s: &str| s.trim_end_matches("Hz").parse::<i32>().unwrap();
        let pc = |s: &str| s.trim_end_matches('%').parse::<i32>().unwrap();
        assert!(hz(&l[0].pitch) < hz(&l[1].pitch), "the villain is lower: {} vs {}", l[0].pitch, l[1].pitch);
        assert!(pc(&l[0].volume) > 15, "an angry villain is loud: {}", l[0].volume);
        assert!(pc(&l[2].rate) < pc(&l[1].rate) && hz(&l[2].pitch) < hz(&l[1].pitch), "sad is slower and lower");
        assert_eq!((l[3].pitch.as_str(), l[3].volume.as_str()), ("+0Hz", "+0%"), "the narrator stays steady");
    }

    /// Who speaks each line of a scene file in which voice: `SCENE=path cargo test --lib voices_of_scene -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn voices_of_scene() {
        let Ok(path) = std::env::var("SCENE") else { return };
        let scene: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for l in lines(&scene, first_voice("").unwrap()) {
            println!("shot {} {:8} {:10} {} {} t{} | {}", l.shot, l.kind, l.who, l.voice, l.pitch, l.timbre, l.text.chars().take(30).collect::<String>());
        }
    }

    /// ISSUE-245: the rabbit, the turtle and the storyteller all spoke as one man; only the rabbit sounded different.
    #[test]
    fn the_storyteller_is_not_one_of_the_characters() {
        let scene = json!({ "cast": {
                "r": { "name": "กระต่าย", "voice": "male", "role": "boaster" },
                "t": { "name": "เต่า", "voice": "male", "role": "hero" },
            }, "shots": [
            { "narrate": "กาลครั้งหนึ่ง" },
            { "say": { "who": "r", "text": "แข่งกันไหม" } },
            { "say": { "who": "เต่า", "text": "ได้สิ" } },
        ]});
        let l = lines(&scene, MALE);
        assert_eq!(l[0].voice, FEMALE, "every character is a man, so the narrator is a woman");
        assert_eq!((l[1].voice.as_str(), l[2].voice.as_str()), (MALE, MALE));
        // ISSUE-261: the two men still differ in size, but neither is pushed up toward the woman telling the story
        assert!(l[2].timbre < l[1].timbre && l[1].timbre <= 1.0, "the turtle bigger than the rabbit, the rabbit no lighter than a man: {} {}", l[1].timbre, l[2].timbre);
        for x in &l[1..] {
            let hz: i32 = x.pitch.trim_end_matches("Hz").parse().unwrap();
            assert!(hz <= 8, "a man's line stays in a man's range: {}", x.pitch);
        }
        assert_eq!(l[0].timbre, 1.0);
        // a woman among the characters: the narrator keeps the voice asked for, and whoever shares it is a size apart
        let mixed = json!({ "cast": { "a": { "name": "แม่", "voice": "female" }, "b": { "name": "ลุง", "voice": "male" } },
            "shots": [{ "narrate": "เช้าวันหนึ่ง" }, { "say": { "who": "a", "text": "ไปไหน" } }, { "say": { "who": "b", "text": "ไปนา" } }] });
        let m = lines(&mixed, MALE);
        assert_eq!(m[0].voice, MALE);
        assert!((m[2].timbre - 1.0).abs() >= 0.08, "the man shares the narrator's voice but not its size: {}", m[2].timbre);
    }

    /// ISSUE-270: with only two free voices, the narrator keeps one and no character sounds like the narrator or like
    /// another character (pitch with role ≥ 20 Hz apart, or a different base voice; size ≥ 0.1 apart).
    #[test]
    fn no_two_voices_sound_alike() {
        let casts = [
            json!({ "r": { "name": "กระต่าย", "voice": "male", "role": "boaster" }, "t": { "name": "เต่า", "voice": "male", "role": "hero" }, "f": { "name": "จิ้งจอก", "voice": "male" } }),
            json!({ "a": { "name": "แม่", "voice": "female", "role": "hero" }, "b": { "name": "ป้า", "voice": "female" }, "c": { "name": "ลุง", "voice": "male" } }),
            json!({ "a": { "name": "พี่", "voice": "male" }, "b": { "name": "น้อง", "voice": "male" } }),
        ];
        for (n, cast) in casts.iter().enumerate() {
            let mut shots = vec![json!({ "narrate": "กาลครั้งหนึ่ง" })];
            for k in cast.as_object().unwrap().keys() {
                shots.push(json!({ "say": { "who": k, "text": "ไปกันเถอะ" } }));
            }
            for first in [MALE, FEMALE] {
                let l = lines(&json!({ "cast": cast, "shots": shots }), first);
                let hz = |x: &Line| x.pitch.trim_end_matches("Hz").parse::<i32>().unwrap();
                for (i, a) in l.iter().enumerate() {
                    for b in &l[i + 1..] {
                        if a.voice != b.voice || a.who == b.who {
                            continue;
                        }
                        assert!((hz(a) - hz(b)).abs() >= VOICE_GAP_HZ, "cast {n}: {} and {} share {} at {} / {}", a.who, b.who, a.voice, a.pitch, b.pitch);
                        assert!((a.timbre - b.timbre).abs() >= TIMBRE_GAP - 1e-9, "cast {n}: {} and {} same size {} / {}", a.who, b.who, a.timbre, b.timbre);
                    }
                }
                assert!(l.iter().filter(|x| x.who == "narrator").all(|x| x.voice == l[0].voice), "one narrator voice");
            }
        }
    }

    #[test]
    fn the_music_dips_under_the_voice() {
        let mut bed = vec![10000i16; SR as usize * 3];
        mix(&mut bed, &vec![1000i16; SR as usize], 1.0);
        assert_eq!(bed[100], 10000);
        assert!((bed[SR as usize + 100] - (3500 + 950)).abs() < 5);
        assert_eq!(bed[bed.len() - 1], 10000);
    }

    /// ISSUE-260: dead air before, after and inside a line is cut to a breath; the word times move with the sound.
    #[test]
    fn a_line_loses_its_dead_air_and_its_words_keep_their_place() {
        let sr = SR as usize;
        let tone = |sec: f64| (0..(sec * sr as f64) as usize).map(|i| ((i as f64 * 0.06).sin() * 12000.0) as i16).collect::<Vec<_>>();
        let mut s = vec![0i16; sr / 2];
        s.extend(tone(0.5));
        s.extend(vec![0i16; sr]);
        s.extend(tone(0.5));
        s.extend(vec![0i16; sr / 2]);
        let words = vec![(0.5, 0.5, "หนึ่ง".to_string()), (2.0, 0.5, "สอง".to_string())];
        let (out, w) = tidy(s, words);
        let len = out.len() as f64 / sr as f64;
        assert!(len > 1.1 && len < 1.35, "0.5 + 0.15 + 0.5 and two short breaths: {len}");
        assert!(w[0].0 < 0.05, "the first word starts right away: {}", w[0].0);
        assert!((w[1].0 - w[0].0 - 0.65).abs() < 0.03, "the pause is 0.15 s: {}", w[1].0 - w[0].0);
        assert!((w[1].1 - 0.5).abs() < 0.02);
        let env = envelope(&out);
        assert_eq!(env.len(), (out.len() as f64 / (sr as f64 / 12.0)).ceil() as usize);
        assert!(env.iter().any(|v| *v > 0.9) && env.iter().any(|v| *v < 0.2), "loud words and a quiet pause");
    }
}
