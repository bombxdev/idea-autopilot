//! The autopilot loop: refresh quota, ask the governor, pick the next idea stage, run it,
//! and fold the result back into the idea.
use chrono::{Local, Timelike};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Notify;

use crate::calendar::Calendar;
use crate::db::{self, Idea};
use crate::governor::{self, Inputs, DEFAULT_RESERVE_PER_WORK_HOUR};
use crate::state::{AppState, CurrentRun};
use crate::{activity, prompts, reports, runner, usage, workspace};

const FETCH_EVERY: i64 = 5 * 60;
const MAX_REPEATS: i64 = 6;

pub fn calendar(st: &AppState) -> Calendar {
    let c = st.db.lock();
    let sched = db::get_setting(&c, "schedule")
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    Calendar::new(sched, &db::overrides(&c).unwrap_or_default())
}

/// An idea needs the owner's attention (ready to use, finished, stuck): desktop toast (not at night),
/// phone push through the Telegram bot (the phone's own do-not-disturb decides), in-app event.
pub fn notify_idea(app: &AppHandle, idea_id: i64, title: &str, body: &str) {
    let quiet = {
        let h = Local::now().hour();
        !(7..23).contains(&h)
    };
    if !quiet {
        let _ = app.notification().builder().title(title).body(body).show();
    }
    crate::chat::push(app, format!("{title}\n{body}"));
    let _ = app.emit("idea-notify", serde_json::json!({ "id": idea_id, "title": title, "body": body }));
}

pub fn notify(app: &AppHandle, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
    crate::chat::push(app, format!("{title}
{body}"));
}

pub async fn run_loop(app: AppHandle) {
    loop {
        if let Err(e) = tick(&app).await {
            let st = app.state::<AppState>();
            st.push_log(format!("[scheduler] {e:#}"));
        }
        let _ = app.emit("state-changed", ());
        let st = app.state::<AppState>();
        // a chat is open: the owner may be steering from the phone, so sync more often (ISSUE-064)
        let every = if st.rt.lock().sessions.is_empty() { 30 } else { 10 };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(every), st.wake.notified()).await;
    }
}

async fn tick(app: &AppHandle) -> anyhow::Result<()> {
    let st = app.state::<AppState>();
    let now = Local::now();
    let ts = now.timestamp();

    if let Err(e) = crate::sync::tick(app) {
        st.push_log(format!("[sync] {e:#}"));
    }
    // while idle: try models nobody has checked yet for the bot's kind of work
    crate::model_check::tick(app);
    import_inbox(app);
    crate::remote::tick(app);
    crate::pausing::keep(app);
    crate::naming::tick(app);

    let cal = calendar(&st);
    let bot_used_today: f64 = {
        let day_start = cal.bot_day_start(now).timestamp();
        let snaps = db::snapshots_since(&st.db.lock(), day_start).unwrap_or_default();
        db::deltas(&snaps).iter().map(|d| d.bot).sum()
    };

    // which account does the work: the first one switched on whose own quota lets the bot run (accounts.rs);
    // with none configured, the single AI chosen in settings (providers.rs), as before
    crate::quota_parts::mark(app);
    let accts = crate::accounts::usable(&st.db.lock());
    let owner_active = activity::user_active(&st.ws);
    let mut bot_used_today = bot_used_today;
    let (provider, meter, user_active, account_shared) = if accts.is_empty() {
        st.rt.lock().account = None;
        let (p, m) = {
            let c = st.db.lock();
            let p = crate::providers::chosen(&c);
            let m = crate::providers::meter(&c, &p);
            (p, m)
        };
        let shared = p == "claude";
        (p.clone(), m, shared && owner_active, shared)
    } else {
        for a in &accts {
            refresh_account(&st, a, now, ts).await;
        }
        let sel = select_account(&st, &accts, now, &cal, bot_used_today, owner_active);
        let m = if account_real(&sel) { crate::providers::Meter::Real } else { crate::providers::Meter::Budget };
        let shared = sel.shared_with_owner();
        // the run decision measures the chosen account on its own history too, like select_account does (ISSUE-103)
        if !shared {
            bot_used_today = db::account_week_gain_since(&st.db.lock(), &sel.id, cal.bot_day_start(now).timestamp());
        }
        {
            let mut rt = st.rt.lock();
            rt.account = Some(sel.clone());
            if let Some(s) = rt.acct_snaps.get(&sel.id).cloned() {
                // only the machine's own login feeds the owner-usage history the reserve is learned from
                if sel.home.is_empty() && rt.snap.as_ref().map(|o| o.ts != s.ts).unwrap_or(true) {
                    rt.snap_pending = true;
                }
                rt.snap = Some(s);
            }
            rt.snap_note = rt.acct_notes.get(&sel.id).cloned();
        }
        (sel.kind.clone(), m, shared && owner_active, shared)
    };
    // nothing to run with yet: the owner skipped connecting an AI in the first-run setup (ISSUE-105). Ideas wait
    // quietly instead of each run failing with "no AI on this machine".
    let no_ai = accts.is_empty() && provider == "none";
    let budget_mode = meter == crate::providers::Meter::Budget;
    let need_fetch = accts.is_empty() && {
        let rt = st.rt.lock();
        budget_mode || ts - rt.last_fetch >= FETCH_EVERY || rt.snap.is_none()
    };
    if need_fetch {
        let (snap, note) = if budget_mode {
            // our own meter is cheap: recompute every tick
            let c = st.db.lock();
            let cfg = usage::BudgetCfg::load(&c);
            let spans = db::run_spans_since(&c, usage::week_start(now, cfg.reset_day).timestamp().min(ts - 5 * 3600)).unwrap_or_default();
            (Some(usage::budget_snapshot(&spans, now, cfg)), None)
        } else {
            usage::fetch().await
        };
        let mut rt = st.rt.lock();
        rt.last_fetch = ts;
        rt.snap_note = note;
        if let Some(s) = snap {
            rt.snap = Some(s);
            if !budget_mode || ts - rt.last_snap_log >= FETCH_EVERY {
                rt.snap_pending = true;
                rt.last_snap_log = ts;
            }
        }
    }

    // learn the user's per-work-hour usage once an hour
    if ts - st.rt.lock().last_learn > 3600 {
        let snaps = db::snapshots_since(&st.db.lock(), ts - 28 * 86400).unwrap_or_default();
        let learned = governor::learn_reserve(&db::deltas(&snaps), &cal);
        let fallback = db::get_setting(&st.db.lock(), "reserve_per_hour")
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_RESERVE_PER_WORK_HOUR);
        let policy = crate::tuner::learn(&st.db.lock(), |s| crate::router::base(s).0).unwrap_or_default();
        let mut rt = st.rt.lock();
        rt.policy = policy;
        rt.last_learn = ts;
        rt.reserve_learned = learned.is_some() && !budget_mode;
        // the self-metered budget only counts the bot, so there is no user usage to reserve for
        rt.reserve_per_hour = if budget_mode { 0.0 } else { learned.unwrap_or(fallback) };
    }

    let pending = next_idea(&st).is_some();
    let decision = {
        // read what the governor needs under a SHORT rt lock, then release it so
        // the recalc + the nested db write don't hold rt (the main-thread UI commands
        // from the page's load()/refresh() would otherwise block on it -> "Not Responding")
        let (snap, paused, turbo, reserve_per_hour, has_current, snap_pending) = {
            let mut rt = st.rt.lock();
            rt.user_active = user_active;
            if rt.turbo_until != 0 && rt.turbo_until < ts {
                rt.turbo_until = 0;
            }
            (rt.snap.clone(), rt.paused, rt.turbo_until > ts, if account_shared { rt.reserve_per_hour } else { 0.0 }, rt.current.is_some(), std::mem::take(&mut rt.snap_pending))
        };
        let full = full_mode(&st);
        let sel_id = st.rt.lock().account.as_ref().map(|a| a.id.clone());
        let reserve_fixed = sel_id.as_deref().and_then(|id| fixed_reserve_left(&st, id, snap.as_ref()));
        // the app sending work on this account (a bot stage, a chat, a picture) is the bot's use (ISSUE-193)
        let app_busy = has_current || sel_id.as_deref().is_some_and(|id| crate::quota_parts::busy_since(id, ts - 120));
        // recalc with NO lock held
        let inp = Inputs {
            now,
            snap: snap.as_ref(),
            user_active,
            paused,
            turbo,
            full,
            reserve_per_hour,
            reserve_fixed,
            bot_used_today,
            cal: &cal,
        };
        let mut d = governor::decide(&inp);
        if no_ai {
            d.allow = false;
            d.code = "no_ai".into();
            d.reason = "ยังไม่ได้เชื่อม AI — ไปที่ ตั้งค่า → บัญชี AI แล้วเพิ่มบัญชีหรือใส่ API key (ไอเดียที่จดไว้รอไว้ก่อน)".into();
        }
        // same inputs with the thrift rules lifted: may a full-power idea run right now? (a paused bot still says no)
        let pd = governor::decide(&Inputs { turbo: true, ..inp.clone() });
        st.rt.lock().power_decision = pd;
        // persist the snapshot with only the db lock (never nested inside rt)
        if snap_pending {
            if let Some(s) = &snap {
                let code = if has_current { "running" } else { d.code.as_str() };
                let _ = db::insert_snapshot_code(&st.db.lock(), s, app_busy, user_active, Some(code));
            }
        }
        // store results under a brief rt lock
        {
            let mut rt = st.rt.lock();
            rt.decision = d.clone();
            rt.keep_awake = rt.current.is_some() || (d.allow && pending) || rt.turbo_until > ts || (full && pending);
        }
        d
    };
    crate::tray::refresh(app);

    // stop a running stage only in clear-cut cases
    let (running, forced, cancel, power_run) = {
        let rt = st.rt.lock();
        (rt.current.is_some(), rt.current.as_ref().map(|c| c.forced).unwrap_or(false), rt.cancel.clone(), rt.current.as_ref().map(|c| c.power).unwrap_or(false))
    };
    if running {
        // a full-power run is judged by the thrift-free decision: it only stops for the hard limits
        let kd = if power_run { st.rt.lock().power_decision.clone() } else { decision.clone() };
        if let Some(why) = governor::should_kill(&kd) {
            if !forced || decision.paused {
                st.push_log(format!("■ หยุดงานที่รันอยู่: {why}"));
                db::log_event(&st.db.lock(), "stop", None, &format!("หยุดงานที่รันอยู่: {why}"));
                if let Some(c) = cancel {
                    c.notify_one();
                }
            }
        }
    } else if crate::sync::is_follower(&st) {
        // followers never run the bot; the leader machine does
    } else {
        let forced_id = st.rt.lock().force.take();
        let cooldown = st.rt.lock().cooldown_until > ts;
        let power_ok = st.rt.lock().power_decision.allow && !no_ai;
        // (idea, forced by "do it now", full power)
        let pick = match forced_id {
            Some(id) => {
                // each lock is taken and released on its own line: a second `db.lock()` inside the same
                // expression (a closure of `.map`, `.and_then`) waits for the first one forever
                let found = db::get_idea(&st.db.lock(), id).ok();
                found.and_then(|i| {
                    let now_ts = db::now();
                    let switch = auto_switch(&st);
                    let pinned = crate::idea_ai::pinned_account(&st.db.lock(), i.id).filter(|_| !switch);
                    let limited = pinned.and_then(|a| {
                        let l = crate::limits::get(&st.db.lock(), &a, now_ts);
                        l.map(|l| (a, l))
                    });
                    if let Some((a, (until, why))) = limited {
                        let msg = format!("#{} รอก่อน: บัญชี {a} ชนลิมิต ({why}) — จะเริ่มเองเมื่อโควต้ามา ประมาณ {}", i.id, crate::limits::when_text(until, now_ts));
                        st.push_log(format!("⏳ {msg}"));
                        notify_idea(app, i.id, "⏳ ติดลิมิต", &msg);
                        return None;
                    }
                    let pinned = crate::idea_ai::pinned_account(&st.db.lock(), i.id).filter(|_| !switch);
                    let held = pinned.and_then(|a| {
                        let p = crate::connect::parked(&st.db.lock(), &a, now_ts);
                        p.map(|p| (a, p))
                    });
                    if let Some((a, p)) = held {
                        let msg = format!("#{} รอก่อน: บัญชี {a} เชื่อมต่อไม่ได้ ({}) — {}", i.id, p["cause"].as_str().unwrap_or(""), p["fix"].as_str().unwrap_or(""));
                        st.push_log(format!("🔌 {msg}"));
                        notify_idea(app, i.id, "🔌 บัญชี AI เชื่อมต่อไม่ได้", &msg);
                        return None;
                    }
                    let p = crate::power::is_on(&st.db.lock(), i.id);
                    Some((i, true, p))
                })
            }
            // ideas the owner wants at full power go first, and may run in work hours
            None if power_ok && !cooldown && next_power_idea(&st).is_some() => next_power_idea(&st).map(|i| (i, false, true)),
            None if !cooldown && next_pinned_idea(&st).is_some() => next_pinned_idea(&st).map(|i| (i, false, false)),
            None if decision.allow && !cooldown => next_idea(&st).map(|i| (i, false, false)),
            None => None,
        };
        if no_ai && pick.is_some() {
            st.push_log("⏸ ยังไม่ได้เชื่อม AI — ไปที่ ตั้งค่า → บัญชี AI ก่อน แล้วบอทจะเริ่มทำเอง".to_string());
        }
        let picked = pick.is_some();
        if let Some((idea, forced, power)) = pick.filter(|_| !no_ai) {
            if let Some(stage) = idea.current_stage() {
                launch(app.clone(), idea, stage, forced, power)?;
            }
        }
        // Super Autopilot (ISSUE-186): only with leftover quota — nothing of the owner's is waiting and work is allowed
        if !picked && !no_ai && decision.allow && !cooldown {
            crate::super_auto::tick(app);
        }
    }

    // portable brain: refresh once a day
    let last_brain: i64 = db::get_setting(&st.db.lock(), "brain_exported").and_then(|v| v.parse().ok()).unwrap_or(0);
    if ts - last_brain > 20 * 3600 {
        if let Err(e) = crate::brain::export(&st) {
            st.push_log(format!("[brain] {e:#}"));
        }
    }

    // morning digest at 07:30
    if now.hour() == 7 && now.minute() >= 30 || now.hour() > 7 {
        let today = now.format("%Y-%m-%d").to_string();
        let last = db::get_setting(&st.db.lock(), "digest_day");
        if last.as_deref() != Some(today.as_str()) {
            db::set_setting(&st.db.lock(), "digest_day", &today)?;
            let d = reports::make_digest(&st)?;
            notify(app, "☀️ สรุปเช้านี้พร้อมแล้ว", d.get("headline").and_then(|v| v.as_str()).unwrap_or(""));
        }
    }
    Ok(())
}

/// Does this account have a real, readable quota (a Claude login) rather than the app's own hours budget?
fn account_real(a: &crate::accounts::Account) -> bool {
    match a.kind.as_str() {
        "claude" => claude_login_dir(a).join(".credentials.json").is_file() && !budget_forced(),
        // Codex writes its real limits into its session logs (usage.rs); until it has run once there is nothing to read
        "codex" => usage::codex_snapshot(&usage::codex_home(&a.home), db::now()).is_some(),
        // agy reports its plan quota itself (agy.rs)
        "antigravity" => crate::providers::installed("antigravity"),
        _ => false,
    }
}

fn budget_forced() -> bool {
    false
}

fn claude_login_dir(a: &crate::accounts::Account) -> std::path::PathBuf {
    if a.home.is_empty() { usage::claude_dir() } else { std::path::PathBuf::from(&a.home) }
}

/// Read one account's quota (real for a Claude login, the app's own budget for the rest) and keep its history for the charts.
async fn refresh_account(st: &AppState, a: &crate::accounts::Account, now: chrono::DateTime<Local>, ts: i64) {
    let real = account_real(a);
    let due = {
        let rt = st.rt.lock();
        !real || !rt.acct_snaps.contains_key(&a.id) || ts - rt.acct_fetch.get(&a.id).copied().unwrap_or(0) >= FETCH_EVERY
    };
    if !due {
        return;
    }
    let (snap, note) = if real && a.kind == "codex" {
        (usage::codex_snapshot(&usage::codex_home(&a.home), ts), None)
    } else if real && a.kind == "antigravity" {
        crate::agy::fetch_quota(&crate::accounts::env_for(a), &a.model).await
    } else if real {
        usage::fetch_in(&claude_login_dir(a)).await
    } else {
        let c = st.db.lock();
        let cfg = usage::BudgetCfg::load(&c);
        let since = usage::week_start(now, cfg.reset_day).timestamp().min(ts - 5 * 3600);
        let spans = db::run_spans_since_account(&c, since, &a.id, a.id == a.kind).unwrap_or_default();
        // metered the way the provider really limits it (only Claude/ChatGPT sign-ins have 5-hour + weekly windows)
        (Some(crate::vendor_limits::meter(crate::vendor_limits::info(a).kind, &spans, now, cfg)), None)
    };
    // OmniRoute: the quota of the providers behind it, and connections that need the owner (every 10 minutes)
    if crate::omniroute::is(a) && ts - st.rt.lock().acct_balance.get(&format!("omni:{}", a.id)).map(|b| b.0).unwrap_or(0) >= 600 {
        st.rt.lock().acct_balance.insert(format!("omni:{}", a.id), (ts, String::new()));
        let key = crate::accounts::secret(&st.root, &a.id);
        let (others, dup_ok) = {
            let c = st.db.lock();
            (crate::accounts::list(&c), crate::db::get_setting(&c, &crate::omniroute::dup_key(&a.id)).is_some_and(|v| v == "1"))
        };
        let a2 = a.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || crate::omniroute::refresh(&a2, key.as_deref(), &others, dup_ok)).await;
    }
    // the balance, where the key can read it (every 10 minutes)
    if crate::vendor_limits::has_balance(a) && ts - st.rt.lock().acct_balance.get(&a.id).map(|b| b.0).unwrap_or(0) >= 600 {
        if let Some(key) = crate::accounts::secret(&st.root, &a.id) {
            let b = crate::vendor_limits::balance(a, &key).await;
            let mut rt = st.rt.lock();
            match b {
                Some(t) => rt.acct_balance.insert(a.id.clone(), (ts, t)),
                None => {
                    let old = rt.acct_balance.get(&a.id).map(|x| x.1.clone()).unwrap_or_default();
                    rt.acct_balance.insert(a.id.clone(), (ts, old))
                }
            };
        }
    }
    let mut log_it = false;
    let mut since_last = ts - FETCH_EVERY;
    {
        let mut rt = st.rt.lock();
        let last = rt.acct_fetch.get(&a.id).copied().unwrap_or(0);
        since_last = since_last.min(last.max(ts - 2 * FETCH_EVERY));
        rt.acct_fetch.insert(a.id.clone(), ts);
        match note {
            Some(n) => rt.acct_notes.insert(a.id.clone(), n),
            None => rt.acct_notes.remove(&a.id),
        };
        if let Some(s) = snap.clone() {
            rt.acct_snaps.insert(a.id.clone(), s);
            log_it = real || ts - last >= FETCH_EVERY;
        }
    }
    if let (true, Some(s)) = (log_it, snap) {
        db::insert_account_usage(&st.db.lock(), &a.id, &s, crate::quota_parts::busy_since(&a.id, since_last - 30));
    }
}

/// What is left this week of the reserve the owner set for this account (`account_reserve`, ISSUE-193): their own
/// use this week counts against it. None = no fixed reserve (the learned rule).
fn fixed_reserve_left(st: &AppState, account: &str, snap: Option<&usage::Snapshot>) -> Option<f64> {
    let pct = *crate::quota_parts::reserves(&st.db.lock()).get(account)?;
    let since = snap.and_then(|s| s.week_reset).map(|r| r - 7 * 24 * 3600).unwrap_or(db::now() - 7 * 24 * 3600);
    let (user, _) = crate::quota_parts::split_since(&st.db.lock(), account, since);
    Some((pct - user).max(0.0))
}

/// Does this account read a real quota (not the app's own hours meter)?
pub fn reads_real_quota(a: &crate::accounts::Account) -> bool {
    account_real(a)
}

/// The first account the governor lets work right now; when none can, the first one (so the reason shows).
fn select_account(st: &AppState, accts: &[crate::accounts::Account], now: chrono::DateTime<Local>, cal: &crate::calendar::Calendar, bot_used_today: f64, owner_active: bool) -> crate::accounts::Account {
    let (paused, turbo, reserve) = {
        let rt = st.rt.lock();
        (rt.paused, rt.turbo_until > now.timestamp(), rt.reserve_per_hour)
    };
    let full = full_mode(st);
    let mut first_blocked: Option<crate::accounts::Account> = None;
    let mut first_ok: Option<crate::accounts::Account> = None;
    let day_start = cal.bot_day_start(now).timestamp();
    for a in accts {
        let snap = st.rt.lock().acct_snaps.get(&a.id).cloned();
        let shared = a.shared_with_owner();
        // the owner also uses it outside the app (their own sign-in, or set so): keep room for them (ISSUE-193)
        let mine = crate::quota_parts::uses_myself(&st.db.lock(), a);
        // what the bot used today *on this account*: the machine's own Claude login keeps the owner/bot split it always
        // had; every other account is measured on its own history. It used to be the Claude login's figure for all of
        // them, so a Codex account at 2 % of its week was held as "used up for today" (ISSUE-102).
        let bot_used_today = if shared { bot_used_today } else { db::account_week_gain_since(&st.db.lock(), &a.id, day_start) };
        let d = governor::decide(&Inputs {
            now,
            snap: snap.as_ref(),
            user_active: mine && owner_active,
            paused,
            turbo,
            full,
            reserve_per_hour: if mine { reserve } else { 0.0 },
            reserve_fixed: fixed_reserve_left(st, &a.id, snap.as_ref()),
            bot_used_today,
            cal,
        });
        // an account that hit its usage limit waits until its quota is back
        let mut d = d;
        if let Some((until, why)) = crate::limits::get(&st.db.lock(), &a.id, now.timestamp()) {
            d.allow = false;
            d.reason = format!("ชนลิมิต: {why} — รอถึง {}", crate::limits::when_text(until, now.timestamp()));
        }
        if let Some(why) = crate::omniroute::blocked(&a.id) {
            d.allow = false;
            d.reason = format!("พักไว้: {why}");
        }
        // an account that cannot connect (sign-in lost, bad key, no network) is skipped until it is fixed or its hold ends (ISSUE-099)
        if let Some(why) = crate::commands::not_connected(st, a, now.timestamp()) {
            d.allow = false;
            d.reason = why;
        }
        {
            let mut rt = st.rt.lock();
            rt.acct_allowed.insert(a.id.clone(), (d.allow, d.reason.clone()));
            rt.acct_decisions.insert(a.id.clone(), d.clone());
        }
        if d.allow && first_ok.is_none() {
            first_ok = Some(a.clone());
        }
        first_blocked.get_or_insert_with(|| a.clone());
    }
    first_ok.or(first_blocked).unwrap_or_else(|| accts[0].clone())
}

/// The first waiting idea that is covered by full-power mode.
fn next_power_idea(st: &AppState) -> Option<Idea> {
    let ideas = db::list_ideas(&st.db.lock()).ok()?;
    let on = {
        let c = st.db.lock();
        ideas.iter().filter(|i| crate::power::is_on(&c, i.id)).map(|i| i.id).collect::<std::collections::BTreeSet<i64>>()
    };
    let now = db::now();
    let grace = db::get_setting(&st.db.lock(), "grace_secs").and_then(|v| v.trim().parse::<i64>().ok()).filter(|v| *v >= 0).unwrap_or(90);
    ideas.into_iter().find(|i| {
        on.contains(&i.id)
            && (i.status == "inbox" || i.status == "active")
            && i.current_stage().is_some()
            && !crate::remote::held(st, i.id)
            && !(i.status == "inbox" && now - i.updated < grace)
    })
}

/// Switch to another account when the one an idea is pinned to cannot work now (out of quota, at its limit, cannot
/// connect)? Setting `account_switch`: "auto" (default) or "wait" (keep waiting for that account) (ISSUE-102).
fn auto_switch(st: &AppState) -> bool {
    crate::fallback::mode(&st.db.lock()) != "wait"
}

/// The account that works on an idea pinned to one: the pinned account while it may work, else its backups in order
/// (the idea's own, then the ones for every idea — ISSUE-176). When none may work: "auto" lets the account the bot is
/// using do the step (None), "list" and "wait" wait for the pinned account (ISSUE-102).
fn pinned_now(st: &AppState, idea_id: i64) -> Option<String> {
    let p = crate::idea_ai::pinned_account(&st.db.lock(), idea_id)?;
    let mode = crate::fallback::mode(&st.db.lock());
    if mode == "wait" {
        return Some(p);
    }
    let chain = crate::fallback::chain(&st.db.lock(), idea_id, &p);
    let allowed = |a: &String| st.rt.lock().acct_allowed.get(a).map(|x| x.0).unwrap_or(true);
    if let Some(a) = chain.iter().find(|a| allowed(a)) {
        return Some(a.clone());
    }
    if mode == "auto" { None } else { Some(p) }
}

/// A waiting idea that the owner pinned to an account, when that account may work right now (its own quota decides).
fn next_pinned_idea(st: &AppState) -> Option<Idea> {
    let (ideas, allowed) = {
        let ideas = db::list_ideas(&st.db.lock()).ok()?;
        let rt = st.rt.lock();
        (ideas, rt.acct_allowed.iter().filter(|(_, v)| v.0).map(|(k, _)| k.clone()).collect::<std::collections::BTreeSet<String>>())
    };
    let now = db::now();
    let grace = db::get_setting(&st.db.lock(), "grace_secs").and_then(|v| v.trim().parse::<i64>().ok()).filter(|v| *v >= 0).unwrap_or(90);
    ideas.into_iter().find(|i| {
        (i.status == "inbox" || i.status == "active")
            && i.current_stage().is_some()
            && !crate::remote::held(st, i.id)
            && !(i.status == "inbox" && now - i.updated < grace)
            && pinned_now(st, i.id).is_some_and(|a| allowed.contains(&a))
    })
}

/// Full mode (setting "full_mode" = 1): on until the owner switches it off, kept across restarts.
pub fn full_mode(st: &AppState) -> bool {
    db::get_setting(&st.db.lock(), "full_mode").as_deref() == Some("1")
}

fn next_idea(st: &AppState) -> Option<Idea> {
    let ideas = db::list_ideas(&st.db.lock()).ok()?;
    let current = st.rt.lock().account.as_ref().map(|a| a.id.clone());
    let now = db::now();
    let grace = db::get_setting(&st.db.lock(), "grace_secs").and_then(|v| v.trim().parse::<i64>().ok()).filter(|v| *v >= 0).unwrap_or(90);
    ideas
        .into_iter()
        // ideas the owner is driving through Remote Control are left alone
        .find(|i| {
            (i.status == "inbox" || i.status == "active")
                && i.current_stage().is_some()
                && !crate::remote::held(st, i.id)
                // a just-typed (or just-edited) idea waits a little: time to notice a slip and fix the text
                && !(i.status == "inbox" && now - i.updated < grace)
                // an idea pinned to another account waits for that account (next_pinned_idea)
                && pinned_now(st, i.id).map(|a| Some(&a) == current.as_ref()).unwrap_or(true)
        })
}

fn import_inbox(app: &AppHandle) {
    let st = app.state::<AppState>();
    let mut dirs = vec![st.ws.join("inbox")];
    if let Some(s) = crate::sync::sync_dir(&st).filter(|_| !crate::sync::is_follower(&st)) {
        dirs.push(s.join("inbox"));
    }
    if let Some(extra) = db::get_setting(&st.db.lock(), "extra_inbox") {
        dirs.extend(extra.split(';').map(str::trim).filter(|x| !x.is_empty()).map(std::path::PathBuf::from));
    }
    for dir in dirs {
        import_dir(&st, &dir);
    }
}

fn import_dir(st: &AppState, dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
        if !p.is_file() || !(ext == "md" || ext == "txt") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&p) {
            let ok = match crate::sync::forward(st, "add", serde_json::json!({ "text": text })) {
                Some(r) => r.is_ok(),
                None => add_idea(st, &text).is_ok(),
            };
            if !text.trim().is_empty() && ok {
                let done = dir.join("imported");
                let _ = std::fs::create_dir_all(&done);
                let _ = std::fs::rename(&p, done.join(e.file_name()));
            }
        }
    }
}

/// Parse a one-line idea ("!" = urgent, "?" = research only) and create its folder.
pub fn add_idea(st: &AppState, text: &str) -> anyhow::Result<i64> {
    add_idea_in(st, text, None)
}

/// Same, filed under a set: "work" or "personal" (None = the owner's last choice).
pub fn add_idea_in(st: &AppState, text: &str, scope: Option<&str>) -> anyhow::Result<i64> {
    add_job(st, text, scope, "ideas")
}

/// A new job in its own area of the workspace: "ideas", or "images" / "videos" for a picture or video job
/// (ISSUE-194) — its folder is made there from the start.
pub fn add_job(st: &AppState, text: &str, scope: Option<&str>, area: &str) -> anyhow::Result<i64> {
    let mut t = text.trim();
    let mut priority = 0;
    let mut research_only = false;
    loop {
        if let Some(r) = t.strip_prefix('!') {
            priority = 1;
            t = r.trim_start();
        } else if let Some(r) = t.strip_prefix('?') {
            research_only = true;
            t = r.trim_start();
        } else {
            break;
        }
    }
    anyhow::ensure!(!t.is_empty(), "ไอเดียว่าง");
    // a readable stand-in until the short summary title arrives (naming.rs)
    let title = crate::naming::fallback_title(t);
    let c = st.db.lock();
    let next_id: i64 = c.query_row("SELECT COALESCE(MAX(id),0)+1 FROM ideas", [], |r| r.get(0))?;
    let slug = workspace::make_slug(next_id, &title);
    workspace::create_idea_folder_in(&st.ws, &slug, area, &title, t)?;
    let id = db::insert_idea(&c, &slug, &title, t, priority, research_only)?;
    let scope = db::norm_scope(&scope.map(String::from).or_else(|| db::get_setting(&c, "scope_default")).unwrap_or_default());
    if scope == "work" {
        db::set_scope(&c, id, scope)?;
    }
    db::log_event(&c, "added", Some(id), &format!("จดไอเดีย: {title}"));
    drop(c);
    st.rt.lock().sync_dirty = true;
    st.wake.notify_one();
    Ok(id)
}

/// Language to talk to the owner in for this idea: what they typed when that is clear (unless
/// "follow my input" is switched off), otherwise the main language from settings. Rules only.
pub fn idea_lang(st: &AppState, idea: &Idea) -> String {
    let (main, follow) = {
        let c = st.db.lock();
        (db::get_setting(&c, "language").unwrap_or_default(), db::get_setting(&c, "lang_follow").as_deref() != Some("0"))
    };
    crate::lang::resolve(&main, follow, &format!("{}\n{}", idea.title, idea.body))
}

/// A tier forced in settings (per stage first, then global); "auto" or unset = router decides.
/// Claude family names from older settings (haiku/sonnet/opus) still work.
fn forced_model(st: &AppState, stage: &str, idea_id: i64, acct: Option<&crate::accounts::Account>) -> Option<String> {
    let c = st.db.lock();
    // the idea's own model was chosen for the account it is pinned to: not applied on another one (that account is off)
    let mine = crate::idea_ai::get(&c, idea_id).filter(|a| a.account.is_empty() || acct.is_some_and(|x| x.id == a.account)).and_then(|a| a.model_forced().map(String::from));
    mine.or_else(|| db::get_setting(&c, &format!("model_{stage}")).filter(|v| !v.is_empty() && v != "auto"))
        // the account's own choice: set to a model name = manual, "auto" = the router decides
        .or_else(|| acct.filter(|a| !a.is_auto_model()).map(|a| a.model.trim().to_string()))
        .or_else(|| db::get_setting(&c, "model_default").filter(|v| !v.is_empty() && v != "auto"))
}

/// An effort forced in settings (per stage first, then global); unset or "auto" = the router decides.
/// In full-power mode only the idea's own effort counts: the general defaults are thrift settings, and full power is
/// the owner asking for the most this once.
fn forced_effort(st: &AppState, stage: &str, idea_id: i64, acct: Option<&crate::accounts::Account>, power: bool) -> Option<String> {
    let c = st.db.lock();
    let ok = |v: &String| ["low", "medium", "high", "xhigh"].contains(&v.as_str());
    let mine = crate::idea_ai::get(&c, idea_id).filter(|a| a.account.is_empty() || acct.is_some_and(|x| x.id == a.account)).and_then(|a| a.effort_forced().map(String::from));
    if power {
        return mine;
    }
    mine.or_else(|| db::get_setting(&c, &format!("effort_{stage}")).filter(ok))
        .or_else(|| acct.and_then(|a| a.forced_effort().map(String::from)))
        .or_else(|| db::get_setting(&c, "effort_default").filter(ok))
}

fn launch(app: AppHandle, idea: Idea, stage: String, forced: bool, power: bool) -> anyhow::Result<()> {
    let st = app.state::<AppState>();
    // the account that works on this idea: the one the owner pinned it to, else the one the bot is using
    let idea_cfg = crate::idea_ai::get(&st.db.lock(), idea.id);
    let account = {
        let pinned = pinned_now(&st, idea.id);
        let found = pinned.and_then(|id| crate::accounts::usable(&st.db.lock()).into_iter().find(|a| a.id == id));
        let chosen = found.or_else(|| st.rt.lock().account.clone());
        // say so when the bot moved this idea off the account it was pinned to
        let want = idea_cfg.as_ref().map(|a| a.account.clone()).filter(|a| !a.is_empty());
        if let (Some(w), Some(c)) = (want, chosen.as_ref()) {
            if w != c.id {
                let why = st.rt.lock().acct_allowed.get(&w).map(|x| x.1.clone()).unwrap_or_default();
                let msg = format!("#{} สลับบัญชีชั่วคราว: {w} ใช้ไม่ได้ตอนนี้ ({why}) — ใช้ {} ทำขั้นนี้แทน", idea.id, c.title());
                st.push_log(format!("🔀 {msg}"));
                db::log_event(&st.db.lock(), "run", Some(idea.id), &msg);
            }
        }
        chosen
    };
    let dir = workspace::idea_dir(&st.ws, &idea.slug);
    workspace::create_idea_folder(&st.ws, &idea.slug, &idea.title, &idea.body)?;
    if let Err(e) = workspace::ensure_repo(&dir, &idea, &crate::remote::ia_path()) {
        st.push_log(format!("[git] {e:#}"));
    }
    let others = {
        let c = st.db.lock();
        let all = db::list_ideas(&c)?;
        let others: Vec<Idea> = all.into_iter().filter(|i| i.id != idea.id).collect();
        workspace::write_inputs(&dir, &db::directive_rows(&c, idea.id)?, &db::questions(&c, Some(idea.id), false)?, &crate::providers::chosen(&c))?;
        workspace::ideas_summary_for_context(&others)
    };
    let _ = std::fs::remove_file(dir.join("STATUS.json"));
    let lang = idea_lang(&st, &idea);
    // a picture or short video made with code: a short brief, no skills or tools offered (media.rs, ISSUE-191)
    let lean = if stage == "build" && idea_cfg.as_ref().map(|c| c.team.is_empty()).unwrap_or(true) { crate::media::lean_prompt(&st, &idea) } else { None };
    let lean_run = lean.is_some();
    let prompt = lean.unwrap_or_else(|| prompts::build_prompt(&idea, &stage, &others, &lang));
    // the agent that runs it: statistics, probes and quota below are all this agent's / account's own
    let provider = account.as_ref().map(|a| a.kind.clone()).unwrap_or_else(|| crate::providers::chosen(&st.db.lock()));
    // surplus / scarcity are judged on the quota of the account that really runs it, not the main one
    let decision = {
        let rt = st.rt.lock();
        if power {
            rt.power_decision.clone()
        } else {
            account.as_ref().and_then(|a| rt.acct_decisions.get(&a.id).cloned()).unwrap_or_else(|| rt.decision.clone())
        }
    };
    // a failure on another stage (the idea moved on after it) is not this stage's trouble
    let routed = {
        let mut i = idea.clone();
        if i.fail_count > 0 {
            let last: Option<String> = st
                .db
                .lock()
                .query_row("SELECT stage FROM runs WHERE idea_id=?1 AND status NOT IN ('running','cancelled') ORDER BY id DESC LIMIT 1", [idea.id], |r| r.get(0))
                .ok();
            if last.is_some_and(|s| s != stage) {
                i.fail_count = 0;
            }
        }
        i
    };
    let stage_runs = crate::tuner::stage_runs(&st.db.lock(), &provider, &stage);
    let learned = crate::router::Learned { offset: st.rt.lock().policy.offset(&provider, &stage), probe: crate::tuner::should_probe(stage_runs) };
    let forced_m = forced_model(&st, &stage, idea.id, account.as_ref());
    let mut choice = if power {
        crate::router::choose_power(&stage, forced_m.as_deref())
    } else {
        crate::router::choose(&stage, &routed, &decision, forced_m.as_deref(), learned)
    };
    if lean_run {
        choice.tools = "Bash,Read,Write,Edit,Glob,Grep".into();
        choice.reason.push_str(" · งานสร้างสื่อแบบสั้น");
    }
    if let Some(e) = forced_effort(&st, &stage, idea.id, account.as_ref(), power) {
        choice.effort = e;
        choice.reason.push_str(" · ตั้ง effort ไว้เอง");
    }
    let minutes = prompts::stage(&stage).map(|s| s.minutes).unwrap_or(30);
    let (model_name, custom_cmd) = {
        let c = st.db.lock();
        // a tier name goes through the agent's tier map; anything else is an exact model the user typed
        let m = match crate::router::tier_of(&choice.model) {
            Some(t) => crate::providers::tier_model(&c, &provider, t),
            None => choice.model.clone(),
        };
        (m, db::get_setting(&c, "custom_cmd").unwrap_or_default())
    };
    // cost-aware pick: the model that has been cheapest per good run for this stage on this agent, or a listed model that
    // still needs evidence. Not for full power, a forced model, an idea in trouble, or a run that already probes a cheaper tier.
    let mut model_name = model_name;
    if !power && forced_m.is_none() && !choice.probed && !crate::router::in_trouble(&routed, &stage) {
        let usual = match crate::router::tier_of(&choice.model) {
            Some(t) => st.rt.lock().policy.version(&provider, t),
            None => Some(model_name.clone()),
        };
        let (mut rows, extras) = {
            let c = st.db.lock();
            (crate::economics::rows(&c), crate::economics::extras(&c))
        };
        crate::economics::fill(&mut rows, &st.root, &st.ws);
        let found = usual
            .and_then(|u| crate::economics::pick_from(&rows, &provider, &stage, &u))
            .map(|p| (p.model, p.note))
            .or_else(|| crate::economics::probe_extra(&rows, stage_runs, &provider, &stage, &extras).map(|m| (m, "ลองโมเดลในรายการเทียบราคา เพื่อเก็บสถิติ".to_string())));
        if let Some((m, note)) = found {
            choice.reason.push_str(&format!(" · {note}"));
            choice.model = m.clone();
            model_name = m;
        }
    }
    // a model this account cannot run (another provider's name, a Mistral API name for Vibe) is swapped for one it can
    if let Some(a) = account.as_ref() {
        let checks = crate::model_check::all(&st.db.lock());
        let (m, note) = crate::acct_models::fit(a, &st.root, &model_name, &checks);
        if let Some(n) = note {
            choice.reason.push_str(&format!(" · {n}"));
        }
        model_name = m;
    }
    let (week, five) = {
        let rt = st.rt.lock();
        // the quota of the account that really runs it
        let snap = account.as_ref().and_then(|a| rt.acct_snaps.get(&a.id)).or(rt.snap.as_ref());
        (snap.map(|s| s.week_pct), snap.map(|s| s.five_pct))
    };
    let run_id = {
        let c = st.db.lock();
        let id = db::start_run(&c, idea.id, &stage, &choice, week, five, &provider, &model_name, power, account.as_ref().map(|a| a.id.as_str()).unwrap_or(""))?;
        let label = prompts::stage(&stage).map(|s| s.label).unwrap_or("");
        db::log_event(&c, "run", Some(idea.id), &format!("เริ่ม{label}: {}", idea.title));
        id
    };
    // recipes for this run: one variant per family, copied into the idea folder (the agent may only work there)
    let mut offered_slugs: Vec<String> = vec![];
    {
        let c = st.db.lock();
        let mut offers = if lean_run { vec![] } else { crate::skills::select(&c) };
        // skills the owner named when adding the idea come first and are always offered
        if let Some(cfg) = idea_cfg.as_ref().filter(|_| !lean_run) {
            let mut pinned = crate::skills::pinned_offers(&c, &cfg.skills);
            offers.retain(|o| !pinned.iter().any(|p| p.slug == o.slug));
            pinned.extend(offers);
            offers = pinned;
        }
        crate::skills::record_offered(&c, run_id, &offers);
        crate::skills::materialize(&st.root, &dir, &offers);
        offered_slugs = offers.iter().map(|o| o.slug.clone()).collect();
        if !offers.is_empty() {
            let names: Vec<&str> = offers.iter().map(|o| o.name.as_str()).collect();
            drop(c);
            st.push_log(format!("🧰 สกิลที่เสนอให้รอบนี้: {}", names.join(", ")));
        }
    }
    let cancel = Arc::new(Notify::new());
    {
        let mut rt = st.rt.lock();
        rt.current = Some(CurrentRun {
            run_id,
            idea_id: idea.id,
            stage: stage.clone(),
            title: idea.title.clone(),
            started: db::now(),
            forced,
            power,
            deadline: db::now() + ((minutes + 5) * 60) as i64,
            stage_no: idea.stage_idx + 1,
            stage_total: idea.recipe.len() as i64,
            last_activity: db::now(),
            // shown at once: the first message of an agent can take a few minutes (it loads its skills and reads the plan)
            last_line: format!("⏳ กำลังเปิด {} … ข้อความแรกอาจใช้เวลา 1–3 นาที (อ่านแผนและโหลดสกิล)", crate::providers::label(&provider)),
            lang: lang.clone(),
            provider: crate::providers::label(&provider),
            model: crate::modelname::label(&provider, None, if model_name.is_empty() { &choice.model } else { &model_name }),
            account: account.as_ref().map(|a| if a.label.trim().is_empty() { a.id.clone() } else { a.label.clone() }).unwrap_or_default(),
            account_id: account.as_ref().map(|a| a.id.clone()).unwrap_or_default(),
        });
        rt.cancel = Some(cancel.clone());
        rt.live_log.clear();
    }
    st.push_log(format!(
        "▶ {} — {} ({} · {}{} · {} — {})",
        idea.title,
        stage,
        crate::providers::label(&provider),
        choice.model,
        if model_name.is_empty() { String::new() } else { format!(" = {model_name}") },
        choice.effort,
        choice.reason
    ));

    // team mode (teams.rs + team.rs): the idea's team, led by this run's AI — any AI that takes tools (MCP)
    let team = idea_cfg.as_ref().map(|c| c.team.clone()).filter(|t| !t.is_empty()).and_then(|t| crate::teams::find(&st.root, &t));
    let needs_name = account.as_ref().and_then(|a| crate::catalog::vendor(&a.vendor_id())).is_some_and(crate::catalog::needs_model_name);
    let lead_account = account.as_ref().map(|a| a.id.clone()).unwrap_or_default();
    let team_on = match &team {
        Some(t) => match crate::team::applies(&provider, &stage, crate::video::ia_exe().is_some()) {
            Ok(()) => true,
            Err(why) => {
                st.push_log(format!("👥 ทีม {}: {why}", t.name));
                false
            }
        },
        None => false,
    };
    let subagents_ok = team_on && crate::team::subagents_ok(&provider, needs_name);
    // a Claude lead uses `ask_other_ai` only when someone works on another account; every other lead always does
    let team_roles: Vec<crate::roles::Role> = team.as_ref().filter(|_| team_on).map(|t| crate::teams::members(&st.root, t)).unwrap_or_default();
    let team_others = team_on && (!subagents_ok || team_roles.iter().any(|r| !r.account.is_empty()) || !crate::team::other_accounts(&st.db.lock(), &lead_account).is_empty());
    let prompt = match team.as_ref().filter(|_| team_on) {
        Some(t) => {
            let helpers = t.helpers.max(1);
            st.push_log(format!(
                "👥 ทีม {} {}: หัวหน้า {} · สมาชิก {}",
                t.emoji,
                t.name,
                if lead_account.is_empty() { provider.clone() } else { lead_account.clone() },
                if team_roles.is_empty() { "ผู้ช่วยทั่วไป".to_string() } else { team_roles.iter().map(|r| r.name.clone()).collect::<Vec<_>>().join(", ") }
            ));
            let how = if subagents_ok { format!("{}{}", crate::team::prompt(helpers), if team_others { crate::team::prompt_others() } else { "" }) } else { crate::team::prompt_any(helpers) };
            format!("{prompt}{how}{}", crate::roles::team_prompt(&t.name, &team_roles, &lead_account, subagents_ok))
        }
        None => prompt,
    };

    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        let log_path = dir.join("logs").join(format!("run-{run_id:05}-{stage}.jsonl"));
        let app2 = app.clone();
        let app3 = app.clone();
        let res = runner::run(
            runner::RunSpec {
                cwd: &dir,
                prompt,
                provider,
                model: model_name,
                effort: choice.effort,
                tools: choice.tools,
                custom_cmd,
                timeout_mins: minutes + 5,
                log_path: &log_path,
                lang: &lang,
                env: {
                    let mut env = account.as_ref().map(|a| crate::accounts::env_with_secret(a, &st.root)).unwrap_or_default();
                    if subagents_ok {
                        if let Some(p) = crate::team::agents_file(&st.root, &team_roles) {
                            env.push((crate::team::TEAM_ENV.into(), p.to_string_lossy().into_owned()));
                        }
                    }
                    // tools (MCP) that a skill offered to this run needs (mcp.rs) — only those, they cost tokens every turn
                    let mut extra: Vec<(String, serde_json::Value)> = if team_others { crate::team::team_server(idea.id, &lead_account).into_iter().collect() } else { vec![] };
                    extra.extend(crate::media::mcp_entry(&st, idea.id)); // generate_image (ISSUE-183)
                    // + the tools picked for this idea with "/" (ISSUE-171), and TOOLS.md says how to use each
                    let picked = crate::mcp::idea_tools(&st.db.lock(), idea.id);
                    let tools = if lean_run { vec![] } else { crate::mcp::for_idea(&st.root, &picked, &offered_slugs) };
                    if lean_run {
                        extra.clear();
                    }
                    crate::mcp::write_tools_md(&workspace::idea_dir(&st.ws, &idea.slug), &tools);
                    if let Some(p) = crate::mcp::config_for(&st.root, &tools, &format!("idea{}", idea.id), &extra) {
                        let mut names: Vec<String> = tools.iter().map(|s| s.id.clone()).collect();
                        names.extend(extra.iter().map(|(k, _)| k.clone()));
                        st.push_log(format!("🔌 เครื่องมือ (MCP) ที่ให้รอบนี้: {}", names.join(", ")));
                        env.push((crate::runner::MCP_CONFIG_ENV.into(), p.to_string_lossy().into_owned()));
                    }
                    env
                },
            },
            cancel,
            move |line| {
                let st = app2.state::<AppState>();
                if let Some(c) = st.rt.lock().current.as_mut() {
                    c.last_activity = db::now();
                    if let Some(l) = line.lines().rev().find(|l| !l.trim().is_empty()) {
                        c.last_line = l.trim().chars().take(160).collect();
                    }
                }
                if !line.is_empty() {
                    st.push_log(line);
                    let _ = app2.emit("live-log", ());
                }
            },
            move |q| {
                // live quota while the bot works; the loop re-checks limits right away
                let st = app3.state::<AppState>();
                let changed = st.rt.lock().snap.as_ref().map(|s| (s.five_pct - q.five_pct).abs() >= 1.0).unwrap_or(true);
                st.rt.lock().snap = Some(q);
                if changed {
                    st.wake.notify_one();
                }
            },
        )
        .await;
        let outcome = res.unwrap_or_else(|e| runner::Outcome {
            status: "error".into(),
            error: Some(format!("{e:#}")),
            ..Default::default()
        });
        if let Err(e) = finish(&app, idea.id, run_id, &stage, &outcome) {
            st.push_log(format!("[finish] {e:#}"));
        }
        {
            let mut rt = st.rt.lock();
            rt.current = None;
            rt.cancel = None;
            rt.last_fetch = 0; // refresh quota right after a run
            rt.sync_dirty = true;
            rt.last_learn = 0; // re-learn the model policy with this run's result
        }
        st.wake.notify_one();
        let _ = app.emit("state-changed", ());
    });
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct StatusFile {
    summary: Option<String>,
    title: Option<String>,
    /// short English name for the folder (clarify stage), e.g. "phi peaks card game"
    slug_en: Option<String>,
    intents: Option<Vec<String>>,
    recipe: Option<Vec<String>>,
    recipe_remaining: Option<Vec<String>>,
    verdict: Option<String>,
    questions: Vec<StatusQuestion>,
    repeat: bool,
    ready: Option<Ready>,
    knowledge: bool,
    needs_from_user: Vec<String>,
    /// skills the agent really opened and followed this run
    skills_used: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct StatusQuestion {
    q: String,
    options: Vec<String>,
    guess: Option<String>,
}

#[derive(Debug, Default, Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Ready {
    pub how_to_run: String,
    pub cwd: String,
    /// a file to open with its default app (e.g. index.html), relative to the idea folder
    pub open: String,
}

fn clean_recipe(v: Vec<String>, research_only: bool) -> Vec<String> {
    v.into_iter()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| prompts::is_known(s))
        .filter(|s| !research_only || matches!(s.as_str(), "research" | "verdict" | "learn" | "experiment"))
        .collect()
}

fn finish(app: &AppHandle, idea_id: i64, run_id: i64, stage: &str, out: &runner::Outcome) -> anyhow::Result<()> {
    let st = app.state::<AppState>();
    let mut idea = db::get_idea(&st.db.lock(), idea_id)?;
    let dir = workspace::idea_dir(&st.ws, &idea.slug);
    let status_path = dir.join("STATUS.json");
    let status: Option<StatusFile> = std::fs::read_to_string(&status_path)
        .ok()
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok());
    if status_path.exists() {
        let _ = std::fs::rename(&status_path, dir.join("logs").join(format!("status-{run_id:05}.json")));
    }
    // the agent ended "fine" but left no STATUS.json: nothing was done (a weak model that misread its task said the
    // task file was empty and stopped) — count it as a failed try instead of moving the idea on
    let adjusted;
    let out = if out.status == "ok" && status.is_none() {
        let mut o = out.clone();
        o.status = "error".into();
        // the agent's last words, from the live log of this run
        let said = st.rt.lock().live_log.iter().rev().map(|l| l.trim_start_matches("💬").trim()).find(|l| !l.is_empty() && !l.starts_with('✓') && !l.starts_with('>')).unwrap_or("").chars().take(200).collect::<String>();
        o.error = Some(format!("AI จบรอบโดยไม่ได้ส่งผลงาน (ไม่มี STATUS.json) — มักเป็นเพราะโมเดลอ่านคำสั่งไม่ครบหรือเล็กเกินไป แอปจะตรวจโมเดลนี้ใหม่ และรอบถัดไปจะใช้โมเดลที่ผ่านการตรวจ · AI ตอบว่า: {said}"));
        // try this model again with the check job: if it is chat-only, the next run moves to one that passed
        let (kind, model): (String, String) = st.db.lock().query_row("SELECT COALESCE(provider,''), COALESCE(model_used,'') FROM runs WHERE id=?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or_default();
        let acct: String = st.db.lock().query_row("SELECT COALESCE(account,'') FROM runs WHERE id=?1", [run_id], |r| r.get(0)).unwrap_or_default();
        // OmniRoute's models are filed apart from Claude's even though Claude Code runs them
        let kind = crate::accounts::find(&st.db.lock(), &acct).map(|a| crate::model_check::check_kind(&a)).unwrap_or(kind);
        if crate::model_check::applies(&kind) && !model.is_empty() {
            crate::model_check::retry(&st.db.lock(), &crate::model_check::key(&kind, &model));
            crate::model_check::enqueue_front(&acct, &[model]);
        }
        adjusted = o;
        &adjusted
    } else {
        out
    };

    let (week_after, five_after) = {
        let rt = st.rt.lock();
        (rt.snap.as_ref().map(|s| s.week_pct), rt.snap.as_ref().map(|s| s.five_pct))
    };
    db::finish_run(
        &st.db.lock(),
        &db::Run {
            id: run_id,
            status: out.status.clone(),
            input_tokens: out.input_tokens,
            output_tokens: out.output_tokens,
            cache_read: out.cache_read,
            cache_write: out.cache_write,
            cost_usd: out.cost_usd,
            num_turns: out.num_turns,
            session_id: out.session_id.clone(),
            model_id: out.model_id.clone(),
            week_after,
            five_after,
            error: out.error.clone(),
            ..Default::default()
        },
    )?;
    // a Codex run leaves its conversation id: the chat continues the same thread, and `codex resume <id>` opens it in Codex
    if let (Some(tid), Some(a)) = (out.session_id.as_deref(), st.rt.lock().account.clone()) {
        if a.kind == "codex" {
            let _ = db::set_setting(&st.db.lock(), &format!("codex_tid_{idea_id}"), &format!("{}|{tid}", a.id));
        }
    }
    {
        // which offered skills were really used (the agent's own report + the marker left when a skill file is read)
        let reported = status.as_ref().map(|s| s.skills_used.clone()).unwrap_or_default();
        let log = dir.join("logs").join(format!("run-{run_id:05}-{stage}.jsonl"));
        crate::skills::finish_run(&st.db.lock(), run_id, &log, &reported);
        // parts a Claude lead gave to its own helpers (subagents) — the other parts are recorded as they are handed out
        crate::db::team_parts_from_log(&st.db.lock(), idea_id, &log);
    }

    // OmniRoute: which provider/model really did this run (the run itself only knows "auto/coding" or a combo)
    {
        let (acct, started, ended): (String, i64, i64) = st
            .db
            .lock()
            .query_row("SELECT COALESCE(account,''), started, COALESCE(ended, strftime('%s','now')) FROM runs WHERE id=?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap_or_default();
        if let Some(a) = crate::accounts::find(&st.db.lock(), &acct).filter(crate::omniroute::is) {
            let (app, key) = (app.clone(), crate::accounts::secret(&st.root, &a.id));
            std::thread::spawn(move || {
                if let Some(s) = crate::omniroute::served(&a, key.as_deref(), started, ended.max(crate::db::now())) {
                    let st = app.state::<AppState>();
                    let msg = format!("🔀 OmniRoute ส่งงานรอบนี้ไปที่ {s}");
                    st.push_log(msg.clone());
                    db::log_event(&st.db.lock(), "run", Some(idea_id), &msg);
                }
            });
        }
    }
    // every problem is written down in the idea's ISSUES.md with its likely cause and what to do
    if matches!(out.status.as_str(), "error" | "timeout" | "rate_limited") {
        workspace::log_issue(&dir, run_id, stage, &out.status, out.error.as_deref().unwrap_or(""), false);
    }
    // if the user archived/stopped the idea meanwhile, only record the run
    if !(idea.status == "inbox" || idea.status == "active") {
        return Ok(());
    }

    match out.status.as_str() {
        "cancelled" => return Ok(()),
        "rate_limited" => {
            let now = db::now();
            let account: String = st.db.lock().query_row("SELECT COALESCE(account,'') FROM runs WHERE id=?1", [run_id], |r| r.get(0)).unwrap_or_default();
            if account.is_empty() {
                st.rt.lock().cooldown_until = now + 20 * 60;
                db::log_event(&st.db.lock(), "limit", Some(idea_id), "ชนลิมิต — พัก 20 นาทีแล้วลองใหม่");
            } else {
                // only this account waits (until its quota is back); the others carry on
                let text = out.error.clone().unwrap_or_default();
                let snap = st.rt.lock().acct_snaps.get(&account).cloned();
                let acct = crate::accounts::find(&st.db.lock(), &account);
                if let Some(a) = acct.as_ref().filter(|a| crate::model_check::applies(&crate::model_check::check_kind(a)) && crate::acct_models::model_level_limit(&text)) {
                    let model: String = st.db.lock().query_row("SELECT COALESCE(model_used,'') FROM runs WHERE id=?1", [run_id], |r| r.get(0)).unwrap_or_default();
                    let checks = crate::model_check::all(&st.db.lock());
                    if let Some(next) = (!model.is_empty()).then(|| crate::acct_models::alternative(a, &model, &checks, now)).flatten() {
                        let until = crate::limits::parse_reset(&text, now).unwrap_or(now + 15 * 60).clamp(now + 60, now + 6 * 3600);
                        crate::acct_models::lock_model(&a.id, &model, until);
                        let msg = format!("โมเดล {model} ของ {} ติดลิมิตเฉพาะตัว — พักโมเดลนี้ถึง {} ระหว่างนี้ใช้ {next} แทน (บัญชีไม่ต้องรอ)", a.title(), crate::limits::when_text(until, now));
                        st.push_log(format!("⏳ {msg}"));
                        db::log_event(&st.db.lock(), "limit", Some(idea_id), &msg);
                        return Ok(());
                    }
                }
                let until = crate::vendor_limits::limit_until(acct.as_ref(), &text, snap.as_ref(), now);
                let why = crate::limits::why(&text);
                let name = acct.map(|a| a.title()).unwrap_or_else(|| account.clone());
                crate::limits::set(&st.db.lock(), &account, until, &why);
                let msg = format!("{name} ชนลิมิต: {why} — รอถึง {} แล้วจะเริ่มใหม่เอง", crate::limits::when_text(until, now));
                st.push_log(format!("⏳ {msg}"));
                db::log_event(&st.db.lock(), "limit", Some(idea_id), &msg);
                notify_idea(app, idea_id, &format!("⏳ {name} ติดลิมิต"), &msg);
            }
            return Ok(());
        }
        "error" => {
            // a connection problem (sign-in lost, bad key, certificate, network, no credit) is the account's, not the
            // idea's: hold the account, tell the owner, and let another account carry on (ISSUE-099)
            let account: String = st.db.lock().query_row("SELECT COALESCE(account,'') FROM runs WHERE id=?1", [run_id], |r| r.get(0)).unwrap_or_default();
            let acct = if account.is_empty() { None } else { crate::accounts::find(&st.db.lock(), &account) };
            if let Some(a) = acct {
                let text = out.error.clone().unwrap_or_default();
                if let Some(d) = crate::connect::diagnose(&text, a.uses_key()).filter(|d| d.kind != "model") {
                    let now = db::now();
                    crate::connect::park(&st.db.lock(), &a.id, &d, now + crate::connect::hold_secs(d.kind));
                    let others = crate::accounts::usable(&st.db.lock()).iter().any(|x| x.id != a.id);
                    let msg = format!("{} เชื่อมต่อไม่ได้: {} — {}{}", a.title(), d.cause, d.fix, if others { " ระหว่างนี้บอทใช้บัญชีอื่นทำต่อ" } else { "" });
                    st.push_log(format!("🔌 {msg}"));
                    db::log_event(&st.db.lock(), "error", Some(idea_id), &msg);
                    notify_idea(app, idea_id, &format!("🔌 {} เชื่อมต่อไม่ได้", a.title()), &msg);
                    st.wake.notify_one();
                    return Ok(());
                }
            }
            idea.fail_count += 1;
            if idea.fail_count >= 3 {
                idea.status = "failed".into();
                idea.summary = format!("ทำขั้น {stage} ไม่สำเร็จ 3 ครั้ง: {}", out.error.clone().unwrap_or_default().chars().take(120).collect::<String>());
                notify_idea(app, idea.id, &format!("⚠️ ไอเดียติดปัญหา · #{}", idea.id), &format!("{} — ดูสาเหตุและวิธีแก้ในแท็บ “ปัญหา”", idea.title));
            }
            db::save_idea(&st.db.lock(), &idea)?;
            db::log_event(&st.db.lock(), "error", Some(idea_id), &format!("ขั้น {stage} ผิดพลาด"));
            return Ok(());
        }
        _ => {}
    }

    if idea.fail_count > 0 {
        workspace::log_issue(&dir, run_id, stage, "recovered", &format!("{}", idea.fail_count), true);
    }
    idea.fail_count = 0;
    let timed_out = out.status == "timeout";
    let s = status.unwrap_or_default();
    if let Some(sum) = s.summary.as_ref().filter(|x| !x.trim().is_empty()) {
        let _ = st.db.lock().execute("UPDATE runs SET summary=?2 WHERE id=?1", rusqlite::params![run_id, sum.trim()]);
    }
    if let Some(sum) = s.summary.as_ref().filter(|x| !x.trim().is_empty()) {
        idea.summary = sum.trim().to_string();
    }
    // keep at most 3 open questions per idea so the user isn't buried
    let existing = db::questions(&st.db.lock(), Some(idea.id), false)?;
    let mut open = existing.iter().filter(|q| q.answer.is_none()).count();
    for q in s.questions.iter().filter(|q| !q.q.trim().is_empty()) {
        if open >= 3 || existing.iter().any(|e| e.question == q.q.trim()) {
            continue;
        }
        db::insert_question(&st.db.lock(), idea.id, q.q.trim(), &q.options, q.guess.as_deref())?;
        open += 1;
    }
    if let Some(r) = s.ready.as_ref().filter(|r| !r.how_to_run.trim().is_empty() || !r.open.trim().is_empty()) {
        idea.run_cmd = Some(serde_json::to_string(r)?);
    }
    if s.knowledge {
        idea.knowledge = true;
        if let Ok(k) = std::fs::read_to_string(dir.join("KNOWLEDGE.md")) {
            let _ = std::fs::write(st.ws.join("knowledge").join(format!("{}.md", idea.slug)), k);
        }
    }
    for n in s.needs_from_user {
        if !idea.needs.contains(&n) {
            idea.needs.push(n);
        }
    }

    let mut english: Option<String> = None;
    match stage {
        "clarify" => {
            if let Some(t) = s.title.filter(|t| !t.trim().is_empty()) {
                idea.title = t.trim().chars().take(60).collect();
            }
            english = s.slug_en.filter(|t| !t.trim().is_empty());
            if let Some(i) = s.intents {
                idea.intents = i;
            }
            let mut recipe = clean_recipe(s.recipe.unwrap_or_default(), idea.research_only);
            if recipe.is_empty() {
                recipe = vec!["research".into(), "verdict".into()];
            }
            idea.recipe = recipe;
            idea.stage_idx = 0;
            idea.status = "active".into();
        }
        _ if idea.recipe.get(idea.stage_idx as usize).map(String::as_str) != Some(stage) => {
            // the user steered this idea while the stage was running; keep their new plan
            if let Some(v) = s.verdict {
                idea.verdict = Some(v.to_uppercase());
            }
        }
        _ => {
            let at = (idea.stage_idx as usize).min(idea.recipe.len());
            if let Some(rest) = s.recipe_remaining {
                let mut r: Vec<String> = idea.recipe[..(at + 1).min(idea.recipe.len())].to_vec();
                r.extend(clean_recipe(rest, idea.research_only));
                idea.recipe = r;
            }
            if let Some(v) = s.verdict {
                idea.verdict = Some(v.to_uppercase());
            }
            let again = (s.repeat || (timed_out && stage == "build")) && idea.repeat_count < MAX_REPEATS;
            if again {
                idea.repeat_count += 1;
            } else {
                idea.stage_idx += 1;
                idea.repeat_count = 0;
            }
            if stage == "verdict" && idea.verdict.as_deref() == Some("NO-GO") {
                idea.stage_idx = idea.recipe.len() as i64;
            }
        }
    }

    let finished = idea.status == "active" && idea.stage_idx as usize >= idea.recipe.len();
    if finished {
        idea.status = if idea.run_cmd.is_some() { "ready".into() } else { "done".into() };
    }
    db::save_idea(&st.db.lock(), &idea)?;
    let label = prompts::stage(stage).map(|s| s.label).unwrap_or(stage);
    // history for every idea: one commit per stage, so any agent/tool can diff or roll back
    let _ = workspace::ensure_repo(&dir, &idea, &crate::remote::ia_path());
    workspace::commit(&dir, &format!("bot: {label} — {}", idea.title));
    if let Some(en) = english {
        if let Err(e) = rename_to_english(&st, &mut idea, &en) {
            st.push_log(format!("[rename] {e:#}"));
        }
    }
    db::log_event(&st.db.lock(), "stage", Some(idea.id), &format!("{label}เสร็จ: {}", idea.title));
    // progress to the phone after every stage (the final "ready / finished" message is sent separately)
    if !finished && db::get_setting(&st.db.lock(), "telegram_progress").as_deref() != Some("0") {
        crate::chat::push(app, format!("⏳ #{} {} — {label}เสร็จ ({}/{})", idea.id, idea.title, idea.stage_idx, idea.recipe.len()));
    }
    if finished {
        let (t, b) = if idea.status == "ready" {
            ("▶ พร้อมใช้งานแล้ว", format!("ไอเดีย #{}: {} — เปิดแอปแล้วกด ▶ ลองเล่น", idea.id, idea.title))
        } else {
            ("✓ ไอเดียเสร็จแล้ว", format!("ไอเดีย #{}: {} — {}", idea.id, idea.title, idea.summary))
        };
        db::log_event(&st.db.lock(), "finished", Some(idea.id), &format!("{t}: {}", idea.title));
        notify_idea(app, idea.id, &format!("{t} · #{}", idea.id), &b);
    }
    Ok(())
}

/// Give a folder that is only `idea-0016` its English name (`idea-0016-shared-group-calendar`) so
/// it can be recognised at a glance. Skipped while a live session works inside the folder.
pub fn rename_to_english(st: &AppState, idea: &mut Idea, english: &str) -> anyhow::Result<()> {
    // an automatic name made from stray Latin words in a Thai text ("idea-0024-discord") is replaced too
    if !crate::naming::auto_slug(idea) || st.rt.lock().sessions.contains_key(&idea.id) {
        return Ok(());
    }
    let Some(new) = workspace::slug_with_english(idea.id, english) else { return Ok(()) };
    move_folder(st, idea, &new)
}

/// Move an idea's folder (and its knowledge note and synced copy) to a new name.
pub fn move_folder(st: &AppState, idea: &mut Idea, new: &str) -> anyhow::Result<()> {
    if st.rt.lock().sessions.contains_key(&idea.id) {
        return Ok(()); // a chat session works inside it now
    }
    let new = new.to_string();
    let (from, to) = (workspace::idea_dir(&st.ws, &idea.slug), workspace::renamed_dir(&st.ws, &idea.slug, &new));
    let area = workspace::area_of(&st.ws, &idea.slug);
    if to.exists() {
        anyhow::bail!("{} มีอยู่แล้ว", to.display());
    }
    std::fs::rename(&from, &to)?;
    let k = st.ws.join("knowledge");
    let _ = std::fs::rename(k.join(format!("{}.md", idea.slug)), k.join(format!("{new}.md")));
    if let Some(sd) = crate::sync::sync_dir(st) {
        let w = sd.join("workspace").join(area);
        let _ = std::fs::rename(w.join(&idea.slug), w.join(&new));
    }
    db::set_slug(&st.db.lock(), idea.id, &new)?;
    db::log_event(&st.db.lock(), "rename", Some(idea.id), &format!("ตั้งชื่อโฟลเดอร์ {} → {new}", idea.slug));
    idea.slug = new;
    Ok(())
}

/// Change the text of an idea after it was added (a slip of the Enter key, a better wording).
/// Before the bot has gone beyond interpretation the idea starts over from a clean slate, so the
/// title, the English folder name and the plan all follow the new text; later, the bot is told.
pub fn edit_idea(st: &AppState, id: i64, text: &str) -> anyhow::Result<()> {
    let mut t = text.trim();
    let mut priority = None;
    let mut research_only = None;
    loop {
        if let Some(r) = t.strip_prefix('!') {
            priority = Some(1);
            t = r.trim_start();
        } else if let Some(r) = t.strip_prefix('?') {
            research_only = Some(true);
            t = r.trim_start();
        } else {
            break;
        }
    }
    anyhow::ensure!(!t.is_empty(), "ไอเดียว่าง");
    let title = crate::naming::fallback_title(t);
    crate::naming::retry(id);
    let mut idea = db::get_idea(&st.db.lock(), id)?;
    let old_slug = idea.slug.clone();
    let early = idea.status == "inbox" || idea.stage_idx <= 1;
    idea.title = title.clone();
    idea.body = t.to_string();
    if let Some(p) = priority {
        idea.priority = p;
    }
    if let Some(r) = research_only {
        idea.research_only = r;
    }
    // one lock for both questions: a second `rt.lock()` in the same expression waits for the first forever
    let busy = {
        let rt = st.rt.lock();
        rt.sessions.contains_key(&id) || rt.current.as_ref().map(|c| c.idea_id) == Some(id)
    };
    if early && !busy {
        idea.recipe.clear();
        idea.intents.clear();
        idea.stage_idx = 0;
        idea.summary.clear();
        idea.status = "inbox".into();
        idea.repeat_count = 0;
        idea.fail_count = 0;
        // folder name follows the new text again (the AI gives it an English name when it re-reads it)
        let new_slug = workspace::make_slug(id, &title);
        let (from, to) = (workspace::idea_dir(&st.ws, &old_slug), workspace::renamed_dir(&st.ws, &old_slug, &new_slug));
        if new_slug != old_slug && from.is_dir() && !to.exists() {
            std::fs::rename(&from, &to)?;
            let k = st.ws.join("knowledge");
            let _ = std::fs::rename(k.join(format!("{old_slug}.md")), k.join(format!("{new_slug}.md")));
            db::set_slug(&st.db.lock(), id, &new_slug)?;
            idea.slug = new_slug;
        }
    }
    db::save_idea(&st.db.lock(), &idea)?;
    workspace::rewrite_idea_md(&workspace::idea_dir(&st.ws, &idea.slug), &idea.title, &idea.body);
    db::log_event(&st.db.lock(), "edited", Some(id), &format!("แก้ข้อความไอเดีย: {title}"));
    if !early || busy {
        steer(st, id, &format!("เจ้าของแก้ข้อความไอเดียใหม่ (อ่าน IDEA.md ส่วน “ไอเดียจากเจ้าของ”): {title}"))?;
    }
    st.rt.lock().sync_dirty = true;
    st.wake.notify_one();
    Ok(())
}

/// Insert a "replan" step at the current position so the bot re-reads the new directive.
pub fn steer(st: &AppState, id: i64, directive: &str) -> anyhow::Result<()> {
    let c = st.db.lock();
    let mut idea = db::get_idea(&c, id)?;
    db::add_directive(&c, id, directive)?;
    // changing something that was ready/done: keep it out of "ready" until the owner says it works
    db::mark_fixing(&c, id);
    if idea.status != "inbox" {
        let at = (idea.stage_idx as usize).min(idea.recipe.len());
        idea.recipe.insert(at, "replan".into());
        idea.stage_idx = at as i64;
        idea.repeat_count = 0;
        idea.fail_count = 0;
        idea.status = "active".into();
    }
    db::save_idea(&c, &idea)?;
    db::bump(&c, id); // after the save: it writes the old order back
    db::log_event(&c, "steer", Some(id), &format!("สั่งงาน: {directive}"));
    drop(c);
    st.wake.notify_one();
    Ok(())
}

pub fn state_json(st: &AppState) -> serde_json::Value {
    // looked up before taking the runtime lock: it may start a short `where` process
    let providers = crate::providers::summary(&st.db.lock());
    let onboarded = db::get_setting(&st.db.lock(), "onboarded").as_deref() == Some("1");
    let seen_version = db::get_setting(&st.db.lock(), "seen_version");
    let shelf = crate::pausing::get(&st.db.lock());
    let full = full_mode(st);
    let (super_new, super_results) = { let c = st.db.lock(); if crate::super_auto::on(&c) { crate::super_auto::waiting(&c) } else { (0, 0) } };
    let (power_mode, power_ideas, agents, idea_ai, usable, limits) = {
        let c = st.db.lock();
        (crate::power::mode(&c), crate::power::ideas(&c), crate::agents::list(&c), crate::idea_ai::all_json(&c), crate::accounts::usable(&c), crate::limits::all_json(&c, db::now()))
    };
    // every account's quota in four plain parts, and the same as lines for ia / Telegram (ISSUE-193)
    let quota = crate::quota_parts::all(st);
    let quota_lines: Vec<String> = crate::quota_parts::overall(&quota).into_iter().chain(quota.iter().map(crate::quota_parts::line)).collect();
    // accounts that cannot connect now, with the cause and what to do: every screen can warn and offer the fix (ISSUE-099)
    let problems: Vec<serde_json::Value> = usable
        .iter()
        .filter_map(|a| {
            let p = crate::connect::parked(&st.db.lock(), &a.id, db::now());
            p.map(|mut p| {
                p["id"] = json!(a.id);
                p["title"] = json!(a.title());
                p
            })
        })
        .collect();
    let rt = st.rt.lock();
    json!({
        "decision": rt.decision,
        "snap": rt.snap,
        "snap_note": rt.snap_note,
        "current": rt.current,
        "force": rt.force,
        "account": rt.account.as_ref().map(|a| serde_json::json!({ "id": a.id, "label": a.title(), "kind": a.kind })),
        "power": { "allow": rt.power_decision.allow, "reason": rt.power_decision.reason, "mode": power_mode, "ideas": power_ideas },
        "paused": rt.paused,
        // paused before switching the PC off (or left open by a PC that went off): offered to carry on
        "shelf": shelf,
        "turbo_until": rt.turbo_until,
        "full_mode": full,
        "super_waiting": { "new": super_new, "results": super_results },
        "quota": quota,
        "quota_lines": quota_lines,
        "user_active": rt.user_active,
        "reserve_per_hour": rt.reserve_per_hour,
        "reserve_learned": rt.reserve_learned,
        "cooldown_until": rt.cooldown_until,
        "account_limits": limits,
        "account_problems": problems,
        "role": rt.role,
        "sessions": rt.sessions.values().collect::<Vec<_>>(),
        "agents": agents,
        "idea_ai": idea_ai,
        // each usable account's plan: its governor decision and the quota it reads
        "accounts": usable.iter().map(|a| serde_json::json!({
            "id": a.id, "label": a.title(), "kind": a.kind, "shared": a.shared_with_owner(),
            "decision": rt.acct_decisions.get(&a.id),
            "snap": rt.acct_snaps.get(&a.id),
            "limit": crate::vendor_limits::info(a).kind.id(),
            "active": rt.account.as_ref().map(|x| x.id == a.id).unwrap_or(false),
        })).collect::<Vec<_>>(),
        "version": env!("CARGO_PKG_VERSION"),
        "seen_version": seen_version,
        "providers": providers,
        "onboarded": onboarded,
        "holds": rt.holds.iter().filter(|(_, t)| **t > crate::db::now()).map(|(i, _)| *i).collect::<Vec<_>>(),
        "machine": crate::sync::machine(),
    })
}
