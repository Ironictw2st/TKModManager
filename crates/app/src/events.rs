//! Worker threads never touch Qt. They send `UiEvent`s over a channel that the GUI thread drains
//! from a short `QTimer` (see `App::pump`).

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use tkmm_core::cli::StartupArgs;
use tkmm_core::conflicts::ConflictReport;
use tkmm_core::coop::{CoopInstall, CoopRelease};
use tkmm_core::dll::{CatalogEntry, DllStatus, InstalledDll, RemoteDll};
use tkmm_core::hash::{PackHash, Progress};
use tkmm_core::launch::{LaunchStatus, SaveGame};
use tkmm_core::nexus::{InstallError, InstallRequest, Installed, User};
use tkmm_core::packs::ModEntry;
use tkmm_core::paths::{GameInstall, GamePaths};
use tkmm_core::se_scan::SeInfo;
use tkmm_core::steam_ugc;
use tkmm_core::update::UpdateMeta;
use tkmm_core::workshop::{CollectionResult, WorkshopItem};

/// What a hashing run was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashPurpose {
    Export,
    Verify,
}

pub enum UiEvent {
    /// `gen` is the scan's generation; a result older than the newest request is discarded, so a
    /// slow scan of the previous game copy cannot overwrite a newer one.
    Scanned { gen: u64, paths: GamePaths, mods: Vec<ModEntry>, installs: Vec<GameInstall> },
    Workshop(HashMap<String, WorkshopItem>),
    SeScan(HashMap<String, SeInfo>),
    Dll(DllStatus),
    /// `true` when it came from the startup check (offer the install in a popup).
    DllRemote(Result<RemoteDll, String>, bool),
    DllCatalog(Result<Vec<CatalogEntry>, String>),
    DllProgress(f64),
    DllInstalled(Result<InstalledDll, String>),
    Launch(LaunchStatus),
    Saves(Vec<SaveGame>),
    HashProgress(Progress),
    Hashed(HashPurpose, Result<Vec<PackHash>, String>),
    Conflicts(ConflictReport),
    Collection(Result<CollectionResult, String>),
    AppUpdate(Result<Option<UpdateMeta>, String>, bool),
    UpdateProgress(f64),
    UpdateInstalled(Result<(), String>),
    Cli(StartupArgs),
    /// Text for the background-task line under the header ("" hides it).
    Task(String),
    /// A Nexus download or archive install finished. `downloaded` = the archive is ours to
    /// delete once it is installed.
    NexusInstalled { result: Result<Installed, InstallError>, archive: std::path::PathBuf, request: InstallRequest, downloaded: bool },
    NexusFailed(String),
    /// Update check of installed Nexus mods: how many have a newer file. `true` = user asked.
    NexusChecked(Result<usize, String>, bool),
    NexusUser(Result<User, String>),
    /// Pre-launch Workshop check: fresh details, and the enabled items with a pending update.
    LaunchChecked { items: HashMap<String, WorkshopItem>, stale: Vec<String> },
    SteamDl(steam_ugc::Event),
    SteamDlDone(Result<(), String>),
    /// Import profile: how many items Steam subscribed to, those it did not, and why it stopped.
    Subscribed { count: usize, failed: Vec<(u64, String)>, error: Option<String> },
    /// "Repair download": a step or download progress, then how it ended. `reset` = stage 3.
    Repair(tkmm_core::repair::RepairEvent),
    RepairDone { outcome: tkmm_core::repair::RepairOutcome, reset: bool },
    /// "Create mod report" finished: the file it wrote.
    Report(Result<std::path::PathBuf, String>),
    /// "Send report" finished (message for the user, or why it failed).
    ReportSent(Result<String, String>),
    /// Three Kingdoms Coop found in the game folder (None = not installed).
    Coop(Option<CoopInstall>),
    /// Newest Coop release (None = no release with a Setup). `true` = the startup check.
    CoopRemote(Result<Option<CoopRelease>, String>, bool),
    CoopProgress(f64),
    TkfaProgress(f64),
    /// Three Kingdoms For All's DLL: Ok(true) = installed, Ok(false) = already the newest.
    TkfaDone(Result<bool, String>),
    /// Setup was downloaded, verified and has exited: its exit code, or why it never ran.
    CoopSetupDone(Result<u32, String>),
}

#[derive(Clone)]
pub struct Bus(Sender<UiEvent>);

impl Bus {
    pub fn new() -> (Bus, Receiver<UiEvent>) {
        let (tx, rx) = channel();
        (Bus(tx), rx)
    }

    pub fn send(&self, e: UiEvent) {
        let _ = self.0.send(e);
    }

    /// Run `f` on a new thread and deliver its event.
    pub fn spawn(&self, f: impl FnOnce(&Bus) -> Option<UiEvent> + Send + 'static) {
        let bus = self.clone();
        std::thread::spawn(move || {
            if let Some(e) = f(&bus) {
                bus.send(e);
            }
        });
    }
}
