//! Quota in plain words for many AI accounts (ISSUE-193).
//!
//! For an account with a 5-hour / weekly window the week is four parts that always add up to 100:
//! **คุณใช้** (outside Idea Autopilot) · **บอทใช้** (anything sent through the app: bot stages, Super Autopilot,
//! chats from the desktop, phone, Telegram, Remote Control, Codex pictures) · **กันไว้ให้คุณ** (the reserve still
//! kept) · **บอทใช้ได้อีก** (what is left for the bot). Pay-as-you-go and daily-limit accounts have no such week and
//! are described in words instead. The owner may set a reserve per account (`account_reserve`), else the old rule.
use crate::db;
use crate::state::AppState;
use parking_lot::Mutex;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::LazyLock;
use tauri::{AppHandle, Manager};

/// account id -> the last time the app was sending work on it (bot, chats, pictures)
static BUSY_AT: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn migrate(c: &Connection) {
    let _ = c.execute("ALTER TABLE account_usage ADD COLUMN bot INTEGER NOT NULL DEFAULT 0", []);
    // readings from before the bot flag existed say nothing about who used it: remember when it started
    if db::get_setting(c, "bot_flag_since").is_none() {
        let _ = db::set_setting(c, "bot_flag_since", &db::now().to_string());
    }
}

fn flag_since(c: &Connection) -> i64 {
    db::get_setting(c, "bot_flag_since").and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Note that the app is working on this account now (also called by the picture maker).
pub fn touch(account: &str) {
    if !account.is_empty() {
        BUSY_AT.lock().insert(account.to_string(), db::now());
    }
}

/// Was the app working on this account at any time since `since`?
pub fn busy_since(account: &str, since: i64) -> bool {
    BUSY_AT.lock().get(account).is_some_and(|t| *t >= since)
}

/// Every scheduler tick: which accounts is the app sending work on right now.
pub fn mark(app: &AppHandle) {
    let st = app.state::<AppState>();
    let (run_acct, chats): (Option<String>, Vec<i64>) = {
        let rt = st.rt.lock();
        let run = rt.current.as_ref().map(|c| if c.account_id.is_empty() { rt.account.as_ref().map(|a| a.id.clone()).unwrap_or_default() } else { c.account_id.clone() });
        let chats = rt.sessions.values().filter(|s| matches!(s.status.as_str(), "working" | "starting") || s.busy_since > 0).map(|s| s.idea_id).collect();
        (run, chats)
    };
    if let Some(a) = run_acct {
        touch(&a);
    }
    if chats.is_empty() {
        return;
    }
    // a chat with no account of its own runs on this PC's own Claude sign-in
    let own = crate::accounts::usable(&st.db.lock()).into_iter().find(|a| a.shared_with_owner()).map(|a| a.id);
    for id in chats {
        let a = crate::remote::session_account(app, id);
        touch(if a.is_empty() { own.as_deref().unwrap_or("") } else { &a });
    }
}

/// Does the owner also use this account outside the app? Set per account (`account_owner_use`); by default yes for an
/// AI signed in on this PC itself (no folder of its own: the same login the owner opens by hand), no otherwise.
pub fn uses_myself(c: &Connection, a: &crate::accounts::Account) -> bool {
    let m: HashMap<String, bool> = db::get_setting(c, "account_owner_use").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    m.get(&a.id).copied().unwrap_or_else(|| default_mine(a))
}

pub fn default_mine(a: &crate::accounts::Account) -> bool {
    a.home.trim().is_empty() && a.auth != "key" && matches!(a.kind.as_str(), "claude" | "codex" | "gemini" | "antigravity" | "qwen")
}

pub fn set_mine(c: &Connection, account: &str, mine: Option<bool>) -> Result<(), String> {
    let mut m: HashMap<String, bool> = db::get_setting(c, "account_owner_use").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    match mine {
        Some(v) => m.insert(account.to_string(), v),
        None => m.remove(account),
    };
    db::set_setting(c, "account_owner_use", &serde_json::to_string(&m).unwrap_or_default()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn account_owner_use_set(st: tauri::State<AppState>, id: String, mine: bool) -> Result<(), String> {
    set_mine(&st.db.lock(), &id, Some(mine))?;
    st.wake.notify_one();
    Ok(())
}

/// The owner's fixed reserve per account (percent of the week); none = the old automatic rule.
pub fn reserves(c: &Connection) -> HashMap<String, f64> {
    db::get_setting(c, "account_reserve").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

pub fn set_reserve(c: &Connection, account: &str, pct: Option<f64>) -> Result<(), String> {
    let mut m = reserves(c);
    match pct {
        Some(p) if p.is_finite() => {
            m.insert(account.to_string(), p.clamp(0.0, 100.0));
        }
        _ => {
            m.remove(account);
        }
    }
    db::set_setting(c, "account_reserve", &serde_json::to_string(&m).unwrap_or_default()).map_err(|e| e.to_string())
}

/// (owner, bot) weekly points of one account since `since`, from its own history: a rise is the bot's when the app
/// was working on that account around it. Readings far apart or a drop (a weekly reset) are skipped.
pub fn split_since(c: &Connection, account: &str, since: i64) -> (f64, f64) {
    // readings from before the flag existed are left out: `parts` puts what was not seen on the side that normally
    // uses the account (a bot-only Codex showed "you used 10%" from that old history)
    let since = since.max(flag_since(c));
    let rows: Vec<(i64, f64, bool)> = c
        .prepare("SELECT ts, week_pct, bot FROM account_usage WHERE account=?1 AND ts>=?2 ORDER BY ts")
        .and_then(|mut s| s.query_map(params![account, since], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0))).map(|it| it.flatten().collect()))
        .unwrap_or_default();
    split(&rows)
}

pub fn split(rows: &[(i64, f64, bool)]) -> (f64, f64) {
    let (mut user, mut bot) = (0.0, 0.0);
    for w in rows.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let d = b.1 - a.1;
        if d <= 0.0 || b.0 - a.0 > 40 * 60 {
            continue;
        }
        if b.2 {
            bot += d;
        } else {
            user += d;
        }
    }
    (user, bot)
}

/// The four parts of one window account (whole numbers that add up to 100) and what the bot may still use today.
pub fn parts(week: f64, user_seen: f64, bot_seen: f64, shared: bool, bot_budget: f64, today_left: f64) -> Value {
    let week = week.clamp(0.0, 100.0);
    // what the history did not see is put on the side that normally uses this account
    let (you, bot) = if shared {
        let bot = bot_seen.min(week);
        (week - bot, bot)
    } else {
        let you = user_seen.min(week);
        (you, week - you)
    };
    let left = bot_budget.clamp(0.0, 100.0 - week);
    let keep = 100.0 - week - left;
    // whole numbers that still add up to 100
    let (you_r, bot_r, left_r) = (you.round(), bot.round(), left.round());
    let keep_r = (100.0 - you_r - bot_r - left_r).max(0.0);
    json!({ "you": you_r, "bot": bot_r, "keep": keep_r, "left": left_r, "keep_exact": keep, "today_left": today_left.max(0.0).round() })
}

/// The parts of every usable account, for the screens and the status lines.
pub fn all(st: &AppState) -> Vec<Value> {
    let accts = crate::accounts::usable(&st.db.lock());
    let fixed = reserves(&st.db.lock());
    accts
        .iter()
        .map(|a| {
            let (snap, d, active) = {
                let rt = st.rt.lock();
                // "the bot uses it" only while the bot is not paused: the last account it picked stays in `rt.account` during a
                // pause, and the sidebar said "● บอทใช้อยู่" next to "พักบอทอยู่" (ISSUE-204)
                (rt.acct_snaps.get(&a.id).cloned(), rt.acct_decisions.get(&a.id).cloned(), !rt.paused && rt.account.as_ref().is_some_and(|x| x.id == a.id))
            };
            let info = crate::vendor_limits::info(a);
            let limit = info.kind.id();
            let real = crate::scheduler::reads_real_quota(a);
            let mine = uses_myself(&st.db.lock(), a);
            let mut v = json!({ "id": a.id, "label": a.title(), "kind": a.kind, "limit": limit, "active": active, "reserve_pct": fixed.get(&a.id), "real": real, "mine": mine });
            // just started: a real quota that is simply not read yet is not "unknown until first use"
            if snap.is_none() && real {
                v["loading"] = json!(true);
            }
            if let (Some(s), Some(d)) = (snap.as_ref(), d.as_ref()) {
                v["reset"] = json!(s.week_reset);
                v["week"] = json!(s.week_pct);
                // a window quota counts only when it is read (a Codex account before its first run is still a guess)
                let window = limit == "window" && real;
                v["window"] = json!(window);
                if window {
                    let since = s.week_reset.map(|r| r - 7 * 24 * 3600).unwrap_or(db::now() - 7 * 24 * 3600);
                    let (u, b) = split_since(&st.db.lock(), &a.id, since);
                    v["parts"] = parts(s.week_pct, u, b, mine, d.bot_budget, d.today_allowance - d.bot_used_today);
                }
            }
            v
        })
        .collect()
}

/// One account in one line, for `ia status`, Telegram and the tray.
pub fn line(a: &Value) -> String {
    let name = a["label"].as_str().unwrap_or("");
    let dot = if a["active"].as_bool() == Some(true) { "● " } else { "  " };
    if let Some(p) = a.get("parts").filter(|p| p.is_object()) {
        let n = |k: &str| p[k].as_f64().unwrap_or(0.0);
        return format!("{dot}{name}: บอทใช้ได้อีก {:.0}% (คุณใช้ {:.0} · บอทใช้ {:.0} · กันไว้ให้คุณ {:.0})", n("left"), n("you"), n("bot"), n("keep"));
    }
    format!("{dot}{name}: {}", words(a))
}

/// An account without a read weekly quota, in words.
pub fn words(a: &Value) -> String {
    if a["loading"].as_bool() == Some(true) {
        return "กำลังอ่านโควต้า…".into();
    }
    match a["limit"].as_str().unwrap_or("") {
        "paid" => "จ่ายตามใช้ — ไม่มีโควต้ารายสัปดาห์ (ไม่นับรวม)".into(),
        "daily" => "ลิมิตรายวัน — หยุดเองเมื่อชนลิมิตของวัน (ไม่นับรวม)".into(),
        _ => "ยังอ่านโควต้าไม่ได้ — จะเห็นหลังใช้ครั้งแรก".into(),
    }
}

/// The overall line over window accounts only (the average of each part).
pub fn overall(list: &[Value]) -> Option<String> {
    let w: Vec<&Value> = list.iter().filter(|a| a.get("parts").is_some_and(|p| p.is_object())).collect();
    if w.len() < 2 {
        return None;
    }
    let avg = |k: &str| w.iter().map(|a| a["parts"][k].as_f64().unwrap_or(0.0)).sum::<f64>() / w.len() as f64;
    Some(format!("รวม {} บัญชี: บอทใช้ได้อีก {:.0}% (คุณใช้ {:.0} · บอทใช้ {:.0} · กันไว้ให้คุณ {:.0}) — นับเฉพาะบัญชีที่มีโควต้าราย 5 ชม./สัปดาห์", w.len(), avg("left"), avg("you"), avg("bot"), avg("keep")))
}

#[tauri::command]
pub fn account_reserve_set(st: tauri::State<AppState>, id: String, pct: Option<f64>) -> Result<(), String> {
    set_reserve(&st.db.lock(), &id, pct)?;
    st.rt.lock().last_fetch = 0;
    st.wake.notify_one();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_parts_add_up_to_100_and_never_go_negative() {
        for (week, u, b, shared, budget) in [(88.0, 70.0, 10.0, true, -18.4), (3.0, 0.0, 3.0, false, 94.0), (0.0, 0.0, 0.0, true, 97.0), (61.0, 5.0, 2.0, false, 120.0), (100.0, 90.0, 20.0, true, -3.0)] {
            let p = parts(week, u, b, shared, budget, -5.0);
            let n = |k: &str| p[k].as_f64().unwrap();
            for k in ["you", "bot", "keep", "left", "today_left"] {
                assert!(n(k) >= 0.0 && n(k) <= 100.0, "{k} {p}");
            }
            assert_eq!(n("you") + n("bot") + n("keep") + n("left"), 100.0, "{p}");
        }
        // the owner's Claude: what history did not see is the owner's; a Codex the owner does not use: the bot's
        let p = parts(88.0, 70.0, 10.0, true, -18.4, 0.0);
        assert_eq!((p["you"].as_f64(), p["bot"].as_f64(), p["left"].as_f64()), (Some(78.0), Some(10.0), Some(0.0)));
        let p = parts(3.0, 0.0, 1.0, false, 94.0, 2.0);
        assert_eq!((p["you"].as_f64(), p["bot"].as_f64(), p["left"].as_f64()), (Some(0.0), Some(3.0), Some(94.0)));
    }

    #[test]
    fn a_rise_while_the_app_worked_on_the_account_is_the_bots() {
        let rows = [(0, 10.0, false), (300, 12.0, false), (600, 15.0, true), (900, 15.0, true), (5000, 20.0, false), (5300, 2.0, false), (5600, 3.0, true)];
        let (u, b) = split(&rows);
        assert_eq!((u, b), (2.0, 4.0), "far-apart readings and the reset are skipped");
    }

    #[test]
    fn the_owners_own_sign_ins_count_as_theirs_unless_set_otherwise() {
        let acc = |id: &str, kind: &str, home: &str, auth: &str| crate::accounts::Account { id: id.into(), kind: kind.into(), label: String::new(), enabled: true, home: home.into(), model: "auto".into(), effort: "auto".into(), vendor: String::new(), auth: auth.into(), base_url: String::new() };
        assert!(default_mine(&acc("claude", "claude", "", "login")));
        assert!(default_mine(&acc("Codex_SriTrang", "codex", "", "login")), "this PC's own Codex sign-in");
        assert!(!default_mine(&acc("Codex_Second", "codex", "D:/h", "login")), "a login of the bot's own");
        assert!(!default_mine(&acc("stepfun01", "claude", "", "key")), "an API key");
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT);").unwrap();
        let bot = acc("Codex_Second", "codex", "D:/h", "login");
        set_mine(&c, "Codex_Second", Some(true)).unwrap();
        assert!(uses_myself(&c, &bot));
        set_mine(&c, "Codex_Second", None).unwrap();
        assert!(!uses_myself(&c, &bot));
    }

    #[test]
    fn a_reserve_per_account_is_kept_and_cleared() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT);").unwrap();
        set_reserve(&c, "claude01", Some(40.0)).unwrap();
        set_reserve(&c, "codex01", Some(150.0)).unwrap();
        assert_eq!(reserves(&c).get("claude01"), Some(&40.0));
        assert_eq!(reserves(&c).get("codex01"), Some(&100.0));
        set_reserve(&c, "claude01", None).unwrap();
        assert!(!reserves(&c).contains_key("claude01"));
    }
}
