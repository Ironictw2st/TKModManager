//! Three Kingdoms For All, a separate mod based on Three Kingdoms Coop: campaigns in which all
//! players take their turn at the same time.
//!
//! A pack plus a DLL in the same folder. A script in the pack loads the DLL at the main menu, so
//! the manager injects nothing: enabling the pack is what switches the DLL on. The Script Extender
//! edition (`three_kingdoms_for_all_se.dll`) finds the DLL through our mod list; the original
//! only reads the game launcher's list and does not start from here.

use crate::packs::{ModEntry, ModSource};
use crate::profiles::{Profile, ProfileEntry};
use crate::t;
use std::path::{Path, PathBuf};

/// (pack, DLL), best first: with 190 Expanded's lobby merged in, the Script Extender edition,
/// the original.
const VARIANTS: [(&str, &str); 3] = [
    ("!!!three_kingdoms_for_all_se_190e.pack", SE_DLL),
    ("three_kingdoms_for_all_se.pack", SE_DLL),
    ("three_kingdoms_for_all.pack", "three_kingdoms_for_all.dll"),
];
const SE_DLL: &str = "three_kingdoms_for_all_se.dll";
/// Written by the pack's script into the game folder: whether the DLL started.
pub const START_LOG: &str = "three_kingdoms_for_all_se_start.log";
/// The 190 Expanded packs that carry their own multiplayer lobby.
const EXPANDED: &str = "190_expanded_with_characters";

/// Place in [`VARIANTS`], or None for any other pack.
fn variant(file: &str) -> Option<usize> {
    VARIANTS.iter().position(|(pack, _)| pack.eq_ignore_ascii_case(file))
}

pub fn is_pack(file: &str) -> bool {
    variant(file).is_some()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TkfaProblem {
    /// The DLL is not next to the pack: the lobby changes, but turns stay as they are.
    DllMissing,
    /// The original edition: its DLL does not start from this manager.
    OriginalEdition,
    /// More than one edition is enabled.
    SeveralEnabled,
    /// 190 Expanded is enabled and its own lobby wins.
    LobbyHidden,
    /// Three Kingdoms Coop is enabled too; the two change the same parts of the game.
    WithCoop,
    /// data/ holds different copies of these enabled Workshop packs. The game loads the data/ ones,
    /// so this player would run other files than everybody else.
    DataCopies(Vec<String>),
}

impl TkfaProblem {
    pub fn text(&self) -> String {
        match self {
            TkfaProblem::DllMissing => t!("tkfa-problem-dll-missing"),
            TkfaProblem::OriginalEdition => t!("tkfa-problem-original"),
            TkfaProblem::SeveralEnabled => t!("tkfa-problem-several"),
            TkfaProblem::LobbyHidden => t!("tkfa-problem-lobby-hidden"),
            TkfaProblem::WithCoop => t!("tkfa-problem-coop"),
            TkfaProblem::DataCopies(files) => t!("tkfa-problem-data-copies", files = files.join(", ")),
        }
    }
}

/// The edition this profile uses, or the best installed one when it uses none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tkfa {
    pub key: String,
    pub file: String,
    pub pack_path: String,
    pub dll: PathBuf,
    pub dll_present: bool,
    /// The DLL's file version (`1.0.0-se1`).
    pub version: Option<String>,
    pub enabled: bool,
    /// What is wrong with this profile's launch. Empty while the mod is off.
    pub problems: Vec<TkfaProblem>,
}

fn best<'a>(list: &[&'a ModEntry]) -> Option<&'a ModEntry> {
    list.iter().copied().min_by_key(|m| variant(&m.file))
}

/// `coop_active`: Three Kingdoms Coop's DLL loads at the next start. None = not installed.
pub fn detect(profile: &Profile, scan: &[ModEntry], coop_active: bool) -> Option<Tkfa> {
    let enabled = crate::ops::enabled_packs(profile, scan);
    let on: Vec<&ModEntry> = enabled.iter().copied().filter(|m| is_pack(&m.file)).collect();
    let m = best(&on).or_else(|| best(&scan.iter().filter(|m| is_pack(&m.file)).collect::<Vec<_>>()))?;
    let v = variant(&m.file)?;
    let dll = Path::new(&m.dir).join(VARIANTS[v].1);
    let dll_present = dll.is_file();
    let mut problems = Vec::new();
    if !on.is_empty() {
        if !dll_present {
            problems.push(TkfaProblem::DllMissing);
        }
        if VARIANTS[v].1 != SE_DLL {
            problems.push(TkfaProblem::OriginalEdition);
        }
        if on.len() > 1 {
            problems.push(TkfaProblem::SeveralEnabled);
        }
        // The first pack in the list wins a shared file; only the 190E edition has both lobbies.
        let mine = enabled.iter().position(|e| e.key == m.key);
        let expanded = enabled.iter().position(|e| e.file.to_ascii_lowercase().contains(EXPANDED));
        if expanded.is_some_and(|e| v != 0 || mine.is_some_and(|i| i > e)) {
            problems.push(TkfaProblem::LobbyHidden);
        }
        if coop_active || enabled.iter().any(|e| e.file.eq_ignore_ascii_case(crate::coop::PACK)) {
            problems.push(TkfaProblem::WithCoop);
        }
        let copies: Vec<String> = enabled.iter().filter(|m| m.source == ModSource::Workshop)
            .filter(|m| scan.iter().any(|o| o.source == ModSource::Data && o.file.eq_ignore_ascii_case(&m.file) && o.size != m.size))
            .map(|m| m.file.clone()).collect();
        if !copies.is_empty() {
            problems.push(TkfaProblem::DataCopies(copies));
        }
    }
    let version = if dll_present { std::fs::read(&dll).ok().and_then(|b| file_version(&b)) } else { None };
    Some(Tkfa { key: m.key.clone(), file: m.file.clone(), pack_path: m.path.clone(), dll, dll_present, version, enabled: !on.is_empty(), problems })
}

/// Switch the mod on (only `key`, first in the load order so its lobby wins) or off (every
/// edition). The caller passes the installed packs to know which entries are editions.
pub fn set_enabled(entries: &mut Vec<ProfileEntry>, key: &str, on: bool, scan: &[ModEntry]) {
    let is_edition = |k: &str| scan.iter().any(|m| m.key == k && is_pack(&m.file));
    for e in entries.iter_mut().filter(|e| is_edition(&e.key)) {
        e.enabled = false;
    }
    if !on {
        return;
    }
    let mut mine = match entries.iter().position(|e| e.key == key) {
        Some(i) => entries.remove(i),
        None => ProfileEntry { key: key.into(), enabled: true, label: None, collapsed: false },
    };
    mine.enabled = true;
    entries.insert(0, mine);
}

/// `FileVersion` from a DLL's version resource, without the build mode ("1.0.0-se1 release").
fn file_version(dll: &[u8]) -> Option<String> {
    let name: Vec<u8> = "FileVersion\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let at = dll.windows(name.len()).position(|w| w == name)? + name.len();
    let text: Vec<u16> = dll[at..].chunks_exact(2).take(64).map(|c| u16::from_le_bytes([c[0], c[1]]))
        .skip_while(|&c| c == 0).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&text).split_whitespace().next().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::PackType;

    fn pack(dir: &Path, file: &str) -> ModEntry {
        let dir = dir.to_string_lossy().into_owned();
        ModEntry {
            key: format!("k:{file}"), file: file.into(), path: format!("{dir}/{file}"), dir, source: ModSource::Data, workshop_id: None,
            pack_type: PackType::Mod, size: 0, mtime: 0, preview_path: None, installed_updated: None, latest_updated: None,
            workshop_evidence: Default::default(), nexus: None, integrity: None, disk: None,
        }
    }

    fn profile(entries: &[(&str, bool)]) -> Profile {
        let entries = entries.iter().map(|(f, on)| ProfileEntry { key: format!("k:{f}"), enabled: *on, label: None, collapsed: false }).collect();
        Profile { name: "p".into(), entries, dll: true, skip_intro: false, last_played: None, se_config: None }
    }

    const MERGED: &str = "!!!three_kingdoms_for_all_se_190e.pack";
    const SE: &str = "three_kingdoms_for_all_se.pack";
    const ORIGINAL: &str = "three_kingdoms_for_all.pack";
    const E190: &str = "!!190_expanded_with_charactersIntrex.pack";

    #[test]
    fn detects_and_warns() {
        use TkfaProblem::*;
        let dir = tempfile::tempdir().unwrap();
        let scan: Vec<ModEntry> = [E190, ORIGINAL, SE, MERGED, crate::coop::PACK].iter().map(|f| pack(dir.path(), f)).collect();
        let problems = |p: &[(&str, bool)], coop| detect(&profile(p), &scan, coop).unwrap().problems;

        assert_eq!(detect(&profile(&[]), &scan[..1], false), None);
        let off = detect(&profile(&[(E190, true), (MERGED, false)]), &scan, true).unwrap();
        assert!(!off.enabled && !off.dll_present && off.problems.is_empty() && off.file == MERGED);

        assert_eq!(problems(&[(MERGED, true), (E190, true)], false), vec![DllMissing]);
        std::fs::write(dir.path().join(SE_DLL), b"MZ").unwrap();
        assert_eq!(problems(&[(MERGED, true), (E190, true)], false), vec![]);
        assert_eq!(problems(&[(E190, true), (MERGED, true)], false), vec![LobbyHidden]);
        assert_eq!(problems(&[(SE, true), (E190, true)], false), vec![LobbyHidden]);
        assert_eq!(problems(&[(SE, true)], false), vec![]);
        assert_eq!(problems(&[(MERGED, true), (SE, true)], false), vec![SeveralEnabled]);
        assert_eq!(problems(&[(ORIGINAL, true)], false), vec![DllMissing, OriginalEdition]);
        assert_eq!(problems(&[(SE, true)], true), vec![WithCoop]);
        assert_eq!(problems(&[(SE, true), (crate::coop::PACK, true)], false), vec![WithCoop]);
    }

    #[test]
    fn data_copy_of_a_workshop_pack() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(SE_DLL), b"MZ").unwrap();
        let ws = ModEntry { key: "ws:1/a.pack".into(), source: ModSource::Workshop, size: 10, ..pack(dir.path(), "a.pack") };
        let data = |size| ModEntry { size, ..pack(dir.path(), "A.pack") };
        let mut p = profile(&[(SE, true)]);
        p.entries.push(ProfileEntry { key: ws.key.clone(), enabled: true, label: None, collapsed: false });
        let problems = |d: ModEntry| detect(&p, &[pack(dir.path(), SE), ws.clone(), d], false).unwrap().problems;
        assert_eq!(problems(data(11)), vec![TkfaProblem::DataCopies(vec!["a.pack".into()])]);
        assert_eq!(problems(data(10)), vec![]);
    }

    #[test]
    fn switching() {
        let dir = tempfile::tempdir().unwrap();
        let scan: Vec<ModEntry> = [E190, ORIGINAL, MERGED].iter().map(|f| pack(dir.path(), f)).collect();
        let mut p = profile(&[(E190, true), (ORIGINAL, true), (MERGED, false)]);
        let state = |p: &Profile| p.entries.iter().map(|e| (e.key[2..].to_string(), e.enabled)).collect::<Vec<_>>();
        set_enabled(&mut p.entries, &format!("k:{MERGED}"), true, &scan);
        assert_eq!(state(&p), vec![(MERGED.to_string(), true), (E190.to_string(), true), (ORIGINAL.to_string(), false)]);
        set_enabled(&mut p.entries, &format!("k:{MERGED}"), false, &scan);
        assert_eq!(state(&p), vec![(MERGED.to_string(), false), (E190.to_string(), true), (ORIGINAL.to_string(), false)]);
        set_enabled(&mut p.entries, "k:new", true, &scan);
        assert_eq!((p.entries[0].key.as_str(), p.entries[0].enabled, p.entries.len()), ("k:new", true, 4));
    }

    #[test]
    fn version_resource() {
        let mut b = b"MZ..".to_vec();
        b.extend("FileVersion\0\0".encode_utf16().chain("1.0.0-se1 release\0x".encode_utf16()).flat_map(u16::to_le_bytes));
        assert_eq!(file_version(&b).as_deref(), Some("1.0.0-se1"));
        assert_eq!(file_version(b"MZ"), None);
    }
}
