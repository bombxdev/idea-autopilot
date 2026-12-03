//! Sounds of the story world for the films (ISSUE-232): a bed of ambience for each shot's place and time (wind on the
//! snow, the river, birds by day and crickets by night, drips in a cave…) and story sounds at the moment they happen
//! (a wolf's howl, an avalanche, thunder, steps in the snow, a heartbeat…). Everything is made here from noise and
//! tones, so nothing is downloaded and there is no licence to worry about. A shot asks for sounds with `"sfx"`
//! (a name, a list of names, or `{"sound": "howl", "at": 1.2}`); words in its text add the obvious ones too.
use serde_json::Value;
use std::f64::consts::PI;

const SR: f64 = 44100.0;

/// The story sounds the films know, with the words that call each one (Thai and English).
pub const SOUNDS: [(&str, &[&str]); 27] = [
    ("howl", &["หอน", "howl"]),
    ("growl", &["คำราม", "ขู่คำราม", "growl", "roar"]),
    ("bark", &["เห่า", "bark"]),
    ("rumble", &["ถล่ม", "แผ่นดินไหว", "หิมะไหล", "หินร่วง", "avalanche", "rockslide", "earthquake"]),
    ("thunder", &["ฟ้าร้อง", "ฟ้าผ่า", "thunder"]),
    ("rain", &["ฝนตก", "สายฝน", "พายุฝน", "rain"]),
    ("gust", &["ลมแรง", "ลมพัด", "พายุ", "ลมกระโชก", "ลมเย็น", "storm", "gust"]),
    ("snap", &["เชือกขาด", "สะพานขาด", "กิ่งหัก", "หักดัง", "น้ำแข็งแตก", "แตกร้าว", "snap", "crack"]),
    ("splash", &["ตกน้ำ", "ลงน้ำ", "น้ำกระเซ็น", "splash"]),
    ("steps", &["ฝีเท้า", "ย่ำ", "รอยเท้า", "เดินตาม", "footstep"]),
    ("heartbeat", &["หัวใจเต้น", "ใจเต้น", "ใจสั่น", "heartbeat"]),
    ("knock", &["เคาะ", "knock"]),
    ("bell", &["ระฆัง", "กระดิ่ง", "bell"]),
    ("phone", &["โทรศัพท์ดัง", "โทรเข้า", "เสียงโทรศัพท์", "phone rings"]),
    ("horn", &["บีบแตร", "แตรรถ", "horn"]),
    ("birds", &["นกร้อง", "เสียงนก", "birdsong"]),
    ("fire", &["กองไฟ", "ไฟลุก", "campfire"]),
    ("drip", &["น้ำหยด", "หยดน้ำ", "drip"]),
    ("door", &["ปิดประตู", "ประตูปิด", "กระแทกประตู", "door slam"]),
    ("whimper", &["ครางหงิง", "ร้องหงิง", "สะอื้น", "whimper"]),
    // ISSUE-243: the sounds a fable's narrator used to SAY ("ปรี๊ด! ฟึ่บ! กรุบ กรุบ ครอก ฟี้") — now heard as sounds
    ("whistle", &["นกหวีด", "ปรี๊ด", "เป่าหวีด", "whistle"]),
    ("whoosh", &["ฟึ่บ", "ฟึ้บ", "พุ่งออก", "วิ่งพรวด", "หายวับ", "whoosh"]),
    ("crunch", &["กรุบ", "แทะ", "เคี้ยว", "งับ", "crunch"]),
    ("clink", &["กริ๊ง", "กริ้ง", "หยอด", "clink"]),
    ("snore", &["ครอก", "คร่อก", "กรน", "หลับปุ๋ย", "snore"]),
    ("burp", &["เรอ", "burp"]),
    ("pant", &["หอบ", "แฮ่ก", "pant"]),
];

/// A small steady random number generator for noise.
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f64 / u32::MAX as f64) * 2.0 - 1.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() + 1.0) / 2.0
    }
}

/// A resonant band-pass (RBJ biquad) for shaping noise.
struct Band {
    b0: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}
impl Band {
    fn new(f: f64, q: f64) -> Band {
        let mut b = Band { b0: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 };
        b.tune(f, q);
        b
    }
    fn tune(&mut self, f: f64, q: f64) {
        let w = 2.0 * PI * f.clamp(20.0, SR / 2.2) / SR;
        let al = w.sin() / (2.0 * q);
        let a0 = 1.0 + al;
        self.b0 = al / a0;
        self.b2 = -al / a0;
        self.a1 = -2.0 * w.cos() / a0;
        self.a2 = (1.0 - al) / a0;
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

fn len(sec: f64) -> usize {
    (sec * SR) as usize
}

/// Fade in and out so nothing clicks.
fn edges(v: &mut [f64], a: f64, r: f64) {
    let n = v.len();
    for (i, x) in v.iter_mut().enumerate() {
        let t = i as f64 / SR;
        let left = (n - i) as f64 / SR;
        *x *= (t / a.max(1e-3)).min(1.0) * (left / r.max(1e-3)).min(1.0);
    }
}

/// Echoes, for a cave or a wide valley.
fn echo(v: &mut Vec<f64>, taps: &[(f64, f64)]) {
    let extra = taps.iter().map(|(d, _)| len(*d)).max().unwrap_or(0);
    let dry = v.clone();
    v.resize(dry.len() + extra, 0.0);
    for (d, g) in taps {
        let k = len(*d);
        for (i, x) in dry.iter().enumerate() {
            v[i + k] += x * g;
        }
    }
}

/// One story sound, as samples in -1..1.
pub fn sound(name: &str, seed: u32) -> Vec<f64> {
    let mut r = Rng(0x2545_F491 ^ seed.wrapping_mul(2_654_435_761) | 1);
    match name {
        // a wolf: rises, holds with a slow waver, falls away — echoing over the hills
        "howl" => {
            let n = len(2.8);
            let base = 360.0 + 60.0 * r.unit();
            let mut ph = 0.0;
            let mut breath = Band::new(base * 2.0, 6.0);
            let mut v: Vec<f64> = (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    let glide = if t < 0.7 { base + (base * 0.7) * (t / 0.7).powf(0.6) } else if t < 2.0 { base * 1.7 } else { base * 1.7 - base * 0.6 * ((t - 2.0) / 0.8) };
                    let f = glide + 9.0 * (2.0 * PI * 5.2 * t).sin();
                    ph += 2.0 * PI * f / SR;
                    let tone = ph.sin() + 0.32 * (2.0 * ph).sin() + 0.12 * (3.0 * ph).sin();
                    breath.tune(f * 2.0, 6.0);
                    (tone * 0.55 + breath.run(r.next()) * 0.5) * 0.8
                })
                .collect();
            edges(&mut v, 0.3, 0.7);
            echo(&mut v, &[(0.23, 0.32), (0.51, 0.18), (0.83, 0.09)]);
            v
        }
        "whimper" => {
            let n = len(1.1);
            let mut ph = 0.0;
            let mut v: Vec<f64> = (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    let k = t % 0.36;
                    let f = 900.0 - 350.0 * (k / 0.36) + 25.0 * (2.0 * PI * 9.0 * t).sin();
                    ph += 2.0 * PI * f / SR;
                    (ph.sin() + 0.2 * (2.0 * ph).sin()) * (PI * k / 0.36).sin().powi(2) * 0.45
                })
                .collect();
            edges(&mut v, 0.02, 0.1);
            v
        }
        "growl" => {
            let n = len(1.2);
            let mut lp = 0.0;
            let mut ph = 0.0;
            let mut v: Vec<f64> = (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    ph += 2.0 * PI * (85.0 + 10.0 * (2.0 * PI * 3.0 * t).sin()) / SR;
                    lp += 0.08 * (r.next() - lp);
                    let am = 0.6 + 0.4 * (2.0 * PI * 24.0 * t).sin();
                    ((ph.sin() + 0.5 * (2.0 * ph).sin() + 0.3 * (3.0 * ph).sin()) * 0.5 + lp * 2.5) * am * 0.6
                })
                .collect();
            edges(&mut v, 0.15, 0.3);
            v
        }
        "bark" => {
            let mut v = vec![0.0; len(0.75)];
            for start in [0.0, 0.34] {
                let mut ph = 0.0;
                let mut b = Band::new(1100.0, 2.0);
                for i in 0..len(0.17) {
                    let t = i as f64 / SR;
                    ph += 2.0 * PI * (520.0 - 900.0 * t) / SR;
                    let x = ((ph.sin() + 0.5 * (2.0 * ph).sin()) * 0.5 + b.run(r.next()) * 0.8) * (-14.0 * t).exp() * (t / 0.01).min(1.0);
                    v[len(start) + i] += x * 0.8;
                }
            }
            v
        }
        // a heavy slide of snow or rock: low roar that builds, then crunches away
        "rumble" => {
            let n = len(3.2);
            let (mut brown, mut lp) = (0.0, 0.0);
            let mut crunch = Band::new(700.0, 1.2);
            let mut v: Vec<f64> = (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    brown = (brown + r.next() * 0.04) * 0.998;
                    lp += 0.02 * (brown - lp);
                    let env = (t / 0.5).min(1.0) * (-(t - 0.5).max(0.0) * 0.9).exp();
                    let grit = crunch.run(r.next()) * if r.unit() < 0.004 { 6.0 } else { 0.6 };
                    (lp * 1.5 + grit * 0.2) * env
                })
                .collect();
            edges(&mut v, 0.05, 0.6);
            v
        }
        "thunder" => {
            let n = len(3.5);
            let (mut brown, mut lp) = (0.0, 0.0);
            let mut v: Vec<f64> = (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    brown = (brown + r.next() * 0.05) * 0.997;
                    lp += 0.03 * (brown - lp);
                    let crack = r.next() * (-30.0 * t).exp() * 0.9;
                    crack * 0.6 + lp * 2.0 * (-(t * 0.9)).exp() * (0.7 + 0.3 * (2.0 * PI * 2.3 * t).sin())
                })
                .collect();
            edges(&mut v, 0.005, 0.8);
            v
        }
        "rain" => {
            let n = len(3.0);
            let mut b = Band::new(5000.0, 0.7);
            let mut v: Vec<f64> = (0..n).map(|_| b.run(r.next()) * 0.35 + if r.unit() < 0.0015 { r.next() * 0.5 } else { 0.0 }).collect();
            edges(&mut v, 0.4, 0.8);
            v
        }
        "gust" => {
            let n = len(3.0);
            let mut b = Band::new(500.0, 1.5);
            let mut v: Vec<f64> = (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    let s = (PI * t / 3.0).sin();
                    b.tune(300.0 + 700.0 * s * s, 1.5);
                    b.run(r.next()) * s * 1.1
                })
                .collect();
            edges(&mut v, 0.1, 0.3);
            v
        }
        // a rope or branch giving way: a sharp crack with a little fray after it
        "snap" => {
            let n = len(0.5);
            let mut b = Band::new(2400.0, 1.0);
            (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    let x = r.next();
                    x * (-90.0 * t).exp() * 0.9 + b.run(x) * (-12.0 * t).exp() * if r.unit() < 0.02 { 2.5 } else { 0.4 }
                })
                .collect()
        }
        "splash" => {
            let n = len(0.9);
            let mut b = Band::new(1500.0, 0.8);
            let mut v: Vec<f64> = (0..n).map(|i| b.run(r.next()) * (-6.0 * (i as f64 / SR)).exp() * 1.3).collect();
            edges(&mut v, 0.01, 0.2);
            v
        }
        // four steps crunching in snow
        "steps" => {
            let mut v = vec![0.0; len(2.0)];
            let mut b = Band::new(1800.0, 1.1);
            for k in 0..4 {
                let at = len(0.1 + 0.46 * k as f64 + 0.04 * r.unit());
                for i in 0..len(0.16) {
                    let t = i as f64 / SR;
                    let grain = if r.unit() < 0.25 { 1.0 } else { 0.25 };
                    v[at + i] += b.run(r.next()) * grain * (t / 0.015).min(1.0) * (-22.0 * t).exp() * 3.0;
                }
            }
            v
        }
        // a referee's whistle: a high trill, short then long
        "whistle" => {
            let n = len(0.9);
            let mut ph = 0.0;
            let mut b = Band::new(3000.0, 3.0);
            (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    let on = if t < 0.16 { 1.0 } else if t < 0.24 { 0.0 } else { 1.0 };
                    let f = 2900.0 + 120.0 * (2.0 * PI * 32.0 * t).sin();
                    ph += 2.0 * PI * f / SR;
                    let env = (t / 0.01).min(1.0) * if t > 0.75 { ((0.9 - t) / 0.15).max(0.0) } else { 1.0 };
                    (ph.sin() * 0.5 + b.run(r.next()) * 0.25) * on * env * (0.75 + 0.25 * (2.0 * PI * 32.0 * t).sin())
                })
                .collect()
        }
        // something dashes past: noise that sweeps up and away
        "whoosh" => {
            let n = len(0.6);
            let mut b = Band::new(400.0, 1.4);
            (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    b.tune(400.0 + 2600.0 * (t / 0.6), 1.4);
                    b.run(r.next()) * (PI * t / 0.6).sin().powf(1.5) * 2.4
                })
                .collect()
        }
        // nibbling: little crisp bites
        "crunch" => {
            let mut v = vec![0.0; len(1.4)];
            let mut b = Band::new(3200.0, 1.2);
            for k in 0..6 {
                let at = len(0.05 + 0.21 * k as f64 + 0.03 * r.unit());
                for i in 0..len(0.09) {
                    let t = i as f64 / SR;
                    let crackle = if r.unit() < 0.35 { 1.0 } else { 0.3 };
                    v[at + i] += b.run(r.next()) * crackle * (-40.0 * t).exp() * 2.6;
                }
            }
            v
        }
        // a pebble into a glass jar
        "clink" => {
            let n = len(0.9);
            (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    let hit = |t: f64| if t < 0.0 { 0.0 } else { [(1900.0, 1.0), (4650.0, 0.45), (7300.0, 0.2)].iter().map(|(f, g)| (2.0 * PI * f * t).sin() * g * (-9.0 * t).exp()).sum::<f64>() };
                    (hit(t) + hit(t - 0.13) * 0.4) * 0.45
                })
                .collect()
        }
        // a snore: a rattly breath in, a whistly breath out
        "snore" => {
            let n = len(2.2);
            let mut lo = Band::new(140.0, 2.0);
            let mut hi = Band::new(1500.0, 3.0);
            (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    if t < 1.1 {
                        let flutter = 0.6 + 0.4 * (2.0 * PI * 28.0 * t).sin();
                        lo.run(r.next()) * flutter * (PI * t / 1.1).sin() * 3.2
                    } else {
                        let u = t - 1.1;
                        hi.run(r.next()) * (PI * u / 1.1).sin() * 0.9
                    }
                })
                .collect()
        }
        "burp" => {
            let n = len(0.5);
            let mut ph = 0.0;
            let mut b = Band::new(300.0, 2.0);
            (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    let f = 120.0 - 40.0 * t + 12.0 * (2.0 * PI * 22.0 * t).sin();
                    ph += 2.0 * PI * f / SR;
                    let tone = (ph.sin() + 0.5 * (2.0 * ph).sin() + 0.3 * (3.0 * ph).sin()) * 0.5;
                    (tone + b.run(r.next()) * 0.6) * (t / 0.03).min(1.0) * ((0.5 - t) / 0.15).clamp(0.0, 1.0) * 0.9
                })
                .collect()
        }
        // out of breath: quick breaths in and out
        "pant" => {
            let mut v = vec![0.0; len(1.6)];
            let mut b = Band::new(900.0, 1.5);
            for k in 0..5 {
                let at = len(0.32 * k as f64);
                let l = len(0.2);
                for i in 0..l {
                    let t = i as f64 / SR;
                    v[at + i] += b.run(r.next()) * (PI * t / 0.2).sin() * if k % 2 == 0 { 1.4 } else { 0.9 };
                }
            }
            v
        }
        "heartbeat" => {
            let mut v = vec![0.0; len(2.7)];
            for k in 0..3 {
                for (off, g) in [(0.0, 1.0), (0.22, 0.7)] {
                    let at = len(0.85 * k as f64 + off);
                    for i in 0..len(0.2) {
                        let t = i as f64 / SR;
                        v[at + i] += (2.0 * PI * 55.0 * t).sin() * (-25.0 * t).exp() * g * 0.9;
                    }
                }
            }
            v
        }
        "knock" => {
            let mut v = vec![0.0; len(1.0)];
            let mut b = Band::new(260.0, 4.0);
            for k in 0..3 {
                let at = len(0.22 * k as f64);
                for i in 0..len(0.12) {
                    let t = i as f64 / SR;
                    v[at + i] += b.run(r.next() * (-60.0 * t).exp()) * 12.0;
                }
            }
            v
        }
        "bell" => {
            let n = len(2.5);
            (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    [(1.0, 1.0), (2.76, 0.5), (5.4, 0.25), (8.93, 0.12)].iter().map(|(m, g)| (2.0 * PI * 520.0 * m * t).sin() * g * (-(1.2 + m * 0.6) * t).exp()).sum::<f64>() * 0.4
                })
                .collect()
        }
        "phone" => {
            let n = len(2.0);
            (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    let on = (t % 1.0) < 0.8;
                    if on { ((2.0 * PI * 440.0 * t).sin() + (2.0 * PI * 480.0 * t).sin()) * 0.22 * (0.5 + 0.5 * (2.0 * PI * 20.0 * t).sin().signum()) } else { 0.0 }
                })
                .collect()
        }
        "horn" => {
            let n = len(0.6);
            let mut v: Vec<f64> = (0..n)
                .map(|i| {
                    let t = i as f64 / SR;
                    ((2.0 * PI * 400.0 * t).sin().signum() * 0.5 + (2.0 * PI * 500.0 * t).sin().signum() * 0.5) * 0.18
                })
                .collect();
            edges(&mut v, 0.02, 0.05);
            v
        }
        "birds" => birds(&mut r, 2.5, 1.0),
        "fire" => {
            let n = len(3.0);
            let mut lp = 0.0;
            let mut v: Vec<f64> = (0..n)
                .map(|_| {
                    lp += 0.05 * (r.next() - lp);
                    lp * 1.2 + if r.unit() < 0.0009 { r.next() * 0.8 } else { 0.0 }
                })
                .collect();
            edges(&mut v, 0.3, 0.5);
            v
        }
        "drip" => {
            let mut v = vec![0.0; len(0.3)];
            for (i, x) in v.iter_mut().enumerate() {
                let t = i as f64 / SR;
                *x = (2.0 * PI * (1100.0 * t + 9000.0 * t * t)).sin() * (-60.0 * t).exp() * 0.6;
            }
            echo(&mut v, &[(0.18, 0.4), (0.37, 0.2)]);
            v
        }
        "door" => {
            let n = len(0.6);
            let mut b = Band::new(150.0, 2.0);
            (0..n).map(|i| b.run(r.next() * (-40.0 * (i as f64 / SR)).exp()) * 12.0).collect()
        }
        _ => vec![],
    }
}

fn birds(r: &mut Rng, sec: f64, busy: f64) -> Vec<f64> {
    let mut v = vec![0.0; len(sec)];
    let mut at = 0.1;
    while at < sec - 0.4 {
        let f0 = 2600.0 + 1400.0 * r.unit();
        let notes = 2 + (r.unit() * 3.0) as usize;
        for k in 0..notes {
            let s = len(at + 0.11 * k as f64);
            for i in 0..len(0.07) {
                let t = i as f64 / SR;
                if let Some(x) = v.get_mut(s + i) {
                    *x += (2.0 * PI * (f0 * t + 9000.0 * t * t)).sin() * (PI * t / 0.07).sin() * 0.18;
                }
            }
        }
        at += (0.5 + 1.2 * r.unit()) / busy;
    }
    v
}

/// The ambience a place makes, as one steady loop-free bed for `sec` seconds.
pub fn ambience(bg: &str, time: &str, stormy: bool, sec: f64, seed: u32) -> Vec<f64> {
    let mut r = Rng(0x9E37_79B9 ^ seed | 1);
    let n = len(sec);
    let night = time == "night";
    let mut wind = Band::new(400.0, 0.9);
    let mut water = Band::new(1800.0, 0.6);
    let (mut brown, mut lp, mut swell) = (0.0f64, 0.0f64, 0.0f64);
    let gust_speed = 0.11 + 0.05 * r.unit();
    let mut v: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / SR;
            let x = r.next();
            let wavy = 0.55 + 0.45 * (2.0 * PI * gust_speed * t + 1.3 * (2.0 * PI * 0.037 * t).sin()).sin();
            let blow = |w: &mut Band, f: f64, g: f64| {
                w.tune(f * (0.7 + 0.6 * wavy), 0.9);
                w.run(x) * wavy * g
            };
            match bg {
                "snow" => blow(&mut wind, 450.0, if stormy { 0.75 } else { 0.4 }),
                "mountain" => blow(&mut wind, 380.0, if stormy { 0.6 } else { 0.28 }),
                "forest" | "park" | "field" => blow(&mut wind, 600.0, 0.1),
                "river" => {
                    let bubble = 0.75 + 0.25 * (2.0 * PI * 0.7 * t).sin() * (2.0 * PI * 1.9 * t).sin();
                    water.run(x) * 0.42 * bubble
                }
                "beach" => {
                    lp += 0.01 * (x - lp);
                    swell = (2.0 * PI * t / 6.5).sin().max(0.0).powf(1.5);
                    (water.run(x) * 0.25 + lp * 1.5) * (0.25 + swell)
                }
                "cave" => {
                    brown = (brown + x * 0.02) * 0.999;
                    lp += 0.01 * (brown - lp);
                    lp * 0.12
                }
                "street" => {
                    brown = (brown + x * 0.03) * 0.998;
                    lp += 0.02 * (brown - lp);
                    lp * 0.16 * (0.8 + 0.2 * (2.0 * PI * 0.09 * t).sin())
                }
                "office" | "room" => {
                    lp += 0.005 * (x - lp);
                    lp * 0.8 + (2.0 * PI * 120.0 * t).sin() * 0.004
                }
                "night" => 0.0,
                _ => 0.0,
            }
        })
        .collect();
    let _ = swell;
    // life in the place: birds by day, crickets by night, drips in a cave
    let outdoor_life = matches!(bg, "forest" | "park" | "field" | "river" | "night" | "street" | "mountain");
    if night && (outdoor_life || bg == "beach") && bg != "street" {
        for (i, x) in v.iter_mut().enumerate() {
            let t = i as f64 / SR;
            let chirp = ((2.0 * PI * 30.0 * t).sin() > 0.3) as u8 as f64 * ((t * 1.7).fract() < 0.45) as u8 as f64;
            *x += (2.0 * PI * 4600.0 * t).sin() * chirp * 0.035;
        }
    } else if !night && matches!(bg, "forest" | "park" | "field" | "river") {
        let b = birds(&mut r, sec, if bg == "forest" { 1.2 } else { 0.7 });
        for (x, y) in v.iter_mut().zip(b) {
            *x += y * 0.45;
        }
    }
    if bg == "cave" {
        let mut at = 0.4 + r.unit();
        while at < sec - 0.6 {
            let d = sound("drip", (at * 1000.0) as u32);
            add(&mut v, &d, at, 0.5);
            at += 1.1 + 1.6 * r.unit();
        }
    }
    edges(&mut v, 0.35, 0.35);
    v
}

fn add(v: &mut [f64], s: &[f64], at: f64, gain: f64) {
    let k = len(at.max(0.0));
    for (i, x) in s.iter().enumerate() {
        if let Some(y) = v.get_mut(k + i) {
            *y += x * gain;
        }
    }
}

/// The feeling of a story's music (ISSUE-234): `"mood"` in the scene, else guessed from its words.
pub fn feel_of(scene: &Value) -> String {
    let m = scene["mood"].as_str().unwrap_or("").trim().to_lowercase();
    if ["warm", "sad", "tense", "fun", "epic"].contains(&m.as_str()) {
        return m;
    }
    let text = format!(
        "{} {} {}",
        scene["message"].as_str().unwrap_or(""),
        scene["title"].as_str().unwrap_or(""),
        scene["shots"].as_array().map(|l| l.iter().map(text_of).collect::<Vec<_>>().join(" ")).unwrap_or_default()
    )
    .to_lowercase();
    let has = |ws: &[&str]| ws.iter().filter(|w| text.contains(*w)).count();
    let score = [
        ("tense", has(&["อันตราย", "หนี", "พายุ", "ถล่ม", "ลุ้น", "รอด", "ไล่", "ติดกับ", "หน้าผา", "danger", "escape"])),
        ("sad", has(&["เศร้า", "ร้องไห้", "สูญเสีย", "จากไป", "คิดถึง", "น้ำตา", "เสียใจ", "sad", "cry"])),
        ("fun", has(&["ขำ", "ฮา", "ตลก", "555", "แกล้ง", "funny", "lol"])),
        ("epic", has(&["ชนะ", "สำเร็จ", "ฮีโร่", "ยิ่งใหญ่", "ภารกิจ", "win", "hero"])),
    ];
    score.iter().filter(|(_, n)| *n > 0).max_by_key(|(_, n)| *n).map(|(k, _)| k.to_string()).unwrap_or_else(|| "warm".into())
}

/// A small piano-like note: a few harmonics that fade, a soft hammer.
fn pluck(f: f64, t: f64, decay: f64) -> f64 {
    if t < 0.0 {
        return 0.0;
    }
    let a = (t / 0.006).min(1.0) * (-decay * t).exp();
    a * [(1.0, 1.0), (2.0, 0.42), (3.0, 0.18), (4.0, 0.09)].iter().map(|(m, g)| (2.0 * PI * f * m * t).sin() * g * (-(decay * 0.6) * m * t).exp()).sum::<f64>()
}

/// Music made here for a story, in its feeling: key, chords, tempo and instruments chosen per feeling. Quiet on
/// purpose (it sits under the voice); fades in and out.
pub fn music(feel: &str, seed: u32, total: f64) -> Vec<f64> {
    let n = len(total);
    let mut r = Rng(0x51ED_270B ^ seed | 1);
    // (bpm, chords as root + intervals in semitones, pad level, pluck pattern per beat, drums)
    let note = |semi: f64| 220.0 * 2f64.powf(semi / 12.0);
    let (bpm, prog, pad_g, pluck_every, drums): (f64, [[f64; 4]; 4], f64, f64, &str) = match feel {
        // F major: I vi IV V, slow and warm
        "warm" => (76.0, [[-4.0, 0.0, 3.0, 7.0], [-7.0, -4.0, 0.0, 3.0], [-11.0, -7.0, -4.0, 0.0], [-9.0, -5.0, -2.0, 2.0]], 0.05, 0.5, ""),
        // A minor: i VI III VII, sparse
        "sad" => (66.0, [[0.0, 3.0, 7.0, 12.0], [-4.0, 0.0, 3.0, 8.0], [3.0, 7.0, 10.0, 15.0], [-2.0, 2.0, 5.0, 10.0]], 0.06, 1.0, ""),
        // D minor pulse: i i VI V, a low beat like a heart
        "tense" => (92.0, [[-7.0, -4.0, 0.0, 5.0], [-7.0, -4.0, 0.0, 5.0], [-11.0, -7.0, -4.0, 1.0], [-12.0, -8.0, -5.0, 0.0]], 0.035, 0.5, "pulse"),
        // C major bounce
        "fun" => (116.0, [[3.0, 7.0, 10.0, 15.0], [0.0, 3.0, 7.0, 12.0], [-4.0, 0.0, 3.0, 8.0], [-2.0, 2.0, 5.0, 10.0]], 0.03, 0.5, "bounce"),
        // D minor rising to F: big drums
        _ => (100.0, [[-7.0, -4.0, 0.0, 5.0], [-11.0, -7.0, -4.0, 1.0], [-4.0, 0.0, 3.0, 8.0], [-9.0, -5.0, -2.0, 3.0]], 0.05, 0.5, "toms"),
    };
    let beat = 60.0 / bpm;
    let bar = beat * 4.0;
    let mut out = vec![0.0; n];
    let mut lp = 0.0;
    for (i, x) in out.iter_mut().enumerate() {
        let t = i as f64 / SR;
        let ci = ((t / bar) as usize) % 4;
        let chord = prog[ci];
        let tb = t % beat;
        let tbar = t % bar;
        // the pad: the chord, soft, with a slow swell and a slight detune
        let swell = 0.7 + 0.3 * (PI * tbar / bar).sin();
        let pad = chord.iter().map(|s| { let f = note(*s); (2.0 * PI * f * t).sin() + 0.5 * (2.0 * PI * f * 1.003 * t).sin() }).sum::<f64>() * pad_g * swell;
        // the plucked notes walk up the chord
        let step = beat * pluck_every;
        let k = (t / step) as usize;
        let ts = t % step;
        let pl = pluck(note(chord[k % 4] + 12.0), ts, if feel == "sad" { 2.2 } else { 3.2 }) * 0.11;
        // the bass: the root on the bar
        let bass = (2.0 * PI * note(chord[0] - 12.0) * t).sin() * (-1.8 * tbar).exp() * 0.12;
        let noise = r.next();
        let dr = match drums {
            "pulse" => (2.0 * PI * 55.0 * tb).sin() * (-14.0 * tb).exp() * 0.35 + (2.0 * PI * 55.0 * (t - beat * 0.35).rem_euclid(beat)).sin() * (-14.0 * (t - beat * 0.35).rem_euclid(beat)).exp() * 0.2,
            "bounce" => {
                let kick = if (t / beat) as usize % 2 == 0 { (2.0 * PI * (55.0 * tb + 40.0 * (1.0 - (-25.0 * tb).exp()))).sin() * (-10.0 * tb).exp() * 0.35 } else { noise * (-30.0 * tb).exp() * 0.12 };
                let th = (t + beat / 2.0) % beat;
                kick + noise * (-80.0 * th).exp() * 0.04
            }
            "toms" => {
                let tt = t % (beat * 2.0);
                (2.0 * PI * (70.0 + 50.0 * (-8.0 * tt).exp()) * tt).sin() * (-5.0 * tt).exp() * 0.4
            }
            _ => 0.0,
        };
        lp += 0.2 * (pad - lp);
        let fade = (t / 1.5).min(1.0) * ((total - t) / 2.0).clamp(0.0, 1.0);
        *x = (lp + pl + bass + dr) * fade;
    }
    out
}

/// Lay the story's music under the track (which already has the cut sounds).
pub fn score(track: &mut [i16], feel: &str, seed: u32, total: f64) {
    let m = music(feel, seed, total);
    for (x, v) in track.iter_mut().zip(m) {
        let y = *x as f64 / i16::MAX as f64 + v * 0.55;
        *x = (y.tanh() * i16::MAX as f64) as i16;
    }
}

/// Every film about as loud as the others (ISSUE-234): the loud parts brought to one level, peaks kept soft.
pub fn master(track: &mut [i16]) {
    if track.is_empty() {
        return;
    }
    // loudness of the louder half of the film (quiet gaps do not pull the level down)
    let win = 4410;
    let mut levels: Vec<f64> = track.chunks(win).map(|c| (c.iter().map(|x| (*x as f64 / 32768.0).powi(2)).sum::<f64>() / c.len() as f64).sqrt()).collect();
    levels.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let loud = levels[levels.len() / 2..].iter().sum::<f64>() / (levels.len() - levels.len() / 2).max(1) as f64;
    if loud < 1e-4 {
        return;
    }
    let gain = (0.16 / loud).clamp(0.25, 3.0);
    for x in track.iter_mut() {
        let y = *x as f64 / 32768.0 * gain;
        *x = ((y / 0.95).tanh() * 0.95 * 32767.0) as i16;
    }
}

/// ISSUE-260: a breath of quiet before a big hit: the music and the world dip for a moment just before each `hits`
/// time, so the hit lands harder (the voice is laid on later and is not touched).
pub fn hush_before(track: &mut [i16], hits: &[f64]) {
    let n = track.len();
    for &h in hits {
        let (a, b) = (len((h - 0.2).max(0.0)), len((h - 0.03).max(0.0)));
        let ramp = len(0.03).max(1);
        for i in a.saturating_sub(ramp)..(b + ramp).min(n) {
            let d = if i < a { (a - i) as f64 / ramp as f64 } else if i >= b { (i - b) as f64 / ramp as f64 } else { 0.0 };
            let g = 0.35 + 0.65 * d.clamp(0.0, 1.0);
            track[i] = (track[i] as f64 * g) as i16;
        }
    }
}

/// ISSUE-260: loudness as the platforms measure it (ITU-R BS.1770: K-weighted, 400 ms blocks, gated), in LUFS, of a
/// stereo pair.
pub fn lufs(l: &[f64], r: &[f64]) -> f64 {
    fn biquad(x: &[f64], b: [f64; 3], a: [f64; 3]) -> Vec<f64> {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        x.iter()
            .map(|&v| {
                let y = (b[0] * v + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2) / a[0];
                (x2, x1, y2, y1) = (x1, v, y1, y);
                y
            })
            .collect()
    }
    let kw = |x: &[f64]| -> Vec<f64> {
        let (g, q, fc) = (3.999843853973347, 0.7071752369554196, 1681.974450955533);
        let a = 10f64.powf(g / 40.0);
        let w = 2.0 * PI * fc / SR;
        let (cw, al) = (w.cos(), w.sin() / (2.0 * q));
        let sa = a.sqrt();
        let y = biquad(
            x,
            [a * ((a + 1.0) + (a - 1.0) * cw + 2.0 * sa * al), -2.0 * a * ((a - 1.0) + (a + 1.0) * cw), a * ((a + 1.0) + (a - 1.0) * cw - 2.0 * sa * al)],
            [(a + 1.0) - (a - 1.0) * cw + 2.0 * sa * al, 2.0 * ((a - 1.0) - (a + 1.0) * cw), (a + 1.0) - (a - 1.0) * cw - 2.0 * sa * al],
        );
        let (q2, fc2) = (0.5003270373238773, 38.13547087602444);
        let w2 = 2.0 * PI * fc2 / SR;
        let (c2, a2) = (w2.cos(), w2.sin() / (2.0 * q2));
        biquad(&y, [(1.0 + c2) / 2.0, -(1.0 + c2), (1.0 + c2) / 2.0], [1.0 + a2, -2.0 * c2, 1.0 - a2])
    };
    let (kl, kr) = (kw(l), kw(r));
    let (blk, hop) = (len(0.4), len(0.1));
    let mut z = Vec::new();
    let mut i = 0;
    while i + blk <= kl.len() {
        let p = (kl[i..i + blk].iter().map(|v| v * v).sum::<f64>() + kr[i..i + blk].iter().map(|v| v * v).sum::<f64>()) / blk as f64;
        z.push(p);
        i += hop;
    }
    let loud = |p: f64| -0.691 + 10.0 * p.max(1e-12).log10();
    let abs: Vec<f64> = z.into_iter().filter(|p| loud(*p) > -70.0).collect();
    if abs.is_empty() {
        return -70.0;
    }
    let rel = loud(abs.iter().sum::<f64>() / abs.len() as f64) - 10.0;
    let gated: Vec<f64> = abs.into_iter().filter(|p| loud(*p) > rel).collect();
    loud(gated.iter().sum::<f64>() / gated.len().max(1) as f64)
}

/// ISSUE-260: the film's sound as a stereo pair at -14 LUFS (what TikTok and YouTube play at), peaks held under
/// -1.5 dBFS by a look-ahead limiter. `mid` is the mono mix, `side` the left/right part of the story sounds.
/// Returns interleaved 16-bit samples.
pub fn master_stereo(mid: &[i16], side: &[f64]) -> Vec<i16> {
    let n = mid.len();
    let mut l: Vec<f64> = (0..n).map(|i| mid[i] as f64 / 32768.0 + side.get(i).copied().unwrap_or(0.0)).collect();
    let mut r: Vec<f64> = (0..n).map(|i| mid[i] as f64 / 32768.0 - side.get(i).copied().unwrap_or(0.0)).collect();
    let ceil = 10f64.powf(-1.5 / 20.0);
    for _ in 0..3 {
        let now = lufs(&l, &r);
        if now <= -69.0 {
            break;
        }
        let g = 10f64.powf((-14.0 - now) / 20.0).clamp(0.1, 8.0);
        if (g - 1.0).abs() < 0.02 {
            break;
        }
        l.iter_mut().chain(r.iter_mut()).for_each(|v| *v *= g);
        limit(&mut l, &mut r, ceil);
    }
    limit(&mut l, &mut r, ceil);
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        out.push((l[i].clamp(-1.0, 1.0) * 32767.0) as i16);
        out.push((r[i].clamp(-1.0, 1.0) * 32767.0) as i16);
    }
    out
}

/// A look-ahead peak limiter: the gain is down before a peak arrives (5 ms ahead) and comes back over ~80 ms.
fn limit(l: &mut [f64], r: &mut [f64], ceil: f64) {
    let n = l.len();
    let la = len(0.005).max(1);
    let need: Vec<f64> = (0..n).map(|i| { let p = l[i].abs().max(r[i].abs()); if p > ceil { ceil / p } else { 1.0 } }).collect();
    // the smallest gain needed in the next `la` samples (a sliding minimum)
    let mut ahead = vec![1.0; n];
    let mut dq: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    for j in (0..n).rev() {
        while dq.back().is_some_and(|&k| need[k] >= need[j]) {
            dq.pop_back();
        }
        dq.push_back(j);
        while dq.front().is_some_and(|&k| k > j + la) {
            dq.pop_front();
        }
        ahead[j] = need[*dq.front().unwrap_or(&j)];
    }
    let rel = 1.0 - (-1.0 / (0.08 * SR)).exp();
    let mut g = 1.0f64;
    for i in 0..n {
        g = if ahead[i] < g { ahead[i] } else { g + (1.0 - g) * rel };
        let g2 = g.min(ahead[i]);
        l[i] *= g2;
        r[i] *= g2;
    }
}

/// The text a shot shows or says, to spot the sounds it implies.
fn text_of(s: &Value) -> String {
    ["caption", "narrate", "speak", "big"].iter().filter_map(|k| s[*k].as_str()).chain(s["say"]["text"].as_str()).collect::<Vec<_>>().join(" ").to_lowercase()
}

/// When the voice says `word` in this shot, in seconds from the cut (ISSUE-234): from the voice's word times, else
/// where the word sits in the shot's text, spread over `dur`.
pub fn word_time(s: &Value, word: &str, dur: f64) -> Option<f64> {
    let word = word.trim();
    if word.is_empty() {
        return None;
    }
    if let Some(ws) = s["voice"]["words"].as_array() {
        // the words strung together, each with where it starts in the string
        let mut joined = String::new();
        let mut starts = Vec::new();
        for w in ws {
            starts.push((joined.len(), w[0].as_f64().unwrap_or(0.0)));
            joined.push_str(w[2].as_str().unwrap_or(""));
        }
        if let Some(at) = joined.find(word) {
            let t = starts.iter().take_while(|(b, _)| *b <= at).last().map(|(_, t)| *t).unwrap_or(0.0);
            return Some(crate::voice::LEAD + t);
        }
    }
    let text = text_of(s);
    let at = text.find(word)?;
    let total = text.len().max(1) as f64;
    Some(crate::voice::LEAD + (dur - 0.6).max(0.3) * at as f64 / total)
}

/// The story sounds of one shot: what it asks for in `sfx`, plus what its words imply. (sound, seconds into the shot)
/// A sound lands on its word (`"on": "หอน"`, or the word in the text that called it), else at its `at`.
pub fn cues(s: &Value) -> Vec<(&'static str, f64)> {
    cues_in(s, 3.0)
}

pub fn cues_in(s: &Value, dur: f64) -> Vec<(&'static str, f64)> {
    let known = |n: &str| SOUNDS.iter().map(|(k, _)| *k).find(|k| *k == n.trim().to_lowercase());
    let mut out: Vec<(&'static str, f64)> = Vec::new();
    let push = |n: &'static str, at: f64, out: &mut Vec<(&'static str, f64)>| {
        if !out.iter().any(|(k, _)| *k == n) {
            out.push((n, at));
        }
    };
    let asked: Vec<Value> = match &s["sfx"] {
        Value::Array(l) => l.clone(),
        Value::Null => vec![],
        v => vec![v.clone()],
    };
    for a in &asked {
        let (name, at) = match a {
            Value::String(n) => (n.as_str(), 0.3),
            Value::Object(_) => {
                let on = a["on"].as_str().and_then(|w| word_time(s, w, dur));
                (a["sound"].as_str().or(a["name"].as_str()).unwrap_or(""), on.or(a["at"].as_f64()).unwrap_or(0.3))
            }
            _ => continue,
        };
        if let Some(k) = known(name) {
            push(k, at, &mut out);
        }
    }
    // ISSUE-243: the sounds of what the characters' bodies do
    for a in s["actors"].as_array().into_iter().flatten() {
        for (at, k) in [(0.3, a), (dur * 0.55, &a["then"])] {
            let at = k["on"].as_str().and_then(|w| word_time(s, w, dur)).unwrap_or(at);
            let snd = match (k["emote"].as_str(), k["body"].as_str()) {
                (Some("zzz"), _) => Some("snore"),
                (Some("burp"), _) | (None, Some("full")) => Some("burp"),
                (_, Some("tired")) => Some("pant"),
                _ => None,
            };
            if let Some(n) = snd {
                push(n, at + 0.25, &mut out);
            }
        }
    }
    let text = text_of(s);
    for (k, words) in SOUNDS.iter() {
        if let Some(w) = words.iter().find(|w| text.contains(*w)) {
            push(k, word_time(s, w, dur).unwrap_or(0.35), &mut out);
        }
    }
    out
}

/// Lay the world's sounds over a film's track (mono 16-bit at 44.1 kHz): each shot's ambience, faded into the next,
/// and its story sounds. The music steps back a little so the world can be heard.
pub fn lay(track: &mut [i16], scene: &Value, starts: &[f64], total: f64) {
    let mut side = vec![0.0; track.len()];
    lay_pan(track, &mut side, scene, starts, total);
}

/// ISSUE-260: where on the screen a shot's sound comes from (0 left … 1 right): the character it belongs to (the one
/// who snores, or `who` on an asked sound), the only character in the shot, else the middle.
fn pan_of(s: &Value, name: &str) -> f64 {
    let actors = s["actors"].as_array().cloned().unwrap_or_default();
    let x_of = |id: &str| actors.iter().find(|a| a["id"].as_str() == Some(id)).and_then(|a| a["x"].as_f64());
    for a in s["sfx"].as_array().into_iter().flatten().chain(std::iter::once(&s["sfx"]).filter(|v| v.is_object())) {
        if a["sound"].as_str().or(a["name"].as_str()).is_some_and(|n| n.trim().eq_ignore_ascii_case(name)) {
            if let Some(x) = a["who"].as_str().and_then(x_of) {
                return x;
            }
        }
    }
    if matches!(name, "snore" | "burp" | "pant") {
        for a in &actors {
            for k in [a, &a["then"]] {
                let hit = match name {
                    "snore" => k["emote"].as_str() == Some("zzz"),
                    "burp" => k["emote"].as_str() == Some("burp") || k["body"].as_str() == Some("full"),
                    _ => k["body"].as_str() == Some("tired"),
                };
                if hit {
                    return a["x"].as_f64().unwrap_or(0.5);
                }
            }
        }
    }
    if actors.len() == 1 {
        return actors[0]["x"].as_f64().unwrap_or(0.5);
    }
    0.5
}

/// `lay`, with each story sound also placed left or right in `side` (stereo = mid ± side)
pub fn lay_pan(track: &mut [i16], side: &mut [f64], scene: &Value, starts: &[f64], total: f64) {
    let shots = scene["shots"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    if shots.is_empty() || starts.is_empty() {
        return;
    }
    let mut bed = vec![0.0f64; track.len()];
    let all_text = shots.iter().map(text_of).collect::<Vec<_>>().join(" ");
    for (i, s) in shots.iter().enumerate() {
        let Some(&at) = starts.get(i) else { break };
        let end = starts.get(i + 1).copied().unwrap_or(total);
        let bg = s["bg"].as_str().unwrap_or("plain");
        let time = s["time"].as_str().unwrap_or(if bg == "night" { "night" } else { "day" });
        let cs = cues_in(s, end - at);
        let stormy = cs.iter().any(|(k, _)| matches!(*k, "gust" | "rumble" | "thunder")) || ["พายุ", "storm", "blizzard"].iter().any(|w| all_text.contains(w));
        // a little overlap so one place fades into the next
        let amb = ambience(bg, time, stormy, (end - at) + 0.5, i as u32 * 7919 + 13);
        add(&mut bed, &amb, at - 0.15, 0.55);
        for (k, (name, off)) in cs.iter().enumerate() {
            let mut snd = sound(name, (i * 31 + k) as u32);
            if bg == "cave" && !matches!(*name, "drip" | "howl") {
                echo(&mut snd, &[(0.14, 0.35), (0.31, 0.18)]);
            }
            let gain = match *name {
                "rumble" | "thunder" => 0.9,
                "howl" | "growl" | "bark" | "snap" | "splash" | "whistle" | "whoosh" => 0.7,
                "snore" | "burp" | "crunch" | "clink" => 0.8,
                _ => 0.55,
            };
            // ISSUE-260: 12 ms early, so the hit of the sound lands on the frame and not after it
            let when = at + off.clamp(0.0, (end - at - 0.2).max(0.0)) - 0.012;
            add(&mut bed, &snd, when, gain);
            let pan = ((pan_of(s, name) - 0.5) * 2.0).clamp(-1.0, 1.0) * 0.7;
            if pan.abs() > 0.05 {
                add(side, &snd, when, gain * 0.6 * pan);
            }
        }
    }
    for (x, b) in track.iter_mut().zip(bed) {
        let v = (*x as f64 / i16::MAX as f64) * 0.8 + b * 0.6;
        *x = (v.tanh() * i16::MAX as f64) as i16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn loud(v: &[f64]) -> f64 {
        (v.iter().map(|x| x * x).sum::<f64>() / v.len().max(1) as f64).sqrt()
    }

    #[test]
    fn every_sound_is_heard_and_stays_in_range() {
        for (k, _) in SOUNDS {
            let s = sound(k, 3);
            assert!(!s.is_empty(), "{k}");
            assert!(loud(&s) > 0.01, "{k} is too quiet: {}", loud(&s));
            assert!(s.iter().all(|x| x.is_finite() && x.abs() < 4.0), "{k}");
        }
        for bg in ["snow", "mountain", "forest", "river", "beach", "cave", "street", "office", "field", "park"] {
            let a = ambience(bg, "day", false, 2.0, 1);
            assert_eq!(a.len(), len(2.0));
            assert!(loud(&a) > 0.003 && a.iter().all(|x| x.is_finite()), "{bg}: {}", loud(&a));
        }
        assert!(loud(&ambience("forest", "night", false, 2.0, 1)) > 0.003, "crickets at night");
        assert!(loud(&ambience("snow", "day", true, 2.0, 1)) > loud(&ambience("snow", "day", false, 2.0, 1)), "a storm blows harder");
    }

    #[test]
    fn a_shot_asks_for_sounds_or_its_words_imply_them() {
        let s = json!({ "say": { "who": "a", "text": "ได้ยินเสียงหอนไหม" }, "narrate": "หิมะถล่มปิดทาง", "sfx": ["steps", { "sound": "heartbeat", "at": 1.5 }, "nope"] });
        let c = cues(&s);
        let names: Vec<&str> = c.iter().map(|(k, _)| *k).collect();
        assert_eq!(names, ["steps", "heartbeat", "howl", "rumble"]);
        assert_eq!(c[1].1, 1.5);
        assert!(cues(&json!({ "caption": "เงินเดือนออกแล้ว" })).is_empty());
    }

    /// ISSUE-234: music in the story's feeling, every film about as loud.
    #[test]
    fn music_has_a_feeling_and_films_are_as_loud() {
        assert_eq!(feel_of(&json!({ "mood": "sad", "shots": [] })), "sad");
        assert_eq!(feel_of(&json!({ "message": "หนีพายุให้รอด", "shots": [{ "narrate": "หิมะถล่ม อันตราย" }] })), "tense");
        assert_eq!(feel_of(&json!({ "shots": [{ "caption": "วันธรรมดา" }] })), "warm");
        for f in ["warm", "sad", "tense", "fun", "epic"] {
            let m = music(f, 1, 6.0);
            assert!(loud(&m) > 0.005 && m.iter().all(|x| x.is_finite() && x.abs() < 1.5), "{f}: {}", loud(&m));
        }
        let rms = |t: &[i16]| (t.iter().map(|x| (*x as f64 / 32768.0).powi(2)).sum::<f64>() / t.len() as f64).sqrt();
        let mut quiet: Vec<i16> = (0..44100).map(|i| ((i as f64 * 0.05).sin() * 6000.0) as i16).collect();
        let mut loud_t: Vec<i16> = (0..44100).map(|i| ((i as f64 * 0.05).sin() * 20000.0) as i16).collect();
        master(&mut quiet);
        master(&mut loud_t);
        assert!((rms(&quiet) - rms(&loud_t)).abs() < 0.03, "{} vs {}", rms(&quiet), rms(&loud_t));
    }

    /// ISSUE-234: a sound lands on the word the voice says, not at a fixed second.
    #[test]
    fn a_sound_lands_on_its_word() {
        let s = json!({ "narrate": "หิมะถล่มปิดทาง", "voice": { "words": [[0.0, 0.3, "หิมะ"], [0.4, 0.3, "ถล่ม"], [0.8, 0.4, "ปิดทาง"]] },
            "sfx": [{ "sound": "howl", "on": "ปิดทาง" }] });
        let c = cues_in(&s, 3.0);
        let at = |n: &str| c.iter().find(|(k, _)| *k == n).map(|(_, t)| *t).unwrap();
        assert!((at("howl") - (crate::voice::LEAD + 0.8)).abs() < 1e-9);
        assert!((at("rumble") - (crate::voice::LEAD + 0.4)).abs() < 1e-9, "the word that called it");
        // no voice: where the word sits in the line, spread over the shot
        let quiet = json!({ "narrate": "ลมพัดแรง แล้วฟ้าร้อง", "sfx": [{ "sound": "bell", "at": 2.0 }] });
        let c = cues_in(&quiet, 4.0);
        assert_eq!(c[0], ("bell", 2.0));
        let thunder = c.iter().find(|(k, _)| *k == "thunder").unwrap().1;
        assert!(thunder > 1.5 && thunder < 4.0, "{thunder}");
    }

    #[test]
    fn the_world_is_laid_under_the_film() {
        let scene = json!({ "shots": [
            { "bg": "snow", "time": "day", "narrate": "ลมแรงจนมองไม่เห็นทาง" },
            { "bg": "cave", "say": { "who": "a", "text": "หอนเรียกฝูง" } },
        ]});
        let mut track = vec![0i16; len(6.0)];
        lay(&mut track, &scene, &[0.0, 3.0], 6.0);
        let first = track[..len(3.0)].iter().map(|x| (*x as f64).abs()).sum::<f64>();
        let second = track[len(3.0)..].iter().map(|x| (*x as f64).abs()).sum::<f64>();
        assert!(first > 0.0 && second > 0.0);
    }
}

#[cfg(test)]
mod levels {
    use super::*;
    use serde_json::json;
    /// ISSUE-260: every film plays at -14 LUFS with its peaks under the ceiling, and a sound can sit to one side.
    #[test]
    fn a_film_plays_at_the_platform_loudness() {
        let n = len(6.0);
        for amp in [0.02, 0.3, 0.9] {
            let mid: Vec<i16> = (0..n).map(|i| ((i as f64 * 0.05).sin() * amp * 32000.0) as i16).collect();
            let out = master_stereo(&mid, &vec![0.0; n]);
            let l: Vec<f64> = out.iter().step_by(2).map(|x| *x as f64 / 32768.0).collect();
            let r: Vec<f64> = out.iter().skip(1).step_by(2).map(|x| *x as f64 / 32768.0).collect();
            let got = lufs(&l, &r);
            assert!((got + 14.0).abs() < 1.0, "amp {amp}: {got} LUFS");
            let peak = l.iter().chain(&r).fold(0.0f64, |a, b| a.max(b.abs()));
            assert!(peak <= 10f64.powf(-1.4 / 20.0), "amp {amp}: peak {peak}");
        }
        // a sound on the left is louder on the left
        let mid = vec![0i16; n];
        let side: Vec<f64> = (0..n).map(|i| (i as f64 * 0.05).sin() * 0.2).collect();
        let mut m2 = mid.clone();
        m2.iter_mut().zip(&side).for_each(|(m, s)| *m = (s * 32768.0) as i16);
        let out = master_stereo(&m2, &side);
        let el: f64 = out.iter().step_by(2).map(|x| (*x as f64).abs()).sum();
        let er: f64 = out.iter().skip(1).step_by(2).map(|x| (*x as f64).abs()).sum();
        assert!(el > er * 4.0, "left {el} right {er}");
        assert!(pan_of(&json!({ "actors": [{ "id": "a", "x": 0.2 }] }), "pop") < 0.3);
        assert!(pan_of(&json!({ "actors": [{ "id": "a", "x": 0.2 }, { "id": "b", "x": 0.8, "emote": "zzz" }] }), "snore") > 0.7);
    }

    #[test]
    fn the_music_holds_its_breath_before_a_hit() {
        let mut t = vec![10000i16; len(2.0)];
        hush_before(&mut t, &[1.0]);
        assert!(t[len(0.9)] < 4000, "quiet just before");
        assert_eq!(t[len(1.05)], 10000);
        assert_eq!(t[len(0.5)], 10000);
    }

    #[test]
    #[ignore]
    fn print_levels() {
        let l = |v: &[f64]| ((v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt(), v.iter().fold(0.0f64, |m, x| m.max(x.abs())));
        for (k, _) in super::SOUNDS { println!("{k} {:?}", l(&super::sound(k, 3))); }
        for bg in ["snow", "mountain", "forest", "river", "beach", "cave", "street", "office", "field", "park"] { println!("amb {bg} {:?}", l(&super::ambience(bg, "day", false, 3.0, 1))); }
        println!("amb snow storm {:?}", l(&super::ambience("snow", "day", true, 3.0, 1)));
        println!("amb forest night {:?}", l(&super::ambience("forest", "night", false, 3.0, 1)));
    }
}
