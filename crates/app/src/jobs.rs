//! Installs from Nexus Mods (nxm:// links and archives on disk), switching between installed
//! Nexus files, and "Force update" of Workshop items through the Steam helper process.

use crate::app::{App, DIRTY_ALL, DIRTY_DETAILS, DIRTY_LAUNCH, DIRTY_LIST};
use crate::events::UiEvent;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tkmm_core::nexus::{self, InstallError, InstallRequest, Installed};
use tkmm_core::pack_health::Severity;
use tkmm_core::steam_ugc::{self, Event};

impl App {
    pub unsafe fn set_task(&self, text: &str) {
        self.task_label.set_text(&qt_core::qs(text));
        self.task_label.set_visible(!text.is_empty());
        self.task_expires.set(None);
    }

    /// A result line that goes away by itself after a few seconds.
    pub unsafe fn set_task_done(&self, text: &str) {
        self.set_task(text);
        self.task_expires.set(Some(std::time::Instant::now() + std::time::Duration::from_secs(10)));
    }

    /// A "Mod Manager Download" link from nexusmods.com.
    pub unsafe fn install_nxm(self: &Rc<Self>, url: &str) {
        let link = match nexus::parse_nxm(url) {
            Ok(l) => l,
            Err(e) => return crate::dialogs::error(&self.window, &t!("jobs-nxm-bad-link", error = e)),
        };
        let key = self.ctx.settings().nexus_api_key;
        if key.trim().is_empty() {
            crate::dialogs::error(
                &self.window,
                &t!("jobs-nexus-no-key"),
            );
            self.open_settings(crate::settings_ui::Section::Nexus);
            return;
        }
        self.set_task(&t!("jobs-nexus-fetching", mod_id = link.mod_id.to_string(), file_id = link.file_id.to_string()));
        self.bus.spawn(move |bus| {
            let b = bus.clone();
            let progress = move |f: f64| b.send(UiEvent::Task(t!("jobs-nexus-downloading", percent = (f * 100.0).round())));
            match nexus::download(&key, &link, &progress) {
                Ok(d) => {
                    bus.send(UiEvent::Task(t!("jobs-nexus-installing", name = &d.request.mod_name)));
                    let result = nexus::install_archive(&nexus::root(), &d.archive, &d.request, None);
                    Some(UiEvent::NexusInstalled { result, archive: d.archive, request: d.request, downloaded: true })
                }
                Err(e) => Some(UiEvent::NexusFailed(e)),
            }
        });
    }

    /// "Install from archive…": a zip/7z/rar picked from disk (or dropped on the window).
    pub unsafe fn install_archive_file(self: &Rc<Self>, path: &Path) {
        let request = nexus::request_for_local(path);
        self.run_install(path.to_path_buf(), request, None, false);
    }

    pub unsafe fn pick_archive(self: &Rc<Self>) {
        let file = qt_widgets::QFileDialog::get_open_file_name_4a(
            &self.window,
            &qt_core::qs(t!("jobs-archive-title")),
            &qt_core::qs(""),
            &qt_core::qs(format!("{} (*.zip *.7z *.rar);;{} (*.*)", t!("jobs-archive-filter"), t!("jobs-all-files"))),
        )
        .to_std_string();
        if !file.is_empty() {
            self.install_archive_file(Path::new(&file));
        }
    }

    unsafe fn run_install(self: &Rc<Self>, archive: PathBuf, request: InstallRequest, variant: Option<String>, downloaded: bool) {
        self.set_task(&t!("jobs-installing", name = if request.mod_name.is_empty() { &request.slot } else { &request.mod_name }));
        self.bus.spawn(move |_| {
            let result = nexus::install_archive(&nexus::root(), &archive, &request, variant.as_deref());
            Some(UiEvent::NexusInstalled { result, archive, request, downloaded })
        });
    }

    pub unsafe fn on_nexus_installed(self: &Rc<Self>, result: Result<Installed, InstallError>, archive: PathBuf, request: InstallRequest, downloaded: bool) {
        match result {
            Ok(done) => {
                if downloaded {
                    let _ = std::fs::remove_file(&archive);
                }
                // Enable packs that are new to the list; a re-install or another version of an
                // installed mod keeps the state the profile already has.
                let keys: Vec<String> = {
                    let st = self.st.borrow();
                    done.packs.iter().map(|p| format!("nx:{}/{}", done.slot, p)).filter(|k| !st.by_key.contains_key(k)).collect()
                };
                self.pending_enable.borrow_mut().extend(keys);
                let name = if done.mod_name.is_empty() { done.slot.clone() } else { done.mod_name.clone() };
                let packs = done.packs.len();
                self.set_task_done(&if request.file.version.is_empty() {
                    t!("jobs-installed", name = name, count = packs)
                } else {
                    t!("jobs-installed-version", name = name, version = &request.file.version, count = packs)
                });
                self.rescan();
            }
            Err(InstallError::Variants(folders)) => {
                self.set_task("");
                let chosen = crate::dialogs::choose(
                    &self.window,
                    &t!("jobs-variant-title"),
                    &t!("jobs-variant-text"),
                    &folders,
                );
                match chosen {
                    Some(v) => self.run_install(archive, request, Some(v), downloaded),
                    None if downloaded => {
                        let _ = std::fs::remove_file(&archive);
                    }
                    None => {}
                }
            }
            Err(InstallError::Failed(e)) => {
                if downloaded {
                    let _ = std::fs::remove_file(&archive);
                }
                self.on_nexus_failed(&e);
            }
        }
    }

    pub unsafe fn on_nexus_failed(self: &Rc<Self>, e: &str) {
        self.set_task("");
        crate::dialogs::error(&self.window, &t!("jobs-install-failed", error = e));
    }

    /// Called after every scan: switch on what an install just added. The game loads packs by
    /// file name, so a new pack that is already enabled from elsewhere (Workshop, data/, an older
    /// install) takes that copy's place in the load order and the old copy is switched off.
    pub fn enable_pending(self: &Rc<Self>) {
        let keys: Vec<String> = {
            let st = self.st.borrow();
            self.pending_enable.borrow().iter().filter(|k| st.by_key.contains_key(*k)).cloned().collect()
        };
        if keys.is_empty() {
            return;
        }
        self.pending_enable.borrow_mut().retain(|k| !keys.contains(k));
        if self.st.borrow().game_running {
            return;
        }
        let mut replaced = Vec::new();
        {
            let mut st = self.st.borrow_mut();
            let active = st.active();
            for key in &keys {
                let Some(file) = st.module(key).map(|m| m.file.clone()) else { continue };
                let old: Vec<String> = active
                    .entries
                    .iter()
                    .filter(|e| e.enabled && e.key != *key)
                    .filter(|e| st.module(&e.key).map(|m| m.file.eq_ignore_ascii_case(&file)).unwrap_or(false))
                    .map(|e| e.key.clone())
                    .collect();
                for k in &old {
                    if let Some(m) = st.module(k) {
                        replaced.push(format!("{} ({})", m.file, st.source_label(m)));
                    }
                }
                st.update_active(|p| tkmm_core::profile_ops::replace_in_place(&mut p.entries, key, &old));
            }
            st.toggle(&keys, Some(true));
        }
        if !replaced.is_empty() {
            unsafe { self.set_task_done(&t!("jobs-replaced-old", mods = replaced.join(", "))) };
        }
        self.mark(DIRTY_ALL);
    }

    pub unsafe fn nexus_set_active(self: &Rc<Self>, slot: &str, dir: &str) {
        if self.st.borrow().game_running {
            return crate::dialogs::error(&self.window, &t!("jobs-quit-before-switch"));
        }
        match nexus::set_active(&nexus::root(), slot, dir) {
            Ok(()) => self.rescan(),
            Err(e) => crate::dialogs::error(&self.window, &e),
        }
    }

    pub unsafe fn nexus_remove(self: &Rc<Self>, slot: &str, dir: &str, label: &str) {
        if self.st.borrow().game_running {
            return crate::dialogs::error(&self.window, &t!("jobs-quit-before-delete"));
        }
        if !crate::dialogs::confirm(&self.window, &t!("jobs-delete-version-title"), &t!("jobs-delete-version-text", name = label)) {
            return;
        }
        match nexus::remove_version(&nexus::root(), slot, dir) {
            Ok(()) => self.rescan(),
            Err(e) => crate::dialogs::error(&self.window, &e),
        }
    }

    /// Refresh the Nexus file lists of installed mods. `verbose` = the user asked (report the
    /// result); otherwise it is the quiet startup check, which honours the cache age.
    pub fn check_nexus_updates(self: &Rc<Self>, verbose: bool) {
        let s = self.ctx.settings();
        if s.nexus_api_key.trim().is_empty() || nexus::slots(&nexus::root()).values().all(|i| i.mod_id.is_none()) {
            if verbose {
                unsafe { crate::dialogs::info(&self.window, &t!("jobs-nexus-title"), &t!("jobs-nexus-nothing-to-check")) };
            }
            return;
        }
        let max_age = if verbose { 0 } else { u64::from(s.workshop_cache_hours.max(1)) * 3600 };
        let key = s.nexus_api_key;
        self.bus.spawn(move |_| Some(UiEvent::NexusChecked(nexus::check_updates(&key, max_age), verbose)));
    }

    pub unsafe fn on_nexus_checked(self: &Rc<Self>, r: Result<usize, String>, verbose: bool) {
        match r {
            Ok(n) => {
                if verbose {
                    let text = match n {
                        0 => t!("jobs-nexus-all-current"),
                        n => t!("jobs-nexus-newer", count = n),
                    };
                    crate::dialogs::info(&self.window, &t!("jobs-nexus-title"), &text);
                }
                if n > 0 || verbose {
                    self.rescan();
                }
            }
            Err(e) if verbose => crate::dialogs::error(&self.window, &t!("jobs-nexus-check-failed", error = e)),
            Err(e) => eprintln!("nexus update check: {e}"),
        }
    }

    // ------------------------------------------------------------------ Steam

    /// Ask Steam to download the newest version of these Workshop items now.
    pub unsafe fn force_update(self: &Rc<Self>, ids: Vec<String>) {
        if self.steam_busy.get() {
            return;
        }
        if self.st.borrow().game_running {
            return crate::dialogs::error(&self.window, &t!("jobs-steam-quit-first"));
        }
        let ids: Vec<u64> = ids.iter().filter_map(|s| s.parse().ok()).collect();
        if ids.is_empty() {
            return;
        }
        self.steam_busy.set(true);
        self.steam_results.borrow_mut().clear();
        self.set_task(&t!("jobs-steam-updating", count = ids.len()));
        let workshop = self.ctx.game_paths().workshop_dir.map(std::path::PathBuf::from);
        let cached = self.st.borrow().workshop.clone();
        self.bus.spawn(move |bus| {
            let b = bus.clone();
            // Fresh sizes and dates to check the result against (the cache can be hours old).
            let keys: Vec<String> = ids.iter().map(u64::to_string).collect();
            let published = tkmm_core::workshop::workshop_latest(&keys).unwrap_or(cached);
            let expected = steam_ugc::Expected { workshop_dir: workshop.as_deref(), published: &published };
            let r = steam_ugc::spawn_helper(&ids, &expected, &mut |e| b.send(UiEvent::SteamDl(e)));
            Some(UiEvent::SteamDlDone(r))
        });
    }

    pub unsafe fn on_steam_event(self: &Rc<Self>, e: Event) {
        match e {
            Event::Progress { id, done, total } => {
                let title = self.st.borrow().workshop.get(&id.to_string()).map(|w| w.title.clone()).unwrap_or_else(|| id.to_string());
                let pct = if total > 0 { done * 100 / total } else { 0 };
                self.set_task(&t!("jobs-steam-downloading", title = &title, percent = pct));
            }
            Event::Finished { id, ok, message } => self.steam_results.borrow_mut().push((id, ok, message)),
            Event::Fatal { .. } | Event::State { .. } | Event::Step { .. } => {}
        }
    }

    pub unsafe fn on_steam_done(self: &Rc<Self>, r: Result<(), String>) {
        self.steam_busy.set(false);
        self.rescan();
        let results = std::mem::take(&mut *self.steam_results.borrow_mut());
        let failed: Vec<String> = {
            let st = self.st.borrow();
            results
                .iter()
                .filter(|(_, ok, _)| !ok)
                .map(|(id, _, msg)| {
                    let title = st.workshop.get(&id.to_string()).map(|w| w.title.clone()).unwrap_or_else(|| id.to_string());
                    t!("jobs-steam-item-failed", title = title, message = msg)
                })
                .collect()
        };
        let ok = results.iter().filter(|r| r.1).count();
        // A launch was waiting on this update: never block it, only say what did not update.
        if self.launch_after_steam.replace(false) {
            let problem = match &r {
                Err(e) => Some(e.clone()),
                Ok(()) if !failed.is_empty() => Some(failed.join("\n")),
                Ok(()) => None,
            };
            self.set_task("");
            let go = match problem {
                None => true,
                Some(p) => crate::dialogs::confirm(
                    &self.window,
                    &t!("jobs-steam-update-title"),
                    &t!("jobs-steam-update-incomplete", items = p),
                ),
            };
            if go {
                // The helper was Three Kingdoms as far as Steam knew; let Steam close that
                // session before the game starts (Play again skips the wait).
                self.launch_after_steam.set(true);
                self.set_launch_message("writing", &t!("jobs-waiting-for-steam"));
                self.bus.spawn(|_| {
                    steam_ugc::wait_until_released(std::time::Duration::from_secs(2), std::time::Duration::from_secs(10));
                    Some(UiEvent::LaunchChecked { items: Default::default(), stale: Vec::new() })
                });
            } else {
                self.set_launch_message("idle", "");
            }
            self.mark(DIRTY_LIST | DIRTY_DETAILS | DIRTY_LAUNCH);
            return;
        }
        match r {
            Err(e) => {
                self.set_task("");
                crate::dialogs::error(&self.window, &t!("jobs-force-update-failed", error = e));
            }
            Ok(()) if failed.is_empty() => self.set_task_done(&t!("jobs-steam-done", count = ok)),
            Ok(()) => {
                self.set_task("");
                crate::dialogs::error(&self.window, &t!("jobs-steam-some-failed", updated = ok, failed = failed.len(), items = failed.join("\n")));
            }
        }
        self.mark(DIRTY_LIST | DIRTY_DETAILS);
    }

    // ------------------------------------------------------------------ Repair download

    /// Damaged or unfinished downloads among the active profile's packs, as
    /// (title, file, verdict). Broken ones first.
    fn enabled_download_problems(&self) -> Vec<(String, String, tkmm_core::pack_health::Verdict, String)> {
        let st = self.st.borrow();
        let mut out: Vec<_> = tkmm_core::ops::enabled_packs(&st.active(), &st.mods)
            .into_iter()
            .filter_map(|m| {
                let v = tkmm_core::pack_health::verdict(m)?;
                Some((st.title_of(&m.key), m.file.clone(), v, m.workshop_id.clone()?))
            })
            .collect();
        out.sort_by_key(|p| p.2.severity != Severity::Broken);
        out
    }

    /// May the game start with the active profile's downloads? A cut-off pack: never; offer the
    /// repair (the game starts once it is done). A download that only looks unfinished: the
    /// player decides, if `ask_suspect`. Returns true when the launch can go ahead.
    pub unsafe fn downloads_ok_for_launch(self: &Rc<Self>, ask_suspect: bool) -> bool {
        let problems = self.enabled_download_problems();
        let broken = problems.iter().any(|p| p.2.severity == Severity::Broken);
        if problems.is_empty() || (!broken && !ask_suspect) {
            return true;
        }
        let lines: Vec<String> = problems.iter().map(|(title, file, v, _)| t!("repair-launch-line", title = title, file = file, problem = &v.text)).collect();
        let ids: Vec<String> = problems.iter().map(|p| p.3.clone()).collect();
        if self.steam_busy.get() {
            crate::dialogs::error(&self.window, &t!("repair-launch-busy", items = lines.join("\n")));
            return false;
        }
        if broken {
            let pick = crate::dialogs::ask_buttons(
                &self.window,
                &t!("repair-launch-title"),
                &t!("repair-launch-broken", count = problems.len(), items = lines.join("\n")),
                &[t!("repair-button-repair-start"), t!("dialog-cancel")],
                1,
            );
            if pick == 0 {
                self.launch_after_repair.set(true);
                self.repair_downloads(ids);
            }
            return false;
        }
        let pick = crate::dialogs::ask_buttons(
            &self.window,
            &t!("repair-launch-title"),
            &t!("repair-launch-suspect", count = problems.len(), items = lines.join("\n")),
            &[t!("repair-button-repair-start"), t!("repair-button-start-anyway"), t!("dialog-cancel")],
            2,
        );
        match pick {
            0 => {
                self.launch_after_repair.set(true);
                self.repair_downloads(ids);
                false
            }
            1 => true,
            _ => false,
        }
    }

    /// "Repair download" for these Workshop items: steps 1 and 2 right away, step 3 after the
    /// player agrees (see `tkmm_core::repair`).
    pub unsafe fn repair_downloads(self: &Rc<Self>, ids: Vec<String>) {
        if self.steam_busy.get() {
            self.launch_after_repair.set(false);
            return;
        }
        if self.st.borrow().game_running {
            self.launch_after_repair.set(false);
            return crate::dialogs::error(&self.window, &t!("jobs-steam-quit-first"));
        }
        let items = {
            let st = self.st.borrow();
            let mods = st.mods.iter().filter(|m| m.workshop_id.as_ref().map(|i| ids.contains(i)).unwrap_or(false));
            tkmm_core::repair::items_for(mods, |id| st.workshop.get(id).map(|w| w.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| id.to_string()))
        };
        if items.is_empty() {
            // Nothing damaged (any more): a plain update is what is left to do.
            self.launch_after_repair.set(false);
            return self.force_update(ids);
        }
        self.steam_busy.set(true);
        self.repair_items.replace(items.clone());
        self.set_task(&t!("repair-starting", count = items.len()));
        self.mark(DIRTY_DETAILS | DIRTY_LAUNCH);
        let ctx = self.ctx.clone();
        self.bus.spawn(move |bus| {
            let b = bus.clone();
            let outcome = tkmm_core::repair::run(&ctx, items, &mut |e| b.send(UiEvent::Repair(e)));
            if matches!(outcome, tkmm_core::repair::RepairOutcome::Fixed(_)) {
                // The helper was Three Kingdoms as far as Steam knew; let that session end first.
                steam_ugc::wait_until_released(std::time::Duration::from_secs(2), std::time::Duration::from_secs(10));
            }
            Some(UiEvent::RepairDone { outcome, reset: false })
        });
    }

    pub unsafe fn on_repair_event(self: &Rc<Self>, e: tkmm_core::repair::RepairEvent) {
        use tkmm_core::repair::RepairEvent;
        match e {
            RepairEvent::Stage(text) => self.set_task(&text),
            RepairEvent::Progress { id, done, total } => {
                let title = self.repair_items.borrow().iter().find(|i| i.id == id).map(|i| i.title.clone()).unwrap_or_else(|| id.to_string());
                let pct = if total > 0 { done * 100 / total } else { 0 };
                self.set_task(&t!(
                    "repair-downloading",
                    title = title,
                    done = tkmm_core::fmt::format_bytes(done),
                    total = tkmm_core::fmt::format_bytes(total),
                    percent = pct
                ));
            }
        }
    }

    pub unsafe fn on_repair_done(self: &Rc<Self>, outcome: tkmm_core::repair::RepairOutcome, reset: bool) {
        use tkmm_core::repair::RepairOutcome;
        self.steam_busy.set(false);
        let launch = self.launch_after_repair.get();
        match outcome {
            RepairOutcome::Fixed(ids) => {
                self.launch_after_repair.set(false);
                self.set_task_done(&t!("repair-done", count = ids.len()));
                // The launch goes on once the rescan sees the repaired files.
                self.launch_after_scan.set(launch);
            }
            RepairOutcome::Failed(why) => {
                self.launch_after_repair.set(false);
                self.set_task("");
                crate::dialogs::error(&self.window, &t!("repair-failed", error = why));
            }
            RepairOutcome::NeedsReset { items, why, .. } if !reset => self.offer_reset(items, why),
            RepairOutcome::NeedsReset { why, .. } => {
                self.launch_after_repair.set(false);
                self.set_task("");
                crate::dialogs::error(&self.window, &t!("repair-failed", error = why.join("\n")));
            }
        }
        self.rescan();
        self.mark(DIRTY_LIST | DIRTY_DETAILS | DIRTY_LAUNCH);
    }

    /// Steps 1 and 2 did not help: describe exactly what step 3 does and do it only on "yes".
    unsafe fn offer_reset(self: &Rc<Self>, items: Vec<tkmm_core::repair::RepairItem>, why: Vec<String>) {
        use tkmm_core::fmt::format_bytes;
        self.set_task("");
        let Some(ws) = self.st.borrow().paths.workshop_dir.clone() else {
            self.launch_after_repair.set(false);
            return crate::dialogs::error(&self.window, &t!("repair-failed", error = why.join("\n")));
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let ids: Vec<u64> = items.iter().map(|i| i.id).collect();
        let plan = match tkmm_core::repair::plan_reset(std::path::Path::new(&ws), &ids, now) {
            Ok(p) => p,
            Err(e) => {
                self.launch_after_repair.set(false);
                return crate::dialogs::error(&self.window, &e);
            }
        };
        let expected: u64 = items.iter().map(|i| i.expected_bytes.unwrap_or(0)).sum();
        let space = tkmm_core::pack_health::free_bytes(std::path::Path::new(&ws))
            .map(|f| t!("repair-reset-space", free = format_bytes(f), need = format_bytes(tkmm_core::pack_health::space_needed(expected))))
            .unwrap_or_default();
        let titles: Vec<String> = items.iter().map(|i| format!("• {}", i.title)).collect();
        let files: Vec<String> = plan.delete.iter().map(|p| format!("   {}", p.display())).collect();
        let acf = plan
            .acf
            .as_ref()
            .map(|(acf, backup)| t!("repair-reset-acf", acf = acf.display().to_string(), backup = backup.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
            .unwrap_or_default();
        let text = t!(
            "repair-reset-text",
            items = titles.join("\n"),
            why = why.join("\n"),
            files = files.join("\n"),
            acf = acf,
            space = space
        );
        let pick = crate::dialogs::ask_buttons(&self.window, &t!("repair-reset-title"), &text, &[t!("repair-button-reset"), t!("dialog-cancel")], 1);
        if pick != 0 {
            self.launch_after_repair.set(false);
            self.mark(DIRTY_LAUNCH);
            return;
        }
        if self.st.borrow().game_running {
            self.launch_after_repair.set(false);
            return crate::dialogs::error(&self.window, &t!("jobs-steam-quit-first"));
        }
        self.steam_busy.set(true);
        self.repair_items.replace(items.clone());
        let ctx = self.ctx.clone();
        self.bus.spawn(move |bus| {
            let b = bus.clone();
            let outcome = tkmm_core::repair::run_reset(&ctx, items, plan, &mut |e| b.send(UiEvent::Repair(e)));
            if matches!(outcome, tkmm_core::repair::RepairOutcome::Fixed(_)) {
                steam_ugc::wait_until_released(std::time::Duration::from_secs(2), std::time::Duration::from_secs(10));
            }
            Some(UiEvent::RepairDone { outcome, reset: true })
        });
    }

    /// Workshop ids of every mod with a pending update.
    pub fn pending_workshop_ids(&self) -> Vec<String> {
        let st = self.st.borrow();
        let cutoff = st.cutoff(self.ctx.settings().outdated_before);
        let mut ids: Vec<String> = st
            .mods
            .iter()
            .filter(|m| matches!(tkmm_core::status::mod_status(Some(m), st.ws_of(m), cutoff).kind, tkmm_core::status::StatusKind::Pending | tkmm_core::status::StatusKind::Broken))
            .filter_map(|m| m.workshop_id.clone())
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }
}

/// Crash log written by the panic hook (see main.rs).
pub fn crash_log_path() -> PathBuf {
    tkmm_core::paths::app_data_dir().join("crash.log")
}

impl App {
    /// "Create mod report": every loaded mod with its source and version, plus the game's crash
    /// files and log ends, written to the Desktop for sending to a mod author.
    pub unsafe fn create_report(self: &Rc<Self>) {
        let profile = self.st.borrow().active();
        let ctx = self.ctx.clone();
        self.set_task(&t!("jobs-report-creating"));
        self.bus.spawn(move |_| Some(UiEvent::Report(tkmm_core::report::save(&tkmm_core::report::build(&ctx, &profile)))));
    }

    pub unsafe fn on_report(self: &Rc<Self>, r: Result<PathBuf, String>) {
        match r {
            Ok(path) => {
                self.set_task_done(&t!("jobs-report-saved", path = path.display().to_string()));
                crate::details::reveal(&path.to_string_lossy());
            }
            Err(e) => {
                self.set_task("");
                crate::dialogs::error(&self.window, &t!("jobs-report-failed", error = e));
            }
        }
    }
}

/// Discord forum webhook for "Send report" (from report_webhook.txt at build time; absent in
/// builds without it, which then have no Send button).
pub const REPORT_WEBHOOK: Option<&str> = option_env!("TKMM_REPORT_WEBHOOK");

impl App {
    /// "Send report": ask what happened, then post the mod report and the newest crash dump as a
    /// new thread in the mod's Discord forum.
    pub unsafe fn send_report(self: &Rc<Self>) {
        let Some(hook) = REPORT_WEBHOOK.filter(|h| !h.is_empty()) else { return };
        let note = crate::dialogs::ask_multiline(
            &self.window,
            &t!("jobs-send-report-title"),
            &t!("jobs-send-report-text"),
            &t!("jobs-send-report-send"),
        );
        let Some(note) = note else { return };
        let profile = self.st.borrow().active();
        let ctx = self.ctx.clone();
        self.set_task(&t!("jobs-report-sending"));
        self.bus.spawn(move |_| Some(UiEvent::ReportSent(tkmm_core::report::send_to_discord(&ctx, &profile, hook, &note))));
    }

    pub unsafe fn on_report_sent(self: &Rc<Self>, r: Result<String, String>) {
        match r {
            Ok(msg) => {
                self.set_task("");
                crate::dialogs::info(&self.window, &t!("jobs-report-sent-title"), &t!("jobs-report-sent", result = msg));
            }
            Err(e) => {
                self.set_task("");
                crate::dialogs::error(&self.window, &t!("jobs-report-send-failed", error = e));
            }
        }
    }
}
