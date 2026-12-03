//! Installing an AI's command-line program from inside the app (the "Install CLI" button), so an account for it can work.
//!
//! The commands are fixed, the ones each provider documents (npm for Claude Code, Codex, Gemini CLI and OpenCode; uv for
//! Mistral Vibe), and run only when the owner presses the button after seeing the command. Nothing else is installed.
//! When the network cannot reach the default npm registry the owner may name another one (a mirror); it is used only
//! as the last attempt and only if given.
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::sync::LazyLock;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Default)]
struct Job {
    kind: String,
    /// idle | running | ok | error
    state: String,
    lines: Vec<String>,
    message: String,
    /// install | update
    mode: String,
    /// when it failed: the cause in plain words and what the owner can do by hand (ISSUE-209)
    cause: String,
    steps: Vec<Value>,
    /// the cause was the network: a retry through a mirror registry may help
    net: bool,
}

static JOB: LazyLock<Mutex<Job>> = LazyLock::new(|| Mutex::new(Job { state: "idle".into(), ..Default::default() }));

/// tool, arguments (without the tool's name)
pub fn plan(kind: &str) -> Option<(&'static str, Vec<&'static str>)> {
    Some(match kind {
        "claude" => ("npm", vec!["install", "-g", "@anthropic-ai/claude-code"]),
        "codex" => ("npm", vec!["install", "-g", "@openai/codex"]),
        "gemini" => ("npm", vec!["install", "-g", "@google/gemini-cli"]),
        "opencode" => ("npm", vec!["install", "-g", "opencode-ai"]),
        // Python pinned to 3.12: uv took the machine's newest (3.15) and tree-sitter had to be compiled (ISSUE-196)
        "mistral" => ("uv", vec!["tool", "install", "--python", "3.12", "mistral-vibe"]),
        "qwen" => ("npm", vec!["install", "-g", "@qwen-code/qwen-code"]),
        // Google's own installer (no npm package): https://antigravity.google/docs/getting-started
        #[cfg(windows)]
        "antigravity" => ("powershell", vec!["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", "irm https://antigravity.google/cli/install.ps1 | iex"]),
        #[cfg(not(windows))]
        "antigravity" => ("bash", vec!["-c", "curl -fsSL https://antigravity.google/cli/install.sh | bash"]),
        _ => return None,
    })
}

/// The command as the owner sees it before pressing the button.
pub fn display(kind: &str) -> String {
    plan(kind).map(|(t, a)| format!("{t} {}", a.join(" "))).unwrap_or_default()
}

fn valid_registry(r: &str) -> bool {
    r.starts_with("https://") && r.len() < 200 && r.chars().all(|c| c.is_ascii_alphanumeric() || "-._~:/?=&%".contains(c) && c != '&')
}

fn push(line: &str) {
    let t = line.trim();
    if t.is_empty() {
        return;
    }
    let mut j = JOB.lock();
    j.lines.push(t.chars().take(300).collect());
    let n = j.lines.len();
    if n > 80 {
        j.lines.drain(..n - 80);
    }
}

/// Run one attempt, streaming its output into the job; Ok(true) = exit code 0.
fn attempt(tool: &std::path::Path, args: &[String], env: &[(&str, &str)]) -> Result<bool, String> {
    let mut c = std::process::Command::new(tool);
    c.args(args).envs(env.iter().copied()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let mut child = c.spawn().map_err(|e| format!("เริ่มคำสั่งไม่ได้: {e}"))?;
    let out = child.stdout.take();
    let err = child.stderr.take();
    let t1 = std::thread::spawn(move || {
        if let Some(o) = out {
            for l in BufReader::new(o).lines().map_while(Result::ok) {
                push(&l);
            }
        }
    });
    let t2 = std::thread::spawn(move || {
        if let Some(o) = err {
            for l in BufReader::new(o).lines().map_while(Result::ok) {
                push(&l);
            }
        }
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
    let code = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                return Err("ใช้เวลาเกิน 10 นาที".into());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(200)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let _ = t1.join();
    let _ = t2.join();
    Ok(code)
}

fn network_trouble(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        let u = l.to_uppercase();
        ["ETIMEDOUT", "ECONNRESET", "ENOTFOUND", "UNABLE_TO_GET_ISSUER_CERT", "SELF_SIGNED", "CERT_", "EAI_AGAIN", "FETCH FAILED", "ERROR SENDING REQUEST", "CERTIFICATE"].iter().any(|w| u.contains(w))
    })
}

fn run(app: &AppHandle, kind: &str, registry: &str) {
    let Some((tool, base)) = plan(kind) else {
        let mut j = JOB.lock();
        j.state = "error".into();
        j.message = "ไม่รู้จักโปรแกรมนี้".into();
        return;
    };
    let args: Vec<String> = base.iter().map(|s| s.to_string()).collect();
    run_cmd(app, kind, tool, args, registry, false);
}

fn run_cmd(app: &AppHandle, kind: &str, tool: &str, args: Vec<String>, registry: &str, update: bool) -> bool {
    let finish = |state: &str, message: &str| {
        let mut j = JOB.lock();
        j.state = state.into();
        j.message = message.into();
        if state == "error" {
            let (cause, steps, net) = diagnose(kind, tool, &args, &j.lines, message);
            (j.cause, j.steps, j.net) = (cause, steps, net);
        }
        drop(j);
        let _ = app.emit("cli-install", kind);
    };
    let given = std::path::Path::new(tool);
    let Some(path) = (if given.is_absolute() && given.is_file() { Some(given.to_path_buf()) } else { crate::providers::resolve_bin(tool) }) else {
        finish("error", &format!("หาโปรแกรม {tool} ไม่พบ"));
        return false;
    };
    push(&format!("$ {tool} {}", args.join(" ")));
    // 1: as is · 2: Node told to use the Windows certificate store (networks that inspect HTTPS) · 3: the registry the owner named
    let mut tries: Vec<(Vec<String>, Vec<(&str, &str)>, &str)> = vec![(args.clone(), vec![("UV_NATIVE_TLS", "1")], "")];
    if tool == "npm" {
        tries.push((args.clone(), vec![("NODE_OPTIONS", "--use-system-ca")], "ใช้ใบรับรองของ Windows"));
        if !registry.is_empty() {
            let mut a = args.clone();
            a.push(format!("--registry={registry}"));
            tries.push((a, vec![("NODE_OPTIONS", "--use-system-ca")], "ใช้ registry ที่ระบุ"));
        }
    }
    let mut ok = false;
    for (n, (a, env, note)) in tries.iter().enumerate() {
        if n > 0 {
            let seen: Vec<String> = JOB.lock().lines.clone();
            if !network_trouble(&seen) {
                break; // not a network problem: another attempt would fail the same way
            }
            push(&format!("— ลองอีกครั้ง ({note})"));
        }
        match attempt(&path, a, env) {
            Ok(true) => {
                ok = true;
                break;
            }
            Ok(false) => {}
            Err(e) => {
                push(&e);
                break;
            }
        }
    }
    crate::providers::forget_found();
    let runner = if kind == "mistral" { "mistral" } else { kind };
    if update {
        let before = CHECK.lock().items.iter().find(|i| i["kind"] == kind).and_then(|i| i["current"].as_str().map(String::from)).unwrap_or_default();
        let now = installed_version(kind).unwrap_or_default();
        let latest = CHECK.lock().items.iter().find(|i| i["kind"] == kind).and_then(|i| i["latest"].as_str().map(String::from)).unwrap_or_default();
        set_current(kind, &now);
        let name = crate::providers::label(kind);
        if ok && !now.is_empty() && (latest.is_empty() || !newer(&latest, &now)) {
            push(&format!("✓ {now}"));
            finish("ok", &format!("อัปเดต {name} แล้ว ({before} → {now})"));
            crate::scheduler::notify(app, &format!("อัปเดต {name} เสร็จแล้ว"), &format!("{before} → {now} — ใช้งานต่อได้เลย"));
            let _ = app.emit("cli-updates", ());
            return true;
        }
        let msg = if ok {
            // the command passed but the program the app calls is still the old one: another copy comes first on PATH
            format!("คำสั่งอัปเดตผ่าน แต่ตัวที่เครื่องเรียกใช้ยังเป็น {now} — มี {name} อีกชุดหนึ่งที่เครื่องเรียกก่อน")
        } else {
            format!("อัปเดต {name} ไม่สำเร็จ")
        };
        finish("error", &msg);
        crate::scheduler::notify(app, &format!("อัปเดต {name} ไม่สำเร็จ"), "เปิดแอปเพื่อดูสาเหตุและวิธีทำเอง");
        let _ = app.emit("cli-updates", ());
        return false;
    }
    if ok && crate::providers::installed(runner) {
        // proof that the program really starts: its own version line
        let bin = crate::providers::def(runner).map(|d| d.bin).unwrap_or(runner);
        let ver = crate::providers::resolve_bin(bin)
            .and_then(|p| {
                let mut c = std::process::Command::new(p);
                c.arg("--version").stdin(std::process::Stdio::null());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    c.creation_flags(0x0800_0000);
                }
                crate::runner::output_within(&mut c, 20).ok()
            })
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(80).collect::<String>())
            .unwrap_or_default();
        push(&format!("✓ {bin} --version → {}", if ver.is_empty() { "(ไม่ตอบ)" } else { &ver }));
        finish("ok", &format!("ติดตั้งแล้ว{} — ตอนนี้ล็อกอินหรือใส่ key แล้วกด “ทดสอบ” ได้", if ver.is_empty() { String::new() } else { format!(" ({ver})") }));
        true
    } else if ok {
        finish("error", "ติดตั้งแล้วแต่ยังหาโปรแกรมไม่เจอใน PATH — ปิดแล้วเปิดโปรแกรมนี้ใหม่");
        false
    } else {
        finish("error", "ติดตั้งไม่สำเร็จ — ดูข้อความด้านล่าง หรือรันคำสั่งเองใน terminal");
        false
    }
}

// ---------- newer versions of the AIs' programs (ISSUE-209) ----------

#[derive(Default)]
struct Check {
    running: bool,
    checked: i64,
    items: Vec<Value>,
}
static CHECK: LazyLock<Mutex<Check>> = LazyLock::new(|| Mutex::new(Check::default()));

/// Where each program's newest version is published: npm or PyPI. Antigravity has no public version feed.
fn package(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "claude" => ("npm", "@anthropic-ai/claude-code"),
        "codex" => ("npm", "@openai/codex"),
        "gemini" => ("npm", "@google/gemini-cli"),
        "opencode" => ("npm", "opencode-ai"),
        "qwen" => ("npm", "@qwen-code/qwen-code"),
        "mistral" => ("pypi", "mistral-vibe"),
        _ => return None,
    })
}

/// The first "1.2.3"-like word of a version line ("codex-cli 0.98.0", "2.1.3 (Claude Code)", "vibe 3.1.0").
pub fn semver(s: &str) -> Option<String> {
    s.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|w| w.trim_matches('.'))
        .find(|w| w.split('.').count() >= 2 && w.split('.').all(|p| !p.is_empty()))
        .map(String::from)
}

/// Is `a` a later version than `b`?
pub fn newer(a: &str, b: &str) -> bool {
    let n = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (a, b) = (n(a), n(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

fn bin_of(kind: &str) -> Option<std::path::PathBuf> {
    crate::providers::resolve_bin(crate::providers::def(kind).map(|d| d.bin)?)
}

pub fn installed_version(kind: &str) -> Option<String> {
    let mut c = std::process::Command::new(bin_of(kind)?);
    c.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let o = crate::runner::output_within(&mut c, 30).ok()?;
    semver(&String::from_utf8_lossy(&o.stdout)).or_else(|| semver(&String::from_utf8_lossy(&o.stderr)))
}

fn set_current(kind: &str, v: &str) {
    if let Some(i) = CHECK.lock().items.iter_mut().find(|i| i["kind"] == kind) {
        i["current"] = json!(v);
        let latest = i["latest"].as_str().unwrap_or("").to_string();
        i["newer"] = json!(!latest.is_empty() && !v.is_empty() && newer(&latest, v));
    }
}

/// The newest published version. Reading a version is harmless, so a mirror is tried when npm itself is out of reach.
fn latest_version(kind: &str, registry: &str) -> Result<String, String> {
    let (src, pkg) = package(kind).ok_or("ไม่มีแหล่งบอกเวอร์ชัน")?;
    let urls: Vec<String> = if src == "npm" {
        let p = pkg.replace('/', "%2F");
        let mut v = vec![format!("https://registry.npmjs.org/{p}/latest")];
        if !registry.is_empty() {
            v.push(format!("{}/{p}/latest", registry.trim_end_matches('/')));
        }
        v.push(format!("https://registry.npmmirror.com/{p}/latest"));
        v
    } else {
        vec![format!("https://pypi.org/pypi/{pkg}/json")]
    };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(async {
        let c = reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).user_agent("idea-autopilot").build().map_err(|e| e.to_string())?;
        let mut last = String::new();
        for u in &urls {
            match c.get(u).send().await {
                Ok(r) if r.status().is_success() => {
                    let v: Value = r.json().await.unwrap_or_default();
                    if let Some(s) = v["version"].as_str().or(v["info"]["version"].as_str()) {
                        return Ok(s.to_string());
                    }
                }
                Ok(r) => last = format!("HTTP {}", r.status().as_u16()),
                Err(e) => last = e.to_string(),
            }
        }
        Err(format!("อ่านเวอร์ชันล่าสุดไม่ได้: {last}"))
    })
}

/// How this copy of the program is updated: the way it was installed. Err = the app cannot do it (why).
pub fn update_plan(kind: &str) -> Result<(String, Vec<String>), String> {
    let bin = bin_of(kind).ok_or("ยังไม่ได้ติดตั้งโปรแกรมนี้")?;
    let dir = bin.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    // npm's global folder: the commands sit next to node_modules (Windows) or in bin/ beside lib/node_modules
    let by_npm = dir.join("node_modules").is_dir() || dir.parent().is_some_and(|p| p.join("lib").join("node_modules").is_dir());
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    match (kind, package(kind)) {
        ("mistral", _) => Ok(("uv".into(), s(&["tool", "upgrade", "mistral-vibe"]))),
        ("antigravity", _) => plan(kind).map(|(t, a)| (t.to_string(), s(&a))).ok_or_else(|| "ไม่รู้จักโปรแกรมนี้".into()),
        (_, Some(("npm", pkg))) if by_npm => Ok(("npm".into(), vec!["install".into(), "-g".into(), format!("{pkg}@latest")])),
        // Claude Code's own installer (~/.local/bin): it updates itself
        ("claude", _) if !bin.to_string_lossy().to_lowercase().contains("appdata\\roaming\\claude\\") => Ok((bin.to_string_lossy().to_string(), s(&["update"]))),
        _ => Err(format!("โปรแกรมนี้ติดตั้งมาด้วยวิธีอื่น ({}) ที่แอปอัปเดตแทนไม่ได้ — อัปเดตจากที่ที่ติดตั้งมา", dir.display())),
    }
}

/// Check every program the owner has an account for. Notifies once per new version.
pub fn check_all(app: &AppHandle) {
    {
        let mut c = CHECK.lock();
        if c.running {
            return;
        }
        c.running = true;
    }
    use tauri::Manager;
    let st = app.state::<crate::state::AppState>();
    let (kinds, registry, told) = {
        let c = st.db.lock();
        let mut k: Vec<String> = crate::accounts::list(&c).into_iter().map(|a| a.kind).collect();
        k.sort();
        k.dedup();
        (k, crate::db::get_setting(&c, "npm_registry").unwrap_or_default(), crate::db::get_setting(&c, "cli_update_told").unwrap_or_default())
    };
    let mut items = Vec::new();
    let mut fresh = Vec::new();
    for k in kinds.iter().filter(|k| package(k).is_some()) {
        let Some(cur) = installed_version(k) else { continue };
        let (latest, err) = match latest_version(k, &registry) {
            Ok(v) => (v, String::new()),
            Err(e) => (String::new(), e),
        };
        let is_newer = !latest.is_empty() && newer(&latest, &cur);
        let how = update_plan(k);
        if is_newer && !told.split(',').any(|t| t == format!("{k}@{latest}")) {
            fresh.push((k.clone(), cur.clone(), latest.clone()));
        }
        items.push(json!({
            "kind": k, "label": crate::providers::label(k), "current": cur, "latest": latest, "newer": is_newer, "error": err,
            "command": how.as_ref().map(|(t, a)| format!("{} {}", std::path::Path::new(t).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or(t.clone()), a.join(" "))).unwrap_or_default(),
            "cannot": how.err().unwrap_or_default(),
        }));
    }
    {
        let mut c = CHECK.lock();
        c.items = items;
        c.checked = crate::db::now();
        c.running = false;
    }
    if !fresh.is_empty() {
        let names: Vec<String> = fresh.iter().map(|(k, a, b)| format!("{} {a} → {b}", crate::providers::label(k))).collect();
        crate::scheduler::notify(app, "มีเวอร์ชันใหม่ของโปรแกรม AI", &format!("{} — กดอัปเดตในแอปได้เลย", names.join(", ")));
        let mut t: Vec<String> = told.split(',').filter(|s| !s.is_empty()).map(String::from).collect();
        t.extend(fresh.iter().map(|(k, _, b)| format!("{k}@{b}")));
        let keep = t.len().saturating_sub(40);
        let _ = crate::db::set_setting(&st.db.lock(), "cli_update_told", &t[keep..].join(","));
    }
    let _ = app.emit("cli-updates", ());
}

/// Check now and then every 12 hours, starting shortly after the app opens.
pub fn start_checks(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(90));
        loop {
            check_all(&app);
            std::thread::sleep(std::time::Duration::from_secs(12 * 3600));
        }
    });
}

#[tauri::command]
pub fn cli_updates() -> Value {
    let c = CHECK.lock();
    json!({ "running": c.running, "checked": c.checked, "items": c.items })
}

#[tauri::command]
pub fn cli_updates_check(app: AppHandle) {
    std::thread::spawn(move || check_all(&app));
}

/// Update these programs one after another, in the background; the window follows `cli_install_status`.
#[tauri::command]
pub fn cli_update_start(app: AppHandle, kinds: Vec<String>, registry: Option<String>) -> Result<(), String> {
    let registry = registry.unwrap_or_default().trim().to_string();
    if !registry.is_empty() && !valid_registry(&registry) {
        return Err("ที่อยู่ registry ต้องขึ้นต้นด้วย https:// และไม่มีอักขระแปลก".into());
    }
    let mut plans = Vec::new();
    for k in &kinds {
        plans.push((k.clone(), update_plan(k)?));
    }
    {
        let mut j = JOB.lock();
        if j.state == "running" {
            return Err("กำลังติดตั้ง/อัปเดตอีกตัวอยู่ รอให้เสร็จก่อน".into());
        }
        *j = Job { kind: kinds.first().cloned().unwrap_or_default(), state: "running".into(), mode: "update".into(), ..Default::default() };
    }
    std::thread::spawn(move || {
        for (k, (tool, args)) in plans {
            {
                let mut j = JOB.lock();
                *j = Job { kind: k.clone(), state: "running".into(), mode: "update".into(), ..Default::default() };
            }
            let _ = app.emit("cli-install", &k);
            if !run_cmd(&app, &k, &tool, args, &registry, true) {
                break; // stop at the first failure: its cause stays on screen
            }
        }
    });
    Ok(())
}

/// What went wrong in words, and how to do it by hand — including on work computers without admin rights or
/// where PowerShell is blocked (the app itself never goes through PowerShell for npm / uv).
pub fn diagnose(kind: &str, tool: &str, args: &[String], lines: &[String], message: &str) -> (String, Vec<Value>, bool) {
    let all = format!("{}\n{message}", lines.join("\n"));
    let low = all.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| low.contains(w));
    let tool_name = std::path::Path::new(tool).file_stem().map(|f| f.to_string_lossy().to_string()).unwrap_or(tool.to_string());
    let bin = crate::providers::def(kind).map(|d| d.bin).unwrap_or(kind);
    let cmd = format!("{tool_name} {}", args.join(" "));
    // a step: what to do in words, and the command to copy (may be empty)
    let step = |text: &str, cmd: &str| json!({ "text": text, "cmd": cmd });
    let by_hand = step("ทำเอง: เปิด Command Prompt (cmd) หรือ Terminal แล้วรันคำสั่งนี้", &cmd);
    let mut steps: Vec<Value> = Vec::new();
    let cause;
    let mut net = false;
    if message.starts_with("หาโปรแกรม") {
        if tool_name == "npm" {
            cause = "เครื่องนี้ยังไม่มี Node.js (npm) ซึ่งใช้ติดตั้ง/อัปเดตโปรแกรม AI".to_string();
            steps.push(step("ติดตั้ง Node.js แล้วเปิดแอปนี้ใหม่", "winget install OpenJS.NodeJS.LTS"));
            steps.push(step("ถ้า winget ถูกบล็อก: โหลด Node.js LTS จากเว็บ (ไฟล์ .msi) — ถ้าไม่มีสิทธิ์ admin ให้เลือกไฟล์ .zip แตกไว้ในโฟลเดอร์ของคุณ แล้วเพิ่มโฟลเดอร์นั้นใน PATH ของผู้ใช้", "https://nodejs.org"));
        } else if tool_name == "uv" {
            cause = "เครื่องนี้ยังไม่มี uv ซึ่งใช้ติดตั้ง/อัปเดต Mistral Vibe".to_string();
            steps.push(step("ติดตั้ง uv แล้วเปิดแอปนี้ใหม่", "winget install --id astral-sh.uv"));
            steps.push(step("ถ้า winget ถูกบล็อก ใช้ pip แทน", "pip install --user uv"));
        } else {
            cause = "หาโปรแกรมที่ใช้อัปเดตไม่พบ".to_string();
            steps.push(by_hand);
        }
        return (cause, steps, false);
    }
    if has(&["ebusy", "being used by another process", "os error 32", "resource busy", "text file busy"]) || (has(&["eperm"]) && has(&["unlink", "rename", "rmdir"])) {
        cause = "ไฟล์ของโปรแกรมกำลังถูกใช้อยู่ — มีแชตหรืองานของบอทที่ใช้ AI ตัวนี้ค้างอยู่".to_string();
        steps.push(step("กด “พักทั้งหมด · ปิดเครื่องได้” ด้านบน (หรือรอให้งานที่ใช้ AI ตัวนี้จบ) แล้วกด “ลองอีกครั้ง”", ""));
        steps.push(step("ถ้ายังไม่ได้ ปิดหน้าต่าง terminal ที่เปิดโปรแกรม AI ตัวนี้ค้างไว้ แล้วลองใหม่", bin));
    } else if has(&["eacces", "eperm", "permission denied", "access is denied", "os error 5", "requires elevation", "administrator", "operation not permitted"]) {
        cause = "เครื่องนี้ไม่ให้สิทธิ์เขียนโฟลเดอร์ที่ติดตั้งโปรแกรมไว้ (มักเป็นคอมฯ ที่ทำงานที่ไม่มีสิทธิ์ admin)".to_string();
        if tool_name == "npm" {
            steps.push(step("ย้ายที่ติดตั้งไปไว้ในโฟลเดอร์ของคุณเอง (ไม่ต้องใช้ admin) — รันใน cmd", "npm config set prefix \"%APPDATA%\\npm\""));
            steps.push(step("แล้วติดตั้งใหม่ จากนั้นปิดแล้วเปิดแอปนี้ใหม่", &cmd));
        } else {
            steps.push(by_hand);
        }
        steps.push(step("หรือขอให้ฝ่าย IT รันคำสั่งนี้ให้", &cmd));
    } else if has(&["running scripts is disabled", "executionpolicy", "execution policy", "blocked by group policy", "this program is blocked", "applocker", "is not recognized as"]) {
        cause = "เครื่องนี้ปิดการใช้ PowerShell หรือสคริปต์ตามนโยบายองค์กร".to_string();
        if kind == "antigravity" {
            steps.push(step("โหลดตัวติดตั้ง Antigravity จากเว็บแล้วติดตั้งเอง", "https://antigravity.google/docs/getting-started"));
        } else {
            steps.push(step("ใช้ Command Prompt (cmd) แทน PowerShell แล้วรันคำสั่งนี้", &cmd));
        }
    } else if network_trouble(lines) || has(&["etimedout", "enotfound", "econnrefused", "proxy", "403 forbidden"]) {
        net = true;
        cause = "เครือข่ายเข้าแหล่งดาวน์โหลดไม่ได้ (อาจถูกไฟร์วอลล์บล็อก หรือมีระบบตรวจ HTTPS ของบริษัท)".to_string();
        if tool_name == "npm" {
            steps.push(step("กด “ลองผ่าน npmmirror” (แหล่งสำรองของ npm) หรือรันเองใน cmd", &format!("{cmd} --registry=https://registry.npmmirror.com")));
        } else {
            steps.push(by_hand);
        }
        steps.push(step("ถ้าใช้เน็ตบริษัท ลองต่อเน็ตบ้าน/มือถือแล้วกดลองอีกครั้ง", ""));
    } else if message.contains("ตัวที่เครื่องเรียกใช้ยังเป็น") {
        cause = message.to_string();
        steps.push(step("ดูว่าเครื่องเรียกตัวไหน — รันใน cmd", &format!("where {bin}")));
        steps.push(step("ลบหรืออัปเดตตัวที่อยู่บรรทัดแรก แล้วปิดเปิดแอปนี้ใหม่", ""));
    } else {
        cause = "คำสั่งอัปเดตจบด้วยข้อผิดพลาด — ดูข้อความจากคำสั่งด้านล่าง".to_string();
        steps.push(by_hand);
    }
    if tool_name == "npm" && !net {
        steps.push(step("ถ้าใช้ PowerShell แล้วขึ้นว่า “running scripts is disabled” ให้พิมพ์ npm.cmd แทน npm (หรือใช้ cmd แทน PowerShell)", ""));
    }
    (cause, steps, net)
}

#[tauri::command]
pub fn cli_install_start(app: AppHandle, kind: String, registry: Option<String>) -> Result<(), String> {
    if plan(&kind).is_none() {
        return Err("ไม่รู้จักโปรแกรมนี้".into());
    }
    let registry = registry.unwrap_or_default().trim().to_string();
    if !registry.is_empty() && !valid_registry(&registry) {
        return Err("ที่อยู่ registry ต้องขึ้นต้นด้วย https:// และไม่มีอักขระแปลก".into());
    }
    {
        let mut j = JOB.lock();
        if j.state == "running" {
            return Err("กำลังติดตั้งอีกตัวอยู่ รอให้เสร็จก่อน".into());
        }
        *j = Job { kind: kind.clone(), state: "running".into(), mode: "install".into(), ..Default::default() };
    }
    std::thread::spawn(move || run(&app, &kind, &registry));
    Ok(())
}

#[tauri::command]
pub fn cli_install_status() -> Value {
    let j = JOB.lock().clone();
    json!({ "kind": j.kind, "state": j.state, "lines": j.lines, "message": j.message, "mode": j.mode, "cause": j.cause, "steps": j.steps, "net": j.net })
}

/// The command shown on the button's confirmation.
#[tauri::command]
pub fn cli_install_command(kind: String) -> String {
    display(&kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documented_commands_exist() {
        assert_eq!(display("codex"), "npm install -g @openai/codex");
        assert_eq!(display("mistral"), "uv tool install --python 3.12 mistral-vibe");
        assert!(plan("custom").is_none());
        for k in crate::accounts::KINDS {
            assert!(plan(k).is_some(), "{k}");
        }
    }

    #[test]
    fn a_registry_must_be_a_plain_https_address() {
        assert!(valid_registry("https://registry.npmmirror.com"));
        assert!(!valid_registry("http://x"));
        assert!(!valid_registry("https://x.com & calc"));
        assert!(!valid_registry("https://x.com\"y"));
    }

    #[test]
    fn versions_are_read_and_compared() {
        assert_eq!(semver("codex-cli 0.98.0").as_deref(), Some("0.98.0"));
        assert_eq!(semver("2.1.329 (Claude Code)").as_deref(), Some("2.1.329"));
        assert_eq!(semver("vibe 3.1.0\n").as_deref(), Some("3.1.0"));
        assert_eq!(semver("no version"), None);
        assert!(newer("0.71.1", "0.30.0") && newer("1.10.0", "1.9.9") && newer("2.0", "1.99.99"));
        assert!(!newer("0.30.0", "0.30.0") && !newer("0.9.0", "0.30.0"));
    }

    #[test]
    fn a_failed_update_says_why_and_how_to_do_it_by_hand() {
        let args = vec!["install".to_string(), "-g".into(), "@google/gemini-cli@latest".into()];
        let (c, s, net) = diagnose("gemini", "npm", &args, &["npm error code EBUSY: resource busy or locked, unlink".into()], "อัปเดตไม่สำเร็จ");
        assert!(c.contains("กำลังถูกใช้") && !net && !s.is_empty());
        let (c, s, _) = diagnose("gemini", "npm", &args, &["npm error code EACCES".into()], "x");
        assert!(c.contains("admin") && s.iter().any(|x| x["cmd"].as_str().unwrap().contains("npm config set prefix")));
        let (_, s, net) = diagnose("gemini", "npm", &args, &["npm error code ETIMEDOUT".into()], "x");
        assert!(net && s.iter().any(|x| x["cmd"].as_str().unwrap().contains("npmmirror")));
        let (c, s, _) = diagnose("gemini", "npm", &args, &[], "หาโปรแกรม npm ไม่พบ");
        assert!(c.contains("Node.js") && s.iter().any(|x| x["cmd"].as_str().unwrap().contains("nodejs.org")));
        let (c, s, _) = diagnose("antigravity", "powershell", &[], &["running scripts is disabled on this system".into()], "x");
        assert!(c.contains("PowerShell") && s[0]["cmd"].as_str().unwrap().contains("antigravity.google"));
    }

    #[test]
    fn network_problems_are_recognised() {
        assert!(network_trouble(&["npm error code ETIMEDOUT".into()]));
        assert!(network_trouble(&["UNABLE_TO_GET_ISSUER_CERT_LOCALLY".into()]));
        assert!(!network_trouble(&["npm error code EACCES".into()]));
    }
}
