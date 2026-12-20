//! Steam's per-app Workshop manifest (`steamapps\workshop\appworkshop_779340.acf`).
//!
//! Steam can retain old timestamps. Keep content IDs and app-wide download flags
//! alongside the dates so reports can show contradictory evidence.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcfItem {
    pub installed: Option<u64>,
    pub latest: Option<u64>,
    /// `size` in `WorkshopItemsInstalled`: bytes of the installed version, every file counted.
    pub size: Option<u64>,
    pub evidence: WorkshopEvidence,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkshopEvidence {
    pub manifest: Option<u64>,
    pub latest_manifest: Option<u64>,
    // These flags describe the app's entire Workshop queue.
    pub needs_download: Option<bool>,
    pub needs_update: Option<bool>,
}

impl WorkshopEvidence {
    /// IDs identify content. Steam can install an old author snapshot with today's file date.
    pub fn mismatch(&self) -> bool {
        matches!((self.manifest, self.latest_manifest), (Some(i), Some(l)) if i != l)
    }
}

impl AcfItem {
    /// Steam knows of a newer version than the one installed (by date or by depot manifest).
    pub fn update_pending(&self) -> bool {
        let by_date = matches!((self.latest, self.installed), (Some(l), Some(i)) if l > i);
        by_date || self.evidence.mismatch()
    }
}

/// `...\steamapps\workshop\content\779340` → `...\steamapps\workshop\appworkshop_779340.acf`.
pub fn acf_path(workshop_content_dir: &Path) -> Option<PathBuf> {
    let app_id = workshop_content_dir.file_name()?.to_string_lossy().into_owned();
    let workshop = workshop_content_dir.parent()?.parent()?;
    Some(workshop.join(format!("appworkshop_{app_id}.acf")))
}

pub fn workshop_items(workshop_content_dir: &Path) -> HashMap<String, AcfItem> {
    acf_path(workshop_content_dir)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| parse(&t))
        .unwrap_or_default()
}

/// Split a VDF line into its quoted tokens (`"key"  "value"` → [key, value]).
fn tokens(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else { break };
        out.push(&after[..end]);
        rest = &after[end + 1..];
    }
    out
}

/// Line-based VDF walk, tracking the block path (e.g. AppWorkshop / WorkshopItemDetails / <id>).
pub fn parse(text: &str) -> HashMap<String, AcfItem> {
    let mut items: HashMap<String, AcfItem> = HashMap::new();
    let mut stack: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;
    let mut needs_download = None;
    let mut needs_update = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line == "{" {
            if let Some(name) = pending.take() {
                stack.push(name);
            }
            continue;
        }
        if line == "}" {
            stack.pop();
            continue;
        }
        let t = tokens(line);
        match t.as_slice() {
            [name] => pending = Some(name.to_string()),
            [key, value] => {
                if stack.len() == 1 && stack[0] == "AppWorkshop" {
                    let flag = match *value {
                        "0" => Some(false),
                        "1" => Some(true),
                        _ => None,
                    };
                    match *key {
                        "NeedsDownload" => needs_download = flag,
                        "NeedsUpdate" => needs_update = flag,
                        _ => {}
                    }
                }
                // Both blocks carry per-item data; Details is authoritative for "latest".
                let in_items = stack.len() == 3 && (stack[1] == "WorkshopItemDetails" || stack[1] == "WorkshopItemsInstalled");
                if in_items {
                    let id = stack[2].clone();
                    let n = value.parse::<u64>().ok().filter(|v| *v > 0);
                    let item = items.entry(id).or_default();
                    match *key {
                        "manifest" if stack[1] == "WorkshopItemsInstalled" => item.evidence.manifest = n.or(item.evidence.manifest),
                        "manifest" => item.evidence.manifest = item.evidence.manifest.or(n),
                        "latest_manifest" => item.evidence.latest_manifest = n.or(item.evidence.latest_manifest),
                        "timeupdated" if stack[1] == "WorkshopItemsInstalled" => item.installed = n.or(item.installed),
                        "timeupdated" => item.installed = item.installed.or(n),
                        "latest_timeupdated" => item.latest = n.or(item.latest),
                        "size" if stack[1] == "WorkshopItemsInstalled" => item.size = value.parse().ok(),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    for item in items.values_mut() {
        item.evidence.needs_download = needs_download;
        item.evidence.needs_update = needs_update;
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#""AppWorkshop"
{
	"appid"		"779340"
	"WorkshopItemsInstalled"
	{
		"111"
		{
			"size"		"10"
			"timeupdated"		"1000"
			"manifest"		"1"
		}
		"222"
		{
			"size"		"10"
			"timeupdated"		"2000"
		}
	}
	"WorkshopItemDetails"
	{
		"111"
		{
			"manifest"		"1"
			"timeupdated"		"1000"
			"timetouched"		"5"
			"latest_timeupdated"		"1500"
		}
		"222"
		{
			"timeupdated"		"2000"
			"latest_timeupdated"		"2000"
		}
	}
}
"#;

    #[test]
    fn reads_installed_and_latest() {
        let m = parse(SAMPLE);
        assert_eq!(m["111"], AcfItem { installed: Some(1000), latest: Some(1500), size: Some(10), evidence: WorkshopEvidence { manifest: Some(1), ..Default::default() } });
        assert_eq!(m["222"], AcfItem { installed: Some(2000), latest: Some(2000), size: Some(10), ..Default::default() });
        assert!(m["111"].update_pending());
        assert!(!m["222"].update_pending());
        let new_manifest = AcfItem { evidence: WorkshopEvidence { manifest: Some(1), latest_manifest: Some(2), ..Default::default() }, ..m["222"] };
        assert!(new_manifest.update_pending());
        assert!(!m.contains_key("779340"));
    }

    #[test]
    fn reads_app_flags_and_prefers_installed_block_even_when_last() {
        let items = parse(r#""AppWorkshop"
{
    "NeedsDownload" "0"
    "NeedsUpdate" "1"
    "WorkshopItemDetails"
    {
        "7"
        {
            "manifest" "8"
            "latest_manifest" "18446744073709551614"
            "timeupdated" "12"
        }
    }
    "WorkshopItemsInstalled"
    {
        "7"
        {
            "manifest" "6"
            "timeupdated" "10"
        }
    }
}"#);
        assert_eq!(items["7"].installed, Some(10));
        assert_eq!(items["7"].evidence, WorkshopEvidence {
            manifest: Some(6), latest_manifest: Some(u64::MAX - 1),
            needs_download: Some(false), needs_update: Some(true),
        });
    }

    #[test]
    fn acf_path_from_content_dir() {
        let p = acf_path(Path::new(r"C:\Steam\steamapps\workshop\content\779340")).unwrap();
        assert_eq!(p, PathBuf::from(r"C:\Steam\steamapps\workshop\appworkshop_779340.acf"));
    }
}
