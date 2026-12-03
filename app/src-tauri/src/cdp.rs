//! Drive a headless Edge / Chrome over the DevTools protocol (ISSUE-220): open a page once, then for every video
//! frame tell it the time (`window.__frame(t)`) and take a picture. A 30-second clip at 30 fps is 900 pictures —
//! one browser for all of them, instead of one browser per picture like `webshot` (too slow for animation).
//! Local only: the page is a file in the workspace, the socket is 127.0.0.1.
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

type R<T> = Result<T, String>;

pub struct Page {
    child: std::process::Child,
    ws: WebSocket<TcpStream>,
    next: u64,
    profile: PathBuf,
}

fn http_get(port: u16, path: &str) -> R<String> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok();
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
    // the browser keeps the connection open: read the head, then exactly Content-Length bytes
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = s.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..i]).to_ascii_lowercase();
            let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))).unwrap_or(0);
            if buf.len() >= i + 4 + len {
                return Ok(String::from_utf8_lossy(&buf[i + 4..i + 4 + len]).into_owned());
            }
        }
    }
    Ok(String::from_utf8_lossy(&buf).split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default())
}

impl Page {
    /// Open `file` (an HTML file) at `w`×`h` and wait until it and its fonts are loaded.
    pub fn open(file: &Path, w: u32, h: u32) -> R<Page> {
        let exe = crate::webshot::browser().ok_or("ไม่พบ Microsoft Edge หรือ Chrome ในเครื่อง")?;
        // its own profile every time: two pages opened in the same second (a style film and an `ia record`, or tests)
        // shared one folder, so the second browser handed its page to the first and we drove the wrong page (ISSUE-265)
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let profile = std::env::temp_dir().join(format!("ia-cdp-{}-{}-{seq}", std::process::id(), crate::db::now()));
        let _ = std::fs::create_dir_all(&profile);
        let url = crate::media::file_url(file);
        let mut c = std::process::Command::new(&exe);
        c.args([
            "--headless=new",
            "--disable-gpu",
            // software WebGL for the 3D film looks (ISSUE-221); no GPU needed
            "--enable-unsafe-swiftshader",
            "--use-angle=swiftshader",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--hide-scrollbars",
            "--mute-audio",
            "--disable-background-networking",
            "--disable-sync",
            "--disable-features=msEdgeSidebarV2,EdgeCollections,Translate",
            "--disable-background-timer-throttling",
            "--disable-renderer-backgrounding",
            "--remote-debugging-port=0",
            "--force-device-scale-factor=1",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--window-size={w},{h}"))
        .arg(&url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        let child = c.spawn().map_err(|e| format!("เปิดเบราว์เซอร์ไม่ได้: {e}"))?;
        let fail = |child: std::process::Child, profile: &Path, e: String| -> String {
            let mut child = child;
            let _ = child.kill();
            crate::webshot::end_browser(profile);
            crate::webshot::remove_dir_retry(profile);
            e
        };
        // the browser writes the port it picked into the profile
        let started = Instant::now();
        let port: u16 = loop {
            if let Some(p) = std::fs::read_to_string(profile.join("DevToolsActivePort")).ok().and_then(|s| s.lines().next().and_then(|l| l.trim().parse().ok())) {
                break p;
            }
            if started.elapsed() > Duration::from_secs(25) {
                return Err(fail(child, &profile, "เบราว์เซอร์ไม่เปิดช่องควบคุมภายใน 25 วินาที".into()));
            }
            std::thread::sleep(Duration::from_millis(150));
        };
        let target = loop {
            let list: Value = http_get(port, "/json/list").ok().and_then(|b| serde_json::from_str(&b).ok()).unwrap_or(Value::Null);
            // our page (Edge may also open its own pages, like a sync dialog)
            if let Some(u) = list.as_array().and_then(|l| l.iter().find(|t| t["type"] == "page" && t["url"].as_str().is_some_and(|u| u.starts_with("file:")))).and_then(|t| t["webSocketDebuggerUrl"].as_str()) {
                break u.to_string();
            }
            if started.elapsed() > Duration::from_secs(25) {
                return Err(fail(child, &profile, "หาหน้าเว็บในเบราว์เซอร์ไม่เจอ".into()));
            }
            std::thread::sleep(Duration::from_millis(150));
        };
        let stream = match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => s,
            Err(e) => return Err(fail(child, &profile, e.to_string())),
        };
        stream.set_read_timeout(Some(Duration::from_secs(60))).ok();
        let ws = match tungstenite::client(target.as_str(), stream) {
            Ok((ws, _)) => ws,
            Err(e) => return Err(fail(child, &profile, format!("ต่อเบราว์เซอร์ไม่ได้: {e}"))),
        };
        let mut p = Page { child, ws, next: 1, profile };
        p.call("Emulation.setDeviceMetricsOverride", json!({ "width": w, "height": h, "deviceScaleFactor": 1, "mobile": false }))?;
        // the page, its fonts and its own setup
        let t0 = Instant::now();
        loop {
            let ready = p.eval("document.readyState === 'complete'")?;
            if ready == json!(true) {
                break;
            }
            if t0.elapsed() > Duration::from_secs(30) {
                return Err("หน้าเว็บโหลดไม่เสร็จใน 30 วินาที".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        p.eval("document.fonts.ready.then(() => window.__setup ? window.__setup() : true).then(() => true)")?;
        Ok(p)
    }

    pub fn call(&mut self, method: &str, params: Value) -> R<Value> {
        let id = self.next;
        self.next += 1;
        self.ws.send(Message::text(json!({ "id": id, "method": method, "params": params }).to_string())).map_err(|e| format!("ส่งคำสั่งให้เบราว์เซอร์ไม่ได้: {e}"))?;
        loop {
            let m = self.ws.read().map_err(|e| format!("เบราว์เซอร์ไม่ตอบ: {e}"))?;
            let Message::Text(t) = m else { continue };
            let v: Value = serde_json::from_str(t.as_str()).unwrap_or(Value::Null);
            if v["id"] != json!(id) {
                continue; // an event
            }
            if let Some(e) = v.get("error") {
                return Err(format!("{method}: {}", e["message"].as_str().unwrap_or("error")));
            }
            return Ok(v["result"].clone());
        }
    }

    /// Run JavaScript (promises awaited) and return its value.
    pub fn eval(&mut self, expr: &str) -> R<Value> {
        let r = self.call("Runtime.evaluate", json!({ "expression": expr, "awaitPromise": true, "returnByValue": true }))?;
        if let Some(e) = r.get("exceptionDetails") {
            let msg = e["exception"]["description"].as_str().or(e["text"].as_str()).unwrap_or("error");
            return Err(format!("สคริปต์ในหน้าผิด: {}", msg.lines().next().unwrap_or(msg)));
        }
        Ok(r["result"]["value"].clone())
    }

    /// The page as a JPEG.
    pub fn jpeg(&mut self, quality: u32) -> R<Vec<u8>> {
        use base64::Engine;
        let r = self.call("Page.captureScreenshot", json!({ "format": "jpeg", "quality": quality, "optimizeForSpeed": true }))?;
        base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().unwrap_or("")).map_err(|e| e.to_string())
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.child.kill();
        crate::webshot::end_browser(&self.profile);
        crate::webshot::remove_dir_retry(&self.profile);
    }
}

/// For a page the AI wrote (ISSUE-265): when it has no `window.__frame(t)` of its own, make one that seeks GSAP's
/// global timeline, every CSS / Web Animation and every Lottie animation (ISSUE-268) to `t` (plus `window.__draw(t)`
/// for a canvas), so a page animated the usual way records frame-exact. Returns the length found: `window.__duration`,
/// else the end of the last finite GSAP / CSS animation or the longest Lottie (0 when there is none).
pub const AUTO_FRAME: &str = r#"(async () => {
  const g = window.gsap;
  // Lottie files load on their own after the page: wait (up to 10 s) until every one has its frames
  const lot = () => (window.lottie && window.lottie.getRegisteredAnimations ? window.lottie.getRegisteredAnimations() : []);
  for (let i = 0; i < 100 && lot().some((a) => !a.isLoaded); i++) await new Promise((r) => setTimeout(r, 100));
  for (const a of lot()) a.pause();
  const kids = () => g ? g.globalTimeline.getChildren(false, true, true) : [];
  let t0 = 0;
  if (g) {
    g.ticker.lagSmoothing(0);
    const k = kids();
    t0 = k.length ? Math.min(...k.map((x) => x.startTime())) : g.globalTimeline.time();
    g.globalTimeline.pause();
  }
  if (typeof window.__frame !== "function") {
    window.__frame = (t) => {
      if (g) g.globalTimeline.time(t0 + t, false);
      for (const a of document.getAnimations()) { try { a.pause(); a.currentTime = t * 1000; } catch (e) {} }
      for (const a of lot()) { const d = a.getDuration(false); a.goToAndStop(((a.loop ? (t % d) : Math.min(t, d)) || 0) * 1000, false); }
      if (typeof window.__draw === "function") window.__draw(t);
    };
  }
  if (typeof window.__duration === "number") return window.__duration;
  let d = 0;
  for (const x of kids()) { const e = x.startTime() - t0 + x.totalDuration(); if (e < 3600) d = Math.max(d, e); }
  for (const a of document.getAnimations()) { const c = a.effect && a.effect.getComputedTiming(); if (c && isFinite(c.endTime)) d = Math.max(d, c.endTime / 1000); }
  for (const a of lot()) d = Math.max(d, a.getDuration(false) || 0);
  return d;
})()"#;

/// Render the open page (it defines `window.__frame(t)`) for `secs` at `fps` into an MP4 with `sound`
/// (a WAV, or none). Frames go straight from the browser into ffmpeg — nothing big on disk.
pub fn record(p: &mut Page, ffmpeg: &Path, fps: u32, secs: f64, sound: Option<&Path>, out: &Path, progress: &dyn Fn(usize, usize)) -> R<()> {
    let n = (secs * fps as f64).ceil() as usize;
    let mut c = std::process::Command::new(ffmpeg);
    c.args(["-y", "-v", "error", "-f", "image2pipe", "-c:v", "mjpeg", "-framerate", &fps.to_string(), "-i", "-"]);
    if let Some(s) = sound {
        c.arg("-i").arg(s);
    }
    // ISSUE-260: sharper and truer: the browser's JPEG (full range, BT.601) turned into TV-range BT.709 with a careful
    // scaler, crf 16 with adaptive quantisation that keeps flat colour and dark parts clean, colours tagged
    c.args(["-vf", "scale=in_color_matrix=bt601:in_range=full:out_color_matrix=bt709:out_range=tv:flags=lanczos+accurate_rnd+full_chroma_int,format=yuv420p"]);
    c.args(["-c:v", "libx264", "-preset", "medium", "-crf", "16", "-tune", "animation", "-x264-params", "aq-mode=3", "-profile:v", "high"]);
    c.args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv", "-g", &fps.to_string(), "-r", &fps.to_string()]);
    if sound.is_some() {
        c.args(["-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-shortest"]);
    }
    c.args(["-movflags", "+faststart"]).arg(out).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let mut ff = c.spawn().map_err(|e| format!("เรียก ffmpeg ไม่ได้: {e}"))?;
    let mut stdin = ff.stdin.take().ok_or("ffmpeg ไม่รับภาพ")?;
    let mut err = None;
    for i in 0..n {
        let t = i as f64 / fps as f64;
        if let Err(e) = p.eval(&format!("window.__frame({t:.4})")) {
            err = Some(e);
            break;
        }
        match p.jpeg(95) {
            Ok(j) => {
                if stdin.write_all(&j).is_err() {
                    err = Some("ffmpeg หยุดรับภาพ".into());
                    break;
                }
            }
            Err(e) => {
                err = Some(e);
                break;
            }
        }
        if i % 15 == 0 {
            progress(i, n);
        }
    }
    drop(stdin);
    let o = ff.wait_with_output().map_err(|e| e.to_string())?;
    if let Some(e) = err {
        return Err(e);
    }
    if !o.status.success() || !out.is_file() {
        return Err(format!("ffmpeg ทำวิดีโอไม่สำเร็จ: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page animated with plain CSS (no clock of its own) is seeked exactly: the length is found, and the frame at
    /// 1 s shows the box half way, whatever the real time is (ISSUE-265). Needs Edge or Chrome on the machine.
    #[test]
    fn css_animation_is_seeked_to_each_frame() {
        if crate::webshot::browser().is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("ia-cdp-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let page = dir.join("anim.html");
        std::fs::write(&page, "<html><body style='margin:0'><div id=b style='width:10px;height:10px;background:red;animation:go 2s linear both'></div>\
            <style>@keyframes go{from{margin-left:0}to{margin-left:200px}}</style></body></html>").unwrap();
        let mut p = Page::open(&page, 400, 100).unwrap();
        let dur = p.eval(AUTO_FRAME).unwrap().as_f64().unwrap();
        assert!((dur - 2.0).abs() < 0.01, "length {dur}");
        std::thread::sleep(Duration::from_millis(300));
        let at = |p: &mut Page, t: f64| p.eval(&format!("window.__frame({t}); parseFloat(getComputedStyle(document.getElementById('b')).marginLeft)")).unwrap().as_f64().unwrap();
        assert!((at(&mut p, 1.0) - 100.0).abs() < 1.0);
        assert!((at(&mut p, 0.5) - 50.0).abs() < 1.0);
        assert!((at(&mut p, 2.0) - 200.0).abs() < 1.0);
        drop(p);
        let _ = std::fs::remove_dir_all(&dir);
    }

}
