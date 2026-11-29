//! "Repair download": bring damaged or unfinished Workshop downloads (see `pack_health`) back
//! to the full, current file without the player touching Steam's folders.
//!
//! Staged, gentlest first; each stage runs only for the items the one before did not fix:
//!
//! 1. Ask Steam to download the item now, at high priority, and follow the progress
//!    (`steam_ugc` helper, download mode).
//! 2. Unsubscribe and subscribe again through Steam, then download (resubscribe mode).
//! 3. Only with the player's consent ([`run_reset`]): close Steam, delete the item's content
//!    folder and its partial download, put Steam's Workshop manifest aside (a backup is kept),
//!    start Steam again and follow the fresh download until the files are whole.
//!
//! Stages 1 and 2 need Steam running; stage 3 closes it itself. Before any of them the drive
//! must have room for Steam to stage the download next to the installed copy.

use crate::context::AppContext;
use crate::fmt::format_bytes;
use crate::pack_health;
use crate::packs::{ModEntry, ModSource};
use crate::steam_ugc::{self, Event, Mode};
use crate::t;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// An item to repair, as the UI knows it.
#[derive(Clone, Debug, PartialEq)]
pub struct RepairItem {
    pub id: u64,
    pub title: String,
    /// The item's full size when known (from the pack's index or Steam's record).
    pub expected_bytes: Option<u64>,
}

/// Progress for the task line.
#[derive(Clone, Debug, PartialEq)]
pub enum RepairEvent {
    /// "Repair (step 1 of 3): asking Steam to download ..."
    Stage(String),
    /// Download progress of one item, in bytes.
    Progress { id: u64, done: u64, total: u64 },
}

/// How a repair run ended.
#[derive(Clone, Debug, PartialEq)]
pub enum RepairOutcome {
    /// Every item is whole now.
    Fixed(Vec<u64>),
    /// Steam could not fix these by itself; stage 3 needs the player's go-ahead.
    NeedsReset { items: Vec<RepairItem>, fixed: Vec<u64>, why: Vec<String> },
    /// Stopped: not enough disk space, Steam not reachable, the game running...
    Failed(String),
}

/// The packs in Workshop item `id` as they are on disk now (fresh scan of that one folder).
fn item_entries(ctx: &AppContext, id: u64) -> Vec<ModEntry> {
    let Some(ws) = ctx.game_paths().workshop_dir else { return vec![] };
    let id = id.to_string();
    crate::packs::scan(None, Some(Path::new(&ws)), &[])
        .into_iter()
        .filter(|m| m.source == ModSource::Workshop && m.workshop_id.as_deref() == Some(id.as_str()))
        .collect()
}

/// Whether item `id` still has a damaged or unfinished pack, with the reason when it does.
/// An item with no pack at all (Steam removed it mid-way) counts as not fixed.
pub fn still_broken(entries: &[ModEntry]) -> Option<String> {
    if entries.is_empty() {
        return Some(t!("repair-no-pack"));
    }
    entries.iter().find_map(|m| pack_health::verdict(m).map(|v| v.text))
}

/// Room check for `items` on the drive holding the Workshop folder. `Err` = the message to show.
pub fn check_space(workshop_dir: &Path, items: &[RepairItem]) -> Result<(), String> {
    let expected: u64 = items.iter().map(|i| i.expected_bytes.unwrap_or(0)).sum();
    if expected == 0 {
        return Ok(());
    }
    let need = pack_health::space_needed(expected);
    match pack_health::free_bytes(workshop_dir) {
        Some(free) if free < need => Err(t!(
            "repair-no-space",
            free = format_bytes(free),
            need = format_bytes(need),
            drive = drive_of(workshop_dir)
        )),
        _ => Ok(()),
    }
}

fn drive_of(p: &Path) -> String {
    p.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default()
}

/// Run one helper pass over `items` and forward progress. Per-item failures are not errors.
fn helper_pass(items: &[RepairItem], mode: Mode, timeout: Duration, emit: &mut dyn FnMut(RepairEvent)) -> Result<(), String> {
    let ids: Vec<u64> = items.iter().map(|i| i.id).collect();
    let title = |id: u64| items.iter().find(|i| i.id == id).map(|i| i.title.clone()).unwrap_or_else(|| id.to_string());
    steam_ugc::spawn_helper_mode(&ids, mode, timeout, &mut |e| match e {
        Event::Progress { id, done, total } => emit(RepairEvent::Progress { id, done, total }),
        Event::Step { id, message } => emit(RepairEvent::Stage(t!("repair-step-line", title = title(id), step = message))),
        _ => {}
    })
}

/// Stages 1 and 2. Blocking; for a worker thread. Starts Steam first when it is not running
/// (the helper needs it), and gives it a few minutes to accept clients.
pub fn run(ctx: &AppContext, items: Vec<RepairItem>, emit: &mut dyn FnMut(RepairEvent)) -> RepairOutcome {
    let mut wait_for_steam = false;
    if !steam::running() && steam::exe().is_some() {
        emit(RepairEvent::Stage(t!("repair-starting-steam")));
        wait_for_steam = steam::start().is_ok();
    }
    let started = Instant::now();
    run_with(items, emit, &|id| item_entries(ctx, id), ctx.game_paths().workshop_dir.map(PathBuf::from), &mut |items, mode, e| loop {
        match helper_pass(items, mode, steam_ugc::DEFAULT_TIMEOUT, e) {
            Err(err) if wait_for_steam && started.elapsed() < Duration::from_secs(180) => {
                eprintln!("repair: Steam not ready yet: {err}");
                std::thread::sleep(Duration::from_secs(5));
            }
            r => return r,
        }
    })
}

type Pass<'a> = dyn FnMut(&[RepairItem], Mode, &mut dyn FnMut(RepairEvent)) -> Result<(), String> + 'a;

/// [`run`] with the disk scan and the Steam helper passed in (unit-tested with fakes).
pub fn run_with(
    items: Vec<RepairItem>,
    emit: &mut dyn FnMut(RepairEvent),
    entries: &dyn Fn(u64) -> Vec<ModEntry>,
    workshop_dir: Option<PathBuf>,
    pass: &mut Pass,
) -> RepairOutcome {
    if items.is_empty() {
        return RepairOutcome::Fixed(vec![]);
    }
    if let Some(ws) = &workshop_dir {
        if let Err(e) = check_space(ws, &items) {
            return RepairOutcome::Failed(e);
        }
    }
    let mut left = items.clone();
    let mut why: Vec<String> = Vec::new();
    for (n, mode) in [(1, Mode::Download), (2, Mode::Resubscribe)] {
        let line = if n == 1 { t!("repair-stage-download", count = left.len()) } else { t!("repair-stage-resubscribe", count = left.len()) };
        emit(RepairEvent::Stage(line));
        if let Err(e) = pass(&left, mode, emit) {
            // Steam is not running, or the helper could not start: stage 3 can still help.
            why = vec![e];
            break;
        }
        why.clear();
        left.retain(|i| match still_broken(&entries(i.id)) {
            Some(reason) => {
                why.push(t!("repair-still-broken", title = &i.title, reason = reason));
                true
            }
            None => false,
        });
        if left.is_empty() {
            break;
        }
    }
    let fixed: Vec<u64> = items.iter().map(|i| i.id).filter(|id| !left.iter().any(|l| l.id == *id)).collect();
    if left.is_empty() {
        RepairOutcome::Fixed(fixed)
    } else {
        RepairOutcome::NeedsReset { items: left, fixed, why }
    }
}

// ------------------------------------------------------------------ stage 3

/// Exactly what stage 3 deletes and renames, for the consent dialog and for [`apply_reset`].
#[derive(Clone, Debug, PartialEq)]
pub struct ResetPlan {
    /// Item content folders and partial-download folders/files, each checked to belong to one
    /// of the items (`<...>\workshop\content\779340\<id>`, `...\downloads\779340\<id>`).
    pub delete: Vec<PathBuf>,
    /// Steam's Workshop manifest and where it is moved to.
    pub acf: Option<(PathBuf, PathBuf)>,
}

fn is_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// Build the plan for `ids` under `workshop_content_dir` (`...\steamapps\workshop\content\779340`).
/// Refuses any folder that is not shaped like Steam's own layout, so a wrong setting can never
/// point it somewhere else. Only paths that exist are listed.
pub fn plan_reset(workshop_content_dir: &Path, ids: &[u64], now: u64) -> Result<ResetPlan, String> {
    let app = crate::paths::STEAM_APP_ID;
    let names: Vec<String> = workshop_content_dir.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    let shaped = names.len() >= 4 && names[names.len() - 1] == app && names[names.len() - 2] == "content" && names[names.len() - 3] == "workshop";
    if !shaped {
        return Err(t!("repair-odd-folder", folder = workshop_content_dir.display().to_string()));
    }
    let downloads = pack_health::downloads_dir(workshop_content_dir).ok_or_else(|| t!("repair-odd-folder", folder = workshop_content_dir.display().to_string()))?;
    let mut delete = Vec::new();
    for id in ids {
        let id = id.to_string();
        if !is_id(&id) {
            continue;
        }
        for p in [workshop_content_dir.join(&id), downloads.join(&id)] {
            if p.exists() {
                delete.push(p);
            }
        }
        // Steam's per-item download state next to the downloads folder.
        if let Some(dl_root) = downloads.parent() {
            if let Ok(rd) = std::fs::read_dir(dl_root) {
                let prefix = format!("state_{app}_{id}");
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if e.path().is_file() && name.starts_with(&prefix) && name[prefix.len()..].chars().next().map(|c| !c.is_ascii_digit()).unwrap_or(true) {
                        delete.push(e.path());
                    }
                }
            }
        }
    }
    let acf = crate::steam_acf::acf_path(workshop_content_dir).filter(|p| p.is_file()).map(|p| {
        let backup = p.with_file_name(format!("appworkshop_{app}.acf.tkmm-backup-{now}"));
        (p, backup)
    });
    Ok(ResetPlan { delete, acf })
}

/// Carry out a [`ResetPlan`]. Steam must be closed (it rewrites these files while running).
/// The manifest is moved, never deleted.
pub fn apply_reset(plan: &ResetPlan) -> Result<(), String> {
    for p in &plan.delete {
        let r = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        if let Err(e) = r {
            if p.exists() {
                return Err(t!("repair-delete-failed", path = p.display().to_string(), error = e.to_string()));
            }
        }
    }
    if let Some((acf, backup)) = &plan.acf {
        std::fs::rename(acf, backup).map_err(|e| t!("repair-delete-failed", path = acf.display().to_string(), error = e.to_string()))?;
    }
    Ok(())
}

/// Stage 3, after the player agreed: close Steam, apply `plan`, start Steam, follow the fresh
/// downloads. Blocking; for a worker thread.
pub fn run_reset(ctx: &AppContext, items: Vec<RepairItem>, plan: ResetPlan, emit: &mut dyn FnMut(RepairEvent)) -> RepairOutcome {
    if let Some(ws) = ctx.game_paths().workshop_dir {
        if let Err(e) = check_space(Path::new(&ws), &items) {
            return RepairOutcome::Failed(e);
        }
    }
    emit(RepairEvent::Stage(t!("repair-stage-close-steam")));
    if let Err(e) = steam::close(Duration::from_secs(90)) {
        return RepairOutcome::Failed(e);
    }
    emit(RepairEvent::Stage(t!("repair-stage-delete")));
    if let Err(e) = apply_reset(&plan) {
        return RepairOutcome::Failed(e);
    }
    emit(RepairEvent::Stage(t!("repair-stage-start-steam")));
    if let Err(e) = steam::start() {
        return RepairOutcome::Failed(e);
    }
    // Steam needs a while after start before it accepts API clients; retry the helper.
    let total: u64 = items.iter().map(|i| i.expected_bytes.unwrap_or(0)).sum();
    emit(RepairEvent::Stage(t!("repair-stage-redownload", count = items.len(), size = format_bytes(total))));
    let started = Instant::now();
    loop {
        // A fresh download of several GB: give it time (Steam keeps going if this gives up).
        match helper_pass(&items, Mode::Download, Duration::from_secs(3 * 3600), emit) {
            Ok(()) => break,
            Err(e) if started.elapsed() < Duration::from_secs(180) => {
                eprintln!("repair: Steam not ready yet: {e}");
                std::thread::sleep(Duration::from_secs(5));
            }
            Err(e) => return RepairOutcome::Failed(t!("repair-steam-not-back", error = e)),
        }
    }
    let mut why = Vec::new();
    let left: Vec<RepairItem> = items
        .iter()
        .filter(|i| match still_broken(&item_entries(ctx, i.id)) {
            Some(reason) => {
                why.push(t!("repair-still-broken", title = &i.title, reason = reason));
                true
            }
            None => false,
        })
        .cloned()
        .collect();
    if left.is_empty() {
        RepairOutcome::Fixed(items.iter().map(|i| i.id).collect())
    } else {
        RepairOutcome::Failed(why.join("\n"))
    }
}

/// The repair items for these mods: one per Workshop item with a damaged or unfinished pack.
pub fn items_for<'a>(mods: impl IntoIterator<Item = &'a ModEntry>, title: impl Fn(&str) -> String) -> Vec<RepairItem> {
    let mut out: Vec<RepairItem> = Vec::new();
    for m in mods {
        let (Some(id), Some(v)) = (m.workshop_id.as_deref().and_then(|s| s.parse::<u64>().ok()), pack_health::verdict(m)) else { continue };
        if m.source != ModSource::Workshop {
            continue;
        }
        match out.iter_mut().find(|i| i.id == id) {
            Some(i) => i.expected_bytes = i.expected_bytes.max(v.expected_bytes),
            None => out.push(RepairItem { id, title: title(&id.to_string()), expected_bytes: v.expected_bytes }),
        }
    }
    out
}

/// The Steam client itself: is it running, close it, start it.
pub mod steam {
    use crate::t;
    use core::ffi::c_void;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(key: isize, sub_key: *const u16, value: *const u16, flags: u32, typ: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn reg_dword(sub: &str, name: &str) -> Option<u32> {
        let (k, n) = (wide(sub), wide(name));
        let (mut data, mut len) = (0u32, 4u32);
        let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), 0x10, std::ptr::null_mut(), (&mut data as *mut u32).cast(), &mut len) };
        (rc == 0).then_some(data)
    }

    fn reg_string(sub: &str, name: &str) -> Option<String> {
        let (k, n) = (wide(sub), wide(name));
        let mut buf = vec![0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), 0x02, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len) };
        if rc != 0 {
            return None;
        }
        let chars = (len as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..chars.min(buf.len())]))
    }

    /// Steam.exe from `HKCU\Software\Valve\Steam\SteamExe`.
    pub fn exe() -> Option<PathBuf> {
        reg_string(r"Software\Valve\Steam", "SteamExe").map(|s| PathBuf::from(s.replace('/', "\\"))).filter(|p| p.is_file())
    }

    /// Whether the Steam client runs (its `ActiveProcess\pid` is a live process).
    pub fn running() -> bool {
        reg_dword(r"Software\Valve\Steam\ActiveProcess", "pid")
            .filter(|pid| *pid != 0)
            .and_then(crate::winproc::ProcHandle::open)
            .map(|h| h.is_running())
            .unwrap_or(false)
    }

    /// Ask Steam to quit (`steam.exe -shutdown`) and wait until it has.
    pub fn close(max: Duration) -> Result<(), String> {
        if !running() {
            return Ok(());
        }
        let exe = exe().ok_or_else(|| t!("repair-no-steam-exe"))?;
        std::process::Command::new(&exe).arg("-shutdown").spawn().map_err(|e| t!("repair-close-steam-failed", error = e.to_string()))?;
        let start = Instant::now();
        while running() {
            if start.elapsed() > max {
                return Err(t!("repair-close-steam-timeout"));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        // Steam's helper processes let go of their files a moment later.
        std::thread::sleep(Duration::from_secs(3));
        Ok(())
    }

    /// Start the Steam client.
    pub fn start() -> Result<(), String> {
        let exe = exe().ok_or_else(|| t!("repair-no-steam-exe"))?;
        std::process::Command::new(&exe).spawn().map(|_| ()).map_err(|e| t!("repair-start-steam-failed", error = e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_health::PackProblem;

    const GB: u64 = 1 << 30;

    fn item(id: u64) -> RepairItem {
        RepairItem { id, title: format!("Item {id}"), expected_bytes: Some(GB) }
    }

    fn good(id: u64) -> ModEntry {
        ModEntry { workshop_id: Some(id.to_string()), ..crate::packs::tests::sample_entry() }
    }

    fn cut(id: u64) -> ModEntry {
        ModEntry { integrity: Some(PackProblem::Truncated { have: GB / 2, need: GB }), ..good(id) }
    }

    #[test]
    fn stage_one_fixes_and_stops() {
        let fixed = std::cell::Cell::new(false);
        let mut modes = Vec::new();
        let out = run_with(vec![item(1)], &mut |_| {}, &|id| vec![if fixed.get() { good(id) } else { cut(id) }], None, &mut |_, mode, _| {
            modes.push(mode);
            fixed.set(true);
            Ok(())
        });
        assert_eq!(out, RepairOutcome::Fixed(vec![1]));
        assert_eq!(modes, vec![Mode::Download]);
    }

    #[test]
    fn stage_two_runs_only_for_what_is_left() {
        // Item 1 is fixed by the download; item 2 only by resubscribing.
        let passes = std::cell::RefCell::new(Vec::<(Mode, Vec<u64>)>::new());
        let out = run_with(
            vec![item(1), item(2)],
            &mut |_| {},
            &|id| {
                let p = passes.borrow();
                let ok = match id {
                    1 => !p.is_empty(),
                    _ => p.iter().any(|(m, _)| *m == Mode::Resubscribe),
                };
                vec![if ok { good(id) } else { cut(id) }]
            },
            None,
            &mut |items, mode, _| {
                passes.borrow_mut().push((mode, items.iter().map(|i| i.id).collect()));
                Ok(())
            },
        );
        assert_eq!(out, RepairOutcome::Fixed(vec![1, 2]));
        assert_eq!(*passes.borrow(), vec![(Mode::Download, vec![1, 2]), (Mode::Resubscribe, vec![2])]);
    }

    #[test]
    fn unfixable_items_ask_for_the_reset() {
        let mut stages = Vec::new();
        let out = run_with(vec![item(7)], &mut |e| stages.push(e), &|id| vec![cut(id)], None, &mut |_, _, _| Ok(()));
        match out {
            RepairOutcome::NeedsReset { items, fixed, why } => {
                assert_eq!(items, vec![item(7)]);
                assert!(fixed.is_empty());
                assert!(why[0].contains("Item 7") && why[0].contains("Partial download"), "{why:?}");
            }
            o => panic!("{o:?}"),
        }
        assert_eq!(stages.len(), 2);
        // Steam not running: straight to the reset offer, with the reason.
        let out = run_with(vec![item(7)], &mut |_| {}, &|id| vec![cut(id)], None, &mut |_, _, _| Err("Steam is not running".into()));
        assert!(matches!(out, RepairOutcome::NeedsReset { why, .. } if why == vec!["Steam is not running".to_string()]));
        // A folder Steam emptied is not "fixed".
        assert!(still_broken(&[]).is_some());
    }

    #[test]
    fn no_room_stops_before_steam_is_asked() {
        let huge = RepairItem { expected_bytes: Some(u64::MAX / 4), ..item(1) };
        let out = run_with(vec![huge], &mut |_| {}, &|id| vec![cut(id)], Some(std::env::temp_dir()), &mut |_, _, _| panic!("must not ask Steam"));
        assert!(matches!(&out, RepairOutcome::Failed(m) if m.contains("free")), "{out:?}");
    }

    /// A fake Steam library: `<tmp>\steamapps\workshop\{content,downloads}\779340\<id>` plus the
    /// manifest and a download state file. Never the real one.
    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("SteamLibrary").join("steamapps").join("workshop");
        let content = ws.join("content").join("779340");
        for id in ["2884494238", "3012008202", "111"] {
            std::fs::create_dir_all(content.join(id)).unwrap();
            std::fs::write(content.join(id).join("x.pack"), b"PFH5").unwrap();
        }
        let dl = ws.join("downloads").join("779340").join("2884494238");
        std::fs::create_dir_all(&dl).unwrap();
        std::fs::write(dl.join("part"), vec![1u8; 10]).unwrap();
        std::fs::write(ws.join("downloads").join("state_779340_2884494238.patch"), b"x").unwrap();
        std::fs::write(ws.join("downloads").join("state_779340_28844942380.patch"), b"other item").unwrap();
        std::fs::write(ws.join("appworkshop_779340.acf"), b"\"AppWorkshop\"\n{\n}\n").unwrap();
        (tmp, content)
    }

    #[test]
    fn reset_plan_and_apply_on_a_fixture_library() {
        let (_tmp, content) = fixture();
        let ws = content.parent().unwrap().parent().unwrap().to_path_buf();
        let plan = plan_reset(&content, &[2884494238, 3012008202], 1_800_000_000).unwrap();
        let mut del = plan.delete.clone();
        del.sort();
        let mut want = vec![
            content.join("2884494238"),
            ws.join("downloads").join("779340").join("2884494238"),
            ws.join("downloads").join("state_779340_2884494238.patch"),
            content.join("3012008202"),
        ];
        want.sort();
        assert_eq!(del, want);
        let (acf, backup) = plan.acf.clone().unwrap();
        assert_eq!(backup, ws.join("appworkshop_779340.acf.tkmm-backup-1800000000"));
        apply_reset(&plan).unwrap();
        assert!(!content.join("2884494238").exists() && !content.join("3012008202").exists());
        // Other items, other items' state files and the manifest's contents survive.
        assert!(content.join("111").join("x.pack").is_file());
        assert!(ws.join("downloads").join("state_779340_28844942380.patch").is_file());
        assert!(!acf.exists());
        assert_eq!(std::fs::read(&backup).unwrap(), b"\"AppWorkshop\"\n{\n}\n");
    }

    #[test]
    fn reset_refuses_folders_not_shaped_like_steam() {
        let tmp = tempfile::tempdir().unwrap();
        for odd in [tmp.path().to_path_buf(), tmp.path().join("content").join("779340"), tmp.path().join("workshop").join("content").join("12345")] {
            assert!(plan_reset(&odd, &[1], 0).is_err(), "{}", odd.display());
        }
    }

    #[test]
    fn items_group_packs_per_workshop_item() {
        let mods = [cut(5), ModEntry { file: "b.pack".into(), integrity: Some(PackProblem::Truncated { have: 1, need: 3 * GB }), ..good(5) }, good(6)];
        let items = items_for(&mods, |id| format!("T{id}"));
        assert_eq!(items, vec![RepairItem { id: 5, title: "T5".into(), expected_bytes: Some(3 * GB) }]);
    }
}
