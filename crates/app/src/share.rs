//! Actions > "Export profile" and "Import profile": a mod list as a file to send to a friend.
//! Importing makes the profile, subscribes to the Workshop mods that are missing and gets the
//! Three Kingdoms For All DLL when the list uses it. The hashed export for the strict comparison
//! stays in Settings > Playing together.

use crate::app::App;
use crate::events::UiEvent;
use qt_core::qs;
use qt_widgets::QFileDialog;
use std::rc::Rc;
use tkmm_core::steam_ugc::{self, Event, Mode};
use tkmm_core::{dll, sync};

fn links(missing: &[(u64, String)]) -> String {
    missing.iter().map(|(id, file)| format!("{file}\nhttps://steamcommunity.com/sharedfiles/filedetails/?id={id}")).collect::<Vec<_>>().join("\n\n")
}

impl App {
    pub unsafe fn export_profile(self: &Rc<Self>) {
        let (name, text) = {
            let st = self.st.borrow();
            let profile = st.active();
            let rows = tkmm_core::hash::known_hashes(&tkmm_core::ops::enabled_packs(&profile, &st.mods));
            let se = dll::se_config_for(&profile, &self.ctx.settings()).sim_values();
            let text = sync::build_export(&profile.name, &rows, &crate::settings_ui::today(), &se, st.coop.as_ref().map(|c| c.sync_version()).as_deref(), st.game_build().as_ref());
            (profile.name, text)
        };
        let path = QFileDialog::get_save_file_name_4a(&self.window, &qs(t!("share-export-title")), &qs(sync::export_file_name(&name)), &qs(format!("{} (*.txt)", t!("share-filter")))).to_std_string();
        if path.is_empty() {
            return;
        }
        match std::fs::write(&path, text) {
            Ok(()) => {
                self.set_task_done(&t!("share-exported"));
                crate::details::reveal(&path);
            }
            Err(e) => crate::dialogs::error(&self.window, &t!("err-write-file", path = path, error = e.to_string())),
        }
    }

    pub unsafe fn import_profile(self: &Rc<Self>) {
        let path = QFileDialog::get_open_file_name_4a(&self.window, &qs(t!("share-import-title")), &qs(""), &qs(format!("{} (*.txt)", t!("share-filter")))).to_std_string();
        if path.is_empty() {
            return;
        }
        let text = match std::fs::read(&path) {
            Ok(b) => String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string(),
            Err(e) => return crate::dialogs::error(&self.window, &format!("{path}: {e}")),
        };
        let (plan, name, steam, running) = {
            let st = self.st.borrow();
            let plan = sync::plan_import(&text, &st.mods);
            let taken: Vec<&str> = st.profiles.profiles.iter().map(|p| p.name.as_str()).collect();
            let wanted = plan.name.clone().unwrap_or_else(|| t!("settings-import-text-default-name"));
            let steam = st.paths.store == tkmm_core::paths::GameStore::Steam && steam_ugc::dll_path().is_some();
            (plan, sync::free_name(&wanted, &taken), steam, st.game_running)
        };
        if plan.keys.is_empty() {
            return crate::dialogs::error(&self.window, &t!("settings-nothing-to-import"));
        }
        let subscribe = steam && !plan.missing.is_empty();
        if subscribe && running {
            return crate::dialogs::error(&self.window, &t!("jobs-steam-quit-first"));
        }
        if subscribe && self.steam_busy.get() {
            return crate::dialogs::error(&self.window, &t!("share-steam-busy"));
        }
        let mut ask = vec![t!("share-import-ask", name = &name, count = plan.keys.len())];
        if subscribe {
            ask.push(t!("share-import-subscribe", count = plan.missing.len(), files = plan.missing.iter().map(|m| m.1.as_str()).collect::<Vec<_>>().join("\n")));
        }
        if !plan.unavailable.is_empty() {
            ask.push(t!("share-import-unavailable", files = plan.unavailable.join("\n")));
        }
        if plan.needs_tkfa {
            ask.push(t!("share-import-tkfa"));
        }
        if crate::dialogs::ask_buttons(&self.window, &t!("share-import-title"), &ask.join("\n\n"), &[t!("share-import-button"), t!("dialog-cancel")], 1) != 0 {
            return;
        }
        if let Err(e) = self.settings.make_profile(self, &name, &plan.keys) {
            return crate::dialogs::error(&self.window, &e);
        }
        self.settings.offer_se_settings(self, &text, &name);
        if plan.needs_tkfa && !running {
            self.dll_tab.download_tkfa(self);
        }
        if subscribe {
            self.subscribe_missing(plan.missing);
        } else if plan.missing.is_empty() {
            self.set_task_done(&t!("settings-imported", count = plan.keys.len(), name = &name));
        } else {
            crate::dialogs::show_text(&self.window, &t!("settings-not-installed-title"), &t!("settings-not-installed-intro"), &links(&plan.missing));
        }
    }

    unsafe fn subscribe_missing(self: &Rc<Self>, missing: Vec<(u64, String)>) {
        self.steam_busy.set(true);
        self.set_task(&t!("share-subscribing", count = missing.len()));
        self.bus.spawn(move |_| {
            let ids: Vec<u64> = missing.iter().map(|m| m.0).collect();
            let mut done: Vec<u64> = Vec::new();
            let r = steam_ugc::spawn_helper_mode(&ids, Mode::Subscribe, steam_ugc::SUBSCRIBE_TIMEOUT, &mut |e| {
                if let Event::Finished { id, ok: true, .. } = e {
                    done.push(id);
                }
            });
            let failed = missing.into_iter().filter(|m| !done.contains(&m.0)).collect();
            Some(UiEvent::Subscribed { count: done.len(), failed, error: r.err() })
        });
    }

    pub unsafe fn on_subscribed(self: &Rc<Self>, count: usize, failed: Vec<(u64, String)>, error: Option<String>) {
        self.steam_busy.set(false);
        self.set_task("");
        self.rescan();
        if !failed.is_empty() {
            let intro = match error {
                Some(e) => t!("share-subscribe-error", error = e),
                None => t!("share-subscribe-failed", count = count),
            };
            crate::dialogs::show_text(&self.window, &t!("settings-not-installed-title"), &intro, &links(&failed));
        } else {
            crate::dialogs::info(&self.window, &t!("share-import-title"), &t!("share-subscribed", count = count));
        }
    }
}
