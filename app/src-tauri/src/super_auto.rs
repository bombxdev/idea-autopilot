//! Super Autopilot (ISSUE-186) — "Become a better me": with the PC left on, the bot keeps improving what it built
//! and looks for new ideas on its own, paced by the quota left over after the owner's ideas.
//!
//! One cycle: **think → prove → the owner decides**
//! 1. *scout* (cheap, ≤ once a day per target): play with a finished idea, read its reports, research the web →
//!    `PROPOSALS.json` (≤ 3 cards: why + sources, the change, the metric and pass rule, cost, impact, confidence, size).
//!    *scout_new* does the same for brand-new ideas from the owner's interests.
//! 2. rank by rules (no tokens): impact × confidence ÷ cost. A small, cheap card may start by itself when the owner
//!    allowed it; others wait for "ลอง / ไม่เอา".
//! 3. *trial*: the change is built as a **module on its own git branch** in a separate worktree (the idea folder and
//!    any open chat are untouched), measured before/after against its pass rule → `RESULT.json`. Big ones go in steps.
//! 4. the owner decides: **ประกอบเข้า** merges the branch into `main` as a trial, **ถอดออก** reverts only that merge
//!    (other modules stay), **ใส่กลับ** undoes the unplug, **รวมถาวร** settles it (branch removed, no more unplug),
//!    **ทิ้ง** deletes the branch — every step is plain git, so nothing is lost.
//! The lane runs only when no normal idea is waiting and the governor allows work, with its own daily cap.
//! Only the ideas the owner picked are scouted, in the owner's priority order (ISSUE-200): scouting every finished
//! idea round robin spent tokens on ideas nobody wanted improved. Each scout researches the market and takes stock of
//! what the idea already does well before it proposes anything, and says why the card is worth its cost.

use crate::db::{self, Idea};
use crate::state::{AppState, CurrentRun};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Notify;

type R<T> = Result<T, String>;

const MAX_STEPS: i64 = 4;
const SCOUT_EVERY: i64 = 7 * 24 * 3600;
const NEW_EVERY: i64 = 20 * 3600;

pub fn migrate(c: &Connection) {
    let _ = c.execute_batch(
        "CREATE TABLE IF NOT EXISTS proposals (
            id INTEGER PRIMARY KEY,
            ts INTEGER NOT NULL,
            kind TEXT NOT NULL,
            idea_id INTEGER,
            title TEXT NOT NULL,
            why TEXT NOT NULL DEFAULT '',
            sources TEXT NOT NULL DEFAULT '[]',
            change TEXT NOT NULL DEFAULT '',
            metric TEXT NOT NULL DEFAULT '',
            pass_rule TEXT NOT NULL DEFAULT '',
            est_pct REAL NOT NULL DEFAULT 1,
            impact INTEGER NOT NULL DEFAULT 3,
            confidence INTEGER NOT NULL DEFAULT 3,
            size TEXT NOT NULL DEFAULT 'M',
            state TEXT NOT NULL DEFAULT 'proposed',
            auto INTEGER NOT NULL DEFAULT 0,
            branch TEXT NOT NULL DEFAULT '',
            plug_sha TEXT NOT NULL DEFAULT '',
            plug_merge INTEGER NOT NULL DEFAULT 0,
            unplug_sha TEXT NOT NULL DEFAULT '',
            result TEXT NOT NULL DEFAULT '',
            result_note TEXT NOT NULL DEFAULT '',
            evidence TEXT NOT NULL DEFAULT '[]',
            steps INTEGER NOT NULL DEFAULT 0,
            updated INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS super_runs (
            id INTEGER PRIMARY KEY,
            ts INTEGER NOT NULL,
            kind TEXT NOT NULL,
            idea_id INTEGER,
            proposal_id INTEGER,
            week_before REAL,
            week_after REAL,
            status TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS super_scouted (target TEXT PRIMARY KEY, ts INTEGER NOT NULL);",
    );
    // what the market does and what the idea already does well (ISSUE-200); fails harmlessly once they exist
    let _ = c.execute("ALTER TABLE proposals ADD COLUMN market TEXT NOT NULL DEFAULT ''", []);
    let _ = c.execute("ALTER TABLE proposals ADD COLUMN fit TEXT NOT NULL DEFAULT ''", []);
    // the owner puts finished cards away (ISSUE-206)
    let _ = c.execute("ALTER TABLE proposals ADD COLUMN archived INTEGER NOT NULL DEFAULT 0", []);
    // finished cards are deleted, only their titles stay so the bot does not propose them again (ISSUE-214)
    let _ = c.execute("CREATE TABLE IF NOT EXISTS super_seen (kind TEXT NOT NULL, idea_id INTEGER NOT NULL DEFAULT 0, title TEXT NOT NULL)", []);
    let _ = c.execute_batch(
        "INSERT INTO super_seen(kind,idea_id,title) SELECT kind, IFNULL(idea_id,0), title FROM proposals
           WHERE archived=1 OR state IN ('merged','dropped','rejected') OR (state='kept' AND kind='new');
         DELETE FROM proposals WHERE archived=1 OR state IN ('merged','dropped','rejected') OR (state='kept' AND kind='new');
         UPDATE proposals SET state='stopped' WHERE state='measured' AND result_note LIKE 'รอบทดลองจบแบบ %';",
    );
}

/// A card that is over: its title is kept (not proposed again), the card goes.
fn forget(c: &Connection, id: i64) {
    let _ = c.execute("INSERT INTO super_seen(kind,idea_id,title) SELECT kind, IFNULL(idea_id,0), title FROM proposals WHERE id=?1", [id]);
    let _ = c.execute("DELETE FROM proposals WHERE id=?1", [id]);
}

/// A trial that ended without a result because it was stopped or broke, not because it finished.
pub fn broke(status: &str, result: &str) -> bool {
    result.is_empty() && status != "ok"
}

/// Why a run stopped, in words.
fn why_stopped(status: &str) -> &'static str {
    match status {
        "cancelled" => "ถูกยกเลิกกลางทาง",
        "stalled" => "ค้างไม่ขยับ",
        "timeout" => "หมดเวลา",
        "rate_limited" => "ชนลิมิตของ AI",
        _ => "เกิดข้อผิดพลาด",
    }
}

// ---------- settings ----------

fn setting(c: &Connection, k: &str) -> String {
    db::get_setting(c, k).unwrap_or_default()
}

/// Off until the owner allows it in Settings.
pub fn on(c: &Connection) -> bool {
    setting(c, "super_on") == "1"
}

/// A short break without turning the mode off (ISSUE-202): settings, picks and cards stay as they are.
pub fn paused(c: &Connection) -> bool {
    setting(c, "super_paused") == "1"
}

fn scope(c: &Connection) -> (bool, bool) {
    let s = setting(c, "super_scope");
    if s.trim().is_empty() {
        return (true, true);
    }
    (s.contains("ideas"), s.contains("new"))
}

/// The ideas the owner picked for improving, highest priority first ("12,8,4"). Empty = none are scouted.
pub fn picks(c: &Connection) -> Vec<i64> {
    parse_picks(&setting(c, "super_picks"))
}

pub fn parse_picks(s: &str) -> Vec<i64> {
    let mut v: Vec<i64> = Vec::new();
    for id in s.split(|ch: char| !ch.is_ascii_digit()).filter_map(|t| t.parse::<i64>().ok()) {
        if id > 0 && !v.contains(&id) {
            v.push(id);
        }
    }
    v
}

/// Where an idea stands in the owner's order (picked ones first, in order; the rest after).
fn rank_of(picks: &[i64], id: i64) -> usize {
    picks.iter().position(|p| *p == id).unwrap_or(usize::MAX)
}

fn auto_small(c: &Connection) -> bool {
    setting(c, "super_auto_small") != "0"
}

fn auto_pct(c: &Connection) -> f64 {
    setting(c, "super_auto_pct").trim().parse::<f64>().ok().filter(|v| *v > 0.0).unwrap_or(1.0)
}

/// Share of today's allowance the lane may use (percent).
fn daily_share(c: &Connection) -> f64 {
    setting(c, "super_daily_pct").trim().parse::<f64>().ok().filter(|v| *v > 0.0).unwrap_or(20.0).min(100.0)
}

// ---------- proposals ----------

#[derive(Debug, Clone, Default, Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Card {
    pub title: String,
    pub why: String,
    pub sources: Vec<String>,
    pub change: String,
    pub metric: String,
    pub pass_rule: String,
    pub est_pct: f64,
    pub impact: i64,
    pub confidence: i64,
    pub size: String,
    /// what others in the market do / what users ask for (with links in `sources`)
    pub market: String,
    /// what the idea already does well and how this card builds on it
    pub fit: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ProposalsFile {
    proposals: Vec<Card>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ResultFile {
    /// works | partly | no
    result: String,
    note: String,
    evidence: Vec<String>,
    /// false = a big job that goes on next time
    done: Option<bool>,
}

/// Higher first: what it is worth for what it costs.
pub fn score(impact: i64, confidence: i64, est_pct: f64) -> f64 {
    (impact.clamp(1, 5) * confidence.clamp(1, 5)) as f64 / est_pct.max(0.2)
}

/// Small and cheap enough to try without asking (only when the owner allowed it).
pub fn may_start_alone(size: &str, est_pct: f64, allowed: bool, limit: f64) -> bool {
    allowed && size.eq_ignore_ascii_case("S") && est_pct <= limit
}

fn clean(mut c: Card) -> Option<Card> {
    c.title = c.title.trim().chars().take(140).collect();
    if c.title.is_empty() {
        return None;
    }
    c.impact = c.impact.clamp(1, 5);
    c.confidence = c.confidence.clamp(1, 5);
    c.est_pct = if c.est_pct.is_finite() && c.est_pct > 0.0 { c.est_pct.min(50.0) } else { 1.0 };
    c.size = match c.size.trim().to_uppercase().as_str() {
        "S" => "S",
        "L" => "L",
        _ => "M",
    }
    .into();
    c.sources.truncate(8);
    c.market = c.market.trim().chars().take(600).collect();
    c.fit = c.fit.trim().chars().take(600).collect();
    Some(c)
}

/// Cards from a PROPOSALS.json (at most 3, cleaned).
pub fn parse_proposals(text: &str) -> Vec<Card> {
    let v: ProposalsFile = serde_json::from_str(text).or_else(|_| serde_json::from_str::<Vec<Card>>(text).map(|p| ProposalsFile { proposals: p })).unwrap_or_default();
    v.proposals.into_iter().filter_map(clean).take(3).collect()
}

fn same_title(a: &str, b: &str) -> bool {
    let n = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    n(a) == n(b)
}

/// Store the new cards; a title seen before for the same target (any state) is skipped. Returns how many were added.
fn add_cards(c: &Connection, kind: &str, idea_id: Option<i64>, cards: &[Card]) -> usize {
    let (allowed, limit) = (auto_small(c), auto_pct(c));
    let seen: Vec<String> = c
        .prepare("SELECT title FROM proposals WHERE kind=?1 AND IFNULL(idea_id,0)=?2")
        .and_then(|mut s| s.query_map(params![kind, idea_id.unwrap_or(0)], |r| r.get::<_, String>(0)).map(|it| it.flatten().collect()))
        .unwrap_or_default();
    let mut n = 0;
    for card in cards {
        if seen.iter().any(|t| same_title(t, &card.title)) {
            continue;
        }
        // a new idea is never started by itself: the owner takes it (รับ) or not
        let auto = kind == "improve" && may_start_alone(&card.size, card.est_pct, allowed, limit);
        let ok = c.execute(
            "INSERT INTO proposals(ts,kind,idea_id,title,why,sources,change,metric,pass_rule,est_pct,impact,confidence,size,state,auto,updated,market,fit)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?1,?16,?17)",
            params![
                db::now(),
                kind,
                idea_id,
                card.title,
                card.why,
                serde_json::to_string(&card.sources).unwrap_or_default(),
                card.change,
                card.metric,
                card.pass_rule,
                card.est_pct,
                card.impact,
                card.confidence,
                card.size,
                if auto { "approved" } else { "proposed" },
                auto as i64,
                card.market,
                card.fit
            ],
        );
        if ok.is_ok() {
            n += 1;
        }
    }
    n
}

fn row_json(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    let impact: i64 = r.get("impact")?;
    let confidence: i64 = r.get("confidence")?;
    let est: f64 = r.get("est_pct")?;
    let sources: String = r.get("sources")?;
    let evidence: String = r.get("evidence")?;
    Ok(json!({
        "id": r.get::<_, i64>("id")?, "ts": r.get::<_, i64>("ts")?, "kind": r.get::<_, String>("kind")?,
        "idea_id": r.get::<_, Option<i64>>("idea_id")?, "title": r.get::<_, String>("title")?, "why": r.get::<_, String>("why")?,
        "sources": serde_json::from_str::<Value>(&sources).unwrap_or(json!([])), "change": r.get::<_, String>("change")?,
        "metric": r.get::<_, String>("metric")?, "pass_rule": r.get::<_, String>("pass_rule")?, "est_pct": est,
        "impact": impact, "confidence": confidence, "size": r.get::<_, String>("size")?, "score": score(impact, confidence, est),
        "state": r.get::<_, String>("state")?, "archived": r.get::<_, i64>("archived").unwrap_or(0) == 1, "auto": r.get::<_, i64>("auto")? == 1, "branch": r.get::<_, String>("branch")?,
        "result": r.get::<_, String>("result")?, "result_note": r.get::<_, String>("result_note")?,
        "evidence": serde_json::from_str::<Value>(&evidence).unwrap_or(json!([])), "steps": r.get::<_, i64>("steps")?,
        "updated": r.get::<_, i64>("updated")?,
        "market": r.get::<_, String>("market").unwrap_or_default(), "fit": r.get::<_, String>("fit").unwrap_or_default(),
    }))
}

fn get(c: &Connection, id: i64) -> Option<Value> {
    c.query_row("SELECT * FROM proposals WHERE id=?1", [id], row_json).ok()
}

fn set_state(c: &Connection, id: i64, state: &str) {
    let _ = c.execute("UPDATE proposals SET state=?2, updated=?3 WHERE id=?1", params![id, state, db::now()]);
}

// ---------- pacing ----------

fn day_start() -> i64 {
    use chrono::{Local, TimeZone};
    let d = Local::now().date_naive().and_hms_opt(0, 0, 0).unwrap();
    Local.from_local_datetime(&d).single().map(|t| t.timestamp()).unwrap_or(0)
}

/// Week-% the lane used today.
fn spent_today(c: &Connection) -> f64 {
    c.query_row(
        "SELECT IFNULL(SUM(MAX(0, IFNULL(week_after,week_before) - week_before)),0) FROM super_runs WHERE ts>=?1 AND week_before IS NOT NULL",
        [day_start()],
        |r| r.get::<_, f64>(0),
    )
    .unwrap_or(0.0)
}

/// What the lane may still use today (week-%): its share of today's allowance.
fn left_today(st: &AppState) -> f64 {
    let allowance = st.rt.lock().decision.today_allowance;
    let c = st.db.lock();
    (allowance * daily_share(&c) / 100.0) - spent_today(&c)
}

// ---------- the lane ----------

enum Job {
    Scout(Idea),
    Trial(Idea, i64),
    ScoutNew,
}

/// Called by the scheduler when no normal idea was picked and the governor allows work.
pub fn tick(app: &AppHandle) {
    let st = app.state::<AppState>();
    {
        let c = st.db.lock();
        if !on(&c) || paused(&c) {
            return;
        }
    }
    if st.rt.lock().current.is_some() {
        return;
    }
    if left_today(&st) <= 0.05 {
        return;
    }
    let Some(job) = next_job(&st) else { return };
    if let Err(e) = start(app, job) {
        st.push_log(format!("[super] {e}"));
    }
}

fn next_job(st: &AppState) -> Option<Job> {
    let (scope_ideas, scope_new) = scope(&st.db.lock());
    let ideas = db::list_ideas(&st.db.lock()).ok()?;
    let usable = |id: i64| ideas.iter().find(|i| i.id == id && !crate::remote::held(st, i.id)).cloned();
    // 1. a trial that goes on, then the approved ones by score
    let trials: Vec<(i64, i64, String, i64, i64, f64)> = {
        let c = st.db.lock();
        c.prepare("SELECT id, IFNULL(idea_id,0), state, impact, confidence, est_pct FROM proposals WHERE kind='improve' AND state IN ('running','approved')")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).map(|it| it.flatten().collect()))
            .unwrap_or_default()
    };
    if let Some(t) = trials.iter().find(|t| t.2 == "running") {
        if let Some(i) = usable(t.1) {
            return Some(Job::Trial(i, t.0));
        }
    }
    let order = picks(&st.db.lock());
    let mut approved: Vec<_> = trials.iter().filter(|t| t.2 == "approved").collect();
    // the owner's priority first, then worth for cost
    approved.sort_by(|a, b| rank_of(&order, a.1).cmp(&rank_of(&order, b.1)).then(score(b.3, b.4, b.5).total_cmp(&score(a.3, a.4, a.5))));
    for t in approved {
        if let Some(i) = usable(t.1) {
            return Some(Job::Trial(i, t.0));
        }
    }
    // 2. scouting: only the ideas the owner picked, in their priority order, each at most once a week (ISSUE-200);
    //    then new ideas once a day
    let now = db::now();
    let last = |target: &str| -> i64 { st.db.lock().query_row("SELECT ts FROM super_scouted WHERE target=?1", [target], |r| r.get(0)).unwrap_or(0) };
    if scope_ideas {
        for id in &order {
            let Some(i) = ideas.iter().find(|i| i.id == *id && i.status != "archived" && !crate::remote::held(st, i.id)) else { continue };
            if now - last(&format!("idea:{}", i.id)) > SCOUT_EVERY {
                return Some(Job::Scout(i.clone()));
            }
        }
    }
    if scope_new && now - last("new") > NEW_EVERY {
        return Some(Job::ScoutNew);
    }
    None
}

fn mark_scouted(c: &Connection, target: &str) {
    let _ = c.execute("INSERT INTO super_scouted(target,ts) VALUES(?1,?2) ON CONFLICT(target) DO UPDATE SET ts=?2", params![target, db::now()]);
}

fn super_dir(st: &AppState) -> PathBuf {
    st.ws.join(".super")
}

fn worktree_dir(st: &AppState, idea: &Idea, pid: i64) -> PathBuf {
    super_dir(st).join("wt").join(format!("{}-p{pid}", idea.slug))
}

fn branch_name(pid: i64, title: &str) -> String {
    let slug: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().split('-').filter(|s| !s.is_empty()).take(5).collect::<Vec<_>>().join("-");
    if slug.is_empty() { format!("try/p{pid}") } else { format!("try/p{pid}-{slug}") }
}

fn start(app: &AppHandle, job: Job) -> R<()> {
    let st = app.state::<AppState>();
    let (kind, idea, pid) = match &job {
        Job::Scout(i) => ("scout", Some(i.clone()), None),
        Job::Trial(i, p) => ("trial", Some(i.clone()), Some(*p)),
        Job::ScoutNew => ("scout_new", None, None),
    };
    let (cwd, prompt, title) = match &job {
        Job::Scout(i) => {
            let dir = crate::workspace::idea_dir(&st.ws, &i.slug);
            let _ = std::fs::remove_file(dir.join("PROPOSALS.json"));
            let avoid = titles(&st.db.lock(), "improve", Some(i.id));
            (dir, scout_prompt(i, &avoid, &crate::remote::ia_path()), format!("Super Autopilot · สำรวจ #{} {}", i.id, i.title))
        }
        Job::Trial(i, p) => {
            let card = get(&st.db.lock(), *p).ok_or("ไม่พบข้อเสนอ")?;
            let dir = crate::workspace::idea_dir(&st.ws, &i.slug);
            let wt = worktree_dir(&st, i, *p);
            let branch = card["branch"].as_str().filter(|b| !b.is_empty()).map(String::from).unwrap_or_else(|| branch_name(*p, card["title"].as_str().unwrap_or("")));
            if !wt.exists() {
                crate::workspace::commit(&dir, "ก่อนทดลองโมดูล (Super Autopilot)");
                open_worktree(&dir, &wt, &branch)?;
            }
            let _ = std::fs::remove_file(wt.join("RESULT.json"));
            {
                let c = st.db.lock();
                let _ = c.execute("UPDATE proposals SET state='running', branch=?2, steps=steps+1, updated=?3 WHERE id=?1", params![p, branch, db::now()]);
            }
            let steps = card["steps"].as_i64().unwrap_or(0) + 1;
            (wt, trial_prompt(i, &card, steps, &crate::remote::ia_path()), format!("Super Autopilot · ทดลอง #{} {}", i.id, card["title"].as_str().unwrap_or("")))
        }
        Job::ScoutNew => {
            let dir = super_dir(&st).join("new");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(dir.join("PROPOSALS.json"));
            let ideas = db::list_ideas(&st.db.lock()).unwrap_or_default();
            let avoid = titles(&st.db.lock(), "new", None);
            (dir, new_prompt(&ideas, &avoid, &st.ws.join("knowledge")), "Super Autopilot · หาไอเดียใหม่".to_string())
        }
    };

    // the bot's current account, the middle model tier: thinking work, not the heaviest
    let account = st.rt.lock().account.clone();
    let provider = account.as_ref().map(|a| a.kind.clone()).unwrap_or_else(|| crate::providers::chosen(&st.db.lock()));
    let (model, custom_cmd) = {
        let c = st.db.lock();
        (crate::providers::tier_model(&c, &provider, 1), db::get_setting(&c, "custom_cmd").unwrap_or_default())
    };
    let minutes: u64 = if kind == "trial" { 45 } else { 30 };
    let week_before = st.rt.lock().snap.as_ref().map(|s| s.week_pct);
    let run_row = {
        let c = st.db.lock();
        let _ = c.execute(
            "INSERT INTO super_runs(ts,kind,idea_id,proposal_id,week_before,status) VALUES(?1,?2,?3,?4,?5,'running')",
            params![db::now(), kind, idea.as_ref().map(|i| i.id), pid, week_before],
        );
        // read the row id before log_event adds a row of its own — it used to point at the event, so runs never closed
        let row = c.last_insert_rowid();
        db::log_event(&c, "super", idea.as_ref().map(|i| i.id), &format!("เริ่ม {title}"));
        row
    };
    let cancel = Arc::new(Notify::new());
    {
        let mut rt = st.rt.lock();
        rt.current = Some(CurrentRun {
            run_id: 0,
            idea_id: idea.as_ref().map(|i| i.id).unwrap_or(0),
            stage: format!("super-{kind}"),
            title: title.clone(),
            started: db::now(),
            forced: false,
            power: false,
            deadline: db::now() + ((minutes + 5) * 60) as i64,
            stage_no: 1,
            stage_total: 1,
            last_activity: db::now(),
            last_line: "⏳ Super Autopilot กำลังเริ่ม…".into(),
            lang: "th".into(),
            provider: crate::providers::label(&provider),
            model: model.clone(),
            account: account.as_ref().map(|a| if a.label.trim().is_empty() { a.id.clone() } else { a.label.clone() }).unwrap_or_default(),
            account_id: account.as_ref().map(|a| a.id.clone()).unwrap_or_default(),
        });
        rt.cancel = Some(cancel.clone());
        rt.live_log.clear();
    }
    st.push_log(format!("🚀 {title}"));
    let app = app.clone();
    let env = account.as_ref().map(|a| crate::accounts::env_with_secret(a, &st.root)).unwrap_or_default();
    let logs = super_dir(&st).join("logs");
    let _ = std::fs::create_dir_all(&logs);
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        let log_path = logs.join(format!("{}-{kind}-{run_row}.jsonl", db::now()));
        let app2 = app.clone();
        let res = crate::runner::run(
            crate::runner::RunSpec {
                cwd: &cwd,
                prompt,
                provider,
                model,
                effort: "medium".into(),
                tools: "Bash,Read,Write,Edit,Glob,Grep,TodoWrite,WebSearch,WebFetch".into(),
                custom_cmd,
                timeout_mins: minutes + 5,
                log_path: &log_path,
                lang: "th",
                env,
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
            |_| {},
        )
        .await;
        let status = match &res {
            Ok(o) => o.status.clone(),
            Err(_) => "error".into(),
        };
        let msg = finish(&app, kind, idea.as_ref(), pid, &cwd, &status);
        let week_after = st.rt.lock().snap.as_ref().map(|s| s.week_pct);
        {
            let c = st.db.lock();
            let _ = c.execute("UPDATE super_runs SET week_after=?2, status=?3 WHERE id=?1", params![run_row, week_after, status]);
            db::log_event(&c, "super", idea.as_ref().map(|i| i.id), &msg);
        }
        st.push_log(format!("🚀 {msg}"));
        crate::scheduler::notify(&app, "Super Autopilot", &msg);
        {
            let mut rt = st.rt.lock();
            rt.current = None;
            rt.cancel = None;
            rt.last_fetch = 0;
        }
        st.wake.notify_one();
        let _ = app.emit("state-changed", ());
    });
    Ok(())
}

/// Read what the run left, file it, and say it in one line.
fn finish(app: &AppHandle, kind: &str, idea: Option<&Idea>, pid: Option<i64>, cwd: &Path, status: &str) -> String {
    let st = app.state::<AppState>();
    match kind {
        "scout" | "scout_new" => {
            let file = cwd.join("PROPOSALS.json");
            let cards = std::fs::read_to_string(&file).map(|t| parse_proposals(&t)).unwrap_or_default();
            let _ = std::fs::remove_file(&file);
            if kind == "scout" {
                // looking must not change the idea: anything else it wrote is put aside (git stash, nothing lost)
                if let Some(i) = idea {
                    stash_leftovers(&crate::workspace::idea_dir(&st.ws, &i.slug));
                }
            }
            let c = st.db.lock();
            let target = idea.map(|i| format!("idea:{}", i.id)).unwrap_or_else(|| "new".into());
            if status == "ok" || !cards.is_empty() {
                mark_scouted(&c, &target);
            }
            let n = add_cards(&c, if kind == "scout" { "improve" } else { "new" }, idea.map(|i| i.id), &cards);
            match (kind, idea) {
                (_, _) if n == 0 && status != "ok" => format!("สำรวจไม่สำเร็จ ({status}) — จะลองใหม่รอบหน้า"),
                ("scout", Some(i)) => format!("สำรวจ #{} แล้ว — ข้อเสนอใหม่ {n} ข้อ", i.id),
                _ => format!("หาไอเดียใหม่แล้ว — ได้ {n} ข้อ รอคุณดู"),
            }
        }
        _ => {
            let (Some(i), Some(p)) = (idea, pid) else { return "ทดลองจบ".into() };
            let r: ResultFile = std::fs::read_to_string(cwd.join("RESULT.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            let _ = std::fs::remove_file(cwd.join("RESULT.json"));
            crate::workspace::commit(cwd, &format!("โมดูลทดลอง p{p} (Super Autopilot)"));
            let c = st.db.lock();
            let steps: i64 = c.query_row("SELECT steps FROM proposals WHERE id=?1", [p], |r| r.get(0)).unwrap_or(1);
            // ran out of time or hit a limit: it simply goes on next round
            let unfinished = r.done == Some(false) || (r.result.is_empty() && matches!(status, "ok" | "timeout" | "rate_limited"));
            if unfinished && steps < MAX_STEPS {
                let _ = c.execute("UPDATE proposals SET result_note=?2, updated=?3 WHERE id=?1", params![p, r.note, db::now()]);
                return format!("ทดลองโมดูลของ #{} ขั้นที่ {steps} แล้ว — ทำต่อรอบหน้า", i.id);
            }
            // stopped or broke on the way: not a result — the card waits for "ทำใหม่" (ISSUE-214)
            if broke(status, &r.result) {
                let why = why_stopped(status);
                let _ = c.execute("UPDATE proposals SET state='stopped', result_note=?2, updated=?3 WHERE id=?1", params![p, why, db::now()]);
                return format!("ทดลองโมดูลของ #{} หยุดกลางทาง ({why}) — กด “ทำใหม่” ได้ที่หน้า Super Autopilot", i.id);
            }
            let result = match r.result.as_str() {
                "works" | "partly" | "no" => r.result.clone(),
                _ if status != "ok" => "no".into(),
                _ => "partly".into(),
            };
            let note = if r.note.trim().is_empty() && status != "ok" { format!("รอบทดลองจบแบบ {status}") } else { r.note };
            let _ = c.execute(
                "UPDATE proposals SET state='measured', result=?2, result_note=?3, evidence=?4, updated=?5 WHERE id=?1",
                params![p, result, note, serde_json::to_string(&r.evidence).unwrap_or_default(), db::now()],
            );
            let word = match result.as_str() { "works" => "ได้ผล", "partly" => "ได้ผลบางส่วน", _ => "ไม่ได้ผล" };
            format!("ทดลองโมดูลของ #{} เสร็จ: {word} — รอคุณกด ประกอบเข้า / ทิ้ง", i.id)
        }
    }
}

fn titles(c: &Connection, kind: &str, idea_id: Option<i64>) -> Vec<String> {
    c.prepare("SELECT title FROM (SELECT title, ts AS o FROM proposals WHERE kind=?1 AND IFNULL(idea_id,0)=?2 UNION ALL SELECT title, 9e18 + rowid AS o FROM super_seen WHERE kind=?1 AND idea_id=?2) ORDER BY o DESC LIMIT 40")
        .and_then(|mut s| s.query_map(params![kind, idea_id.unwrap_or(0)], |r| r.get::<_, String>(0)).map(|it| it.flatten().collect()))
        .unwrap_or_default()
}

// ---------- prompts ----------

const CARD_FORMAT: &str = r#"`PROPOSALS.json` (JSON เท่านั้น):
{"proposals":[{"title":"สั้น ชัด ว่าจะทำอะไร","why":"ทำไมคุ้มที่จะทำ: ผู้ใช้ได้อะไร เทียบกับโควต้าที่เสีย (2–3 ประโยค)",
 "market":"ในตลาด/คู่แข่ง/ผู้ใช้จริงทำหรือขออะไรอยู่ (มีหลักฐาน ลิงก์อยู่ใน sources)","fit":"ของเดิมเด่นอะไรอยู่แล้ว ข้อนี้ต่อยอดจุดเด่นนั้นหรือปิดจุดอ่อนไหน",
 "sources":["https://…"],"change":"จะเปลี่ยน/เพิ่มอะไร เป็นโมดูลอิสระอย่างไร","metric":"วัดอะไร","pass_rule":"ผ่านเมื่อ… (ตัวเลข)",
 "est_pct":1.0,"impact":1-5,"confidence":1-5,"size":"S|M|L"}]}
- est_pct = ประมาณโควต้าสัปดาห์ที่ต้องใช้ทำ (%), S = ทำเสร็จในรอบเดียว, L = ต้องหลายรอบ
- impact ให้ตามหลักฐานใน market ไม่ใช่ความรู้สึก · confidence ต่ำถ้าหาหลักฐานไม่เจอ
- ข้อที่ไม่มีหลักฐานจากตลาดหรือผู้ใช้ และไม่ได้ต่อยอดจุดเด่นของเดิม อย่าเสนอ
- เรียงข้อที่คุ้มที่สุดก่อน ไม่มีอะไรดีพอก็ใส่ [] ได้ — อย่าเสนอเพื่อให้มีข้อเสนอ"#;

fn scout_prompt(i: &Idea, avoid: &[String], ia: &str) -> String {
    format!(
        "# Super Autopilot — สำรวจไอเดีย #{id}: {title}\n\n\
         คุณทำงานแทนเจ้าของเพื่อทำให้สิ่งที่สร้างไว้ **ดีขึ้นทีละนิด** ขั้นนี้คือ **คิดและหาเหตุผล ยังไม่ลงมือ**\n\
         - **ห้ามแก้ไฟล์ใดๆ ในโฟลเดอร์นี้** (อ่าน ลองรัน ลองเปิดดูได้) เขียนได้แค่ `PROPOSALS.json`\n\
         เจ้าของเลือกไอเดียนี้มาให้ปรับปรุงเอง อย่าทำมั่ว: ทุกข้อเสนอต้องมาจากการสำรวจตลาด + ของที่มีอยู่แล้ว และบอกได้ว่าคุ้มค่าอย่างไร\n\
         1. **สำรวจของเดิม:** อ่าน IDEA.md, REPORT.md, HOW_TO_RUN.md, PROGRESS.md, ISSUES.md, DIRECTIVES.md แล้วลองใช้ของจริงแบบผู้ใช้ (รันตาม HOW_TO_RUN, หน้าเว็บถ่ายดูด้วย `\"{ia}\" shot <url> media/super-check.png` แล้วลบทิ้ง) สรุปว่า **มีอะไรอยู่แล้ว เด่นตรงไหน อ่อนตรงไหน** ปิด process ที่เปิดเอง\n\
         2. **สำรวจตลาด (ค้นเว็บ อ้างลิงก์):** ของแบบเดียวกันหรือคู่แข่งมีอะไร ผู้ใช้จริงบ่น/ขออะไร (รีวิว, issue, ฟอรัม) มีเครื่องมือฟรีหรือแนวทางใหม่อะไร\n\
         3. **เทียบกัน:** ช่องว่างไหนที่ตลาดต้องการแต่ของเดิมยังไม่มี หรือจุดเด่นไหนของเดิมที่ต่อยอดแล้วจะเด่นขึ้นอีก — ไม่เสนอสิ่งที่ของเดิมทำได้ดีอยู่แล้ว\n\
         4. **วัดความคุ้ม:** คุณค่าที่ผู้ใช้ได้ เทียบโควต้าที่ต้องใช้ เรียงข้อที่คุ้มสุดก่อน งานใหญ่ให้แบ่งเป็นชิ้นเล็กที่ยืนได้เอง\n\
         5. แต่ละข้อต้องเป็น **โมดูลอิสระ**: เพิ่มเป็นไฟล์ใหม่ + จุดเชื่อมให้น้อยที่สุด ถอดออกแล้วของเดิมยังทำงานเหมือนเดิม และต้องวัดผลได้\n\
         6. เขียน {fmt}\n\
         {avoid}\
         ภาษา: ไทย อ่านง่าย ศัพท์เทคนิคอังกฤษได้ · ห้ามสมัคร/จ่ายเงิน/publish/push\n",
        id = i.id,
        title = i.title,
        fmt = CARD_FORMAT,
        avoid = if avoid.is_empty() { String::new() } else { format!("- เคยเสนอแล้ว อย่าเสนอซ้ำ: {}\n", avoid.join(" · ")) },
    )
}

fn trial_prompt(i: &Idea, card: &Value, step: i64, ia: &str) -> String {
    let s = |k: &str| card[k].as_str().unwrap_or("").to_string();
    format!(
        "# Super Autopilot — ทดลองโมดูลให้ไอเดีย #{id}: {title}\n\n\
         โฟลเดอร์นี้เป็น **สำเนาแยก (git worktree, branch ของตัวเอง)** ของไอเดีย — แก้ได้เต็มที่ ของจริงไม่กระทบ\n\
         ## ข้อเสนอ\n- เรื่อง: {t}\n- ทำไม: {why}\n- จะเปลี่ยน: {change}\n- วัดอะไร: {metric}\n- ผ่านเมื่อ: {pass}\n\n\
         ## กติกาโมดูล (Power Rangers)\n\
         - ทำเป็นโมดูลอิสระ: ไฟล์ใหม่อยู่ใน `modules/<ชื่อสั้น>/` + จุดเชื่อมกับของเดิมให้น้อยที่สุด (สวิตช์เปิด/ปิด 1 จุด)\n\
         - ปิดหรือถอดโมดูลแล้ว ของเดิมต้องทำงานเหมือนเดิมทุกอย่าง (ทดสอบให้เห็น) · ห้ามลบหรือรื้อของเดิม\n\
         - เขียน `modules/<ชื่อสั้น>/README.md`: ทำอะไร เปิด/ปิดอย่างไร ผลวัด\n\n\
         ## ขั้นตอน (รอบที่ {step} จากไม่เกิน {max})\n\
         1. วัดผล **ก่อน** ตามเกณฑ์ (ตัวเลขจริง) · 2. ลงมือ · 3. วัดผล **หลัง** แบบเดียวกัน (หน้าเว็บถ่ายด้วย `\"{ia}\" shot`) และลองปิดโมดูลว่าของเดิมยังใช้ได้\n\
         4. ถ้างานใหญ่ทำไม่จบในรอบนี้: เขียน `modules/<ชื่อสั้น>/NEXT.md` ว่าเหลืออะไร แล้วใส่ `\"done\": false`\n\
         5. เขียน `RESULT.json`: {{\"result\":\"works|partly|no\",\"note\":\"สรุปผลเป็นตัวเลข ก่อน→หลัง และสิ่งที่ได้เรียนรู้ 2–4 ประโยค\",\"evidence\":[\"ไฟล์/ภาพ/ลิงก์\"],\"done\":true}}\n\
         - ซื่อตรง: ไม่ได้ผลก็บอกว่าไม่ได้ผล · ห้าม git commit (แอป commit ให้) · ห้ามสมัคร/จ่ายเงิน/publish/push · ปิด process ที่เปิดเอง\n",
        id = i.id,
        title = i.title,
        t = s("title"),
        why = s("why"),
        change = s("change"),
        metric = s("metric"),
        pass = s("pass_rule"),
        max = MAX_STEPS,
    )
}

fn new_prompt(ideas: &[Idea], avoid: &[String], knowledge: &Path) -> String {
    let list: Vec<String> = ideas.iter().rev().take(40).map(|i| format!("- #{} {} ({}) {}", i.id, i.title, i.status, i.summary.chars().take(120).collect::<String>())).collect();
    format!(
        "# Super Autopilot — หาไอเดียใหม่ให้เจ้าของ\n\n\
         เจ้าของชอบคิดไอเดียแต่มีเวลาน้อย ขั้นนี้คือ **ค้นคว้าแล้วเสนอไอเดียใหม่ 0–3 ข้อ** ที่น่าจะถูกใจและทำได้จริงด้วยของฟรี\n\
         - ไอเดียที่เจ้าของจดไว้ (ดูว่าเขาสนใจอะไร):\n{list}\n\
         - คลังความรู้ (อ่านได้): {k}\n\
         1. **สำรวจตลาด (ค้นเว็บ อ้างลิงก์):** แนวโน้ม เครื่องมือใหม่ หรือปัญหาจริงที่คนบ่น/ขอ ในเรื่องที่เจ้าของสนใจ และมีใครทำอยู่แล้วบ้าง\n\
         2. **เทียบกับของที่เจ้าของมี:** ไอเดียในรายการด้านบนอันไหนเด่นอยู่แล้ว ต่อยอดได้ไหม อย่าเสนอซ้ำกับที่มี\n\
         3. **วัดความคุ้ม:** ทำไมเขาน่าจะอยากได้ คุ้มเวลาไหม ไม่มีหลักฐานว่ามีคนต้องการก็อย่าเสนอ\n\
         4. ใส่ `market` = สิ่งที่เจอในตลาด · `fit` = ต่อยอดจากไอเดีย/จุดเด่นเดิมอันไหน\n\
         5. เขียน {fmt}\n\
         - `title` = ข้อความไอเดียสั้นๆ ที่จะจดให้เลย (1–2 ประโยค ภาษาไทย) · `change` = หน้าตาของสิ่งที่จะได้ · metric/pass_rule = รู้ได้อย่างไรว่าไอเดียนี้เวิร์ค\n\
         {avoid}\
         เขียนได้แค่ `PROPOSALS.json` ในโฟลเดอร์นี้ · ห้ามสมัคร/จ่ายเงิน/publish\n",
        list = list.join("\n"),
        k = knowledge.display(),
        fmt = CARD_FORMAT,
        avoid = if avoid.is_empty() { String::new() } else { format!("- เคยเสนอแล้ว อย่าเสนอซ้ำ: {}\n", avoid.join(" · ")) },
    )
}

// ---------- git: modules on branches ----------

fn git(dir: &Path, args: &[&str]) -> R<String> {
    let mut c = std::process::Command::new("git");
    c.arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let o = crate::runner::output_within(&mut c, 120).map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().chars().take(300).collect())
    }
}

/// A separate checkout on its own branch (taken from main), for building one module.
pub fn open_worktree(repo: &Path, wt: &Path, branch: &str) -> R<()> {
    if let Some(p) = wt.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let _ = git(repo, &["worktree", "prune"]);
    let wt_s = wt.to_string_lossy();
    if git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
        git(repo, &["worktree", "add", &wt_s, branch]).map(|_| ())
    } else {
        git(repo, &["worktree", "add", "-b", branch, &wt_s, "HEAD"]).map(|_| ())
    }
}

fn close_worktree(repo: &Path, wt: &Path) {
    let _ = git(repo, &["worktree", "remove", "--force", &wt.to_string_lossy()]);
    let _ = std::fs::remove_dir_all(wt);
    let _ = git(repo, &["worktree", "prune"]);
}

fn stash_leftovers(repo: &Path) {
    if git(repo, &["status", "--porcelain"]).map(|s| !s.is_empty()).unwrap_or(false) {
        let _ = git(repo, &["stash", "push", "-u", "-m", "super-autopilot: สิ่งที่รอบสำรวจเขียนไว้ (ไม่ได้ตั้งใจแก้)"]);
    }
}

/// Plug a module in: merge its branch into the main checkout. Returns the merge commit.
pub fn plug(repo: &Path, branch: &str, title: &str) -> R<String> {
    crate::workspace::commit(repo, "ก่อนประกอบโมดูล (Super Autopilot)");
    if let Err(e) = git(repo, &["merge", "--no-ff", "-m", &format!("เก็บโมดูล: {title}"), branch]) {
        let _ = git(repo, &["merge", "--abort"]);
        return Err(format!("ประกอบเข้าไม่ได้ เพราะชนกับงานล่าสุดของไอเดีย ({e}) — ลองให้บอททดลองใหม่บนของล่าสุด"));
    }
    git(repo, &["rev-parse", "HEAD"])
}

/// Take a module out again: revert only its commit (a merge needs `-m 1`). Other modules stay. Returns the new commit.
pub fn unplug(repo: &Path, sha: &str, is_merge: bool) -> R<String> {
    crate::workspace::commit(repo, "ก่อนถอดโมดูล (Super Autopilot)");
    let mut args = vec!["revert", "--no-edit"];
    if is_merge {
        args.extend(["-m", "1"]);
    }
    args.push(sha);
    if let Err(e) = git(repo, &args) {
        let _ = git(repo, &["revert", "--abort"]);
        return Err(format!("ถอดออกไม่ได้ ({e})"));
    }
    git(repo, &["rev-parse", "HEAD"])
}

fn drop_branch(repo: &Path, branch: &str) {
    if !branch.is_empty() {
        let _ = git(repo, &["branch", "-D", branch]);
    }
}

// ---------- owner actions ----------

fn act(st: &AppState, id: i64, action: &str) -> R<String> {
    let card = get(&st.db.lock(), id).ok_or("ไม่พบข้อเสนอ")?;
    let state = card["state"].as_str().unwrap_or("").to_string();
    let title = card["title"].as_str().unwrap_or("").to_string();
    let idea = card["idea_id"].as_i64().and_then(|i| db::get_idea(&st.db.lock(), i).ok());
    let repo = idea.as_ref().map(|i| crate::workspace::idea_dir(&st.ws, &i.slug));
    let branch = card["branch"].as_str().unwrap_or("").to_string();
    let msg = match action {
        "approve" if state == "proposed" => {
            set_state(&st.db.lock(), id, "approved");
            st.wake.notify_one();
            "รับไว้ทดลองแล้ว — บอทจะทำเมื่อมีโควต้าเหลือ".to_string()
        }
        "reject" if matches!(state.as_str(), "proposed" | "approved") => {
            forget(&st.db.lock(), id);
            "ไม่เอาข้อนี้ — จะไม่เสนอซ้ำ".to_string()
        }
        "accept_new" if card["kind"] == "new" && state == "proposed" => {
            let new_id = crate::scheduler::add_idea_in(st, &title, None).map_err(|e| e.to_string())?;
            // the idea is on the board now; the card is done
            forget(&st.db.lock(), id);
            st.wake.notify_one();
            format!("จดเป็นไอเดีย #{new_id} แล้ว")
        }
        "keep" if state == "measured" => {
            let (repo, idea) = (repo.ok_or("ไม่พบไอเดีย")?, idea.ok_or("ไม่พบไอเดีย")?);
            close_worktree(&repo, &worktree_dir(st, &idea, id));
            let sha = plug(&repo, &branch, &title)?;
            let _ = st.db.lock().execute("UPDATE proposals SET state='kept', plug_sha=?2, plug_merge=1, updated=?3 WHERE id=?1", params![id, sha, db::now()]);
            format!("ประกอบโมดูล “{title}” เข้า #{} แล้ว — ลองใช้ได้เลย ถอดออกได้จนกว่าจะกดรวมถาวร", idea.id)
        }
        "unplug" if state == "kept" && card["kind"] == "improve" => {
            let repo = repo.ok_or("ไม่พบไอเดีย")?;
            let (sha, merge): (String, i64) = st.db.lock().query_row("SELECT plug_sha, plug_merge FROM proposals WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?;
            let undo = unplug(&repo, &sha, merge == 1)?;
            let _ = st.db.lock().execute("UPDATE proposals SET state='unplugged', unplug_sha=?2, updated=?3 WHERE id=?1", params![id, undo, db::now()]);
            format!("ถอดโมดูล “{title}” ออกแล้ว — ส่วนอื่นยังอยู่ครบ")
        }
        "replug" if state == "unplugged" => {
            let repo = repo.ok_or("ไม่พบไอเดีย")?;
            let undo: String = st.db.lock().query_row("SELECT unplug_sha FROM proposals WHERE id=?1", [id], |r| r.get(0)).map_err(|e| e.to_string())?;
            // undoing the unplug puts the module back; that commit is what a later unplug reverts
            let sha = unplug(&repo, &undo, false)?;
            let _ = st.db.lock().execute("UPDATE proposals SET state='kept', plug_sha=?2, plug_merge=0, unplug_sha='', updated=?3 WHERE id=?1", params![id, sha, db::now()]);
            format!("ใส่โมดูล “{title}” กลับแล้ว")
        }
        // the trial is over: the module stays for good, its branch goes (it is in main), no more unplug
        "settle" if state == "kept" && card["kind"] == "improve" => {
            if let Some(repo) = repo.as_ref() {
                drop_branch(repo, &branch);
            }
            // merged for good: nothing left to do with the card, so it goes (ISSUE-214)
            forget(&st.db.lock(), id);
            format!("รวม “{title}” เข้าไอเดียแบบถาวรแล้ว")
        }
        // a trial that stopped or broke on the way: run it again, going on from what it already built
        "retry" if state == "stopped" => {
            let _ = st.db.lock().execute("UPDATE proposals SET state='approved', steps=0, result='', result_note='', updated=?2 WHERE id=?1", params![id, db::now()]);
            st.wake.notify_one();
            format!("จะทดลอง “{title}” ใหม่ ต่อจากที่ทำค้างไว้ — บอทเริ่มเมื่อมีโควต้าเหลือ")
        }
        "drop" if matches!(state.as_str(), "measured" | "unplugged" | "running" | "stopped") => {
            if let (Some(repo), Some(idea)) = (repo.as_ref(), idea.as_ref()) {
                close_worktree(repo, &worktree_dir(st, idea, id));
                if state != "unplugged" {
                    drop_branch(repo, &branch);
                }
            }
            forget(&st.db.lock(), id);
            format!("ทิ้ง “{title}” แล้ว")
        }
        _ => return Err("ทำแบบนี้กับข้อเสนอนี้ตอนนี้ไม่ได้".into()),
    };
    db::log_event(&st.db.lock(), "super", card["idea_id"].as_i64(), &msg);
    Ok(msg)
}

/// Counts for the morning page / nav badge: new cards and results waiting for the owner.
pub fn waiting(c: &Connection) -> (i64, i64) {
    let n = |q: &str| c.query_row(q, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
    (n("SELECT COUNT(*) FROM proposals WHERE state='proposed'"), n("SELECT COUNT(*) FROM proposals WHERE state IN ('measured','stopped')"))
}

#[tauri::command]
pub fn super_status(st: State<AppState>) -> Value {
    let left = left_today(&st);
    let c = st.db.lock();
    // finished cards are deleted when they finish, so every card here still has something to do
    let rows: Vec<Value> = c
        .prepare("SELECT * FROM proposals ORDER BY updated DESC LIMIT 200")
        .and_then(|mut s| s.query_map([], row_json).map(|it| it.flatten().collect()))
        .unwrap_or_default();
    let all = db::list_ideas(&c).unwrap_or_default();
    let titles: std::collections::HashMap<i64, String> = all.iter().map(|i| (i.id, i.title.clone())).collect();
    // ideas the owner can pick: not archived, not a picture/video job
    let media: std::collections::HashSet<i64> = c
        .prepare("SELECT idea_id FROM media_ideas")
        .and_then(|mut s| s.query_map([], |r| r.get::<_, i64>(0)).map(|it| it.flatten().collect()))
        .unwrap_or_default();
    let order = picks(&c);
    let picked: Vec<Value> = order.iter().filter_map(|id| all.iter().find(|i| i.id == *id)).map(|i| json!({"id": i.id, "title": i.title, "status": i.status})).collect();
    let candidates: Vec<Value> = all
        .iter()
        .filter(|i| i.status != "archived" && !media.contains(&i.id) && !order.contains(&i.id))
        .map(|i| json!({"id": i.id, "title": i.title, "status": i.status}))
        .collect();
    let named = |rows: Vec<Value>| -> Vec<Value> {
        rows.into_iter()
            .map(|mut r| {
                if let Some(t) = r["idea_id"].as_i64().and_then(|i| titles.get(&i)) {
                    r["idea_title"] = json!(t);
                }
                r
            })
            .collect()
    };
    let rows = named(rows);
    let (scope_ideas, scope_new) = scope(&c);
    json!({
        "on": on(&c), "paused": paused(&c), "scope_ideas": scope_ideas, "scope_new": scope_new, "auto_small": auto_small(&c), "auto_pct": auto_pct(&c),
        "daily_pct": daily_share(&c), "spent_today": spent_today(&c), "left_today": left.max(0.0), "proposals": rows,
        "picks": picked, "candidates": candidates,
    })
}

#[tauri::command]
pub fn super_act(st: State<AppState>, id: i64, action: String) -> R<String> {
    act(&st, id, &action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trial_stopped_on_the_way_waits_for_a_retry() {
        assert!(broke("cancelled", "") && broke("error", "") && broke("stalled", ""));
        assert!(!broke("ok", ""), "a run that ended normally is not broken");
        assert!(!broke("cancelled", "works"), "it wrote a result before it stopped");
        assert_eq!(why_stopped("cancelled"), "ถูกยกเลิกกลางทาง");
    }

    #[test]
    fn finished_cards_go_but_their_titles_stay() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c);
        c.execute("INSERT INTO proposals(ts,kind,idea_id,title,state) VALUES(1,'improve',4,'do A','kept')", []).unwrap();
        let id = c.last_insert_rowid();
        forget(&c, id);
        assert!(get(&c, id).is_none());
        assert_eq!(titles(&c, "improve", Some(4)), vec!["do A".to_string()]);
    }

    #[test]
    fn the_owners_picks_keep_their_order() {
        assert_eq!(parse_picks("12, 8,4,8,x,0"), vec![12, 8, 4]);
        assert!(parse_picks("").is_empty());
        let p = parse_picks("12,8");
        assert!(rank_of(&p, 12) < rank_of(&p, 8) && rank_of(&p, 8) < rank_of(&p, 3));
    }

    #[test]
    fn worth_for_cost_ranks_and_only_small_cheap_ones_start_alone() {
        assert!(score(5, 4, 1.0) > score(5, 5, 4.0));
        assert!(score(3, 3, 0.0).is_finite());
        assert!(may_start_alone("S", 0.8, true, 1.0));
        assert!(!may_start_alone("S", 0.8, false, 1.0), "the owner did not allow it");
        assert!(!may_start_alone("M", 0.5, true, 1.0));
        assert!(!may_start_alone("s", 2.0, true, 1.0));
    }

    #[test]
    fn proposals_are_read_cleaned_and_capped() {
        let t = r#"{"proposals":[{"title":"  เพิ่มโหมดมืด ","impact":9,"confidence":0,"est_pct":-1,"size":"xl","sources":["a"]},
            {"title":""},{"title":"b"},{"title":"c"},{"title":"d"}]}"#;
        let p = parse_proposals(t);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].title, "เพิ่มโหมดมืด");
        assert_eq!((p[0].impact, p[0].confidence, p[0].est_pct, p[0].size.as_str()), (5, 1, 1.0, "M"));
        assert!(parse_proposals("not json").is_empty());
        assert_eq!(parse_proposals(r#"[{"title":"x","size":"s"}]"#)[0].size, "S");
        assert!(same_title("Dark mode!", "dark  MODE"));
    }

    #[test]
    fn cards_are_stored_once_and_small_ones_are_approved_when_allowed() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT);").unwrap();
        migrate(&c);
        let small = Card { title: "a".into(), size: "S".into(), est_pct: 0.5, impact: 3, confidence: 3, ..Default::default() };
        let big = Card { title: "b".into(), size: "L".into(), est_pct: 5.0, impact: 5, confidence: 4, ..Default::default() };
        assert_eq!(add_cards(&c, "improve", Some(1), &[small.clone(), big.clone()]), 2);
        assert_eq!(add_cards(&c, "improve", Some(1), &[small.clone()]), 0, "the same title is not proposed twice");
        let st = |t: &str| c.query_row("SELECT state FROM proposals WHERE title=?1", [t], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!((st("a").as_str(), st("b").as_str()), ("approved", "proposed"));
        assert_eq!(add_cards(&c, "new", None, &[small]), 1);
        assert_eq!(c.query_row("SELECT state FROM proposals WHERE kind='new'", [], |r| r.get::<_, String>(0)).unwrap(), "proposed", "a new idea always waits for the owner");
        assert_eq!(waiting(&c), (2, 0));
    }

    #[test]
    fn modules_plug_in_and_out_without_touching_each_other() {
        let root = std::env::temp_dir().join(format!("ia_super_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("idea");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        git(&repo, &["config", "user.email", "t@t"]).unwrap();
        git(&repo, &["config", "user.name", "t"]).unwrap();
        std::fs::write(repo.join("core.txt"), "core").unwrap();
        crate::workspace::commit(&repo, "core");
        // two modules, each built in its own worktree from main
        for (n, b) in [("m1", "try/p1"), ("m2", "try/p2")] {
            let wt = root.join(format!("wt-{n}"));
            open_worktree(&repo, &wt, b).unwrap();
            std::fs::create_dir_all(wt.join("modules").join(n)).unwrap();
            std::fs::write(wt.join("modules").join(n).join("x.txt"), n).unwrap();
            crate::workspace::commit(&wt, n);
            close_worktree(&repo, &wt);
        }
        let s1 = plug(&repo, "try/p1", "m1").unwrap();
        plug(&repo, "try/p2", "m2").unwrap();
        assert!(repo.join("modules/m1/x.txt").exists() && repo.join("modules/m2/x.txt").exists());
        // unplug m1: m2 and the core stay
        let u1 = unplug(&repo, &s1, true).unwrap();
        assert!(!repo.join("modules/m1/x.txt").exists());
        assert!(repo.join("modules/m2/x.txt").exists() && repo.join("core.txt").exists());
        // put it back, and out again
        let r1 = unplug(&repo, &u1, false).unwrap();
        assert!(repo.join("modules/m1/x.txt").exists());
        unplug(&repo, &r1, false).unwrap();
        assert!(!repo.join("modules/m1/x.txt").exists() && repo.join("modules/m2/x.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
