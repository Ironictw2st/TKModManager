//! "Force update" for Workshop items: ask Steam to download the newest version of an item now
//! (ISteamUGC::DownloadItem, high priority) instead of whenever it next gets round to it.
//!
//! The Steam API ties the calling process to an app id and makes Steam show the user as
//! playing it, so this never runs inside the manager itself: the manager starts a copy of
//! itself with `--steam-download <id,id,...>`, which loads Valve's redistributable
//! `steam_api64.dll` (shipped next to the exe) at run time, does the downloads, prints one JSON
//! line per event on stdout and exits. Loading the DLL dynamically keeps it out of the
//! manager's import table, so a missing DLL only disables this feature.
//!
//! The helper has four modes (see [`Mode`]): download (the default), resubscribe (unsubscribe
//! and subscribe again, then download: the second step of "Repair download"), subscribe
//! (for an imported profile) and inspect (read-only: report what Steam says about each item).

use crate::t;
use core::ffi::c_void;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const HELPER_FLAG: &str = "--steam-download";
pub const DLL_NAME: &str = "steam_api64.dll";

const STATE_SUBSCRIBED: u32 = 1;
const STATE_INSTALLED: u32 = 4;
const STATE_NEEDS_UPDATE: u32 = 8;
const STATE_DOWNLOADING: u32 = 16;
const STATE_DOWNLOAD_PENDING: u32 = 32;

/// What the helper does with the items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `DownloadItem` at high priority and follow it.
    Download,
    /// Unsubscribe, subscribe again, then download.
    Resubscribe,
    /// Subscribe to items that are not subscribed yet and leave the download to Steam.
    Subscribe,
    /// Read-only: one `State` per item.
    Inspect,
}

impl Mode {
    pub fn arg(self) -> &'static str {
        match self {
            Mode::Download => "download",
            Mode::Resubscribe => "resubscribe",
            Mode::Subscribe => "subscribe",
            Mode::Inspect => "inspect",
        }
    }
    pub fn parse(arg: Option<&str>) -> Mode {
        match arg {
            Some("resubscribe") => Mode::Resubscribe,
            Some("subscribe") => Mode::Subscribe,
            Some("inspect") => Mode::Inspect,
            _ => Mode::Download,
        }
    }
}

/// What Steam reports about one item (`Mode::Inspect`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ItemState {
    /// `EItemState` bits.
    pub state: u32,
    /// `GetItemInstallInfo`: size on disk and the installed version's time stamp.
    pub size_on_disk: Option<u64>,
    pub install_time: Option<u64>,
    /// `GetItemDownloadInfo` while something is queued or downloading.
    pub done: u64,
    pub total: u64,
}

impl ItemState {
    pub fn pending_update(&self) -> Option<bool> {
        if self.busy() || self.needs_update() {
            Some(true)
        } else if self.state & STATE_INSTALLED != 0 {
            Some(false)
        } else {
            None
        }
    }

    pub fn subscribed(&self) -> bool {
        self.state & STATE_SUBSCRIBED != 0
    }
    pub fn busy(&self) -> bool {
        self.state & (STATE_DOWNLOADING | STATE_DOWNLOAD_PENDING) != 0
    }
    pub fn needs_update(&self) -> bool {
        self.state & STATE_NEEDS_UPDATE != 0
    }
    /// Plain English for the mod report ("subscribed, installed, NEEDS UPDATE, ...").
    pub fn describe(&self) -> String {
        let mut bits: Vec<String> = Vec::new();
        bits.push(if self.subscribed() { "subscribed".into() } else { "NOT subscribed".into() });
        bits.push(if self.state & STATE_INSTALLED != 0 { "installed".into() } else { "not installed".into() });
        if self.needs_update() {
            bits.push("NEEDS UPDATE".into());
        }
        if self.state & STATE_DOWNLOADING != 0 {
            bits.push("downloading".into());
        } else if self.state & STATE_DOWNLOAD_PENDING != 0 {
            bits.push("download queued".into());
        }
        if self.total > 0 {
            bits.push(format!("{} of {} downloaded", crate::fmt::format_bytes(self.done), crate::fmt::format_bytes(self.total)));
        }
        if let Some(sz) = self.size_on_disk {
            bits.push(format!("{} on disk by Steam's count", crate::fmt::format_bytes(sz)));
        }
        bits.join(", ")
    }
}

/// One line of the helper's output.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum Event {
    Progress { id: u64, done: u64, total: u64 },
    /// `Mode::Inspect`: what Steam says about the item.
    State { id: u64, info: ItemState },
    /// A step of `Mode::Resubscribe` (shown as the task line).
    Step { id: u64, message: String },
    Finished { id: u64, ok: bool, message: String },
    /// Steam could not be used at all (not running, DLL missing, ...).
    Fatal { message: String },
}

impl Event {
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
    pub fn from_line(line: &str) -> Option<Event> {
        serde_json::from_str(line.trim()).ok()
    }
}

/// `steam_api64.dll` next to the running exe.
pub fn dll_path() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join(DLL_NAME);
    p.is_file().then_some(p)
}

type Hmodule = *mut c_void;

extern "system" {
    fn LoadLibraryW(name: *const u16) -> Hmodule;
    fn GetProcAddress(module: Hmodule, name: *const u8) -> *mut c_void;
}

type InitFlat = unsafe extern "C" fn(err: *mut u8) -> i32;
type NoArgs = unsafe extern "C" fn();
type GetUgc = unsafe extern "C" fn() -> *mut c_void;
type DownloadItem = unsafe extern "C" fn(ugc: *mut c_void, id: u64, high_priority: bool) -> bool;
type GetItemState = unsafe extern "C" fn(ugc: *mut c_void, id: u64) -> u32;
type GetItemDownloadInfo = unsafe extern "C" fn(ugc: *mut c_void, id: u64, done: *mut u64, total: *mut u64) -> bool;
type GetItemInstallInfo = unsafe extern "C" fn(ugc: *mut c_void, id: u64, size: *mut u64, folder: *mut u8, folder_len: u32, stamp: *mut u32) -> bool;
type SubscribeCall = unsafe extern "C" fn(ugc: *mut c_void, id: u64) -> u64;

/// An initialised Steam API session (shut down on drop).
pub struct Steam {
    ugc: *mut c_void,
    shutdown: NoArgs,
    run_callbacks: NoArgs,
    download_item: DownloadItem,
    item_state: GetItemState,
    download_info: GetItemDownloadInfo,
    install_info: GetItemInstallInfo,
    subscribe: SubscribeCall,
    unsubscribe: SubscribeCall,
}

unsafe fn sym<T>(lib: Hmodule, name: &str) -> Result<T, String> {
    let c = format!("{name}\0");
    let p = GetProcAddress(lib, c.as_ptr());
    if p.is_null() {
        return Err(format!("{DLL_NAME} has no {name} (outdated DLL?)"));
    }
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&p))
}

impl Steam {
    /// Load the DLL and connect to the running Steam client as Three Kingdoms. The caller must
    /// have `SteamAppId=779340` in the environment.
    pub fn init(dll: &Path) -> Result<Steam, String> {
        let wide: Vec<u16> = dll.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
        unsafe {
            let lib = LoadLibraryW(wide.as_ptr());
            if lib.is_null() {
                return Err(format!("cannot load {}", dll.display()));
            }
            let init: InitFlat = sym(lib, "SteamAPI_InitFlat")?;
            let get_ugc: GetUgc = sym(lib, "SteamAPI_SteamUGC_v021")?;
            let shutdown: NoArgs = sym(lib, "SteamAPI_Shutdown")?;
            let run_callbacks: NoArgs = sym(lib, "SteamAPI_RunCallbacks")?;
            let download_item: DownloadItem = sym(lib, "SteamAPI_ISteamUGC_DownloadItem")?;
            let item_state: GetItemState = sym(lib, "SteamAPI_ISteamUGC_GetItemState")?;
            let download_info: GetItemDownloadInfo = sym(lib, "SteamAPI_ISteamUGC_GetItemDownloadInfo")?;
            let install_info: GetItemInstallInfo = sym(lib, "SteamAPI_ISteamUGC_GetItemInstallInfo")?;
            let subscribe: SubscribeCall = sym(lib, "SteamAPI_ISteamUGC_SubscribeItem")?;
            let unsubscribe: SubscribeCall = sym(lib, "SteamAPI_ISteamUGC_UnsubscribeItem")?;
            let mut err = [0u8; 1024];
            let code = init(err.as_mut_ptr());
            if code != 0 {
                let len = err.iter().position(|b| *b == 0).unwrap_or(0);
                let text = String::from_utf8_lossy(&err[..len]).into_owned();
                return Err(match code {
                    2 => t!("steam-not-running"),
                    3 => t!("steam-out-of-date"),
                    _ if !text.is_empty() => format!("Steam: {text}"),
                    _ => t!("steam-init-failed", code = code as i64),
                });
            }
            let ugc = get_ugc();
            if ugc.is_null() {
                shutdown();
                return Err(t!("steam-no-ugc"));
            }
            // Only a fully initialised session exists as a `Steam`, so `Drop` (SteamAPI_Shutdown)
            // runs exactly once, at the end of the session.
            Ok(Steam { ugc, shutdown, run_callbacks, download_item, item_state, download_info, install_info, subscribe, unsubscribe })
        }
    }

    fn state(&self, id: u64) -> u32 {
        unsafe { (self.item_state)(self.ugc, id) }
    }

    fn progress(&self, id: u64) -> Option<(u64, u64)> {
        let (mut done, mut total) = (0u64, 0u64);
        unsafe { (self.download_info)(self.ugc, id, &mut done, &mut total) }.then_some((done, total))
    }

    /// Read-only snapshot of what Steam knows about `id`.
    pub fn inspect(&self, id: u64) -> ItemState {
        unsafe { (self.run_callbacks)() };
        let (mut size, mut stamp) = (0u64, 0u32);
        let mut folder = [0u8; 1024];
        let installed = unsafe { (self.install_info)(self.ugc, id, &mut size, folder.as_mut_ptr(), folder.len() as u32, &mut stamp) };
        let (done, total) = self.progress(id).unwrap_or((0, 0));
        ItemState {
            state: self.state(id),
            size_on_disk: installed.then_some(size),
            install_time: (installed && stamp > 0).then_some(u64::from(stamp)),
            done,
            total,
        }
    }

    /// Wait (pumping callbacks) until `pred` holds for the item state, at most `max`.
    fn wait_state(&self, id: u64, max: Duration, pred: impl Fn(u32) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < max {
            unsafe { (self.run_callbacks)() };
            if pred(self.state(id)) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        false
    }

    /// Unsubscribe and subscribe again: Steam then treats the item as a new download instead
    /// of patching the broken copy. Emits a `Step` per stage and a `Finished` only on failure;
    /// returns whether the item is subscribed again.
    pub fn resubscribe(&self, id: u64, emit: &mut dyn FnMut(Event)) -> bool {
        emit(Event::Step { id, message: t!("steam-step-unsubscribe") });
        unsafe { (self.unsubscribe)(self.ugc, id) };
        // Steam may be slow to drop the flag; carry on after a while either way.
        let _ = self.wait_state(id, Duration::from_secs(30), |s| s & STATE_SUBSCRIBED == 0);
        emit(Event::Step { id, message: t!("steam-step-subscribe") });
        unsafe { (self.subscribe)(self.ugc, id) };
        if !self.wait_state(id, Duration::from_secs(60), |s| s & STATE_SUBSCRIBED != 0) {
            emit(Event::Finished { id, ok: false, message: t!("steam-resubscribe-failed") });
            return false;
        }
        true
    }

    /// Subscribe to every item at once and wait until Steam has them all, or `timeout` passes.
    /// Emits one `Finished` per id. Steam downloads them by itself afterwards, so this process
    /// does not have to count as the running game for hours.
    pub fn subscribe_all(&self, ids: &[u64], timeout: Duration, emit: &mut dyn FnMut(Event)) {
        for &id in ids.iter().filter(|&&id| self.state(id) & STATE_SUBSCRIBED == 0) {
            unsafe { (self.subscribe)(self.ugc, id) };
        }
        let start = Instant::now();
        for &id in ids {
            let ok = self.wait_state(id, timeout.saturating_sub(start.elapsed()).max(Duration::from_millis(1)), |s| s & STATE_SUBSCRIBED != 0);
            emit(Event::Finished { id, ok, message: if ok { String::new() } else { t!("steam-not-subscribed") } });
        }
    }

    /// Queue high-priority downloads and follow them until each one settles or `timeout`
    /// passes. Emits progress and one `Finished` per id.
    pub fn force_download(&self, ids: &[u64], timeout: Duration, emit: &mut dyn FnMut(Event)) {
        struct Job {
            id: u64,
            started: Instant,
            seen_busy: bool,
            last: (u64, u64),
            finished: bool,
        }
        let mut jobs: Vec<Job> = Vec::new();
        for &id in ids {
            if unsafe { (self.download_item)(self.ugc, id, true) } {
                jobs.push(Job { id, started: Instant::now(), seen_busy: false, last: (0, 0), finished: false });
            } else {
                emit(Event::Finished { id, ok: false, message: t!("steam-download-refused") });
            }
        }
        let begin = Instant::now();
        while jobs.iter().any(|j| !j.finished) {
            unsafe { (self.run_callbacks)() };
            for j in jobs.iter_mut().filter(|j| !j.finished) {
                let state = self.state(j.id);
                let busy = state & (STATE_DOWNLOADING | STATE_DOWNLOAD_PENDING) != 0;
                j.seen_busy |= busy;
                if let Some(p) = self.progress(j.id).filter(|p| p.1 > 0 && *p != j.last) {
                    j.last = p;
                    emit(Event::Progress { id: j.id, done: p.0, total: p.1 });
                }
                if let Some((ok, message)) = settled(state, j.seen_busy, j.started.elapsed()) {
                    j.finished = true;
                    emit(Event::Finished { id: j.id, ok, message });
                }
            }
            if begin.elapsed() > timeout {
                for j in jobs.iter_mut().filter(|j| !j.finished) {
                    j.finished = true;
                    emit(Event::Finished { id: j.id, ok: false, message: t!("steam-download-timeout") });
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

impl Drop for Steam {
    fn drop(&mut self) {
        unsafe { (self.shutdown)() };
    }
}

/// Has a download settled, given the item state? Steam may take a moment to flag a freshly
/// queued item as pending, so an idle state only counts once it was seen busy or a few
/// seconds have passed.
pub fn settled(state: u32, seen_busy: bool, elapsed: Duration) -> Option<(bool, String)> {
    let busy = state & (STATE_DOWNLOADING | STATE_DOWNLOAD_PENDING) != 0;
    if busy || (!seen_busy && elapsed < Duration::from_secs(5)) {
        return None;
    }
    if state & STATE_INSTALLED != 0 && state & STATE_NEEDS_UPDATE == 0 {
        let msg = if seen_busy { t!("steam-download-updated") } else { t!("steam-download-current") };
        return Some((true, msg));
    }
    if state & STATE_SUBSCRIBED == 0 {
        return Some((false, t!("steam-not-subscribed")));
    }
    Some((false, t!("steam-download-unfinished", state = format!("{state:#x}"))))
}

/// Body of the helper process: `ids` from the command line, events on stdout.
pub fn run_helper(ids: &[u64]) -> i32 {
    run_helper_mode(ids, Mode::Download, DEFAULT_TIMEOUT)
}

/// How long a download may take before the helper gives up on it.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// How long Steam may take to accept a list of new subscriptions.
pub const SUBSCRIBE_TIMEOUT: Duration = Duration::from_secs(45);

/// [`run_helper`] for any mode.
pub fn run_helper_mode(ids: &[u64], mode: Mode, timeout: Duration) -> i32 {
    let mut out = |e: Event| {
        use std::io::Write;
        let mut so = std::io::stdout().lock();
        let _ = writeln!(so, "{}", e.to_line());
        let _ = so.flush();
    };
    let Some(dll) = dll_path() else {
        out(Event::Fatal { message: format!("{DLL_NAME} is missing next to the manager") });
        return 2;
    };
    match Steam::init(&dll) {
        Ok(steam) => {
            match mode {
                Mode::Download => steam.force_download(ids, timeout, &mut out),
                Mode::Inspect => {
                    for &id in ids {
                        out(Event::State { id, info: steam.inspect(id) });
                    }
                }
                Mode::Subscribe => steam.subscribe_all(ids, timeout, &mut out),
                Mode::Resubscribe => {
                    let again: Vec<u64> = ids.iter().copied().filter(|&id| steam.resubscribe(id, &mut out)).collect();
                    steam.force_download(&again, timeout, &mut out);
                }
            }
            0
        }
        Err(message) => {
            out(Event::Fatal { message });
            1
        }
    }
}

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(key: isize, sub_key: *const u16, value: *const u16, flags: u32, typ: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
}

/// Steam's own flag for "Three Kingdoms is running" (`HKCU\Software\Valve\Steam\Apps\<id>\Running`).
/// `None` when it cannot be read (Steam not installed for this user).
pub fn steam_app_running() -> Option<bool> {
    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x10;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let key = wide(&format!("Software\\Valve\\Steam\\Apps\\{}",crate::paths::STEAM_APP_ID));
    let name = wide("Running");
    let (mut data, mut len) = (0u32, 4u32);
    let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut data as *mut u32).cast(), &mut len) };
    (rc == 0).then_some(data != 0)
}

/// After the helper exits, wait until Steam no longer counts the game as running, so the real
/// game does not start while Steam is still closing the helper's session (the game's DLC
/// check can come back empty then). At least `min`, at most `max`. Blocking.
pub fn wait_until_released(min: Duration, max: Duration) {
    let start = Instant::now();
    std::thread::sleep(min.min(max));
    while start.elapsed() < max && steam_app_running() == Some(true) {
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Parse the helper's argument: comma-separated Workshop ids.
pub fn parse_ids(arg: &str) -> Vec<u64> {
    arg.split(',').filter_map(|s| s.trim().parse().ok()).collect()
}

/// The Steam client can report "installed" for an old author snapshot. Keep the
/// target across the download, even if Steam rewrites both IDs to the old one.
fn verified(before: Option<&crate::steam_acf::AcfItem>, after: Option<&crate::steam_acf::AcfItem>) -> bool {
    if after.is_some_and(|a| a.evidence.mismatch()) {
        return false;
    }
    let Some(old) = before.filter(|a| a.evidence.mismatch()) else { return true };
    let Some(new) = after else { return false };
    new.evidence.manifest == old.evidence.latest_manifest
        || (new.evidence.manifest.is_some() && new.evidence.manifest == new.evidence.latest_manifest
            && matches!((new.installed, old.latest), (Some(i), Some(l)) if i > l))
}

/// What a finished download must look like: the published version's size and date
/// (`workshop::WorkshopItem`, keyed by id) and where Steam keeps the items.
pub struct Expected<'a> {
    pub workshop_dir: Option<&'a Path>,
    pub published: &'a std::collections::HashMap<String, crate::workshop::WorkshopItem>,
}

impl Expected<'_> {
    fn acf(&self) -> std::collections::HashMap<String, crate::steam_acf::AcfItem> {
        self.workshop_dir.map(crate::steam_acf::workshop_items).unwrap_or_default()
    }

    /// The installed files cannot be the published version: `(on disk, published)` bytes.
    fn older_files(&self, id: &str, acf: &std::collections::HashMap<String, crate::steam_acf::AcfItem>) -> Option<(u64, u64)> {
        let w = self.published.get(id)?;
        let have = crate::pack_health::folder_bytes(&self.workshop_dir?.join(id));
        // `published` was read just before the download, so the fresh files' date proves nothing.
        w.size_rules_out(have, acf.get(id).and_then(|a| a.installed), 0).then_some((have, w.file_size))
    }
}

/// Force update with checks. Progress is forwarded immediately; each item's `Finished` only
/// after the helper exits and Steam has had a moment to write its Workshop record, and only
/// as a success when Steam's record names the requested version and the files on disk have
/// the published size. Steam can install an older snapshot of an item and rewrite its record
/// to match it; such items are unsubscribed and subscribed again (Steam then downloads the
/// item from scratch, which fixes it) and checked once more.
pub fn spawn_helper(ids: &[u64], expected: &Expected, on_event: &mut dyn FnMut(Event)) -> Result<(), String> {
    let before = expected.acf();
    let mut finished = Vec::new();
    spawn_helper_mode(ids, Mode::Download, DEFAULT_TIMEOUT, &mut |e| match e {
        Event::Finished { .. } => finished.push(e),
        _ => on_event(e),
    })?;
    let start = Instant::now();
    let after = loop {
        let after = expected.acf();
        if start.elapsed() >= Duration::from_secs(5) || finished.iter().all(|e| {
            let Event::Finished { id, ok: true, .. } = e else { return true };
            let key = id.to_string();
            verified(before.get(&key), after.get(&key))
        }) {
            break after;
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let mut older: Vec<u64> = Vec::new();
    let mut done = Vec::new();
    for mut event in finished {
        if let Event::Finished { id, ok, message } = &mut event {
            let key = id.to_string();
            if *ok && expected.older_files(&key, &after).is_some() {
                older.push(*id);
                continue;
            }
            if *ok && !verified(before.get(&key), after.get(&key)) {
                *ok = false;
                *message = t!("steam-version-unverified");
            }
        }
        done.push(event);
    }
    for event in done {
        on_event(event);
    }
    if older.is_empty() {
        return Ok(());
    }
    // Steam called an older snapshot current: start these over from scratch.
    let mut again = Vec::new();
    let r = spawn_helper_mode(&older, Mode::Resubscribe, DEFAULT_TIMEOUT, &mut |e| match e {
        Event::Finished { .. } => again.push(e),
        _ => on_event(e),
    });
    std::thread::sleep(Duration::from_secs(2));
    let acf = expected.acf();
    for id in &older {
        let key = id.to_string();
        let event = match again.iter().find(|e| matches!(e, Event::Finished { id: i, .. } if i == id)) {
            Some(Event::Finished { ok: false, message, .. }) => Event::Finished { id: *id, ok: false, message: message.clone() },
            _ => match expected.older_files(&key, &acf) {
                Some((have, published)) => Event::Finished {
                    id: *id,
                    ok: false,
                    message: t!("steam-older-version", have = crate::fmt::format_bytes(have), published = crate::fmt::format_bytes(published)),
                },
                None if r.is_ok() => Event::Finished { id: *id, ok: true, message: t!("steam-download-redone") },
                None => Event::Finished { id: *id, ok: false, message: r.clone().err().unwrap_or_default() },
            },
        };
        on_event(event);
    }
    Ok(())
}

/// What Steam says about each of `ids` (read-only). Blocking.
pub fn inspect_items(ids: &[u64]) -> Result<std::collections::HashMap<u64, ItemState>, String> {
    let mut out = std::collections::HashMap::new();
    spawn_helper_mode(ids, Mode::Inspect, DEFAULT_TIMEOUT, &mut |e| {
        if let Event::State { id, info } = e {
            out.insert(id, info);
        }
    })?;
    Ok(out)
}

/// [`spawn_helper`] for any mode. Blocking.
pub fn spawn_helper_mode(ids: &[u64], mode: Mode, timeout: Duration, on_event: &mut dyn FnMut(Event)) -> Result<(), String> {
    use std::io::BufRead;
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if dll_path().is_none() {
        return Err(format!("{DLL_NAME} is missing next to the manager; reinstall it to use Force update"));
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let list = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let mut child = std::process::Command::new(exe)
        .args([HELPER_FLAG, &list, mode.arg(), &timeout.as_secs().to_string()])
        .env("SteamAppId", crate::paths::STEAM_APP_ID)
        .env("SteamGameId", crate::paths::STEAM_APP_ID)
        .stdout(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("cannot start the Steam helper: {e}"))?;
    let stdout = child.stdout.take().ok_or("helper has no output")?;
    let mut finished = 0;
    for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(ev) = Event::from_line(&line) {
            match &ev {
                Event::Fatal { message } => {
                    let _ = child.wait();
                    return Err(message.clone());
                }
                Event::Finished { .. } | Event::State { .. } => finished += 1,
                Event::Progress { .. } | Event::Step { .. } => {}
            }
            on_event(ev);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if finished < ids.len() {
        return Err(format!("the Steam helper stopped early ({status})"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_requires_the_target_manifest() {
        use crate::steam_acf::{AcfItem, WorkshopEvidence};
        let old = AcfItem {
            installed: Some(10), latest: Some(20),
            evidence: WorkshopEvidence { manifest: Some(11), latest_manifest: Some(22), ..Default::default() },
            ..Default::default()
        };
        let mut new = old;
        assert!(!verified(Some(&old), Some(&new)));
        assert!(!verified(Some(&old), None));
        new.evidence.latest_manifest = Some(11);
        assert!(!verified(Some(&old), Some(&new)));
        new.evidence.latest_manifest = Some(22);
        new.evidence.manifest = Some(22);
        assert!(verified(Some(&old), Some(&new)));
        new.evidence.latest_manifest = Some(33);
        new.evidence.manifest = Some(33);
        new.installed = Some(30);
        assert!(verified(Some(&old), Some(&new)));
    }

    #[test]
    fn events_round_trip() {
        for e in [
            Event::Progress { id: 1, done: 5, total: 10 },
            Event::Finished { id: 2, ok: true, message: "updated".into() },
            Event::Fatal { message: "no steam".into() },
            Event::Step { id: 3, message: "unsubscribing".into() },
            Event::State { id: 4, info: ItemState { state: 0x19, size_on_disk: Some(5), install_time: None, done: 1, total: 9 } },
        ] {
            assert_eq!(Event::from_line(&e.to_line()), Some(e));
        }
        assert_eq!(Event::from_line("garbage"), None);
    }

    #[test]
    fn settle_rules() {
        let s = Duration::from_secs;
        assert_eq!(settled(STATE_INSTALLED | STATE_DOWNLOADING, true, s(1)), None);
        // Freshly queued, not flagged yet: wait.
        assert_eq!(settled(STATE_INSTALLED | STATE_NEEDS_UPDATE, false, s(1)), None);
        assert_eq!(settled(STATE_INSTALLED, true, s(1)).map(|r| r.0), Some(true));
        assert_eq!(settled(STATE_INSTALLED, false, s(6)).map(|r| r.1), Some("already up to date".to_string()));
        assert_eq!(settled(STATE_SUBSCRIBED | STATE_INSTALLED | STATE_NEEDS_UPDATE, true, s(9)).map(|r| r.0), Some(false));
        assert!(settled(0, true, s(9)).unwrap().1.contains("not subscribed"));
    }

    #[test]
    fn modes_and_state_words() {
        for m in [Mode::Download, Mode::Resubscribe, Mode::Subscribe, Mode::Inspect] {
            assert_eq!(Mode::parse(Some(m.arg())), m);
        }
        assert_eq!(Mode::parse(None), Mode::Download);
        let st = ItemState { state: STATE_SUBSCRIBED | STATE_INSTALLED | STATE_NEEDS_UPDATE | STATE_DOWNLOADING, size_on_disk: None, install_time: None, done: 3 << 29, total: 4 << 30 };
        assert!(st.busy() && st.needs_update() && st.subscribed());
        assert_eq!(st.describe(), "subscribed, installed, NEEDS UPDATE, downloading, 1.5 GB of 4.0 GB downloaded");
    }

    #[test]
    fn parses_id_lists() {
        assert_eq!(parse_ids("1, 22,x,333"), vec![1, 22, 333]);
    }
}
