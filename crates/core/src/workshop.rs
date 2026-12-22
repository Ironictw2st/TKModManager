//! Steam Workshop metadata: titles, descriptions, update times and required items for the
//! installed items, cached in `workshop.cache.json`.
//!
//! Sources, in order: (1) the keyless Web API `ISteamRemoteStorage/GetPublishedFileDetails/v1`
//! for the basic fields; (2) the item's public page for the "Required items" list (the keyless
//! API does not return children) and, for items the API will not describe (unlisted items come
//! back as "result 9"), for the title, size and update time; (3) the CA launcher's own cache
//! (`20190104-moddata.dat`) as an offline seed for titles.

use crate::json_store;
use crate::paths;
use crate::context::AppContext;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const USER_AGENT: &str = "TKModManager";
/// Steam shows page times in the viewer's time zone, picked from this cookie. Offset 0 maps to
/// UK time (an hour off in summer), so ask for Hawaii time, which never shifts: UTC-10.
const PAGE_COOKIE: &str = "timezoneOffset=-36000,0";
/// Seconds to add to a page time to get UTC (see [`PAGE_COOKIE`]).
const PAGE_UTC_SHIFT: u64 = 36_000;
const DETAILS_URL: &str = "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkshopItem {
    pub id: String,
    pub title: String,
    pub description: String,
    pub time_updated: u64,
    pub time_created: u64,
    pub tags: Vec<String>,
    pub preview_url: String,
    pub required_items: Vec<String>,
    pub fetched_at: u64,
    pub from_launcher_cache: bool,
    /// Bytes of the published version, every file counted (the pack and its preview), the
    /// way Steam counts an installed item. 0 = unknown.
    pub file_size: u64,
    /// How far the real size may be from `file_size`: 0 from the Web API (exact), half the last
    /// shown digit from the page ("4.149 GB").
    pub file_size_slack: u64,
    /// Read from the public page (the Web API did not describe the item). `time_updated` is
    /// then to the minute, rounded down.
    pub from_page: bool,
    /// When `file_size` and `time_updated` were last read from Steam (Unix seconds). Files
    /// written after that may be a newer version than this metadata knows of.
    pub sized_at: u64,
}

impl WorkshopItem {
    /// Can an installed copy of `have` bytes (every file in the item folder) not be this
    /// published version? Steam can install an older snapshot of an item and rewrite its own
    /// records (dates and manifest IDs) to match it, so only the size of what is on disk tells.
    /// `installed_updated` is Steam's date for the installed version: when it is newer than this
    /// metadata, the metadata is the stale side and proves nothing.
    /// `files_mtime` is when the files were written (0 = do not check): files newer than this
    /// metadata may be a version it does not know of.
    pub fn size_rules_out(&self, have: u64, installed_updated: Option<u64>, files_mtime: u64) -> bool {
        if self.from_launcher_cache || self.file_size == 0 || have == 0 || files_mtime > self.sized_at {
            return false;
        }
        if installed_updated.is_some_and(|i| i > self.time_updated + 60) {
            return false;
        }
        // Room for rounding and a stray local file (a checksum beside the pack, say).
        let margin = self.file_size_slack + (self.file_size / 2000).max(64 << 10);
        have.abs_diff(self.file_size) > margin
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Cache {
    #[serde(default)]
    pub items: HashMap<String, WorkshopItem>,
}

fn cache_path() -> PathBuf {
    paths::app_data_dir().join("workshop.cache.json")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn load_cache() -> Cache {
    json_store::load::<Cache>(&cache_path()).unwrap_or_default()
}

/// Everything cached, plus launcher-cache seeds for ids that have nothing yet.
pub fn workshop_cached() -> HashMap<String, WorkshopItem> {
    let mut cache = load_cache();
    let mut changed = false;
    for (id, item) in launcher_cache_items() {
        if !cache.items.contains_key(&id) {
            cache.items.insert(id, item);
            changed = true;
        }
    }
    if changed {
        let _ = json_store::save(&cache_path(), &cache);
    }
    cache.items
}

/// Fetch details for `ids` (skipping fresh cache entries unless `force`). Errors are per-item
/// tolerant: whatever Steam returned is cached and returned; a network failure is an error.
/// Blocking (network).
pub fn workshop_fetch(ctx: &AppContext, ids: &[String], force: bool) -> Result<HashMap<String, WorkshopItem>, String> {
    let ttl_secs = u64::from(ctx.settings().workshop_cache_hours.max(1)) * 3600;
    let mut cache = load_cache();
    let t = now();
    let stale: Vec<String> = ids
        .iter()
        .filter(|id| {
            force
                || cache
                    .items
                    .get(*id)
                    .map(|it| it.from_launcher_cache || t.saturating_sub(it.fetched_at) > ttl_secs)
                    .unwrap_or(true)
        })
        .cloned()
        .collect();
    if stale.is_empty() {
        return Ok(cache.items.into_iter().filter(|(k, _)| ids.contains(k)).collect());
    }
    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;
    for chunk in stale.chunks(50) {
        let details = fetch_details(&client, chunk)?;
        let missing: Vec<&String> = chunk.iter().filter(|id| !details.iter().any(|d| &d.id == *id)).collect();
        for mut item in details {
            item.fetched_at = t;
            item.sized_at = t;
            item.required_items = fetch_required_items(&client, &item.id).unwrap_or_default();
            cache.items.insert(item.id.clone(), item);
        }
        for id in missing {
            let Ok(html) = fetch_page(&client, id) else { continue };
            if let Some(mut item) = parse_page_details(&html, id, t) {
                item.fetched_at = t;
                item.sized_at = t;
                item.required_items = parse_required_items(&html, id);
                cache.items.insert(item.id.clone(), item);
            }
        }
    }
    json_store::save(&cache_path(), &cache)?;
    Ok(cache.items.into_iter().filter(|(k, _)| ids.contains(k)).collect())
}

/// Fresh publish times for `ids`, for the pre-launch update check: one details request per 50
/// items and no page scraping, so it is quick. The cache keeps its required items and its
/// fetch time (the full refresh still runs on its own schedule). Blocking (network).
pub fn workshop_latest(ids: &[String]) -> Result<HashMap<String, WorkshopItem>, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let mut fresh = Vec::new();
    for chunk in ids.chunks(50) {
        let details = fetch_details(&client, chunk)?;
        let missing: Vec<&String> = chunk.iter().filter(|id| !details.iter().any(|d| &d.id == *id)).collect();
        fresh.extend(details);
        // Unlisted items: the API says nothing, the page still shows the update time and size.
        let t = now();
        fresh.extend(missing.into_iter().filter_map(|id| parse_page_details(&fetch_page(&client, id).ok()?, id, t)));
    }
    let mut cache = load_cache();
    let t = now();
    for mut item in fresh {
        item.sized_at = t;
        if let Some(old) = cache.items.get(&item.id) {
            item.required_items = old.required_items.clone();
            item.fetched_at = old.fetched_at;
        }
        cache.items.insert(item.id.clone(), item);
    }
    let _ = json_store::save(&cache_path(), &cache);
    Ok(cache.items.into_iter().filter(|(k, _)| ids.contains(k)).collect())
}

fn fetch_details(client: &reqwest::blocking::Client, ids: &[String]) -> Result<Vec<WorkshopItem>, String> {
    let mut form: Vec<(String, String)> = vec![("itemcount".into(), ids.len().to_string())];
    for (i, id) in ids.iter().enumerate() {
        form.push((format!("publishedfileids[{i}]"), id.clone()));
    }
    let resp = client
        .post(DETAILS_URL)
        .form(&form)
        .send()
        .map_err(|e| crate::t!("err-steam-api", error = e.to_string()))?;
    if !resp.status().is_success() {
        return Err(format!("Steam API returned {}", resp.status()));
    }
    let json: serde_json::Value = resp.json().map_err(|e| format!("Steam API JSON: {e}"))?;
    Ok(parse_details(&json))
}

pub fn parse_details(json: &serde_json::Value) -> Vec<WorkshopItem> {
    let Some(arr) = json["response"]["publishedfiledetails"].as_array() else { return vec![] };
    arr.iter()
        .filter(|d| d["result"].as_u64() == Some(1))
        .map(|d| WorkshopItem {
            id: d["publishedfileid"].as_str().unwrap_or("").to_string(),
            title: d["title"].as_str().unwrap_or("").to_string(),
            description: d["description"].as_str().unwrap_or("").to_string(),
            time_updated: d["time_updated"].as_u64().unwrap_or(0),
            time_created: d["time_created"].as_u64().unwrap_or(0),
            tags: d["tags"]
                .as_array()
                .map(|t| t.iter().filter_map(|x| x["tag"].as_str().map(str::to_owned)).collect())
                .unwrap_or_default(),
            preview_url: d["preview_url"].as_str().unwrap_or("").to_string(),
            // The API sends file_size as a string.
            file_size: d["file_size"].as_u64().or_else(|| d["file_size"].as_str()?.parse().ok()).unwrap_or(0),
            ..Default::default()
        })
        .filter(|i| !i.id.is_empty())
        .collect()
}

/// The public Workshop page, in English with UTC times.
fn fetch_page(client: &reqwest::blocking::Client, id: &str) -> Result<String, String> {
    let url = format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}&l=english");
    let resp = client.get(&url).header(reqwest::header::COOKIE, PAGE_COOKIE).send().map_err(|e| e.to_string())?;
    resp.text().map_err(|e| e.to_string())
}

/// Scrape the "Required items" box of the public Workshop page. Best effort.
fn fetch_required_items(client: &reqwest::blocking::Client, id: &str) -> Result<Vec<String>, String> {
    Ok(parse_required_items(&fetch_page(client, id)?, id))
}

/// Text of every `<div class="{class}">...</div>` on the page, trimmed.
fn div_texts<'a>(html: &'a str, class: &str) -> Vec<&'a str> {
    let open = format!("<div class=\"{class}\">");
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(&open) {
        rest = &rest[i + open.len()..];
        let end = rest.find('<').unwrap_or(rest.len());
        out.push(rest[..end].trim());
    }
    out
}

/// Title, size and dates from an English Workshop page fetched with [`PAGE_COOKIE`].
/// `now` (Unix seconds) supplies the year Steam leaves out for dates in the current year.
/// `None` when the page has no item (removed, private, error page).
pub fn parse_page_details(html: &str, id: &str, now: u64) -> Option<WorkshopItem> {
    let stats = div_texts(html, "detailsStatRight");
    let (size, slack) = parse_page_size(stats.first()?)?;
    let dates: Vec<u64> = stats[1..].iter().filter_map(|s| parse_page_date(s, now)).collect();
    let created = *dates.first()?;
    let title = div_texts(html, "workshopItemTitle").first().map(|t| unescape(t)).unwrap_or_default();
    Some(WorkshopItem {
        id: id.to_string(),
        title,
        time_created: created,
        time_updated: *dates.last()?,
        file_size: size,
        file_size_slack: slack,
        from_page: true,
        ..Default::default()
    })
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">")
}

/// "4.149 GB" → (4_149_000_000, 500_000): Steam rounds to three decimals in powers of 1000.
pub fn parse_page_size(s: &str) -> Option<(u64, u64)> {
    let s = s.replace(',', "");
    let (num, unit) = s.trim().split_once(' ')?;
    let mult: u64 = match unit.trim().to_ascii_uppercase().as_str() {
        "B" | "BYTES" => 1,
        "KB" => 1_000,
        "MB" => 1_000_000,
        "GB" => 1_000_000_000,
        "TB" => 1_000_000_000_000,
        _ => return None,
    };
    let (whole, frac) = num.split_once('.').unwrap_or((num, ""));
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digit = mult / 10u64.checked_pow(frac.len() as u32)?;
    if digit == 0 {
        return None;
    }
    let value = whole.parse::<u64>().ok()? * mult + if frac.is_empty() { 0 } else { frac.parse::<u64>().ok()? * digit };
    Some((value, if digit > 1 { digit / 2 } else { 0 }))
}

/// A page date in [`PAGE_COOKIE`]'s time zone ("Dec 20 @ 10:41am", "Jul 27, 2023 @ 2:09pm")
/// → Unix seconds. A date without a year is in the current year, unless that puts it more than
/// a day in the future (then last year).
pub fn parse_page_date(s: &str, now: u64) -> Option<u64> {
    parse_page_clock(s, now.saturating_sub(PAGE_UTC_SHIFT)).map(|t| t + PAGE_UTC_SHIFT)
}

/// [`parse_page_date`] in the page's own clock (`now` on that clock too).
fn parse_page_clock(s: &str, now: u64) -> Option<u64> {
    let (date, time) = s.split_once('@')?;
    let date = date.trim().replace(',', "");
    let mut parts = date.split_whitespace();
    let (first, second) = (parts.next()?, parts.next()?);
    let explicit_year: Option<i64> = parts.next().and_then(|y| y.parse().ok());
    // English pages put the month first ("Dec 20"); some locales swap them ("20 Dec").
    let (month, day) = match month_number(first) {
        Some(m) => (m, second.parse::<u32>().ok()?),
        None => (month_number(second)?, first.parse::<u32>().ok()?),
    };
    let time = time.trim().to_ascii_lowercase();
    let (clock, pm) = if let Some(c) = time.strip_suffix("pm") { (c, true) } else { (time.strip_suffix("am")?, false) };
    let (h, m) = clock.trim().split_once(':')?;
    let (h, m): (u64, u64) = (h.parse().ok()?, m.parse().ok()?);
    if !(1..=12).contains(&h) || m > 59 || !(1..=31).contains(&day) {
        return None;
    }
    let hour = h % 12 + if pm { 12 } else { 0 };
    let at = |year: i64| -> Option<u64> {
        let days = days_from_civil(year, month, day);
        u64::try_from(days * 86_400 + (hour * 3600 + m * 60) as i64).ok()
    };
    match explicit_year {
        Some(y) => at(y),
        None => {
            let year = civil_year((now / 86_400) as i64);
            let this = at(year)?;
            if this > now + 86_400 { at(year - 1) } else { Some(this) }
        }
    }
}

fn month_number(s: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let s = s.to_ascii_lowercase();
    MONTHS.iter().position(|m| s.starts_with(m)).map(|i| i as u32 + 1)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The year containing day `days` since 1970-01-01.
fn civil_year(days: i64) -> i64 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + i64::from(m <= 2)
}

/// Byte offset just past the `</div>` closing the container that `rest` starts inside.
///
/// Each required item is an `<a>` wrapping its own `<div>`, so the *first* `</div>` closes an
/// item, not the section: the nesting has to be walked. Every offset here comes from matching an
/// ASCII substring, so it always lands on a char boundary - slicing at a fixed byte length would
/// panic on the multi-byte characters (em dashes, CJK titles, Cyrillic names) that Workshop pages
/// are full of, and `panic = "abort"` would take the whole app down with it.
fn container_end(rest: &str) -> usize {
    let (mut depth, mut i) = (0usize, 0usize);
    while i < rest.len() {
        let open = rest[i..].find("<div");
        let close = rest[i..].find("</div>");
        match (open, close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                i += o + "<div".len();
            }
            (_, Some(c)) => {
                i += c + "</div>".len();
                if depth == 0 {
                    return i;
                }
                depth -= 1;
            }
            _ => break,
        }
    }
    rest.len()
}

pub fn parse_required_items(html: &str, self_id: &str) -> Vec<String> {
    let Some(start) = html.find("requiredItemsContainer") else { return vec![] };
    let rest = &html[start..];
    // The container holds one <a href="...?id=NNN"> per required item; collect until the
    // section closes, so links further down the page are not mistaken for requirements.
    let window = &rest[..container_end(rest)];
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(i) = window[pos..].find("filedetails/?id=") {
        let s = pos + i + "filedetails/?id=".len();
        let digits: String = window[s..].chars().take_while(|c| c.is_ascii_digit()).collect();
        pos = s;
        if !digits.is_empty() && digits != self_id && !out.contains(&digits) {
            out.push(digits);
        }
    }
    out
}

/// Titles/descriptions the CA launcher already cached, keyed by Workshop id. Only entries whose
/// `packfile` is inside a Workshop item folder can be mapped to an id.
fn launcher_cache_items() -> Vec<(String, WorkshopItem)> {
    let Some(base) = directories::BaseDirs::new() else { return vec![] };
    let file = base.data_dir().join("The Creative Assembly").join("Launcher").join("20190104-moddata.dat");
    let Ok(bytes) = std::fs::read(&file) else { return vec![] };
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return vec![] };
    let Some(arr) = json.as_array() else { return vec![] };
    let needle = format!("/content/{}/", paths::STEAM_APP_ID);
    arr.iter()
        .filter_map(|e| {
            let packfile = e["packfile"].as_str()?.replace('\\', "/");
            let idx = packfile.find(&needle)?;
            let id: String = packfile[idx + needle.len()..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if id.is_empty() {
                return None;
            }
            Some((
                id.clone(),
                WorkshopItem {
                    id,
                    title: e["name"].as_str().unwrap_or("").to_string(),
                    description: e["short"].as_str().unwrap_or("").to_string(),
                    tags: e["category"].as_str().filter(|c| !c.is_empty()).map(|c| vec![c.to_string()]).unwrap_or_default(),
                    from_launcher_cache: true,
                    ..Default::default()
                },
            ))
        })
        .collect()
}

const COLLECTION_URL: &str = "https://api.steampowered.com/ISteamRemoteStorage/GetCollectionDetails/v1/";

/// A Workshop collection id from a URL (`...?id=123`) or a bare number.
pub fn parse_collection_id(input: &str) -> Option<String> {
    let t = input.trim();
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
        return Some(t.to_string());
    }
    let idx = t.find("id=")? + 3;
    let digits: String = t[idx..].chars().take_while(|c| c.is_ascii_digit()).collect();
    (!digits.is_empty()).then_some(digits)
}

pub fn parse_collection_children(json: &serde_json::Value) -> Vec<String> {
    let Some(children) = json["response"]["collectiondetails"][0]["children"].as_array() else { return vec![] };
    let mut rows: Vec<(u64, String)> = children
        .iter()
        .filter_map(|c| Some((c["sortorder"].as_u64().unwrap_or(0), c["publishedfileid"].as_str()?.to_string())))
        .collect();
    rows.sort_by_key(|r| r.0);
    rows.into_iter().map(|r| r.1).collect()
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CollectionResult {
    pub id: String,
    pub title: String,
    /// Item ids in the collection's own order.
    pub children: Vec<String>,
    /// Details for the children (titles for the ones that are not installed).
    pub items: HashMap<String, WorkshopItem>,
}

/// Resolve a Workshop collection (keyless Web API) into its items.
/// Blocking (network).
pub fn workshop_collection(input: &str) -> Result<CollectionResult, String> {
    let id = parse_collection_id(input).ok_or_else(|| crate::t!("err-collection-link"))?;
    let client = reqwest::blocking::Client::builder().user_agent(USER_AGENT).build().map_err(|e| e.to_string())?;
    let form = [("collectioncount".to_string(), "1".to_string()), ("publishedfileids[0]".to_string(), id.clone())];
    let resp = client.post(COLLECTION_URL).form(&form).send().map_err(|e| format!("Steam API: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Steam API returned {}", resp.status()));
    }
    let json: serde_json::Value = resp.json().map_err(|e| format!("Steam API JSON: {e}"))?;
    let children = parse_collection_children(&json);
    if children.is_empty() {
        return Err(crate::t!("err-collection-empty"));
    }
    let title = fetch_details(&client, std::slice::from_ref(&id)).ok().and_then(|v| v.into_iter().next()).map(|i| i.title).unwrap_or_default();
    let mut items = HashMap::new();
    for chunk in children.chunks(50) {
        for item in fetch_details(&client, chunk)? {
            items.insert(item.id.clone(), item);
        }
    }
    Ok(CollectionResult { id, title, children, items })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_ids_and_children() {
        assert_eq!(parse_collection_id("https://steamcommunity.com/sharedfiles/filedetails/?id=2875547086&x=1").as_deref(), Some("2875547086"));
        assert_eq!(parse_collection_id(" 12345 ").as_deref(), Some("12345"));
        assert!(parse_collection_id("hello").is_none());
        let json: serde_json::Value = serde_json::from_str(
            r#"{"response":{"collectiondetails":[{"children":[
                {"publishedfileid":"2","sortorder":2},{"publishedfileid":"1","sortorder":1}]}]}}"#,
        )
        .unwrap();
        assert_eq!(parse_collection_children(&json), vec!["1", "2"]);
    }

    #[test]
    fn parses_details_response() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"response":{"result":1,"resultcount":2,"publishedfiledetails":[
              {"publishedfileid":"1","result":1,"title":"A","description":"d","time_created":1,"time_updated":2,"preview_url":"p","tags":[{"tag":"units"}]},
              {"publishedfileid":"2","result":9}
            ]}}"#,
        )
        .unwrap();
        let items = parse_details(&json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "A");
        assert_eq!(items[0].tags, vec!["units"]);
        assert_eq!(items[0].time_updated, 2);
    }

    #[test]
    fn api_file_size_is_read() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"response":{"publishedfiledetails":[{"publishedfileid":"1","result":1,"time_updated":2,"file_size":"8631482"}]}}"#,
        )
        .unwrap();
        let items = parse_details(&json);
        assert_eq!((items[0].file_size, items[0].file_size_slack, items[0].from_page), (8_631_482, 0, false));
    }

    /// The stats block of an unlisted item's page (the API answers "result 9" for it), in the
    /// Hawaii time `PAGE_COOKIE` asks for.
    #[test]
    fn page_details_of_an_unlisted_item() {
        let html = r#"<div class="workshopItemTitle">190 Expanded [Test Build] &amp; more</div>
            <div class="detailsStatsContainerRight">
                <div class="detailsStatRight">4.149 GB</div>
                <div class="detailsStatRight">Nov 4, 2022 @ 3:46pm</div>
                <div class="detailsStatRight">Dec 20 @ 10:41am</div>
            </div>"#;
        // 2026-12-22 18:00 UTC
        let now = 1_797_962_400;
        let it = parse_page_details(html, "2884494238", now).unwrap();
        assert_eq!(it.title, "190 Expanded [Test Build] & more");
        assert_eq!(it.time_updated, 1_797_799_260); // 2026-12-20 20:41 UTC (Steam: 20:41:22)
        assert_eq!(it.time_created, 1_667_612_760); // 2022-11-05 01:46 UTC
        assert_eq!((it.file_size, it.file_size_slack), (4_149_000_000, 500_000));
        assert!(it.from_page);
        // Never updated: only size and posted date.
        let once = r#"<div class="detailsStatRight">8.816 MB</div><div class="detailsStatRight">Jun 10, 2024 @ 4:02am</div>"#;
        let it = parse_page_details(once, "1", now).unwrap();
        assert_eq!(it.time_updated, it.time_created);
        assert!(parse_page_details("<html>error</html>", "1", now).is_none());
    }

    #[test]
    fn size_rules_out_rollbacks_only() {
        let page = WorkshopItem { time_updated: 1_000_000, file_size: 4_149_000_000, file_size_slack: 500_000, from_page: true, ..Default::default() };
        // The published 4.149 GB version (pack + preview), and with a stray 64-byte checksum.
        assert!(!page.size_rules_out(4_149_262_196, Some(1_000_022), 0));
        assert!(!page.size_rules_out(4_149_262_260, None, 0));
        // Steam's April 2024 snapshot: 1.66 GB, whatever date Steam wrote for it.
        assert!(page.size_rules_out(1_662_851_754, Some(1_000_000), 0));
        assert!(page.size_rules_out(1_662_851_754, Some(1_000_022), 0));
        // A build 8.6 MB smaller than the published one.
        assert!(page.size_rules_out(4_140_590_949, None, 0));
        // Steam installed something newer than this metadata: the metadata is stale.
        assert!(!page.size_rules_out(1_662_851_754, Some(1_000_100), 0));
        // No size known, or nothing on disk.
        assert!(!WorkshopItem::default().size_rules_out(5, None, 0));
        assert!(!page.size_rules_out(0, None, 0));
        // Files written after the size was read: the metadata may be the stale side.
        let fetched = WorkshopItem { sized_at: 500, ..page.clone() };
        assert!(fetched.size_rules_out(1_662_851_754, None, 400));
        assert!(!fetched.size_rules_out(1_662_851_754, None, 600));
        let api = WorkshopItem { time_updated: 10, file_size: 8_631_482, ..Default::default() };
        assert!(!api.size_rules_out(8_631_482, Some(10), 0));
        assert!(api.size_rules_out(8_815_982, Some(10), 0));
    }

    #[test]
    fn page_sizes_and_dates() {
        assert_eq!(parse_page_size("8.816 MB"), Some((8_816_000, 500)));
        assert_eq!(parse_page_size("1,234.5 KB"), Some((1_234_500, 50)));
        assert_eq!(parse_page_size("512 Bytes"), Some((512, 0)));
        assert_eq!(parse_page_size("12 GB"), Some((12_000_000_000, 500_000_000)));
        assert_eq!(parse_page_size("soon"), None);
        let now = 1_797_962_400; // 2026-12-22 18:00 UTC
        // A summer date: Hawaii has no daylight saving (UK time, offset 0, would be an hour off).
        // Steam's own record: 2026-09-02 18:39:25 UTC.
        assert_eq!(parse_page_date("Sep 2 @ 8:39am", now), Some(1_788_374_340));
        assert_eq!(parse_page_date("Jul 27, 2023 @ 2:09pm", now), Some(1_690_502_940));
        // Past midnight UTC but still the previous day in Hawaii.
        assert_eq!(parse_page_date("Dec 31 @ 11:00pm", 1_798_765_200 + 86_400 * 2), Some(1_798_794_000)); // 2027-01-01 09:00 UTC
        // Early January: "Dec 31" without a year is last year's.
        let jan2 = 1_830_384_000 + 86_400; // 2028-01-03 00:00 UTC
        assert_eq!(parse_page_date("Dec 31 @ 1:59pm", jan2), Some(1_830_297_540)); // 2027-12-31 23:59 UTC
        assert_eq!(parse_page_date("20 Dec @ 10:41am", now), Some(1_797_799_260));
        assert_eq!(parse_page_date("Dec 20", now), None);
        assert_eq!(parse_page_date("Dec 20 @ 13:41pm", now), None);
    }

    #[test]
    fn parses_required_items_block() {
        let html = r#"<div class="requiredItemsContainer" id="RequiredItems">
          <a href="https://steamcommunity.com/workshop/filedetails/?id=111" target="_blank"><div class="requiredItem">X</div></a>
          <a href="https://steamcommunity.com/workshop/filedetails/?id=222"><div>Y</div></a>
        </div><a href="https://steamcommunity.com/sharedfiles/filedetails/?id=333">unrelated</a>"#;
        assert_eq!(parse_required_items(html, "999"), vec!["111", "222"]);
        assert!(parse_required_items("<html></html>", "1").is_empty());
    }

    /// Three bytes each, so the `fill` loop below steps the old 4000-byte cut across a character.
    const EM_DASH: &str = "\u{2014}";
    const HAN: &str = "\u{6f22}";

    /// Regression: the window used to be `rest[..end.max(4000.min(rest.len()))]`, i.e. always at
    /// least 4000 bytes. On a page whose required-items section closes early and is followed by
    /// long multi-byte body text - the normal shape of a Workshop page - byte 4000 lands inside a
    /// character and the slice panics. With `panic = "abort"` that kills the whole app, so this
    /// walks `fill` across every alignment.
    #[test]
    fn long_page_with_multibyte_does_not_panic() {
        for fill in 0..6 {
            let html = format!(
                r#"<div class="requiredItemsContainer"><a href="filedetails/?id=111"></a></div><p>{}{}</p>"#,
                "x".repeat(fill),
                EM_DASH.repeat(2000),
            );
            assert_eq!(parse_required_items(&html, "999"), vec!["111"], "fill {fill}");
        }
        // A page of nothing but multi-byte text, with no required items at all.
        assert!(parse_required_items(&format!("<p>{}</p>", HAN.repeat(5000)), "1").is_empty());
    }
}
