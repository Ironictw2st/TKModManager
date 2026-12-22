//! Per-mod status (the dot in the mod list) and the script-extender requirement.
//!
//!   Broken   red    the download is cut off or damaged (see `pack_health`); never launched
//!   Pending  red    Steam has a newer version than the one installed, or the download looks
//!                   unfinished
//!   Old      amber  last Workshop update predates the current game build (informational)
//!   Ok       green  up to date
//!   Unknown  grey   Workshop item without update data
//!   Local    grey   data/ or folder pack: nothing to compare against
//!
//! A mod needs the script extender exactly when its pack ships `SE/script_extender.json`
//! (see `se_scan`); there is no manual override.

use crate::fmt::format_date;
use crate::packs::{ModEntry, ModSource};
use crate::profiles::Profile;
use crate::se_scan::SeInfo;
use crate::t;
use crate::workshop::WorkshopItem;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusKind {
    Broken,
    Pending,
    Old,
    Ok,
    Unknown,
    Local,
}

impl StatusKind {
    pub fn label(self) -> String {
        match self {
            StatusKind::Broken => t!("status-broken"),
            StatusKind::Pending => t!("status-pending"),
            StatusKind::Old => t!("status-old"),
            StatusKind::Ok => t!("status-ok"),
            StatusKind::Unknown => t!("status-unknown"),
            StatusKind::Local => t!("status-local"),
        }
    }
    /// Sort weight: problems first.
    pub fn rank(self) -> u8 {
        match self {
            StatusKind::Broken => 0,
            StatusKind::Pending => 1,
            StatusKind::Old => 2,
            StatusKind::Unknown => 3,
            StatusKind::Local => 4,
            StatusKind::Ok => 5,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModStatus {
    pub kind: StatusKind,
    pub text: String,
    pub latest: Option<u64>,
    pub installed: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkshopUpdate {
    ManifestMismatch,
    Pending,
    PossiblyStale,
    Current,
    Unknown,
}

/// A local manifest ID only describes the release known to the local Steam client.
/// A newer API date can supersede even a matching pair of local IDs.
pub(crate) fn workshop_update(m: &ModEntry, ws: Option<&WorkshopItem>) -> (Option<u64>, WorkshopUpdate) {
    use WorkshopUpdate::*;
    let api = ws.filter(|w| !w.from_launcher_cache).map(|w| w.time_updated).unwrap_or(0);
    let latest = m.latest_updated.unwrap_or(0).max(api);
    let evidence = m.workshop_evidence;
    let same = evidence.manifest.zip(evidence.latest_manifest).map(|(i, l)| i == l);
    let state = match m.installed_updated {
        _ if evidence.mismatch() => ManifestMismatch,
        None | Some(0) => Unknown,
        _ if latest == 0 => Unknown,
        Some(i) if latest > i => {
            if m.mtime >= latest || (same == Some(true) && m.latest_updated == Some(latest)) {
                PossiblyStale
            } else if m.mtime == 0 {
                Unknown
            } else {
                Pending
            }
        }
        Some(i) if i > latest => PossiblyStale,
        _ => Current,
    };
    (Some(latest).filter(|v| *v > 0), state)
}

pub fn mod_status(m: Option<&ModEntry>, ws: Option<&WorkshopItem>, cutoff: u64) -> ModStatus {
    let Some(m) = m else {
        return ModStatus { kind: StatusKind::Unknown, text: t!("status-not-installed"), latest: None, installed: None };
    };
    if let Some(nx) = m.nexus.as_ref().filter(|_| m.source == ModSource::Nexus) {
        return nexus_status(nx);
    }
    if m.source != ModSource::Workshop {
        let text = if m.source == ModSource::Data { t!("status-local-data") } else { t!("status-local-folder") };
        return ModStatus { kind: StatusKind::Local, text, latest: None, installed: None };
    }
    let (latest, state) = workshop_update(m, ws);
    let installed = m.installed_updated;
    // A damaged or unfinished download outranks every date: its pack crashes the game.
    if let Some(v) = crate::pack_health::verdict(m) {
        let kind = if v.severity == crate::pack_health::Severity::Broken { StatusKind::Broken } else { StatusKind::Pending };
        return ModStatus { kind, text: t!("status-health-text", problem = v.text), latest, installed };
    }
    if state == WorkshopUpdate::ManifestMismatch {
        return ModStatus { kind: StatusKind::Pending, text: t!("status-manifest-mismatch"), latest, installed };
    }
    // The files on disk cannot be the published version, whatever Steam's records say (Steam
    // can install an older snapshot and rewrite its dates and manifest IDs to match it).
    if let (Some(w), Some(d)) = (ws, m.disk.as_ref()) {
        if w.size_rules_out(d.folder_bytes, m.installed_updated, m.mtime) {
            let text = t!("status-content-differs", have = crate::fmt::format_bytes(d.folder_bytes), published = crate::fmt::format_bytes(w.file_size));
            return ModStatus { kind: StatusKind::Pending, text, latest, installed };
        }
    }
    if let (WorkshopUpdate::Pending, Some(l), Some(i)) = (state, latest, installed) {
        return ModStatus {
            kind: StatusKind::Pending,
            text: t!("status-pending-text", latest = format_date(l), installed = format_date(i)),
            latest,
            installed,
        };
    }
    if state == WorkshopUpdate::PossiblyStale || (state == WorkshopUpdate::Unknown && latest.is_some()) {
        return ModStatus { kind: StatusKind::Unknown, text: t!("status-unverified"), latest, installed };
    }
    let Some(published) = latest.or(installed) else {
        return ModStatus { kind: StatusKind::Unknown, text: t!("status-no-info"), latest: None, installed };
    };
    if cutoff > 0 && published < cutoff {
        return ModStatus {
            kind: StatusKind::Old,
            text: t!("status-old-text", updated = format_date(published), cutoff = format_date(cutoff)),
            latest,
            installed,
        };
    }
    ModStatus { kind: StatusKind::Ok, text: t!("status-ok-text", updated = format_date(published)), latest, installed }
}

/// Workshop ids among `mods` that have an update Steam has not installed yet, or a damaged or
/// unfinished download (the red dot).
/// Only these are worth asking Steam to download before a launch: `DownloadItem` fetches an
/// item again even when it is already current.
pub fn stale_workshop_ids<'a>(mods: impl IntoIterator<Item = &'a ModEntry>, ws: &std::collections::HashMap<String, WorkshopItem>) -> Vec<String> {
    let mut ids: Vec<String> = mods
        .into_iter()
        .filter(|m| m.source == ModSource::Workshop)
        .filter_map(|m| {
            let id = m.workshop_id.as_ref()?;
            matches!(mod_status(Some(m), ws.get(id), 0).kind, StatusKind::Pending | StatusKind::Broken).then(|| id.clone())
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

fn nexus_status(nx: &crate::nexus::NexusRef) -> ModStatus {
    let have = if nx.active.version.is_empty() { t!("status-nexus-version-unknown") } else { t!("status-nexus-version", version = &nx.active.version) };
    let installed = Some(nx.active.uploaded).filter(|v| *v > 0);
    if let Some(n) = &nx.newer {
        let newer = if n.version.is_empty() { n.name.clone() } else { t!("status-nexus-version", version = &n.version) };
        return ModStatus {
            kind: StatusKind::Pending,
            text: t!("status-nexus-pending", newer = newer, date = format_date(n.uploaded), installed = have),
            latest: Some(n.uploaded),
            installed,
        };
    }
    if nx.mod_id.is_none() {
        return ModStatus { kind: StatusKind::Local, text: t!("status-nexus-archive"), latest: None, installed };
    }
    ModStatus { kind: StatusKind::Ok, text: t!("status-nexus-ok", installed = have), latest: installed, installed }
}

/// What a mod asks of the script extender.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeRequirement {
    pub required: bool,
    pub author: Option<String>,
    pub min_version: Option<String>,
    pub max_version: Option<String>,
    pub notes: Option<String>,
    pub error: Option<String>,
}

pub fn se_requirement(scan: Option<&SeInfo>) -> SeRequirement {
    match scan {
        Some(s) if s.required => SeRequirement {
            required: true,
            author: s.author.clone(),
            min_version: s.min_version.clone(),
            max_version: s.max_version.clone(),
            notes: s.notes.clone(),
            error: s.error.clone(),
        },
        _ => SeRequirement::default(),
    }
}

/// "0.28", "0.28 or newer", "up to 0.28", "0.26 – 0.28", or "".
pub fn range_text(r: &SeRequirement) -> String {
    match (&r.min_version, &r.max_version) {
        (Some(lo), Some(hi)) if lo == hi => lo.clone(),
        (Some(lo), Some(hi)) => t!("se-range-between", min = lo, max = hi),
        (Some(lo), None) => t!("se-range-min", min = lo),
        (None, Some(hi)) => t!("se-range-max", max = hi),
        (None, None) => String::new(),
    }
}

/// "Declared in SE/script_extender.json · by Ironic · version 0.28"
pub fn source_text(r: &SeRequirement) -> String {
    if !r.required {
        return t!("se-source-none");
    }
    let mut bits = vec![t!("se-source-declared")];
    if let Some(a) = &r.author {
        bits.push(t!("se-source-author", author = a));
    }
    let range = range_text(r);
    if !range.is_empty() {
        bits.push(t!("se-source-version", range = range));
    }
    bits.join(" · ")
}

fn parts(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split(['.', '-']).map(|x| x.trim().parse().unwrap_or(0)).collect()
}

/// Dotted numeric compare; missing parts count as 0 (0.28 == 0.28.0).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (pa, pb) = (parts(a), parts(b));
    for i in 0..pa.len().max(pb.len()) {
        match pa.get(i).unwrap_or(&0).cmp(pb.get(i).unwrap_or(&0)) {
            Ordering::Equal => continue,
            o => return o,
        }
    }
    Ordering::Equal
}

pub fn version_less(a: &str, b: &str) -> bool {
    compare_versions(a, b) == Ordering::Less
}

/// Is `have` newer than `max`, compared at the maximum's own precision (max 0.28 allows 0.28.x)?
pub fn version_above_max(have: &str, max: &str) -> bool {
    let n = parts(max).len();
    let h: Vec<String> = parts(have).into_iter().take(n).map(|x| x.to_string()).collect();
    compare_versions(&h.join("."), max) == Ordering::Greater
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SeUnmet {
    Off,
    NoDll,
    TooOld,
    TooNew,
}

/// Why this launch would not satisfy the requirement (None = satisfied or not required).
pub fn se_unmet(r: &SeRequirement, profile_dll: bool, dll_version: Option<&str>) -> Option<SeUnmet> {
    if !r.required {
        return None;
    }
    if !profile_dll {
        return Some(SeUnmet::Off);
    }
    let Some(have) = dll_version else { return Some(SeUnmet::NoDll) };
    if r.min_version.as_deref().map(|m| version_less(have, m)).unwrap_or(false) {
        return Some(SeUnmet::TooOld);
    }
    if r.max_version.as_deref().map(|m| version_above_max(have, m)).unwrap_or(false) {
        return Some(SeUnmet::TooNew);
    }
    None
}

pub fn unmet_text(u: SeUnmet, r: &SeRequirement, have: Option<&str>) -> String {
    let have = have.unwrap_or("?");
    match u {
        SeUnmet::Off => t!("se-unmet-off"),
        SeUnmet::NoDll => t!("se-unmet-no-dll"),
        SeUnmet::TooOld => t!("se-unmet-too-old", range = range_text(r), installed = have),
        SeUnmet::TooNew => t!("se-unmet-too-new", range = range_text(r), installed = have),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeProblem {
    pub kind: SeUnmet,
    pub mods: Vec<String>,
    pub text: String,
}

/// Enabled mods whose script-extender need this launch would not meet, grouped by reason.
pub fn se_problems(profile: &Profile, requirement: impl Fn(&str) -> SeRequirement, title: impl Fn(&str) -> String, dll_version: Option<&str>) -> Vec<SeProblem> {
    let mut out: Vec<SeProblem> = Vec::new();
    for e in profile.entries.iter().filter(|e| e.enabled && !e.is_separator()) {
        let r = requirement(&e.key);
        let Some(u) = se_unmet(&r, profile.dll, dll_version) else { continue };
        let text = unmet_text(u, &r, dll_version);
        match out.iter_mut().find(|p| p.kind == u) {
            Some(p) => {
                p.mods.push(title(&e.key));
                if p.text != text {
                    p.text = match u {
                        SeUnmet::TooOld => t!("se-unmet-some-too-old", installed = dll_version.unwrap_or("?")),
                        SeUnmet::TooNew => t!("se-unmet-some-too-new", installed = dll_version.unwrap_or("?")),
                        _ => text,
                    };
                }
            }
            None => out.push(SeProblem { kind: u, mods: vec![title(&e.key)], text }),
        }
    }
    let order = [SeUnmet::Off, SeUnmet::NoDll, SeUnmet::TooOld, SeUnmet::TooNew];
    out.sort_by_key(|p| order.iter().position(|o| *o == p.kind));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::PackType;
    use crate::profiles::ProfileEntry;

    fn ws(t: u64, seed: bool) -> WorkshopItem {
        WorkshopItem { id: "1".into(), time_updated: t, from_launcher_cache: seed, ..Default::default() }
    }

    fn m(source: ModSource, installed: Option<u64>, latest: Option<u64>) -> ModEntry {
        ModEntry {
            key: "ws:1/a.pack".into(),
            file: "a.pack".into(),
            path: String::new(),
            dir: String::new(),
            source,
            workshop_id: Some("1".into()),
            pack_type: PackType::Mod,
            size: 0,
            mtime: 1,
            preview_path: None,
            installed_updated: installed,
            latest_updated: latest,
            workshop_evidence: Default::default(),
            nexus: None,
            integrity: None,
            disk: None,
        }
    }

    /// The player's report from 22 Dec: an unlisted item (no Web API data), Steam's records all
    /// rewritten to its April 2024 snapshot (dates and manifest IDs agree), a fresh file date.
    #[test]
    fn rollback_with_agreeing_records_is_caught_by_size() {
        let mut item = m(ModSource::Workshop, Some(1_713_379_153), Some(1_713_379_153));
        item.mtime = 1_797_800_000;
        item.workshop_evidence.manifest = Some(5_544_327_964_684_447_597);
        item.workshop_evidence.latest_manifest = Some(5_544_327_964_684_447_597);
        item.disk = Some(crate::pack_health::ItemDisk { folder_bytes: 1_662_851_754, recorded_bytes: Some(1_662_851_754), ..Default::default() });
        // Without the page's size this looked current (the bug).
        assert_ne!(mod_status(Some(&item), None, 0).kind, StatusKind::Pending);
        let page = WorkshopItem { id: "1".into(), time_updated: 1_797_799_260, file_size: 4_149_000_000, file_size_slack: 500_000, from_page: true, sized_at: 1_797_962_400, ..Default::default() };
        let st = mod_status(Some(&item), Some(&page), 0);
        assert_eq!(st.kind, StatusKind::Pending);
        assert!(st.text.contains("older version"), "{}", st.text);
        let map = std::collections::HashMap::from([("1".to_string(), page.clone())]);
        assert_eq!(stale_workshop_ids([&item], &map), vec!["1"]);
        // The right files: no size complaint.
        item.disk.as_mut().unwrap().folder_bytes = 4_149_262_196;
        item.installed_updated = Some(1_797_799_282);
        item.latest_updated = Some(1_797_799_282);
        assert_eq!(mod_status(Some(&item), Some(&page), 0).kind, StatusKind::Ok);
    }

    #[test]
    fn status_kinds() {
        let w = ModSource::Workshop;
        assert_eq!(mod_status(Some(&m(w, Some(1000), Some(1500))), None, 500).kind, StatusKind::Pending);
        assert_eq!(mod_status(Some(&m(w, Some(1000), Some(1000))), Some(&ws(2000, false)), 500).kind, StatusKind::Pending);
        assert_eq!(mod_status(Some(&m(w, Some(1000), Some(1000))), Some(&ws(2000, true)), 500).kind, StatusKind::Ok);
        // Stale manifest: the pack on disk was written after the latest version came out.
        let stale = ModEntry { mtime: 1600, ..m(w, Some(1000), Some(1500)) };
        assert_eq!(mod_status(Some(&stale), None, 500).kind, StatusKind::Unknown);
        assert_eq!(mod_status(Some(&m(w, Some(400), Some(400))), None, 500).kind, StatusKind::Old);
        assert_eq!(mod_status(Some(&m(w, Some(400), Some(400))), None, 0).kind, StatusKind::Ok);
        assert_eq!(mod_status(Some(&m(w, None, None)), None, 500).kind, StatusKind::Unknown);
        assert_eq!(mod_status(Some(&m(ModSource::Data, None, None)), None, 500).kind, StatusKind::Local);
        assert_eq!(mod_status(Some(&m(ModSource::Folder, None, None)), None, 500).kind, StatusKind::Local);
        assert_eq!(mod_status(None, None, 500).kind, StatusKind::Unknown);
    }

    #[test]
    fn damaged_downloads_beat_dates() {
        use crate::pack_health::{ItemDisk, PackProblem};
        let w = ModSource::Workshop;
        // The player's case: Steam wrote part of the new version (new date on the file) but its
        // manifest still says the old one. The date rule alone called that up to date.
        let cut = ModEntry { mtime: 1600, integrity: Some(PackProblem::Truncated { have: 1 << 30, need: 4 << 30 }), ..m(w, Some(1000), Some(1500)) };
        let st = mod_status(Some(&cut), None, 500);
        assert_eq!(st.kind, StatusKind::Broken);
        assert!(st.text.contains("1.0 GB of 4.0 GB"), "{}", st.text);
        let small = ModEntry { mtime: 1600, disk: Some(ItemDisk { folder_bytes: 1 << 30, recorded_bytes: Some(4 << 30), ..Default::default() }), ..m(w, Some(1000), Some(1500)) };
        assert_eq!(mod_status(Some(&small), None, 500).kind, StatusKind::Pending);
        let mut api = std::collections::HashMap::new();
        api.insert("1".to_string(), WorkshopItem { id: "1".into(), ..Default::default() });
        assert_eq!(stale_workshop_ids(&[cut], &api), vec!["1".to_string()]);
    }

    #[test]
    fn rollback_with_fresh_file_is_pending_even_without_dates() {
        let mut item = m(ModSource::Workshop, Some(1713368187), Some(1797799241));
        item.mtime = 1797799338;
        item.workshop_evidence.manifest = Some(5741907167934993958);
        item.workshop_evidence.latest_manifest = Some(8262576342844368900);
        for dates in [Some(1713368187), Some(1797799241), None] {
            item.installed_updated = dates;
            assert_eq!(mod_status(Some(&item), None, 0).kind, StatusKind::Pending);
            assert_eq!(stale_workshop_ids([&item], &Default::default()), vec!["1"]);
        }
        item.installed_updated = item.latest_updated;
        item.workshop_evidence.manifest = item.workshop_evidence.latest_manifest;
        assert_eq!(mod_status(Some(&item), None, 0).kind, StatusKind::Ok);
    }

    #[test]
    fn matching_ids_only_cover_the_local_release() {
        let mut item = m(ModSource::Workshop, Some(100), Some(200));
        item.workshop_evidence.manifest = Some(7);
        item.workshop_evidence.latest_manifest = Some(7);
        assert_eq!(workshop_update(&item, None).1, WorkshopUpdate::PossiblyStale);
        assert_eq!(workshop_update(&item, Some(&ws(300, false))).1, WorkshopUpdate::Pending);
        item.mtime = 300;
        assert_eq!(workshop_update(&item, Some(&ws(300, false))).1, WorkshopUpdate::PossiblyStale);
        item.mtime = 0;
        assert_eq!(workshop_update(&item, Some(&ws(300, false))).1, WorkshopUpdate::Unknown);
    }

    #[test]
    fn stale_ids_only_pending() {
        let w = ModSource::Workshop;
        let current = m(w, Some(1000), Some(1000));
        let manifest_newer = ModEntry { workshop_id: Some("2".into()), ..m(w, Some(1000), Some(1500)) };
        let api_newer = ModEntry { workshop_id: Some("3".into()), ..m(w, Some(1000), Some(1000)) };
        let rewritten = ModEntry { workshop_id: Some("4".into()), mtime: 1600, ..m(w, Some(1000), Some(1500)) };
        let local = ModEntry { workshop_id: Some("5".into()), ..m(ModSource::Data, Some(1000), Some(1500)) };
        let mut api = std::collections::HashMap::new();
        api.insert("3".to_string(), WorkshopItem { id: "3".into(), time_updated: 2000, ..Default::default() });
        let mods = [current, manifest_newer.clone(), api_newer, rewritten, local, manifest_newer];
        assert_eq!(stale_workshop_ids(&mods, &api), vec!["2".to_string(), "3".to_string()]);
    }

    #[test]
    fn nexus_status_kinds() {
        use crate::nexus::{InstalledFile, NexusRef, RemoteFile};
        let mut e = m(ModSource::Nexus, None, None);
        let nx = NexusRef {
            slot: "7".into(),
            mod_id: Some(7),
            mod_name: "M".into(),
            author: String::new(),
            active: InstalledFile { version: "1.0".into(), uploaded: 100, ..Default::default() },
            versions: Vec::new(),
            newer: None,
        };
        e.nexus = Some(nx.clone());
        assert_eq!(mod_status(Some(&e), None, 500).kind, StatusKind::Ok);
        e.nexus = Some(NexusRef { newer: Some(RemoteFile { version: "2.0".into(), uploaded: 200, ..Default::default() }), ..nx.clone() });
        let st = mod_status(Some(&e), None, 500);
        assert_eq!(st.kind, StatusKind::Pending);
        assert!(st.text.contains("2.0"));
        e.nexus = Some(NexusRef { mod_id: None, ..nx });
        assert_eq!(mod_status(Some(&e), None, 500).kind, StatusKind::Local);
    }

    fn info(min: Option<&str>, max: Option<&str>) -> SeInfo {
        SeInfo {
            required: true,
            path: "SE/script_extender.json".into(),
            author: Some("Ironic".into()),
            min_version: min.map(str::to_owned),
            max_version: max.map(str::to_owned),
            notes: None,
            error: None,
        }
    }

    #[test]
    fn requirement_comes_only_from_the_manifest() {
        assert!(se_requirement(Some(&info(Some("0.28"), None))).required);
        assert!(!se_requirement(None).required);
        assert!(!se_requirement(Some(&SeInfo::default())).required);
        assert_eq!(source_text(&se_requirement(Some(&info(Some("0.28"), Some("0.28"))))), "Declared in SE/script_extender.json · by Ironic · version 0.28");
    }

    #[test]
    fn ranges_and_versions() {
        let r = |a, b| se_requirement(Some(&info(a, b)));
        assert_eq!(range_text(&r(Some("0.28"), Some("0.28"))), "0.28");
        assert_eq!(range_text(&r(Some("0.26"), Some("0.28"))), "0.26 – 0.28");
        assert_eq!(range_text(&r(Some("0.28"), None)), "0.28 or newer");
        assert_eq!(range_text(&r(None, Some("0.28"))), "up to 0.28");
        assert!(version_less("0.3", "0.28"));
        assert!(version_less("0.9.0", "0.23.0"));
        assert!(!version_less("0.28.0", "0.28"));
        assert!(!version_above_max("0.28.5", "0.28"));
        assert!(version_above_max("0.29.0", "0.28"));
        assert!(version_above_max("0.28.6", "0.28.5"));
        assert!(!version_above_max("0.30.0", "0.30"));
    }

    #[test]
    fn unmet_order() {
        let r = se_requirement(Some(&info(Some("0.28"), Some("0.28"))));
        assert_eq!(se_unmet(&r, false, Some("0.28.0")), Some(SeUnmet::Off));
        assert_eq!(se_unmet(&r, true, None), Some(SeUnmet::NoDll));
        assert_eq!(se_unmet(&r, true, Some("0.27.9")), Some(SeUnmet::TooOld));
        assert_eq!(se_unmet(&r, true, Some("0.29.0")), Some(SeUnmet::TooNew));
        assert_eq!(se_unmet(&r, true, Some("0.28.3")), None);
        assert_eq!(se_unmet(&SeRequirement::default(), false, None), None);
    }

    #[test]
    fn problems_grouped() {
        let e = |k: &str, on: bool| ProfileEntry { key: k.into(), enabled: on, label: None, collapsed: false };
        let prof = |dll: bool| Profile { name: "p".into(), entries: vec![e("a", true), e("b", true), e("c", false), e("d", true)], dll, skip_intro: false, last_played: None, se_config: None };
        let req = |k: &str| match k {
            "a" => se_requirement(Some(&info(Some("0.28"), Some("0.28")))),
            "c" => se_requirement(Some(&info(None, None))),
            "d" => se_requirement(Some(&info(None, Some("0.24")))),
            _ => SeRequirement::default(),
        };
        let title = |k: &str| k.to_uppercase();
        let off = se_problems(&prof(false), req, title, Some("0.28.0"));
        assert_eq!(off.len(), 1);
        assert_eq!((off[0].kind, off[0].mods.clone()), (SeUnmet::Off, vec!["A".to_string(), "D".to_string()]));
        assert_eq!(se_problems(&prof(true), req, title, None)[0].kind, SeUnmet::NoDll);
        let mixed = se_problems(&prof(true), req, title, Some("0.25.0"));
        assert_eq!(mixed.iter().map(|p| (p.kind, p.mods.clone())).collect::<Vec<_>>(), vec![(SeUnmet::TooOld, vec!["A".to_string()]), (SeUnmet::TooNew, vec!["D".to_string()])]);
        assert_eq!(mixed[0].text, "Needs script extender 0.28; v0.25.0 is installed.");
    }
}
