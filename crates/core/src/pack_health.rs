//! Is a Workshop download whole? Cheap offline checks that catch the case where Steam left a
//! pack half-written: a 1.5 GB file on disk for a 4.0 GB upload, which the game then crashes on
//! while loading it.
//!
//! - **Pack integrity.** A pack's header says how long its two indexes are, and its file index
//!   lists the size of every file stored after it, in order. Header + indexes + every file's
//!   data is the pack's full length, so a file shorter than that was cut off. This reads the
//!   header and the file index only (a few MB even for a 4 GB pack), and the result is cached
//!   per path, size and modified time.
//! - **The item folder against Steam's record.** `appworkshop_779340.acf` records the size of
//!   the version Steam believes is installed. Much less than that on disk, while Steam calls
//!   that version current, means files are missing.
//! - **A leftover download.** Steam stages downloads in `workshop\downloads\779340\<id>`; a
//!   folder there with data in it while the item still has an update pending is a download that
//!   never finished.
//!
//! [`verdict`] turns these into one line for the UI and the mod report, and says whether the
//! game must not start with the pack.

use crate::fmt::format_bytes;
use crate::packs::ModEntry;
use crate::t;
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What is wrong with a pack file itself.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PackProblem {
    /// The file is shorter than its own index says: `have` of `need` bytes are on disk.
    Truncated { have: u64, need: u64 },
    /// Not a pack at all (empty, zeroed or garbage header).
    NotAPack { reason: String },
}

/// What the Workshop item folder holds against what Steam recorded for it.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemDisk {
    /// Every file in `content\779340\<id>` (Steam counts them all, previews included).
    pub folder_bytes: u64,
    /// `size` of the installed version in Steam's Workshop manifest.
    pub recorded_bytes: Option<u64>,
    /// Steam's manifest says a newer version exists than the one installed.
    pub update_pending: bool,
    /// Bytes in Steam's staging folder for this item (`downloads\779340\<id>`).
    pub leftover_bytes: u64,
}

// ------------------------------------------------------------------ pack integrity

const HAS_ENCRYPTED_INDEX: u32 = 0x80;
const HAS_INDEX_WITH_TIMESTAMPS: u32 = 0x40;
const HAS_ENCRYPTED_DATA: u32 = 0x10;

/// Packs larger than this index are not believed (a damaged header would otherwise make us
/// allocate gigabytes); 512 MB is far above any real Three Kingdoms pack index.
const MAX_INDEX: u64 = 512 << 20;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Check one pack. `None` = whole (or a variant this check cannot judge, such as an encrypted
/// index: those are never reported). Reads the header and the file index only.
pub fn check_pack(path: &Path) -> Option<PackProblem> {
    let mut f = match std::fs::File::open(path) {
        Ok(f) => f,
        // Locked by Steam mid-write, or gone: not something to call damaged.
        Err(_) => return None,
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut head = vec![0u8; 8 + 28];
    let n = read_up_to(&mut f, &mut head);
    head.truncate(n);
    check_with(len, &head, |offset, size| {
        let mut buf = vec![0u8; size];
        f.seek(SeekFrom::Start(offset)).ok()?;
        f.read_exact(&mut buf).ok()?;
        Some(buf)
    })
}

fn read_up_to(f: &mut std::fs::File, buf: &mut [u8]) -> usize {
    let mut got = 0;
    while got < buf.len() {
        match f.read(&mut buf[got..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => got += k,
        }
    }
    got
}

/// The check itself, over the file length, its first bytes and a reader for any other range
/// (unit-tested on byte vectors).
pub fn check_with(len: u64, head: &[u8], mut read: impl FnMut(u64, usize) -> Option<Vec<u8>>) -> Option<PackProblem> {
    let not_a_pack = |reason: String| Some(PackProblem::NotAPack { reason });
    if len == 0 {
        return not_a_pack(t!("health-reason-empty"));
    }
    // Old Workshop packs may carry an 8-byte "MFH" preamble before the real header.
    let start = if head.len() >= 12 && &head[0..3] == b"MFH" { 8usize } else { 0 };
    let Some(magic) = head.get(start..start + 4) else {
        return Some(PackProblem::Truncated { have: len, need: (start + 28) as u64 });
    };
    if &magic[0..3] != b"PFH" {
        return not_a_pack(if magic.iter().all(|b| *b == 0) { t!("health-reason-zeroed") } else { t!("health-reason-magic") });
    }
    let version = magic[3];
    let Some(bits) = u32_at(head, start + 4) else {
        return Some(PackProblem::Truncated { have: len, need: (start + 28) as u64 });
    };
    if bits & (HAS_ENCRYPTED_INDEX | HAS_ENCRYPTED_DATA) != 0 {
        return None;
    }
    // Header length and the per-file index layout by version (see rpfm_lib's pack readers):
    // magic, type/flags, four index counts and sizes, then a timestamp (none in PFH0, u64 in
    // PFH2/3, u32 since PFH4) and in PFH6 a 280-byte subheader. PFH5's "extended header"
    // flag is ignored the way rpfm and the game ignore it.
    let (header_len, stamp_len, has_compressed_flag): (u64, usize, bool) = match version {
        b'0' => (24, 0, false),
        b'2' | b'3' => (32, if bits & HAS_INDEX_WITH_TIMESTAMPS != 0 { 8 } else { 0 }, false),
        b'4' => (28, if bits & HAS_INDEX_WITH_TIMESTAMPS != 0 { 4 } else { 0 }, false),
        b'5' => (28, if bits & HAS_INDEX_WITH_TIMESTAMPS != 0 { 4 } else { 0 }, true),
        b'6' => (28 + 280, if bits & HAS_INDEX_WITH_TIMESTAMPS != 0 { 4 } else { 0 }, true),
        _ => return None,
    };
    let base = start as u64;
    let field = |i: usize| u32_at(head, start + 8 + 4 * i).map(u64::from);
    let (Some(pack_index), Some(file_count), Some(file_index)) = (field(1), field(2), field(3)) else {
        return Some(PackProblem::Truncated { have: len, need: base + header_len });
    };
    let index_start = base + header_len;
    let index_end = index_start + pack_index + file_index;
    if pack_index + file_index > MAX_INDEX {
        return not_a_pack(t!("health-reason-index"));
    }
    if len < index_end {
        // Not even the index is complete; the data is missing too, so at least this much.
        return Some(PackProblem::Truncated { have: len, need: index_end });
    }
    let index = read(index_start + pack_index, file_index as usize)?;
    let mut pos = 0usize;
    let mut data = 0u64;
    for _ in 0..file_count {
        let size = u32_at(&index, pos)? as u64;
        pos += 4 + stamp_len + usize::from(has_compressed_flag);
        let nul = index.get(pos..)?.iter().position(|b| *b == 0)?;
        pos += nul + 1;
        data += size;
    }
    let need = index_end + data;
    (len < need).then_some(PackProblem::Truncated { have: len, need })
}

type CacheKey = (PathBuf, u64, u64);

fn cache() -> &'static Mutex<HashMap<CacheKey, Option<PackProblem>>> {
    static CACHE: std::sync::OnceLock<Mutex<HashMap<CacheKey, Option<PackProblem>>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// [`check_pack`], remembered while the file's size and modified time stay the same.
pub fn check_pack_cached(path: &Path, size: u64, mtime: u64) -> Option<PackProblem> {
    let key = (path.to_path_buf(), size, mtime);
    if let Some(hit) = cache().lock().ok().and_then(|c| c.get(&key).cloned()) {
        return hit;
    }
    let r = check_pack(path);
    if let Ok(mut c) = cache().lock() {
        c.insert(key, r.clone());
    }
    r
}

// ------------------------------------------------------------------ item folders

/// Total bytes of the files under `dir` (recursive). 0 for a missing folder.
pub fn folder_bytes(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_bytes(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// `...\workshop\content\779340` → `...\workshop\downloads\779340`.
pub fn downloads_dir(workshop_content_dir: &Path) -> Option<PathBuf> {
    let app = workshop_content_dir.file_name()?;
    Some(workshop_content_dir.parent()?.parent()?.join("downloads").join(app))
}

/// Folder and staging sizes for item `id`, with Steam's record of it.
pub fn item_disk(workshop_content_dir: &Path, id: &str, acf: Option<&crate::steam_acf::AcfItem>) -> ItemDisk {
    let leftover = downloads_dir(workshop_content_dir).map(|d| folder_bytes(&d.join(id))).unwrap_or(0);
    ItemDisk {
        folder_bytes: folder_bytes(&workshop_content_dir.join(id)),
        recorded_bytes: acf.and_then(|a| a.size),
        update_pending: acf.map(|a| a.update_pending()).unwrap_or(false),
        leftover_bytes: leftover,
    }
}

// ------------------------------------------------------------------ verdict

/// How bad it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum Severity {
    /// The game must not start with this pack: it is cut off or not a pack.
    Broken,
    /// Very likely an unfinished download; worth repairing before playing.
    Suspect,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Verdict {
    pub severity: Severity,
    /// One line: "Partial download: 1.5 GB of 4.0 GB."
    pub text: String,
    /// Expected size of the whole item when known (for the disk-space check).
    pub expected_bytes: Option<u64>,
}

/// Files this much smaller than Steam's record count as missing (Steam's own count includes
/// previews and is exact, so anything past a rounding margin is real).
fn clearly_smaller(have: u64, recorded: u64) -> bool {
    have + (recorded / 100).max(1 << 20) < recorded
}

/// The health of one pack, from what the scan recorded. `None` = nothing wrong found.
pub fn verdict(m: &ModEntry) -> Option<Verdict> {
    match &m.integrity {
        Some(PackProblem::Truncated { have, need }) => {
            return Some(Verdict {
                severity: Severity::Broken,
                text: t!("health-truncated", have = format_bytes(*have), need = format_bytes(*need)),
                expected_bytes: Some((*need).max(m.disk.as_ref().and_then(|d| d.recorded_bytes).unwrap_or(0))),
            })
        }
        Some(PackProblem::NotAPack { reason }) => {
            return Some(Verdict {
                severity: Severity::Broken,
                text: t!("health-not-a-pack", reason = reason),
                expected_bytes: m.disk.as_ref().and_then(|d| d.recorded_bytes),
            })
        }
        None => {}
    }
    let d = m.disk.as_ref()?;
    // Only against the version Steam says is current: with an update pending the record is of
    // the old version (or stale, with the new one already on disk), so sizes differ anyway.
    if let Some(rec) = d.recorded_bytes.filter(|r| !d.update_pending && clearly_smaller(d.folder_bytes, *r)) {
        return Some(Verdict {
            severity: Severity::Suspect,
            text: t!("health-folder-small", have = format_bytes(d.folder_bytes), recorded = format_bytes(rec)),
            expected_bytes: Some(rec),
        });
    }
    if d.update_pending && d.leftover_bytes > 0 {
        return Some(Verdict {
            severity: Severity::Suspect,
            text: t!("health-leftover", size = format_bytes(d.leftover_bytes)),
            expected_bytes: d.recorded_bytes,
        });
    }
    None
}

/// Free bytes on the volume holding `path` (`None` when Windows cannot say).
pub fn free_bytes(path: &Path) -> Option<u64> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let mut p = path.to_path_buf();
    while !p.exists() {
        p = p.parent()?.to_path_buf();
    }
    let wide: Vec<u16> = p.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    let mut avail = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(avail)
}

/// Room Steam needs to download `expected` bytes again: it stages the download next to the
/// installed copy and then moves it in, so twice the item size plus some slack.
pub fn space_needed(expected: u64) -> u64 {
    expected.saturating_mul(2) + (2 << 30)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PFH5 mod pack with the given files, written by hand.
    pub(crate) fn pfh5(files: &[(&str, usize)], timestamps: bool) -> Vec<u8> {
        let mut index = Vec::new();
        let mut data = Vec::new();
        for (p, size) in files {
            index.extend_from_slice(&(*size as u32).to_le_bytes());
            if timestamps {
                index.extend_from_slice(&7u32.to_le_bytes());
            }
            index.push(0);
            index.extend_from_slice(p.as_bytes());
            index.push(0);
            data.extend(std::iter::repeat(0xAB).take(*size));
        }
        let mut out = b"PFH5".to_vec();
        let bits = 3u32 | if timestamps { HAS_INDEX_WITH_TIMESTAMPS } else { 0 };
        for v in [bits, 0, 0, files.len() as u32, index.len() as u32, 0x7fff_ffff] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&index);
        out.extend_from_slice(&data);
        out
    }

    fn check_bytes(b: &[u8]) -> Option<PackProblem> {
        check_with(b.len() as u64, &b[..b.len().min(36)], |o, n| b.get(o as usize..o as usize + n).map(<[u8]>::to_vec))
    }

    #[test]
    fn whole_packs_pass() {
        assert_eq!(check_bytes(&pfh5(&[("a\\b.lua", 10), ("c.txt", 300)], false)), None);
        assert_eq!(check_bytes(&pfh5(&[("a\\b.lua", 10), ("c.txt", 300)], true)), None);
        assert_eq!(check_bytes(&pfh5(&[], false)), None);
        let mut mfh = b"MFH\0\0\0\0\0".to_vec();
        mfh.extend(pfh5(&[("x", 5)], true));
        assert_eq!(check_bytes(&mfh), None);
    }

    #[test]
    fn cut_off_packs_are_truncated() {
        let full = pfh5(&[("a\\b.lua", 1000), ("c.txt", 3000)], true);
        let cut = &full[..full.len() - 2500];
        assert_eq!(check_bytes(cut), Some(PackProblem::Truncated { have: cut.len() as u64, need: full.len() as u64 }));
        // Cut inside the index: the data is missing as well.
        let cut = &full[..30];
        assert!(matches!(check_bytes(cut), Some(PackProblem::Truncated { have: 30, need }) if need > 30));
        // Cut inside the header.
        assert!(matches!(check_bytes(&full[..10]), Some(PackProblem::Truncated { have: 10, .. })));
    }

    #[test]
    fn garbage_is_not_a_pack() {
        assert!(matches!(check_bytes(&[0u8; 4096]), Some(PackProblem::NotAPack { .. })));
        assert!(matches!(check_bytes(b"<html>hello</html>"), Some(PackProblem::NotAPack { .. })));
        assert!(matches!(check_with(0, &[], |_, _| None), Some(PackProblem::NotAPack { .. })));
        // An index size no pack has.
        let mut b = pfh5(&[("x", 5)], false);
        b[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(check_bytes(&b), Some(PackProblem::NotAPack { .. })));
    }

    #[test]
    fn real_rpfm_packs_pass_and_cut_copies_fail() {
        use rpfm_lib::files::{pack::Pack, Container, FileType, RFile};
        use rpfm_lib::games::{pfh_file_type::PFHFileType, pfh_version::PFHVersion, supported_games::*};
        let tmp = tempfile::tempdir().unwrap();
        let games = SupportedGames::default();
        let game = games.game(KEY_THREE_KINGDOMS).unwrap();
        let mut pack = Pack::new_with_name_and_version("t.pack", PFHVersion::PFH5);
        pack.set_pfh_file_type(PFHFileType::Mod);
        for i in 0..50 {
            let body = vec![b'x'; 1000 + i * 37];
            pack.insert(RFile::new_from_vec(&body, FileType::Text, 0, &format!("text/f{i}.txt"))).unwrap();
        }
        let path = tmp.path().join("t.pack");
        pack.save(Some(&path), game, &None).unwrap();
        assert_eq!(check_pack(&path), None);
        let bytes = std::fs::read(&path).unwrap();
        let cut = tmp.path().join("cut.pack");
        std::fs::write(&cut, &bytes[..bytes.len() / 3]).unwrap();
        assert_eq!(check_pack(&cut), Some(PackProblem::Truncated { have: (bytes.len() / 3) as u64, need: bytes.len() as u64 }));
    }

    fn entry(integrity: Option<PackProblem>, disk: Option<ItemDisk>) -> ModEntry {
        ModEntry { integrity, disk, ..crate::packs::tests::sample_entry() }
    }

    #[test]
    fn verdicts() {
        const GB: u64 = 1 << 30;
        let v = verdict(&entry(Some(PackProblem::Truncated { have: 3 * GB / 2, need: 4 * GB }), None)).unwrap();
        assert_eq!(v.severity, Severity::Broken);
        assert_eq!(v.text, "Partial download: 1.5 GB of 4.0 GB is on disk.");
        assert_eq!(v.expected_bytes, Some(4 * GB));
        assert_eq!(verdict(&entry(Some(PackProblem::NotAPack { reason: "x".into() }), None)).unwrap().severity, Severity::Broken);
        let small = ItemDisk { folder_bytes: GB, recorded_bytes: Some(4 * GB), ..Default::default() };
        assert_eq!(verdict(&entry(None, Some(small))).unwrap().severity, Severity::Suspect);
        // Preview images and rounding are not "missing files".
        // A stale manifest: the record is of the old version, which was bigger.
        let stale = ItemDisk { folder_bytes: GB, recorded_bytes: Some(4 * GB), update_pending: true, leftover_bytes: 0 };
        assert_eq!(verdict(&entry(None, Some(stale))), None);
        let close = ItemDisk { folder_bytes: 4 * GB - 40_000, recorded_bytes: Some(4 * GB), ..Default::default() };
        assert_eq!(verdict(&entry(None, Some(close))), None);
        let leftover = ItemDisk { folder_bytes: GB, recorded_bytes: Some(GB), update_pending: true, leftover_bytes: GB / 2 };
        assert_eq!(verdict(&entry(None, Some(leftover.clone()))).unwrap().severity, Severity::Suspect);
        // A staging folder with no update pending is Steam's business (it may be about to clean up).
        assert_eq!(verdict(&entry(None, Some(ItemDisk { update_pending: false, ..leftover }))), None);
        assert_eq!(verdict(&entry(None, None)), None);
    }

    #[test]
    fn item_disk_reads_a_fixture_library() {
        let tmp = tempfile::tempdir().unwrap();
        let content = tmp.path().join("steamapps").join("workshop").join("content").join("779340");
        std::fs::create_dir_all(content.join("42").join("sub")).unwrap();
        std::fs::write(content.join("42").join("a.pack"), vec![0u8; 1000]).unwrap();
        std::fs::write(content.join("42").join("sub").join("b.png"), vec![0u8; 24]).unwrap();
        let dl = tmp.path().join("steamapps").join("workshop").join("downloads").join("779340").join("42");
        std::fs::create_dir_all(&dl).unwrap();
        std::fs::write(dl.join("chunk"), vec![0u8; 500]).unwrap();
        let acf = crate::steam_acf::AcfItem { installed: Some(1), latest: Some(2), size: Some(5000), ..Default::default() };
        let d = item_disk(&content, "42", Some(&acf));
        assert_eq!(d, ItemDisk { folder_bytes: 1024, recorded_bytes: Some(5000), update_pending: true, leftover_bytes: 500 });
        assert_eq!(item_disk(&content, "43", None), ItemDisk::default());
    }

    #[test]
    fn space_rule() {
        assert_eq!(space_needed(4 << 30), 10 << 30);
        assert!(free_bytes(&std::env::temp_dir()).is_some());
    }
}
