//! Profile export / import text and the co-op sync check.
//!
//! Export v2 (tab separated): `key<TAB>file<TAB>size<TAB>sha256` per enabled pack, in load order.
//! v1 lines (`key` or `key<TAB># file`) are still accepted by the parser.
//! Since 0.6.5 an export also carries the profile's script-extender simulation settings as
//! `@se<TAB>key<TAB>value` lines (they must match for a shared multiplayer lobby); older
//! versions skip those lines.
//! After 0.6.5 an `@coop<TAB>version<TAB><ver>` line records the Three Kingdoms Coop runtime
//! (`0.9.0`, `0.9.0-debug`, or `none`); every player needs the same one.
//! After 0.6.6 `@game<TAB>build<TAB><timestamp>/<size>` (the exe's PE fingerprint) and
//! `@game<TAB>label<TAB><store> <file version>` record the game build (store = `GameStore::key`
//! since 0.6.9, the English store name before): a Steam patch or store
//! difference keeps players out of each other's lobby even with identical packs.

use crate::fingerprint::ExeFingerprint;
use crate::hash::PackHash;
use crate::packs::{ModEntry, ModSource};
use crate::paths::GameStore;
use crate::t;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct ExportRow {
    pub key: String,
    pub file: String,
    pub size: Option<u64>,
    pub sha256: Option<String>,
}

/// The game build an export records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameBuild {
    /// `<timestamp>/<size>` of the exe's PE headers: what decides whether two games match.
    pub id: String,
    /// None when an export names a store this manager does not know.
    pub store: Option<GameStore>,
    /// The exe's file version ("1.7.2.12345"), or the whole unrecognised label.
    pub version: String,
}

impl GameBuild {
    /// None when the exe could not be read.
    pub fn new(store: GameStore, version: Option<&str>, fp: Option<&ExeFingerprint>) -> Option<GameBuild> {
        let fp = fp?;
        Some(GameBuild { id: format!("{}/{}", fp.timestamp_hex(), fp.size_hex()), store: Some(store), version: version.unwrap_or("").to_string() })
    }

    /// "Steam 1.7.2.12345" for people.
    pub fn label(&self) -> String {
        let store = self.store.map(GameStore::label).unwrap_or_default();
        format!("{store} {}", self.version).trim().to_string()
    }

    /// `@game label` in an export: the store key, so the text does not depend on the language.
    fn export_label(&self) -> String {
        format!("{} {}", self.store.map(GameStore::key).unwrap_or(""), self.version).trim().to_string()
    }

    fn from_export_label(id: String, label: &str) -> GameBuild {
        match GameStore::parse_prefix(label.trim()) {
            Some((store, rest)) => GameBuild { id, store: Some(store), version: rest.to_string() },
            None => GameBuild { id, store: None, version: label.trim().to_string() },
        }
    }

    fn display(&self) -> String {
        format!("{} ({})", self.label(), self.id)
    }
}

/// `coop`: our Coop runtime (`CoopInstall::sync_version`), None when it is not installed.
/// `game`: our game build, None when the exe could not be read.
pub fn build_export(profile_name: &str, rows: &[PackHash], date: &str, se_sim: &BTreeMap<String, String>, coop: Option<&str>, game: Option<&GameBuild>) -> String {
    let mut out = vec![format!("# TK Mod Manager profile \"{profile_name}\" {date} v2")];
    out.extend(rows.iter().map(|r| format!("{}\t{}\t{}\t{}", r.key, r.file, r.size, r.sha256)));
    out.extend(se_sim.iter().map(|(k, v)| format!("{SE_PREFIX}\t{k}\t{v}")));
    out.push(format!("{COOP_PREFIX}\tversion\t{}", coop.unwrap_or(COOP_NONE)));
    if let Some(g) = game {
        out.push(format!("{GAME_PREFIX}\tbuild\t{}", g.id));
        out.push(format!("{GAME_PREFIX}\tlabel\t{}", g.export_label()));
    }
    out.join("\n")
}

const SE_PREFIX: &str = "@se";
const COOP_PREFIX: &str = "@coop";
const COOP_NONE: &str = "none";
const GAME_PREFIX: &str = "@game";

/// The game build an export records; None for an export without one (older manager, or the
/// exporter's exe could not be read).
pub fn parse_export_game(text: &str) -> Option<GameBuild> {
    let mut id = None;
    let mut label = String::new();
    for (prefix, name, v) in text.lines().filter_map(meta_cols) {
        match (prefix, name) {
            (GAME_PREFIX, "build") if !v.is_empty() => id = Some(v),
            (GAME_PREFIX, "label") => label = v,
            _ => {}
        }
    }
    Some(GameBuild::from_export_label(id?, &label))
}

/// (theirs, ours) as display text when the export's game build differs from ours; None when
/// they agree or either side does not know its build.
pub fn game_mismatch(theirs: Option<&GameBuild>, ours: Option<&GameBuild>) -> Option<(String, String)> {
    let (theirs, ours) = (theirs?, ours?);
    (theirs.id != ours.id).then(|| (theirs.display(), ours.display()))
}

/// The Coop runtime an export records: `Some(None)` = the exporter has none, `None` = made by a
/// manager that does not record Coop.
pub fn parse_export_coop(text: &str) -> Option<Option<String>> {
    text.lines().find_map(|l| {
        let (prefix, name, v) = meta_cols(l)?;
        (prefix == COOP_PREFIX && name == "version").then_some(())?;
        Some((!v.is_empty() && v != COOP_NONE).then(|| v.to_string()))
    })
}

/// `@prefix<TAB>name<TAB>value`. Discord turns tabs into spaces on paste, so a line without tabs
/// is split on whitespace (the value keeps any spaces of its own).
fn meta_cols(line: &str) -> Option<(&str, &str, String)> {
    let line = line.trim();
    if !line.starts_with('@') {
        return None;
    }
    if line.contains('\t') {
        let mut cols = line.split('\t').map(str::trim);
        return Some((cols.next()?, cols.next()?, cols.next().unwrap_or("").to_string()));
    }
    let mut cols = line.split_whitespace();
    Some((cols.next()?, cols.next()?, cols.collect::<Vec<_>>().join(" ")))
}

fn is_sha(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// The columns of a pack line whose tabs became spaces (Discord does this on paste):
/// `key file [size sha256]`. Key and file may both contain spaces, but the key always ends with
/// the file name, which fixes where one stops and the other starts.
fn respaced_pack_cols(line: &str) -> Vec<String> {
    let mut toks: Vec<&str> = line.split_whitespace().collect();
    let mut tail = Vec::new();
    if toks.len() >= 4 && is_sha(toks[toks.len() - 1]) && toks[toks.len() - 2].parse::<u64>().is_ok() {
        tail = toks.split_off(toks.len() - 2);
    } else if toks.len() >= 3 && toks[toks.len() - 2].ends_with(".pack") && toks[toks.len() - 1].parse::<u64>().is_ok() {
        tail = toks.split_off(toks.len() - 1); // exported without a hash
    }
    if let Some(j) = toks.iter().position(|t| *t == "#") {
        return vec![toks[..j].join(" "), format!("# {}", toks[j + 1..].join(" "))];
    }
    for j in 1..toks.len() {
        let (key, file) = (toks[..j].join(" "), toks[j..].join(" "));
        if key.ends_with(&format!("/{file}")) || key.ends_with(&format!(":{file}")) {
            return [key, file].into_iter().chain(tail.iter().map(|s| s.to_string())).collect();
        }
    }
    vec![line.trim().to_string()]
}

/// (theirs, ours) as display text when the export's Coop runtime differs from ours; None when
/// they agree or the export does not say.
pub fn coop_mismatch(theirs: Option<Option<String>>, ours: Option<&str>) -> Option<(String, String)> {
    let theirs = theirs?;
    (theirs.as_deref() != ours).then(|| (theirs.unwrap_or_else(|| t!("sync-not-installed")), ours.map(str::to_string).unwrap_or_else(|| t!("sync-not-installed"))))
}

/// The script-extender simulation settings in an export; None for an export without them
/// (made by an older manager).
pub fn parse_export_se(text: &str) -> Option<BTreeMap<String, String>> {
    let map: BTreeMap<String, String> = text
        .lines()
        .filter_map(|l| {
            let (prefix, k, v) = meta_cols(l)?;
            (prefix == SE_PREFIX).then(|| (k.to_string(), v))
        })
        .filter(|(k, _)| !k.is_empty())
        .collect();
    (!map.is_empty()).then_some(map)
}

pub fn parse_export(text: &str) -> Vec<ExportRow> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<String> = if raw.contains('\t') { raw.split('\t').map(|c| c.trim().to_string()).collect() } else { respaced_pack_cols(line) };
        let cols: Vec<&str> = cols.iter().map(String::as_str).collect();
        let key = cols[0];
        if !(key.starts_with("ws:") || key.starts_with("data:") || key.starts_with("ext:")) {
            continue;
        }
        let second = cols.get(1).copied().unwrap_or("");
        let file = if let Some(f) = second.strip_prefix('#') {
            f.trim().to_string()
        } else if !second.is_empty() {
            second.to_string()
        } else {
            let tail = key.rsplit('/').next().unwrap_or(key);
            tail.trim_start_matches("data:").trim_start_matches("ext:").to_string()
        };
        let size = cols.get(2).and_then(|s| s.parse::<u64>().ok());
        let sha256 = cols.get(3).filter(|s| is_sha(s)).map(|s| s.to_lowercase());
        out.push(ExportRow { key: key.to_string(), file, size, sha256 });
    }
    out
}

/// What importing an export would do here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportPlan {
    /// The profile name in the export's first line.
    pub name: Option<String>,
    /// Our keys in their load order. A Workshop pack that is missing keeps its key, so it takes
    /// its place once Steam has it.
    pub keys: Vec<String>,
    /// Workshop items to subscribe to: (id, one of its files).
    pub missing: Vec<(u64, String)>,
    /// Packs we do not have that are not from the Workshop.
    pub unavailable: Vec<String>,
    /// The list uses Three Kingdoms For All, which needs its DLL.
    pub needs_tkfa: bool,
}

pub fn plan_import(text: &str, mods: &[ModEntry]) -> ImportPlan {
    let mut plan = ImportPlan { name: export_name(text), ..Default::default() };
    for r in parse_export(text) {
        plan.needs_tkfa |= crate::tkfa::starts_here(&r.file);
        let key = match match_local(&r, mods) {
            Some(m) => m.key.clone(),
            None => {
                match r.key.strip_prefix("ws:").and_then(|k| k.split('/').next()).and_then(|id| id.parse::<u64>().ok()) {
                    Some(id) if plan.missing.iter().any(|m| m.0 == id) => {}
                    Some(id) => plan.missing.push((id, r.file.clone())),
                    None => plan.unavailable.push(r.file.clone()),
                }
                r.key.clone()
            }
        };
        if !plan.keys.contains(&key) {
            plan.keys.push(key);
        }
    }
    plan
}

fn export_name(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.trim_start().starts_with("# TK Mod Manager profile \""))?;
    let (from, to) = (line.find('"')? + 1, line.rfind('"')?);
    line.get(from..to).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string)
}

/// `name`, or `name (2)`, `name (3)`… when it is taken.
pub fn free_name(name: &str, taken: &[&str]) -> String {
    let name = name.trim();
    if !taken.contains(&name) {
        return name.to_string();
    }
    (2..).map(|n| format!("{name} ({n})")).find(|n| !taken.contains(&n.as_str())).unwrap_or_default()
}

/// A file name for an exported profile.
pub fn export_file_name(profile: &str) -> String {
    let plain: String = profile.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    format!("{}.txt", plain.trim().trim_end_matches('.'))
}

/// The local pack an exported row refers to: Workshop rows by id + file, the rest by file name
/// (a partner's data/ or folder path differs from ours).
pub fn match_local<'a>(row: &ExportRow, mods: &'a [ModEntry]) -> Option<&'a ModEntry> {
    if row.key.starts_with("ws:") {
        return mods.iter().find(|m| m.key == row.key);
    }
    let file = row.file.to_lowercase();
    mods.iter()
        .find(|m| m.key == row.key)
        .or_else(|| mods.iter().find(|m| m.source != ModSource::Workshop && m.file.to_lowercase() == file))
        .or_else(|| mods.iter().find(|m| m.file.to_lowercase() == file))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncStatus {
    Match,
    Missing,
    Disabled,
    Different,
    Unverified,
}

impl SyncStatus {
    pub fn label(self) -> String {
        match self {
            SyncStatus::Match => t!("sync-identical"),
            SyncStatus::Missing => t!("sync-not-installed"),
            SyncStatus::Disabled => t!("sync-disabled"),
            SyncStatus::Different => t!("sync-different"),
            SyncStatus::Unverified => t!("sync-unverified"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SyncRow {
    pub row: ExportRow,
    pub local: Option<ModEntry>,
    pub status: SyncStatus,
    /// 1-based place in the partner's load order.
    pub theirs_pos: usize,
    /// 1-based place in our load order (enabled packs only); None when not enabled here.
    pub ours_pos: Option<usize>,
    /// One of the packs to move to get the partner's order (the fewest such packs, so a single
    /// moved pack is the only one marked rather than everything it skipped over).
    pub moved: bool,
}

#[derive(Clone, Debug)]
pub struct SyncResult {
    pub rows: Vec<SyncRow>,
    /// Enabled locally but absent from the export, with their 1-based place in our load order.
    pub extra: Vec<(usize, ModEntry)>,
    /// Packs present on both sides load in a different order.
    pub order_differs: bool,
    /// Our keys of the packs on both sides, in the partner's order (for `profile_ops::adopt_order`).
    pub their_order: Vec<String>,
    pub ok: bool,
}

/// Indexes into `seq` of one longest strictly increasing subsequence.
fn longest_increasing(seq: &[usize]) -> HashSet<usize> {
    let n = seq.len();
    let mut len = vec![1usize; n];
    let mut prev = vec![usize::MAX; n];
    for i in 0..n {
        for j in 0..i {
            if seq[j] < seq[i] && len[j] + 1 > len[i] {
                len[i] = len[j] + 1;
                prev[i] = j;
            }
        }
    }
    let mut keep = HashSet::new();
    let mut at = (0..n).max_by_key(|&i| (len[i], std::cmp::Reverse(i)));
    while let Some(i) = at {
        keep.insert(i);
        at = (prev[i] != usize::MAX).then(|| prev[i]);
    }
    keep
}

pub fn verify_export(rows: &[ExportRow], mods: &[ModEntry], enabled_in_order: &[String], local_hashes: &HashMap<String, String>) -> SyncResult {
    let pos: HashMap<&str, usize> = enabled_in_order.iter().enumerate().map(|(i, k)| (k.as_str(), i + 1)).collect();
    let mut out: Vec<SyncRow> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let local = match_local(row, mods).cloned();
            let ours_pos = local.as_ref().and_then(|l| pos.get(l.key.as_str()).copied());
            let status = match &local {
                None => SyncStatus::Missing,
                Some(_) if ours_pos.is_none() => SyncStatus::Disabled,
                Some(l) if row.size.map(|s| s != l.size).unwrap_or(false) => SyncStatus::Different,
                Some(l) => match (&row.sha256, local_hashes.get(&l.key)) {
                    (Some(theirs), Some(ours)) if theirs == ours => SyncStatus::Match,
                    (Some(_), Some(_)) => SyncStatus::Different,
                    _ => SyncStatus::Unverified,
                },
            };
            SyncRow { row: row.clone(), local, status, theirs_pos: i + 1, ours_pos, moved: false }
        })
        .collect();
    // Packs on both sides, in the partner's order (a local pack matched twice counts once).
    let mut seen = HashSet::new();
    let common: Vec<usize> = (0..out.len()).filter(|&i| out[i].ours_pos.is_some() && seen.insert(out[i].local.as_ref().map(|l| l.key.clone()))).collect();
    let their_order: Vec<String> = common.iter().filter_map(|&i| out[i].local.as_ref().map(|l| l.key.clone())).collect();
    let ours: Vec<usize> = common.iter().filter_map(|&i| out[i].ours_pos).collect();
    let keep = longest_increasing(&ours);
    for (n, &i) in common.iter().enumerate() {
        out[i].moved = !keep.contains(&n);
    }
    let order_differs = out.iter().any(|r| r.moved);
    let common_keys: HashSet<&str> = their_order.iter().map(String::as_str).collect();
    let extra: Vec<(usize, ModEntry)> = enabled_in_order
        .iter()
        .enumerate()
        .filter(|(_, k)| !common_keys.contains(k.as_str()))
        .filter_map(|(i, k)| mods.iter().find(|m| &m.key == k).map(|m| (i + 1, m.clone())))
        .collect();
    let ok = out.iter().all(|r| r.status == SyncStatus::Match) && extra.is_empty() && !order_differs;
    SyncResult { rows: out, extra, order_differs, their_order, ok }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::PackType;

    fn m(key: &str, file: &str, size: u64, source: ModSource) -> ModEntry {
        ModEntry {
            key: key.into(),
            file: file.into(),
            path: file.into(),
            dir: String::new(),
            source,
            workshop_id: None,
            pack_type: PackType::Mod,
            size,
            mtime: 0,
            preview_path: None,
            installed_updated: None,
            latest_updated: None,
            workshop_evidence: Default::default(),
            nexus: None,
            integrity: None,
            disk: None,
        }
    }

    fn h(c: char) -> String {
        c.to_string().repeat(64)
    }

    fn ph(key: &str, file: &str, size: u64, c: char) -> PackHash {
        PackHash { key: key.into(), file: file.into(), size, sha256: h(c) }
    }

    #[test]
    fn export_survives_tabs_turned_to_spaces() {
        let mut se = BTreeMap::new();
        se.insert("campaign_turns".to_string(), "2".to_string());
        let packs = [ph("ws:3123/PUZZLE COMPLETE.pack", "PUZZLE COMPLETE.pack", 2013389712, 'a'), ph("data:!cz_bug_fix.pack", "!cz_bug_fix.pack", 168052689, 'b'), ph("ws:9/[mod]Lady_bian_FLC.pack", "[mod]Lady_bian_FLC.pack", 9, 'c')];
        let text = build_export("MP", &packs, "d", &se, Some("0.9.0"), None);
        // Discord's paste: every tab becomes a space.
        let pasted = text.replace('\t', " ");
        assert_eq!(parse_export(&pasted), parse_export(&text));
        assert_eq!(parse_export(&pasted)[0], ExportRow { key: "ws:3123/PUZZLE COMPLETE.pack".into(), file: "PUZZLE COMPLETE.pack".into(), size: Some(2013389712), sha256: Some(h('a')) });
        assert_eq!(parse_export_se(&pasted), Some(se));
        assert_eq!(parse_export_coop(&pasted), Some(Some("0.9.0".into())));
        assert_eq!(parse_export("ws:1/a b.pack # a b.pack")[0].file, "a b.pack");
    }

    #[test]
    fn export_carries_game_build() {
        let steam = GameBuild::new(GameStore::Steam, Some("1.7.2.18053"), Some(&ExeFingerprint { timestamp: 0x69ce4c84, size_of_image: 0x4836000 })).unwrap();
        let epic = GameBuild::new(GameStore::Epic, None, Some(&ExeFingerprint { timestamp: 0x1234, size_of_image: 0x4836000 })).unwrap();
        assert_eq!(steam.id, "0x69ce4c84/0x4836000");
        assert_eq!(GameBuild::new(GameStore::Steam, None, None), None);
        let text = build_export("MP", &[ph("ws:1/a.pack", "a.pack", 10, 'a')], "d", &BTreeMap::new(), None, Some(&steam));
        assert_eq!(parse_export(&text).len(), 1, "@game lines are not packs");
        assert_eq!(parse_export_game(&text), Some(steam.clone()));
        assert_eq!(parse_export_game(&text.replace('\t', " ")), Some(steam.clone()), "survives a Discord paste");
        assert_eq!(parse_export_game(&build_export("MP", &[], "d", &BTreeMap::new(), None, None)), None);
        assert_eq!(game_mismatch(Some(&steam), Some(&steam)), None);
        assert_eq!(game_mismatch(None, Some(&steam)), None);
        assert_eq!(game_mismatch(Some(&epic), Some(&steam)), Some(("Epic (0x1234/0x4836000)".into(), "Steam 1.7.2.18053 (0x69ce4c84/0x4836000)".into())));
    }

    #[test]
    fn game_label_is_exported_by_store_key() {
        let gp = GameBuild::new(GameStore::GamePass, Some("1.7.2"), Some(&ExeFingerprint { timestamp: 1, size_of_image: 2 })).unwrap();
        let text = build_export("MP", &[], "d", &BTreeMap::new(), None, Some(&gp));
        assert!(text.contains("@game\tlabel\tgamepass 1.7.2"), "{text}");
        assert_eq!(parse_export_game(&text), Some(gp.clone()));
        assert_eq!(gp.label(), "Game Pass 1.7.2");
        // Exports from 0.6.7 / 0.6.8 carry the English label.
        let old = "@game\tbuild\t0x1/0x2\n@game\tlabel\tGame Pass 1.7.2\n";
        assert_eq!(parse_export_game(old), Some(gp));
        let old = parse_export_game("@game build 0x1/0x2\n@game label Steam\n").unwrap();
        assert_eq!((old.store, old.version.as_str()), (Some(GameStore::Steam), ""));
        let odd = parse_export_game("@game\tbuild\t0x1/0x2\n@game\tlabel\tSomething 2\n").unwrap();
        assert_eq!((odd.store, odd.label()), (None, "Something 2".to_string()));
    }

    #[test]
    fn import_plan() {
        let rows = [ph("ws:7/!a b.pack", "!a b.pack", 10, 'a'), ph("ws:1/x.pack", "x.pack", 5, 'b'), ph("ws:7/c.pack", "c.pack", 1, 'c'),
            ph("data:mine.pack", "mine.pack", 1, 'd'), ph("data:!!!three_kingdoms_for_all_se_190e.pack", "!!!three_kingdoms_for_all_se_190e.pack", 1, 'e')];
        let rows: Vec<PackHash> = rows.into_iter().map(|r| PackHash { sha256: String::new(), ..r }).collect();
        let text = build_export("My \"best\" list", &rows, "2026-12-31", &BTreeMap::new(), None, None);
        let mods = [m("ws:1/x.pack", "x.pack", 5, ModSource::Workshop), m("ws:9/!!!three_kingdoms_for_all_se_190e.pack", "!!!three_kingdoms_for_all_se_190e.pack", 1, ModSource::Workshop)];
        let plan = plan_import(&text, &mods);
        assert_eq!(plan, ImportPlan {
            name: Some("My \"best\" list".into()),
            keys: ["ws:7/!a b.pack", "ws:1/x.pack", "ws:7/c.pack", "data:mine.pack", "ws:9/!!!three_kingdoms_for_all_se_190e.pack"].map(String::from).to_vec(),
            missing: vec![(7, "!a b.pack".into())],
            unavailable: vec!["mine.pack".into()],
            needs_tkfa: true,
        });
        // Pasted through Discord: tabs are spaces, and these rows have no hash.
        assert_eq!(parse_export(&text.replace('\t', "    ")), parse_export(&text));
        assert_eq!(parse_export(&text)[0].size, Some(10));
        assert_eq!(plan_import("nothing", &mods), ImportPlan::default());
        assert_eq!(free_name("A", &["B"]), "A");
        assert_eq!(free_name("A", &["A", "A (2)"]), "A (3)");
        assert_eq!(export_file_name("190 [MP]: a/b?"), "190 [MP]_ a_b_.txt");
    }

    #[test]
    fn export_roundtrip_and_v1() {
        let text = build_export("MP", &[ph("ws:1/a.pack", "a.pack", 10, 'a'), ph("data:b c.pack", "b c.pack", 20, 'b')], "2026-09-18", &BTreeMap::new(), None, None);
        let rows = parse_export(&text);
        assert_eq!(rows.len(), 2);
        assert_eq!(parse_export_se(&text), None);
        assert_eq!(rows[0], ExportRow { key: "ws:1/a.pack".into(), file: "a.pack".into(), size: Some(10), sha256: Some(h('a')) });
        assert_eq!(rows[1].file, "b c.pack");
        let v1 = parse_export("# old\nws:1/a.pack\t# a.pack\ndata:x.pack\nnot a key\n");
        assert_eq!(v1, vec![
            ExportRow { key: "ws:1/a.pack".into(), file: "a.pack".into(), size: None, sha256: None },
            ExportRow { key: "data:x.pack".into(), file: "x.pack".into(), size: None, sha256: None },
        ]);
    }

    #[test]
    fn export_carries_se_settings() {
        let mut c = crate::se_config::SeConfig::default();
        c.set("marriage_inlaws", "0");
        let text = build_export("MP", &[ph("ws:1/a.pack", "a.pack", 10, 'a')], "d", &c.sim_values(), Some("0.9.0"), None);
        assert_eq!(parse_export(&text).len(), 1, "@se lines are not packs");
        let theirs = parse_export_se(&text).unwrap();
        assert_eq!(theirs.len(), 24);
        assert_eq!(theirs.get("siege_odds_bands").map(String::as_str), Some("1.5:25,3:10,6:2.5"));
        let d = crate::se_config::diff_sim(&crate::se_config::SeConfig::default().sim_values(), &theirs);
        assert_eq!(d, vec![("marriage_inlaws".to_string(), "1".to_string(), "0".to_string())]);
    }

    #[test]
    fn export_carries_coop_version() {
        let with = build_export("MP", &[ph("ws:1/a.pack", "a.pack", 10, 'a')], "d", &BTreeMap::new(), Some("0.9.0-debug"), None);
        let without = build_export("MP", &[], "d", &BTreeMap::new(), None, None);
        assert_eq!(parse_export(&with).len(), 1, "@coop lines are not packs");
        assert_eq!(parse_export_se(&with), None, "@coop lines are not SE settings");
        assert_eq!(parse_export_coop(&with), Some(Some("0.9.0-debug".into())));
        assert_eq!(parse_export_coop(&without), Some(None));
        assert_eq!(parse_export_coop("# old export\nws:1/a.pack\ta.pack\t1\t"), None);

        assert_eq!(coop_mismatch(parse_export_coop(&with), Some("0.9.0-debug")), None);
        assert_eq!(coop_mismatch(parse_export_coop(&with), Some("0.9.0")), Some(("0.9.0-debug".into(), "0.9.0".into())));
        assert_eq!(coop_mismatch(parse_export_coop(&without), Some("0.9.0")), Some(("not installed".into(), "0.9.0".into())));
        assert_eq!(coop_mismatch(parse_export_coop(&without), None), None);
        assert_eq!(coop_mismatch(None, Some("0.9.0")), None, "an older export cannot tell");
    }

    #[test]
    fn verify_statuses() {
        let mods = vec![m("ws:1/a.pack", "a.pack", 10, ModSource::Workshop), m("ext:z:/dev/b.pack", "b.pack", 20, ModSource::Folder), m("data:c.pack", "c.pack", 30, ModSource::Data)];
        let rows = parse_export(&build_export("MP", &[ph("ws:1/a.pack", "a.pack", 10, 'a'), ph("data:b.pack", "b.pack", 20, 'b')], "d", &BTreeMap::new(), None, None));
        let hashes = |a: char| -> HashMap<String, String> { [("ws:1/a.pack".to_string(), h(a)), ("ext:z:/dev/b.pack".to_string(), h('b'))].into_iter().collect() };

        let ok = verify_export(&rows, &mods, &["ws:1/a.pack".into(), "ext:z:/dev/b.pack".into()], &hashes('a'));
        assert!(ok.ok);

        let bad = verify_export(&rows, &mods, &["ext:z:/dev/b.pack".into(), "ws:1/a.pack".into(), "data:c.pack".into()], &hashes('f'));
        assert_eq!(bad.rows.iter().map(|r| r.status).collect::<Vec<_>>(), vec![SyncStatus::Different, SyncStatus::Match]);
        assert_eq!(bad.extra.iter().map(|(p, m)| (*p, m.file.as_str())).collect::<Vec<_>>(), vec![(3, "c.pack")]);
        assert!(bad.order_differs && !bad.ok);
        assert_eq!(bad.rows.iter().map(|r| (r.theirs_pos, r.ours_pos)).collect::<Vec<_>>(), vec![(1, Some(2)), (2, Some(1))]);
        assert_eq!(bad.rows.iter().filter(|r| r.moved).count(), 1);
        assert_eq!(bad.their_order, vec!["ws:1/a.pack".to_string(), "ext:z:/dev/b.pack".to_string()]);

        assert_eq!(verify_export(&rows, &mods, &["ws:1/a.pack".into()], &hashes('a')).rows[1].status, SyncStatus::Disabled);
        assert_eq!(verify_export(&parse_export(&format!("ws:9/zz.pack\tzz.pack\t1\t{}", h('0'))), &mods, &[], &HashMap::new()).rows[0].status, SyncStatus::Missing);
        assert_eq!(verify_export(&parse_export(&format!("data:c.pack\tc.pack\t31\t{}", h('c'))), &mods, &["data:c.pack".into()], &HashMap::new()).rows[0].status, SyncStatus::Different);
    }

    #[test]
    fn one_moved_pack_is_the_only_one_marked() {
        let files = ["a", "b", "c", "d", "e"];
        let mods: Vec<ModEntry> = files.iter().map(|f| m(&format!("data:{f}.pack"), &format!("{f}.pack"), 1, ModSource::Data)).collect();
        let theirs: Vec<PackHash> = files.iter().map(|f| ph(&format!("data:{f}.pack"), &format!("{f}.pack"), 1, 'a')).collect();
        let rows = parse_export(&build_export("MP", &theirs, "d", &BTreeMap::new(), None, None));
        // Ours: e moved to the top.
        let ours: Vec<String> = ["e", "a", "b", "c", "d"].iter().map(|f| format!("data:{f}.pack")).collect();
        let r = verify_export(&rows, &mods, &ours, &HashMap::new());
        assert_eq!(r.rows.iter().filter(|r| r.moved).map(|r| r.row.file.as_str()).collect::<Vec<_>>(), vec!["e.pack"]);
        let same = verify_export(&rows, &mods, &r.their_order, &HashMap::new());
        assert!(!same.order_differs);
    }
}
