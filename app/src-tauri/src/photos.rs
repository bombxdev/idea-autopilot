//! Real photos for the Top 5 videos (ISSUE-223): free pictures from Wikipedia / Wikimedia Commons, each shown with its
//! author and licence. A picture is taken only when its page clearly is the place (the title matches), so a search
//! never puts an unrelated photo on screen; otherwise the topic's photo (the city), otherwise none.
use serde_json::Value;
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;

pub struct Photo {
    pub file: PathBuf,
    pub credit: String,
}

const UA: &str = "IdeaAutopilot/1.0 (personal short-video maker; one request per place)";

async fn api(host: &str, params: &[(&str, &str)]) -> R<Value> {
    let c = reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).user_agent(UA).build().map_err(|e| e.to_string())?;
    let mut last = String::new();
    // Wikipedia answers "429 slow down" to quick runs of requests: keep them 1.2 s apart and wait longer on a 429
    for wait in [0u64, 4000, 10000] {
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        pace().await;
        match c.get(format!("https://{host}/w/api.php")).query(params).send().await {
            Ok(r) if r.status().is_success() => return r.json().await.map_err(|e| e.to_string()),
            Ok(r) => last = format!("HTTP {}", r.status()),
            Err(e) => last = e.to_string(),
        }
    }
    eprintln!("photo lookup {host}: {last}");
    Err(last)
}

/// Wait until 1.2 s have passed since the last request to Wikipedia.
async fn pace() {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let gap = std::time::Duration::from_millis(1200);
    let wait = {
        let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        let at = g.map(|t| (t + gap).max(now)).unwrap_or(now);
        *g = Some(at);
        at - now
    };
    tokio::time::sleep(wait).await;
}

/// Letters only, for comparing names ("ตลาดน้ำคลองแห" ~ "ตลาดน้ำ คลองแห").
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// A page title is the place when one name holds the other and they are close in length.
pub fn same_place(title: &str, name: &str, loose: bool) -> bool {
    let (a, b) = (norm(title), norm(name));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (short, long) = if a.chars().count() <= b.chars().count() { (&a, &b) } else { (&b, &a) };
    long.contains(short.as_str()) && short.chars().count() * 10 >= long.chars().count() * if loose { 5 } else { 6 }
}

/// The Wikipedia page picture of a place, when a page with that name exists (Thai first, then English).
async fn page_image(name: &str, en: Option<&str>, loose: bool) -> Option<String> {
    let mut tries: Vec<(&str, &str)> = vec![("th.wikipedia.org", name)];
    if let Some(e) = en {
        tries.push(("en.wikipedia.org", e));
    }
    for (host, q) in tries {
        let v = api(host, &[("action", "query"), ("format", "json"), ("generator", "search"), ("gsrsearch", q), ("gsrlimit", "3"), ("prop", "pageimages"), ("piprop", "name")]).await.ok()?;
        let pages = v["query"]["pages"].as_object().cloned().unwrap_or_default();
        let mut hits: Vec<&Value> = pages.values().collect();
        hits.sort_by_key(|p| p["index"].as_i64().unwrap_or(99));
        for p in hits {
            if same_place(p["title"].as_str().unwrap_or(""), q, loose) {
                if let Some(img) = p["pageimage"].as_str() {
                    return Some(img.to_string());
                }
            }
        }
    }
    None
}

/// A Commons file at 1080 px wide with its credit; None when the file is not on Commons (a local, non-free image).
async fn commons_file(name: &str) -> Option<(String, String)> {
    let title = format!("File:{}", name.trim_start_matches("File:"));
    let v = api("commons.wikimedia.org", &[("action", "query"), ("format", "json"), ("titles", &title), ("prop", "imageinfo"), ("iiprop", "url|extmetadata"), ("iiurlwidth", "1080"), ("iiextmetadatafilter", "Artist|LicenseShortName")]).await.ok()?;
    let page = v["query"]["pages"].as_object()?.values().next()?.clone();
    let ii = page["imageinfo"].get(0)?;
    let url = ii["thumburl"].as_str().or(ii["url"].as_str())?.to_string();
    let lic = ii["extmetadata"]["LicenseShortName"]["value"].as_str().unwrap_or("").to_string();
    let who = strip_tags(ii["extmetadata"]["Artist"]["value"].as_str().unwrap_or(""));
    let credit = [who.chars().take(40).collect::<String>(), lic, "Wikimedia Commons".into()].into_iter().filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join(" · ");
    Some((url, format!("ภาพ: {credit}")))
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn fetch(url: &str, to: &Path) -> R<()> {
    let c = reqwest::Client::builder().timeout(std::time::Duration::from_secs(40)).user_agent(UA).build().map_err(|e| e.to_string())?;
    pace().await;
    let r = c.get(url).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("HTTP {}", r.status()));
    }
    let b = r.bytes().await.map_err(|e| e.to_string())?;
    std::fs::write(to, &b).map_err(|e| e.to_string())
}

/// A photo of `name` (an English name helps), saved into `dir`; None when no page clearly is that place. `loose` for a
/// topic (a city: "เชียงใหม่" finds "อำเภอเชียงใหม่").
pub fn find(name: &str, en: Option<&str>, dir: &Path, stem: &str, loose: bool) -> Option<Photo> {
    tauri::async_runtime::block_on(async {
        let Some(img) = page_image(name, en, loose).await else {
            eprintln!("photo: no page picture for {name}");
            return None;
        };
        let Some((url, credit)) = commons_file(&img).await else {
            eprintln!("photo: {img} is not on Commons");
            return None;
        };
        save(&url, credit, dir, stem).await
    })
}

async fn save(url: &str, credit: String, dir: &Path, stem: &str) -> Option<Photo> {
    let path = url.split('?').next().unwrap_or(url);
    let ext = path.rsplit('.').next().filter(|e| e.len() <= 4).unwrap_or("jpg").to_lowercase();
    let file = dir.join(format!("{stem}.{ext}"));
    for wait in [0u64, 2000, 5000] {
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        if fetch(url, &file).await.is_ok() {
            return Some(Photo { file, credit });
        }
    }
    None
}

/// Photos of the area itself (for places with no photo of their own): the pictures of the Wikipedia pages named for
/// the city or area ("อำเภอเชียงใหม่", "เทศบาลนครเชียงใหม่"), labelled as the area's atmosphere — never a random file
/// that happens to mention the city (a hotel pool shown as a market).
pub fn area_photos(topic: &str, dir: &Path, n: usize) -> Vec<Photo> {
    tauri::async_runtime::block_on(async {
        let Ok(v) = api("th.wikipedia.org", &[("action", "query"), ("format", "json"), ("generator", "search"), ("gsrsearch", topic), ("gsrlimit", "6"), ("prop", "pageimages"), ("piprop", "name")]).await else { return vec![] };
        let pages = v["query"]["pages"].as_object().cloned().unwrap_or_default();
        let mut hits: Vec<&Value> = pages.values().collect();
        hits.sort_by_key(|p| p["index"].as_i64().unwrap_or(99));
        let key = norm(topic);
        let mut seen = Vec::new();
        let mut out = Vec::new();
        for p in hits {
            let title = norm(p["title"].as_str().unwrap_or(""));
            let Some(img) = p["pageimage"].as_str() else { continue };
            // photos only: no logos, seals, maps or drawings
            let low = img.to_lowercase();
            if !(low.ends_with(".jpg") || low.ends_with(".jpeg")) || ["logo", "seal", "map", "ตรา", "แผนที่"].iter().any(|w| low.contains(w)) {
                continue;
            }
            // a page that is the area: its title holds the area's name and little else
            if !title.contains(&key) || title.chars().count() > key.chars().count() * 3 || seen.contains(&img.to_string()) {
                continue;
            }
            seen.push(img.to_string());
            if let Some((url, credit)) = commons_file(img).await {
                let credit = format!("ภาพบรรยากาศ {topic} · {}", credit.trim_start_matches("ภาพ: "));
                if let Some(ph) = save(&url, credit, dir, &format!("area-{}", out.len())).await {
                    out.push(ph);
                }
            }
            if out.len() >= n {
                break;
            }
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_named_for_the_place_counts() {
        assert!(same_place("ตลาดน้ำคลองแห", "ตลาดน้ำคลองแห", false));
        assert!(same_place("Khlong Hae Floating Market", "khlong hae floating market", false));
        assert!(!same_place("อำเภอเชียงใหม่", "วัดเชียงใหม่ใน", false));
        assert!(!same_place("เทศบาลนครเชียงใหม่", "ถนนคนเดินลีการ์เด้นส์", false));
        assert!(same_place("อำเภอเชียงใหม่", "เชียงใหม่", true));
        assert_eq!(strip_tags("<a href='x'>Taha</a> (talk)"), "Taha (talk)");
    }
}
