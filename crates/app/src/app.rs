//! The main window and the event pump.
//!
//! Rules: slots only change `State` and mark parts of the UI dirty; the 50 ms pump drains worker
//! events and redraws the dirty parts. Widgets are therefore never rebuilt from inside one of
//! their own signals.

use crate::dialogs::UpdateChoice;
use crate::events::{Bus, HashPurpose, UiEvent};
use crate::state::State;
use crate::{details, dll_tab, launch_panel, mod_list, settings_ui, tabs, tray};
use cpp_core::{Ptr, StaticUpcast};
use qt_core::{qs, QBox, QObject, QTimer, SlotNoArgs, SlotOfInt};
use qt_gui::{QGuiApplication, QIcon, QPixmap};
use qt_widgets::{
    q_message_box::StandardButton, QComboBox, QHBoxLayout, QLabel, QMainWindow, QMenu, QMessageBox, QPushButton, QScrollArea, QSplitter,
    QStackedWidget, QTabBar, QToolButton, QVBoxLayout, QWidget,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tkmm_core::cli::StartupArgs;
use tkmm_core::launch::{self, Emit};
use tkmm_core::{dll, ops, profile_ops, se_scan, update, workshop, Ctx};

pub const DIRTY_LIST: u32 = 1;
pub const DIRTY_DETAILS: u32 = 2;
pub const DIRTY_LAUNCH: u32 = 4;
pub const DIRTY_HEADER: u32 = 8;
pub const DIRTY_SETTINGS: u32 = 16;
/// The visible page's own content (DLLs tab, Troubleshooting summary).
pub const DIRTY_PAGE: u32 = 32;
pub const DIRTY_ALL: u32 = 63;

// Pages of the stack; the header tabs use the same index (Settings has a button instead).
pub const PAGE_MODS: i32 = 0;
pub const PAGE_DLLS: i32 = 1;
pub const PAGE_CONFLICTS: i32 = 2;
pub const PAGE_LOGS: i32 = 3;
pub const PAGE_SETTINGS: i32 = 4;

pub struct App {
    pub ctx: Ctx,
    pub bus: Bus,
    rx: RefCell<Receiver<UiEvent>>,
    pub st: RefCell<State>,
    pub dirty: Cell<u32>,
    /// Set while the UI is being filled programmatically: signal handlers ignore changes.
    pub suppress: Cell<bool>,
    pub startup: RefCell<Option<StartupArgs>>,
    /// Window may stay hidden without quitting (started with --minimized).
    pub hidden_ok: Cell<bool>,
    pub last_poll: Cell<Instant>,
    pub last_logs: Cell<Instant>,
    /// Bumped per scan request. Scans run on unsynchronised threads, so without this a slow
    /// earlier one can land after a newer one and put the previous copy's mods back.
    scan_gen: Cell<u64>,
    /// Window had focus on the last tick, for the rescan-on-focus check.
    was_active: Cell<bool>,
    last_focus_scan: Cell<Instant>,
    /// Workshop ids already asked about. Steam never returns some of them (deleted or private
    /// items), so they stay uncached; without this every rescan would request them again.
    ws_requested: RefCell<std::collections::HashSet<String>>,
    pub notes_pending: RefCell<Option<(String, String, Instant)>>,
    pub verify_text: RefCell<String>,
    pub update_meta: RefCell<Option<update::UpdateMeta>>,
    /// Keys a Nexus install just added: enabled in the active profile once a scan finds them.
    pub pending_enable: RefCell<Vec<String>>,
    pub steam_busy: Cell<bool>,
    /// When the task line's result message should disappear.
    pub task_expires: Cell<Option<Instant>>,
    pub steam_results: RefCell<Vec<(u64, bool, String)>>,
    /// The items "Repair download" is working on (titles for the progress line).
    pub repair_items: RefCell<Vec<tkmm_core::repair::RepairItem>>,
    /// A launch is waiting for the pre-launch Workshop update to finish.
    pub launch_after_steam: Cell<bool>,
    /// A launch waits for "Repair download" to finish (then for the rescan that sees the
    /// repaired files: `launch_after_scan`).
    pub launch_after_repair: Cell<bool>,
    pub launch_after_scan: Cell<bool>,

    /// No profile was ever saved on this PC: run the first-time setup.
    pub first_start: Cell<bool>,
    pub tour: RefCell<Option<Rc<crate::tour::Tour>>>,

    pub window: QBox<QMainWindow>,
    pub tabs: QBox<QTabBar>,
    help_menu: QBox<QMenu>,
    /// "New: … Take the tour" for users who had the manager before the tour existed.
    whats_new: QBox<QWidget>,
    whats_new_tour: QBox<QPushButton>,
    whats_new_close: QBox<QPushButton>,
    pub profile_combo: QBox<QComboBox>,
    pub profile_btn: QBox<QToolButton>,
    pub profile_menu: QBox<QMenu>,
    pub settings_btn: QBox<QPushButton>,
    pub banner: QBox<QLabel>,
    pub update_bar: QBox<QWidget>,
    pub update_label: QBox<QLabel>,
    pub update_btn: QBox<QPushButton>,
    /// One line for background work (Nexus downloads, Steam force updates).
    pub task_label: QBox<QLabel>,
    pub stack: QBox<QStackedWidget>,
    pub details_area: QBox<QScrollArea>,
    pub launch_layout: QBox<QVBoxLayout>,
    pub ml: mod_list::ModListUi,
    pub dll_tab: dll_tab::DllTabUi,
    pub conflicts: tabs::ConflictsUi,
    pub logs: tabs::LogsUi,
    pub settings: settings_ui::SettingsUi,
    pub tray: tray::TrayUi,
}

impl StaticUpcast<QObject> for App {
    unsafe fn static_upcast(ptr: Ptr<Self>) -> Ptr<QObject> {
        ptr.window.as_ptr().static_upcast()
    }
}

fn app_update_text(meta: &update::UpdateMeta) -> String {
    let text = t!("app-update-text", version = &meta.version, notes = crate::dialogs::clip_notes(&meta.notes));
    text.trim_end().to_string()
}

pub fn app_icon() -> cpp_core::CppBox<QIcon> {
    unsafe {
        let pm = QPixmap::new();
        let bytes = include_bytes!("../icons/128x128.png");
        pm.load_from_data_uchar_uint(bytes.as_ptr(), bytes.len() as u32);
        QIcon::from_q_pixmap(&pm)
    }
}

impl App {
    pub fn new(ctx: Ctx, bus: Bus, rx: Receiver<UiEvent>, startup: StartupArgs) -> Rc<App> {
        unsafe {
            let window = QMainWindow::new_0a();
            window.set_window_title(&qs("TK Mod Manager"));
            window.set_window_icon(&app_icon());
            window.resize_2a(1400, 900);
            window.set_minimum_size_2a(1000, 620);

            // Left column: header over the stacked pages.
            let left = QWidget::new_0a();
            let left_layout = QVBoxLayout::new_1a(&left);
            left_layout.set_contents_margins_4a(8, 8, 4, 8);
            left_layout.set_spacing(6);

            let header = QHBoxLayout::new_0a();
            let title = QLabel::from_q_string(&qs("TK Mod Manager"));
            let f = qt_gui::QFont::new_copy(title.font());
            f.set_bold(true);
            f.set_point_size(f.point_size() + 2);
            title.set_font(&f);
            header.add_widget(&title);
            header.add_spacing(12);
            let tabs = QTabBar::new_0a();
            tabs.add_tab_1a(&qs(t!("app-tab-mods")));
            tabs.add_tab_1a(&qs(t!("app-tab-dlls")));
            tabs.add_tab_1a(&qs(t!("app-tab-conflicts")));
            tabs.add_tab_1a(&qs(t!("app-tab-logs")));
            tabs.set_draw_base(false);
            header.add_widget(&tabs);
            header.add_stretch_1a(1);
            header.add_widget(QLabel::from_q_string(&qs(t!("app-profile"))).into_ptr());
            let profile_combo = QComboBox::new_0a();
            profile_combo.set_minimum_width(220);
            header.add_widget(&profile_combo);
            let profile_btn = QToolButton::new_0a();
            profile_btn.set_text(&qs(t!("app-profile-actions")));
            profile_btn.set_tool_tip(&qs(t!("app-profile-actions-tip")));
            profile_btn.set_popup_mode(qt_widgets::q_tool_button::ToolButtonPopupMode::InstantPopup);
            let profile_menu = QMenu::new();
            profile_btn.set_menu(&profile_menu);
            header.add_widget(&profile_btn);
            header.add_stretch_1a(1);
            let help_btn = QToolButton::new_0a();
            help_btn.set_text(&qs("?"));
            help_btn.set_tool_tip(&qs(t!("app-help-tip")));
            help_btn.set_popup_mode(qt_widgets::q_tool_button::ToolButtonPopupMode::InstantPopup);
            let help_menu = QMenu::new();
            help_btn.set_menu(&help_menu);
            header.add_widget(&help_btn);
            let settings_btn = QPushButton::from_q_string(&qs(t!("app-settings")));
            settings_btn.set_checkable(true);
            header.add_widget(&settings_btn);
            left_layout.add_layout_1a(&header);

            let whats_new = QWidget::new_0a();
            let wn = QHBoxLayout::new_1a(&whats_new);
            wn.set_contents_margins_4a(0, 0, 0, 0);
            let wn_text = QLabel::from_q_string(&qs(t!("app-whats-new")));
            wn_text.set_word_wrap(true);
            wn.add_widget_2a(&wn_text, 1);
            let whats_new_tour = QPushButton::from_q_string(&qs(t!("app-whats-new-tour")));
            let whats_new_close = QPushButton::from_q_string(&qs(t!("app-whats-new-close")));
            wn.add_widget(&whats_new_tour);
            wn.add_widget(&whats_new_close);
            whats_new.set_visible(false);
            left_layout.add_widget(&whats_new);

            let banner = QLabel::new();
            banner.set_word_wrap(true);
            banner.set_visible(false);
            left_layout.add_widget(&banner);

            let update_bar = QWidget::new_0a();
            let ub = QHBoxLayout::new_1a(&update_bar);
            ub.set_contents_margins_4a(0, 0, 0, 0);
            let update_label = QLabel::new();
            let update_btn = QPushButton::from_q_string(&qs(t!("app-update-install")));
            ub.add_widget(&update_label);
            ub.add_stretch_1a(1);
            ub.add_widget(&update_btn);
            update_bar.set_visible(false);
            left_layout.add_widget(&update_bar);

            let task_label = QLabel::new();
            task_label.set_word_wrap(true);
            task_label.set_visible(false);
            left_layout.add_widget(&task_label);

            let stack = QStackedWidget::new_0a();
            let ml = mod_list::ModListUi::build();
            let conflicts = tabs::ConflictsUi::build();
            let logs = tabs::LogsUi::build();
            let settings = settings_ui::SettingsUi::build();
            let dll_tab = dll_tab::DllTabUi::build(&settings.dll_box, &settings.coop_box);
            stack.add_widget(&ml.root);
            stack.add_widget(&dll_tab.root);
            stack.add_widget(&conflicts.root);
            stack.add_widget(&logs.root);
            stack.add_widget(&settings.root);
            left_layout.add_widget_2a(&stack, 1);

            // Right column: details (scrolls) above the launch controls.
            let right = QWidget::new_0a();
            let right_layout = QVBoxLayout::new_1a(&right);
            right_layout.set_contents_margins_4a(4, 8, 8, 8);
            right_layout.set_spacing(6);
            let details_area = QScrollArea::new_0a();
            details_area.set_widget_resizable(true);
            details_area.set_frame_shape(qt_widgets::q_frame::Shape::NoFrame);
            right_layout.add_widget_2a(&details_area, 1);
            let launch_area = QWidget::new_0a();
            let launch_layout = QVBoxLayout::new_1a(&launch_area);
            launch_layout.set_contents_margins_4a(0, 0, 0, 0);
            right_layout.add_widget(&launch_area);
            right.set_minimum_width(300);
            right.set_maximum_width(420);

            let split = QSplitter::new();
            split.add_widget(&left);
            split.add_widget(&right);
            split.set_stretch_factor(0, 1);
            split.set_stretch_factor(1, 0);
            split.set_children_collapsible(false);
            window.set_central_widget(&split);

            let tray = tray::TrayUi::build(&app_icon());
            let st = State::load();
            let hidden_ok = startup.minimized;

            Rc::new(App {
                ctx,
                bus,
                rx: RefCell::new(rx),
                st: RefCell::new(st),
                dirty: Cell::new(DIRTY_ALL),
                suppress: Cell::new(false),
                startup: RefCell::new(Some(startup)),
                hidden_ok: Cell::new(hidden_ok),
                last_poll: Cell::new(Instant::now()),
                last_logs: Cell::new(Instant::now() - Duration::from_secs(10)),
                scan_gen: Cell::new(0),
                was_active: Cell::new(true),
                last_focus_scan: Cell::new(Instant::now()),
                ws_requested: RefCell::new(std::collections::HashSet::new()),
                notes_pending: RefCell::new(None),
                verify_text: RefCell::new(String::new()),
                update_meta: RefCell::new(None),
                pending_enable: RefCell::new(Vec::new()),
                steam_busy: Cell::new(false),
                task_expires: Cell::new(None),
                steam_results: RefCell::new(Vec::new()),
                repair_items: RefCell::new(Vec::new()),
                launch_after_steam: Cell::new(false),
                launch_after_repair: Cell::new(false),
                launch_after_scan: Cell::new(false),
                first_start: Cell::new(false),
                tour: RefCell::new(None),
                window,
                tabs,
                help_menu,
                whats_new,
                whats_new_tour,
                whats_new_close,
                profile_combo,
                profile_btn,
                profile_menu,
                settings_btn,
                banner,
                update_bar,
                update_label,
                update_btn,
                task_label,
                stack,
                details_area,
                launch_layout,
                ml,
                dll_tab,
                conflicts,
                logs,
                settings,
                tray,
            })
        }
    }

    pub fn mark(&self, bits: u32) {
        self.dirty.set(self.dirty.get() | bits);
    }

    pub fn page(&self) -> i32 {
        unsafe { self.stack.current_index() }
    }

    pub unsafe fn set_page(self: &Rc<Self>, page: i32) {
        self.suppress.set(true);
        self.stack.set_current_index(page);
        self.settings_btn.set_checked(page == PAGE_SETTINGS);
        if page != PAGE_SETTINGS {
            self.tabs.set_current_index(page);
        }
        self.suppress.set(false);
        // The right column shows the focused mod on the Mods page, a page note elsewhere.
        self.mark(DIRTY_DETAILS);
        if page == PAGE_CONFLICTS {
            self.run_conflicts();
        }
        if page == PAGE_LOGS {
            self.last_logs.set(Instant::now() - Duration::from_secs(10));
        }
        if page == PAGE_SETTINGS {
            self.mark(DIRTY_SETTINGS);
        }
        if page == PAGE_DLLS || page == PAGE_LOGS {
            self.mark(DIRTY_PAGE);
        }
    }

    /// The DLLs tab, at one card.
    pub unsafe fn open_dll_card(self: &Rc<Self>, card: dll_tab::Card) {
        self.set_page(PAGE_DLLS);
        self.dll_tab.show_card(card);
    }

    /// Settings, at one section.
    pub unsafe fn open_settings(self: &Rc<Self>, section: settings_ui::Section) {
        self.set_page(PAGE_SETTINGS);
        self.settings.show_section(section);
    }

    /// Wire every signal, start the pump and the background jobs, show the window.
    pub unsafe fn start(self: &Rc<Self>) {
        let this = self.clone();
        self.tabs.current_changed().connect(&SlotOfInt::new(&self.window, move |i| {
            if !this.suppress.get() {
                this.set_page(i);
            }
        }));
        let this = self.clone();
        self.settings_btn.clicked().connect(&SlotNoArgs::new(&self.window, move || {
            let target = if this.page() == PAGE_SETTINGS { this.tabs.current_index() } else { PAGE_SETTINGS };
            this.set_page(target);
        }));
        let this = self.clone();
        self.profile_combo.activated().connect(&SlotOfInt::new(&self.window, move |i| {
            if this.suppress.get() || i < 0 {
                return;
            }
            let name = this.profile_combo.item_data_1a(i).to_string().to_std_string();
            this.switch_profile(&name);
        }));
        self.build_profile_menu();
        let this = self.clone();
        self.update_btn.clicked().connect(&SlotNoArgs::new(&self.window, move || this.confirm_app_update()));

        self.ml.connect(self);
        self.dll_tab.connect(self);
        self.conflicts.connect(self);
        self.logs.connect(self);
        self.settings.connect(self);
        self.tray.connect(self);

        let timer = QTimer::new_1a(&self.window);
        let this = self.clone();
        timer.timeout().connect(&SlotNoArgs::new(&self.window, move || this.pump()));
        timer.start_1a(50);
        std::mem::forget(timer); // parented to the window

        // "?" menu: the tour and the first-time setup, any time.
        let this = self.clone();
        self.help_menu.add_action_q_string(&qs(t!("app-help-tour"))).triggered().connect(&SlotNoArgs::new(&self.window, move || crate::tour::start(&this)));
        let this = self.clone();
        self.help_menu.add_action_q_string(&qs(t!("app-help-setup"))).triggered().connect(&SlotNoArgs::new(&self.window, move || crate::setup::run(&this)));
        let this = self.clone();
        self.whats_new_tour.clicked().connect(&SlotNoArgs::new(&self.window, move || {
            this.dismiss_whats_new();
            crate::tour::start(&this);
        }));
        let this = self.clone();
        self.whats_new_close.clicked().connect(&SlotNoArgs::new(&self.window, move || this.dismiss_whats_new()));

        self.rescan();
        self.refresh_dll();
        let s = self.ctx.settings();
        let new_setup = s.setup_done < tkmm_core::settings::SETUP_VERSION;
        if new_setup && self.first_start.get() && !self.hidden_ok.get() {
            // First start on this PC: the setup runs once the window is up and the first scan
            // had a moment; the update popups wait until it is closed.
            let this = self.clone();
            let t = QTimer::new_1a(&self.window);
            t.set_single_shot(true);
            t.timeout().connect(&SlotNoArgs::new(&self.window, move || {
                crate::setup::run(&this);
                this.startup_checks();
            }));
            t.start_1a(800);
            t.into_ptr();
        } else {
            self.whats_new.set_visible(new_setup);
            self.startup_checks();
        }
        let bus = self.bus.clone();
        let emit: Emit = Arc::new(move |st| bus.send(UiEvent::Launch(st)));
        launch::start_external_watcher(self.ctx.clone(), emit);
        self.st.borrow_mut().game_running = launch::game_running();

        self.tray.set_visible(s.minimize_to_tray || self.hidden_ok.get());
        if !self.hidden_ok.get() {
            self.window.show();
        }
        self.notice_crash_log();
    }

    /// Startup checks offer each update in a popup. The DLL check waits for the app check's
    /// answer (see UiEvent::AppUpdate) so the two popups never stack. The Coop check comes
    /// last, after the DLL popup (`after_dll_startup_check`).
    unsafe fn startup_checks(self: &Rc<Self>) {
        let s = self.ctx.settings();
        if s.check_app_updates {
            self.check_app_update(false);
        } else if s.check_dll_updates {
            self.settings.check_dll(self, true);
        } else {
            self.after_dll_startup_check();
        }
    }

    /// The "what's new" bar was answered: don't offer it again until the next setup version.
    unsafe fn dismiss_whats_new(self: &Rc<Self>) {
        self.whats_new.set_visible(false);
        let mut s = self.ctx.settings();
        s.setup_done = tkmm_core::settings::SETUP_VERSION;
        let _ = self.ctx.set_settings(s);
    }

    /// Tell the user once about a crash.log newer than the last one they saw.
    unsafe fn notice_crash_log(self: &Rc<Self>) {
        let path = crate::jobs::crash_log_path();
        let Some(modified) = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()) else {
            return;
        };
        let mut s = self.ctx.settings();
        if modified <= s.last_crash_seen {
            return;
        }
        s.last_crash_seen = modified;
        let _ = self.ctx.set_settings(s);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let tail = lines[lines.len().saturating_sub(80)..].join("\n");
        crate::dialogs::show_text(
            &self.window,
            &t!("app-crashed-title"),
            &t!("app-crashed-text", path = path.display().to_string()),
            &tail,
        );
    }

    // ------------------------------------------------------------------ background jobs

    pub fn rescan(self: &Rc<Self>) {
        let gen = self.scan_gen.get() + 1;
        self.scan_gen.set(gen);
        let ctx = self.ctx.clone();
        self.bus.spawn(move |_| {
            let paths = ctx.game_paths();
            let mods = ctx.scan();
            Some(UiEvent::Scanned { gen, paths, mods, installs: tkmm_core::paths::detect_installs() })
        });
    }

    pub fn refresh_dll(self: &Rc<Self>) {
        let ctx = self.ctx.clone();
        self.bus.spawn(move |_| Some(UiEvent::Dll(dll::dll_status(&ctx))));
    }

    /// Look for Three Kingdoms Coop in the current game folder.
    pub fn refresh_coop(self: &Rc<Self>) {
        let ctx = self.ctx.clone();
        self.bus.spawn(move |_| {
            let root = ctx.game_paths().game_root;
            Some(UiEvent::Coop(root.and_then(|r| tkmm_core::coop::detect(std::path::Path::new(&r)))))
        });
    }

    /// The last startup check: a newer Coop Setup, only for players who have Coop installed.
    pub fn after_dll_startup_check(self: &Rc<Self>) {
        if self.ctx.settings().check_coop_updates {
            self.settings.check_coop(self, true);
        }
    }

    pub fn refresh_se_scan(self: &Rc<Self>) {
        let ctx = self.ctx.clone();
        self.bus.spawn(move |_| Some(UiEvent::SeScan(se_scan::se_requirements(&ctx, &[]))));
    }

    fn fetch_workshop(self: &Rc<Self>) {
        let ids: Vec<String> = {
            let st = self.st.borrow();
            let mut v: Vec<String> = st.mods.iter().filter_map(|m| m.workshop_id.clone()).collect();
            v.sort();
            v.dedup();
            v
        };
        self.ws_requested.borrow_mut().extend(ids.iter().cloned());
        let ctx = self.ctx.clone();
        self.bus.spawn(move |bus| {
            bus.send(UiEvent::Workshop(workshop::workshop_cached()));
            workshop::workshop_fetch(&ctx, &ids, false).ok().map(UiEvent::Workshop)
        });
    }

    pub fn refresh_saves(self: &Rc<Self>) {
        let store = self.st.borrow().paths.store;
        self.bus.spawn(move |_| Some(UiEvent::Saves(launch::list_saves(store))));
    }

    pub fn check_app_update(self: &Rc<Self>, verbose: bool) {
        let pre = self.ctx.settings().app_channel == "prerelease";
        self.bus.spawn(move |_| Some(UiEvent::AppUpdate(update::check_update(pre), verbose)));
    }

    /// The update bar's button: asks, then installs.
    pub unsafe fn confirm_app_update(self: &Rc<Self>) {
        let Some(meta) = self.update_meta.borrow().clone() else { return };
        if crate::dialogs::confirm(&self.window, &t!("app-update-title"), &app_update_text(&meta)) {
            self.install_app_update();
        }
    }

    /// Startup offer: Install / Skip this version / Not now. Returns whether it is installing.
    unsafe fn offer_app_update(self: &Rc<Self>, meta: &update::UpdateMeta) -> bool {
        if self.ctx.settings().skipped_app_version == meta.version {
            return false;
        }
        match crate::dialogs::ask_update(&self.window, &t!("app-update-title"), &app_update_text(meta)) {
            UpdateChoice::Install => {
                self.install_app_update();
                true
            }
            UpdateChoice::Skip => {
                let mut s = self.ctx.settings();
                s.skipped_app_version = meta.version.clone();
                if let Err(e) = self.ctx.set_settings(s) {
                    crate::dialogs::error(&self.window, &e);
                }
                false
            }
            UpdateChoice::Later => false,
        }
    }

    /// Download and install (no questions; callers have asked).
    unsafe fn install_app_update(self: &Rc<Self>) {
        let Some(meta) = self.update_meta.borrow().clone() else { return };
        self.update_btn.set_enabled(false);
        self.update_label.set_text(&qs(t!("app-update-downloading-version", version = &meta.version)));
        self.bus.spawn(move |bus| {
            let b = bus.clone();
            let r = update::install_update(&meta.asset_url, &move |f| b.send(UiEvent::UpdateProgress(f)));
            Some(UiEvent::UpdateInstalled(r))
        });
    }

    pub fn run_conflicts(self: &Rc<Self>) {
        let keys: Vec<String> = {
            let st = self.st.borrow();
            st.active().entries.iter().filter(|e| e.enabled && !e.is_separator() && st.module(&e.key).is_some()).map(|e| e.key.clone()).collect()
        };
        unsafe { self.conflicts.set_busy(true) };
        let ctx = self.ctx.clone();
        self.bus.spawn(move |_| Some(UiEvent::Conflicts(tkmm_core::conflicts::conflicts_for(&ctx, &keys))));
    }

    pub fn hash_enabled(self: &Rc<Self>, purpose: HashPurpose) {
        let keys: Vec<String> = {
            let st = self.st.borrow();
            st.active().entries.iter().filter(|e| e.enabled && !e.is_separator() && st.module(&e.key).is_some()).map(|e| e.key.clone()).collect()
        };
        let ctx = self.ctx.clone();
        self.bus.spawn(move |bus| {
            let b = bus.clone();
            let r = tkmm_core::hash::hash_packs(&ctx, &keys, &move |p| b.send(UiEvent::HashProgress(p)));
            Some(UiEvent::Hashed(purpose, r))
        });
    }

    // ------------------------------------------------------------------ actions

    pub unsafe fn switch_profile(self: &Rc<Self>, name: &str) {
        {
            let mut st = self.st.borrow_mut();
            if st.profiles.profiles.iter().any(|p| p.name == name) {
                st.profiles.active = name.to_string();
                st.selected.clear();
                st.focused = None;
                st.save_profiles();
            }
        }
        self.mark(DIRTY_ALL);
    }

    pub unsafe fn launch(self: &Rc<Self>, profile_name: Option<String>) {
        if let Some(name) = profile_name.filter(|n| !n.is_empty()) {
            let exists = self.st.borrow().profiles.profiles.iter().any(|p| p.name == name);
            if !exists {
                self.set_launch_message("failed", &t!("app-no-such-profile", name = &name));
                return;
            }
            self.switch_profile(&name);
        }
        // A cut-off pack crashes the game while it loads: repair it first (or, for a download
        // that only looks unfinished, let the player decide).
        if !self.launch_after_steam.get() && !self.downloads_ok_for_launch(true) {
            return;
        }
        // Steam brings Workshop items up to date when it starts a game itself, and so does CA's
        // launcher; starting the exe directly skips that, so an update Steam has not fetched yet
        // would load the old version. Ask Steam first and launch once it is done. Pressing Play
        // again while it runs starts the game without waiting.
        if self.launch_after_steam.replace(false) {
            self.set_task("");
        } else if !self.steam_busy.get() && !self.st.borrow().game_running {
            let ids = self.enabled_workshop_ids();
            let steam = self.st.borrow().paths.store == tkmm_core::paths::GameStore::Steam;
            if steam && !ids.is_empty() && self.ctx.settings().update_workshop_on_launch && tkmm_core::steam_ugc::dll_path().is_some() {
                self.launch_after_steam.set(true);
                self.set_launch_message("writing", &t!("app-checking-workshop"));
                self.check_workshop_before_launch(ids);
                self.mark(DIRTY_LAUNCH);
                return;
            }
        }
        // Automatic updates are disabled or the player skipped the wait.
        let ids = self.enabled_workshop_ids();
        if let Some(dir) = self.ctx.game_paths().workshop_dir.filter(|_| !ids.is_empty()) {
            let acf = tkmm_core::steam_acf::workshop_items(std::path::Path::new(&dir));
            let st = self.st.borrow();
            // Steam's record names another version, or the files on disk cannot be the published one.
            let older = |id: &String| {
                let Some(w) = st.workshop.get(id) else { return false };
                let have = tkmm_core::pack_health::folder_bytes(&std::path::Path::new(&dir).join(id));
                let written = st.mods.iter().filter(|m| m.workshop_id.as_ref() == Some(id)).map(|m| m.mtime).max().unwrap_or(0);
                w.size_rules_out(have, acf.get(id).and_then(|a| a.installed), written)
            };
            let pending: Vec<_> = ids.iter().filter(|id| acf.get(*id).is_some_and(|a| a.evidence.mismatch()) || older(id))
                .map(|id| st.workshop.get(id).map(|w| w.title.clone()).unwrap_or_else(|| id.clone())).collect();
            drop(st);
            if !pending.is_empty() && !crate::dialogs::confirm(&self.window, &t!("jobs-steam-update-title"),
                &t!("jobs-steam-update-incomplete", items = pending.join("\n"))) {
                self.set_launch_message("idle", "");
                return;
            }
        }
        self.launch_now();
    }

    /// Look up the newest publish times of `ids` and hand only the out-of-date ones to Steam
    /// (`UiEvent::LaunchChecked`). Asking Steam for every item re-downloads them all.
    fn check_workshop_before_launch(self: &Rc<Self>, ids: Vec<String>) {
        let ctx = self.ctx.clone();
        let profile = self.st.borrow().active();
        self.bus.spawn(move |_| {
            // Steam may have replaced a pack while the manager was already open.
            let scan = ctx.scan();
            let mods = ops::enabled_packs(&profile, &scan);
            // Offline: the cache and Steam's own manifest still catch most pending updates.
            let items = tkmm_core::workshop::workshop_latest(&ids).unwrap_or_else(|e| {
                eprintln!("pre-launch Workshop check: {e}");
                tkmm_core::workshop::workshop_cached()
            });
            let stale = tkmm_core::status::stale_workshop_ids(mods, &items);
            Some(UiEvent::LaunchChecked { items, stale })
        });
    }

    /// The pre-launch Workshop check is done: update what is out of date, or start right away.
    pub unsafe fn on_launch_checked(self: &Rc<Self>, stale: Vec<String>) {
        // Play was pressed again meanwhile, and the game is already starting.
        if !self.launch_after_steam.get() {
            return;
        }
        if stale.is_empty() {
            self.launch_after_steam.set(false);
            self.launch_now();
        } else {
            self.force_update(stale);
        }
        self.mark(DIRTY_LAUNCH);
    }

    /// Workshop ids of the packs the active profile loads.
    pub fn enabled_workshop_ids(&self) -> Vec<String> {
        let st = self.st.borrow();
        let mut ids: Vec<String> = ops::enabled_packs(&st.active(), &st.mods)
            .into_iter()
            .filter(|m| m.source == tkmm_core::packs::ModSource::Workshop)
            .filter_map(|m| m.workshop_id.clone())
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// Write the list and start the game with the active profile.
    pub unsafe fn launch_now(self: &Rc<Self>) {
        // Never with a cut-off pack, however the launch got here (Play twice, tray, command line).
        if !self.downloads_ok_for_launch(false) {
            self.launch_after_steam.set(false);
            self.set_launch_message("idle", "");
            return;
        }
        let (profile, save) = {
            let st = self.st.borrow();
            (st.active(), Some(st.load_save.clone()).filter(|s| !s.is_empty()))
        };
        // Epic goes through CA's launcher, whose own ticked mods load on top of our list.
        if self.st.borrow().paths.store == tkmm_core::paths::GameStore::Epic {
            let ticked = launch::ca_selected_mods(tkmm_core::paths::GameStore::Epic);
            if !ticked.is_empty()
                && !crate::dialogs::confirm(
                    &self.window,
                    &t!("app-ca-ticked-title"),
                    &t!("app-ca-ticked-text", count = ticked.len(), mods = ticked.join("\n")),
                )
            {
                return;
            }
        }
        // The list names packs by file name only and data/ is never a listed folder, so an older
        // copy left in data/ can load in place of the Workshop / Nexus pack the profile enables.
        let shadowed: Vec<String> = {
            let st = self.st.borrow();
            ops::name_clashes(&profile, &st.mods)
                .iter()
                .filter(|c| st.module(&c.loaded).map(|m| m.source != tkmm_core::packs::ModSource::Data).unwrap_or(false))
                .flat_map(|c| c.data_copies().filter(|d| !d.newer).map(|d| d.path.clone()).collect::<Vec<_>>())
                .collect()
        };
        // Coop: a launch that cannot give the player what the profile is set up for.
        let coop: Vec<String> = self.st.borrow().coop_problems().iter().filter(|p| p.blocking()).map(|p| p.text().to_string()).collect();
        if !coop.is_empty() && !crate::dialogs::confirm(&self.window, &t!("app-coop-title"), &t!("app-coop-start-anyway", problems = coop.join("\n\n"))) {
            return;
        }
        let tkfa: Vec<String> = self.st.borrow().tkfa().map(|t| t.problems.iter().map(|p| p.text()).collect()).unwrap_or_default();
        if !tkfa.is_empty() && !crate::dialogs::confirm(&self.window, &t!("dlls-tkfa-name"), &t!("app-coop-start-anyway", problems = tkfa.join("\n\n"))) {
            self.open_dll_card(crate::dll_tab::Card::ForAll);
            return;
        }
        if !shadowed.is_empty()
            && !crate::dialogs::confirm(
                &self.window,
                &t!("app-shadowed-title"),
                &t!("app-shadowed-text", count = shadowed.len(), files = shadowed.join("\n")),
            )
        {
            return;
        }
        self.set_launch_message("writing", &t!("app-starting"));
        let ctx = self.ctx.clone();
        let bus = self.bus.clone();
        let emit: Emit = Arc::new(move |s| bus.send(UiEvent::Launch(s)));
        match launch::launch_game(&ctx, &emit, &profile, save.as_deref()) {
            Ok(_) => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let mut st = self.st.borrow_mut();
                st.game_running = true;
                st.crash = None;
                st.update_active(|p| p.last_played = Some(now));
            }
            Err(e) => self.set_launch_message("failed", &e),
        }
        self.mark(DIRTY_LAUNCH | DIRTY_LIST);
    }

    /// Switch to another copy of the game (Steam / Epic / Game Pass) and rescan.
    pub unsafe fn set_game_root(self: &Rc<Self>, root: &str) {
        if self.st.borrow().game_running {
            crate::dialogs::error(&self.window, &t!("app-quit-before-switch-copy"));
            self.mark(DIRTY_ALL);
            return;
        }
        let mut s = self.ctx.settings();
        s.game_root = Some(root.to_string());
        if let Err(e) = self.ctx.set_settings(s) {
            crate::dialogs::error(&self.window, &e);
            return;
        }
        self.rescan();
        self.refresh_dll();
        self.refresh_saves();
        self.mark(DIRTY_ALL);
    }

    pub fn set_launch_message(&self, phase: &str, msg: &str) {
        self.st.borrow_mut().launch = Some(tkmm_core::launch::LaunchStatus { phase: phase.into(), message: msg.into(), pid: None, exit_code: None, history_id: None });
        self.mark(DIRTY_LAUNCH);
    }

    unsafe fn build_profile_menu(self: &Rc<Self>) {
        let m = &self.profile_menu;
        let add = |label: String, f: Box<dyn Fn()>| {
            let a = m.add_action_q_string(&qs(label));
            a.triggered().connect(&SlotNoArgs::new(&self.window, move || f()));
        };
        let this = self.clone();
        add(t!("app-menu-new-profile"), Box::new(move || this.profile_new(false)));
        let this = self.clone();
        add(t!("app-menu-duplicate"), Box::new(move || this.profile_new(true)));
        let this = self.clone();
        add(t!("app-menu-rename"), Box::new(move || this.profile_rename()));
        let this = self.clone();
        add(t!("app-menu-delete"), Box::new(move || this.profile_delete()));
        m.add_separator();
        let this = self.clone();
        add(t!("app-menu-export"), Box::new(move || this.export_profile()));
        let this = self.clone();
        add(t!("app-menu-import"), Box::new(move || this.import_profile()));
        m.add_separator();
        let this = self.clone();
        add(t!("app-menu-install-archive"), Box::new(move || this.pick_archive()));
        let this = self.clone();
        add(t!("app-menu-check-nexus"), Box::new(move || this.check_nexus_updates(true)));
        let this = self.clone();
        add(t!("app-menu-force-update"), Box::new(move || {
            let ids = this.pending_workshop_ids();
            if ids.is_empty() {
                crate::dialogs::info(&this.window, &t!("app-workshop-title"), &t!("app-no-pending-workshop"));
            } else {
                this.force_update(ids);
            }
        }));
        m.add_separator();
        let this = self.clone();
        add(t!("app-menu-create-report"), Box::new(move || this.create_report()));
        if crate::jobs::REPORT_WEBHOOK.is_some() {
            let this = self.clone();
            add(t!("app-menu-send-report"), Box::new(move || this.send_report()));
        }
        let this = self.clone();
        add(t!("app-menu-shortcut"), Box::new(move || {
            let name = this.st.borrow().profiles.active.clone();
            match tkmm_core::cli::create_profile_shortcut(&name) {
                Ok(p) => crate::dialogs::info(&this.window, &t!("app-shortcut-created-title"), &t!("app-shortcut-created", path = p)),
                Err(e) => crate::dialogs::error(&this.window, &e),
            }
        }));
    }

    unsafe fn profile_new(self: &Rc<Self>, duplicate: bool) {
        let active = self.st.borrow().profiles.active.clone();
        let initial = if duplicate { t!("app-profile-copy-name", name = &active) } else { String::new() };
        let Some(name) = crate::dialogs::ask_text(&self.window, &if duplicate { t!("app-duplicate-profile-title") } else { t!("app-new-profile-title") }, &t!("app-profile-name"), &initial) else { return };
        let r = {
            let mut st = self.st.borrow_mut();
            let from = duplicate.then(|| st.active());
            let mods = st.mods.clone();
            let r = profile_ops::create(&mut st.profiles, &name, from.as_ref(), &mods);
            if r.is_ok() {
                st.save_profiles();
            }
            r
        };
        match r {
            Ok(()) => self.mark(DIRTY_ALL),
            Err(e) => crate::dialogs::error(&self.window, &e),
        }
    }

    unsafe fn profile_rename(self: &Rc<Self>) {
        let active = self.st.borrow().profiles.active.clone();
        let Some(name) = crate::dialogs::ask_text(&self.window, &t!("app-rename-profile-title"), &t!("app-rename-profile-name"), &active) else { return };
        let r = {
            let mut st = self.st.borrow_mut();
            let r = profile_ops::rename(&mut st.profiles, &active, &name);
            if r.is_ok() {
                st.save_profiles();
            }
            r
        };
        match r {
            Ok(()) => self.mark(DIRTY_ALL),
            Err(e) => crate::dialogs::error(&self.window, &e),
        }
    }

    unsafe fn profile_delete(self: &Rc<Self>) {
        let active = self.st.borrow().profiles.active.clone();
        if !crate::dialogs::confirm(&self.window, &t!("app-delete-profile-title"), &t!("app-delete-profile-text", name = &active)) {
            return;
        }
        let r = {
            let mut st = self.st.borrow_mut();
            let r = profile_ops::delete(&mut st.profiles, &active);
            if r.is_ok() {
                st.save_profiles();
            }
            r
        };
        match r {
            Ok(()) => self.mark(DIRTY_ALL),
            Err(e) => crate::dialogs::error(&self.window, &e),
        }
    }

    /// Apply a forwarded or initial command line.
    pub unsafe fn apply_args(self: &Rc<Self>, args: StartupArgs) {
        if !args.minimized {
            self.show_window();
        }
        if let Some(url) = &args.nxm {
            self.install_nxm(url);
        }
        if args.launch {
            self.launch(args.profile);
        } else if let Some(p) = args.profile {
            self.switch_profile(&p);
        }
    }

    pub unsafe fn show_window(&self) {
        self.hidden_ok.set(false);
        self.window.show();
        self.window.raise();
        self.window.activate_window();
    }

    // ------------------------------------------------------------------ pump

    unsafe fn pump(self: &Rc<Self>) {
        loop {
            let ev = self.rx.borrow().try_recv();
            match ev {
                Ok(e) => self.handle(e),
                Err(_) => break,
            }
        }

        // Debounced notes save.
        let due = matches!(&*self.notes_pending.borrow(), Some((_, _, t)) if t.elapsed() > Duration::from_millis(800));
        if due {
            if let Some((key, text, _)) = self.notes_pending.borrow_mut().take() {
                self.st.borrow_mut().set_meta(&key, |m| m.notes = text);
            }
        }

        // Subscribing and unsubscribing happens in Steam, in another window, and nothing tells us
        // the Workshop folder changed - so rescan when the window comes back to the front.
        // Record the state first: folding the `replace` into the `&&` below would short-circuit
        // while the window is inactive, so losing focus would never be noticed.
        let active = tkmm_core::winproc::app_has_foreground();
        let was_active = self.was_active.replace(active);
        if active && !was_active && self.last_focus_scan.get().elapsed() > Duration::from_secs(3) {
            self.last_focus_scan.set(Instant::now());
            self.rescan();
        }

        // Game-running safety poll (the launch thread reports games it follows).
        if self.last_poll.get().elapsed() > Duration::from_secs(5) {
            self.last_poll.set(Instant::now());
            let running = launch::game_running();
            let changed = {
                let mut st = self.st.borrow_mut();
                let changed = st.game_running != running;
                st.game_running = running;
                changed
            };
            if changed {
                if !running {
                    self.refresh_saves();
                }
                self.mark(DIRTY_LAUNCH | DIRTY_LIST);
            }
        }

        if self.page() == PAGE_LOGS && self.last_logs.get().elapsed() > Duration::from_secs(2) {
            self.last_logs.set(Instant::now());
            self.logs.poll(self);
        }

        // Closing the window quits unless the app lives in the tray.
        if !self.window.is_visible() && !self.hidden_ok.get() && !self.ctx.settings().minimize_to_tray {
            qt_core::QCoreApplication::quit();
            return;
        }

        self.ml.flush_drop(self);
        if self.tour.borrow().is_some() {
            crate::tour::place(self);
        }

        if self.task_expires.get().map(|t| Instant::now() > t).unwrap_or(false) {
            self.set_task("");
        }

        let mut bits = self.dirty.replace(0);
        if bits == 0 {
            return;
        }
        // Don't rebuild the list under a press or drag; try again on a later tick.
        if bits & DIRTY_LIST != 0 && qt_gui::QGuiApplication::mouse_buttons().to_int() != 0 {
            self.dirty.set(DIRTY_LIST);
            bits &= !DIRTY_LIST;
        }
        self.suppress.set(true);
        if bits & DIRTY_HEADER != 0 {
            self.refresh_header();
        }
        if bits & DIRTY_LIST != 0 {
            self.ml.refresh(self);
        }
        if bits & DIRTY_DETAILS != 0 {
            details::refresh(self);
        }
        if bits & DIRTY_LAUNCH != 0 {
            launch_panel::refresh(self);
        }
        if bits & DIRTY_SETTINGS != 0 && self.page() == PAGE_SETTINGS {
            self.settings.refresh(self);
        }
        // The features follow the active profile, which DIRTY_LAUNCH announces.
        if bits & (DIRTY_PAGE | DIRTY_SETTINGS | DIRTY_LAUNCH) != 0 && self.page() == PAGE_DLLS {
            self.dll_tab.refresh(self);
        }
        // The last game's summary changes when a game starts or ends (DIRTY_LAUNCH).
        if bits & (DIRTY_PAGE | DIRTY_LAUNCH) != 0 && self.page() == PAGE_LOGS {
            self.logs.refresh_summary(self);
        }
        self.suppress.set(false);
    }

    unsafe fn handle(self: &Rc<Self>, e: UiEvent) {
        match e {
            UiEvent::Scanned { gen, paths, mods, installs } => {
                if gen != self.scan_gen.get() {
                    return; // superseded: a newer scan was requested while this one ran
                }
                let first = self.st.borrow().mods.is_empty();
                {
                    let mut st = self.st.borrow_mut();
                    // Switching to another copy brings in that copy's own profiles. This also
                    // fires on the first scan, when the loaded file is still the default one.
                    if st.profiles_store != paths.store {
                        st.load_profiles_for(paths.store);
                    }
                    st.paths = paths;
                    st.installs = installs;
                    st.set_mods(mods);
                }
                self.enable_pending();
                {
                    let mut guard = self.st.borrow_mut();
                    let st = &mut *guard;
                    // A row the list no longer shows must not stay selected, or the details pane
                    // keeps describing a pack that just vanished. Group headers are not packs.
                    if !st.filters.show_missing {
                        let by_key = &st.by_key;
                        let kept = |k: &String| by_key.contains_key(k) || tkmm_core::groups::is_separator_key(k);
                        st.selected.retain(kept);
                        if st.focused.as_ref().map(|k| !kept(k)).unwrap_or(false) {
                            st.focused = None;
                        }
                    }
                }
                // A mod subscribed to while the app was open has no cached metadata, so its row
                // would show the raw file name until the next restart. Only ids we have never
                // asked about count, or a deleted item would be refetched on every rescan.
                let unseen = {
                    let st = self.st.borrow();
                    let asked = self.ws_requested.borrow();
                    st.mods
                        .iter()
                        .filter_map(|m| m.workshop_id.as_deref())
                        .any(|id| !st.workshop.contains_key(id) && !asked.contains(id))
                };
                self.mark(DIRTY_ALL);
                self.refresh_se_scan();
                if self.launch_after_scan.replace(false) {
                    self.launch(None);
                }
                self.refresh_coop();
                if !first && unseen {
                    self.fetch_workshop();
                }
                if first {
                    // A leftover from a launch the app did not see out (closed mid-launch):
                    // drop it so a start straight from Epic does not reuse that profile.
                    let store = self.st.borrow().paths.store;
                    if !self.st.borrow().game_running {
                        launch::clear_user_script(store);
                    }
                    self.fetch_workshop();
                    self.refresh_saves();
                    self.seed_from_ca_launcher();
                    self.check_nexus_updates(false);
                    if let Some(args) = self.startup.borrow_mut().take() {
                        if args.launch || args.profile.is_some() || args.nxm.is_some() {
                            self.apply_args(args);
                        }
                    }
                }
            }
            UiEvent::Workshop(items) => {
                self.st.borrow_mut().workshop.extend(items);
                self.mark(DIRTY_LIST | DIRTY_DETAILS | DIRTY_LAUNCH);
            }
            UiEvent::SeScan(map) => {
                self.st.borrow_mut().se_scan = map;
                self.mark(DIRTY_LIST | DIRTY_DETAILS | DIRTY_LAUNCH);
            }
            UiEvent::Dll(s) => {
                self.st.borrow_mut().dll = Some(s);
                self.mark(DIRTY_ALL);
            }
            UiEvent::DllRemote(r, startup) => self.settings.on_dll_remote(self, r, startup),
            UiEvent::DllCatalog(r) => self.settings.on_dll_catalog(self, r),
            UiEvent::DllProgress(f) => self.settings.on_dll_progress(f),
            UiEvent::DllInstalled(r) => {
                self.settings.on_dll_installed(self, r);
                self.refresh_dll();
            }
            UiEvent::Launch(s) => {
                let ended = matches!(s.phase.as_str(), "exited" | "crashed");
                {
                    let mut st = self.st.borrow_mut();
                    if s.phase == "crashed" {
                        st.crash = Some((s.history_id, s.exit_code));
                    }
                    if ended {
                        st.game_running = false;
                    } else if s.phase != "failed" {
                        st.game_running = true;
                    }
                    st.launch = Some(s);
                }
                if ended {
                    self.refresh_saves();
                }
                self.mark(DIRTY_LAUNCH | DIRTY_LIST);
            }
            UiEvent::Saves(s) => {
                self.st.borrow_mut().saves = s;
                self.mark(DIRTY_LAUNCH);
            }
            UiEvent::HashProgress(p) => self.settings.on_hash_progress(&p),
            UiEvent::Hashed(purpose, r) => self.settings.on_hashed(self, purpose, r),
            UiEvent::Conflicts(r) => self.conflicts.show_report(self, r),
            UiEvent::Collection(r) => self.settings.on_collection(self, r),
            UiEvent::AppUpdate(r, verbose) => {
                // Non-verbose = the startup check: offer the update in a popup, then move on
                // to the DLL check unless the app is about to update and restart.
                let mut updating = false;
                match r {
                    Ok(Some(meta)) => {
                        self.update_label.set_text(&qs(t!("app-update-available", version = &meta.version)));
                        self.update_label.set_tool_tip(&qs(&meta.notes));
                        self.update_btn.set_enabled(true);
                        self.update_bar.set_visible(true);
                        *self.update_meta.borrow_mut() = Some(meta);
                        if !verbose {
                            let meta = self.update_meta.borrow().clone();
                            updating = meta.map(|m| self.offer_app_update(&m)).unwrap_or(false);
                        }
                    }
                    Ok(None) if verbose => crate::dialogs::info(&self.window, &t!("app-updates-title"), &t!("app-up-to-date")),
                    Err(e) if verbose => crate::dialogs::error(&self.window, &t!("app-update-check-failed", error = e)),
                    _ => {}
                }
                if !verbose && !updating {
                    if self.ctx.settings().check_dll_updates {
                        self.settings.check_dll(self, true);
                    } else {
                        self.after_dll_startup_check();
                    }
                }
            }
            UiEvent::UpdateProgress(f) => self.update_label.set_text(&qs(t!("app-update-downloading", percent = (f * 100.0).round()))),
            UiEvent::UpdateInstalled(r) => match r {
                Ok(()) => restart(),
                Err(e) => {
                    self.update_btn.set_enabled(true);
                    self.update_label.set_text(&qs(t!("app-update-failed")));
                    crate::dialogs::error(&self.window, &t!("app-update-install-failed", error = e));
                }
            },
            UiEvent::Cli(args) => self.apply_args(args),
            UiEvent::Task(t) => self.set_task(&t),
            UiEvent::NexusInstalled { result, archive, request, downloaded } => self.on_nexus_installed(result, archive, request, downloaded),
            UiEvent::NexusFailed(e) => self.on_nexus_failed(&e),
            UiEvent::NexusChecked(r, verbose) => self.on_nexus_checked(r, verbose),
            UiEvent::NexusUser(r) => self.settings.on_nexus_user(self, r),
            UiEvent::SteamDl(e) => self.on_steam_event(e),
            UiEvent::SteamDlDone(r) => self.on_steam_done(r),
            UiEvent::Subscribed { count, failed, error } => self.on_subscribed(count, failed, error),
            UiEvent::Repair(e) => self.on_repair_event(e),
            UiEvent::RepairDone { outcome, reset } => self.on_repair_done(outcome, reset),
            UiEvent::LaunchChecked { items, stale } => {
                self.st.borrow_mut().workshop.extend(items);
                self.mark(DIRTY_LIST | DIRTY_DETAILS);
                self.on_launch_checked(stale);
            }
            UiEvent::Report(r) => self.on_report(r),
            UiEvent::ReportSent(r) => self.on_report_sent(r),
            UiEvent::Coop(c) => {
                self.st.borrow_mut().coop = c;
                self.mark(DIRTY_ALL);
            }
            UiEvent::CoopRemote(r, startup) => self.settings.on_coop_remote(self, r, startup),
            UiEvent::TkfaProgress(f) => self.dll_tab.on_tkfa_progress(f),
            UiEvent::TkfaDone(r) => {
                self.dll_tab.on_tkfa_done(self, r);
                self.mark(DIRTY_ALL);
            }
            UiEvent::CoopProgress(f) => self.settings.on_coop_progress(f),
            UiEvent::CoopSetupDone(r) => {
                self.settings.on_coop_setup_done(self, r);
                self.refresh_coop();
            }
        }
    }

    /// First run: enable what the CA launcher had enabled.
    unsafe fn seed_from_ca_launcher(self: &Rc<Self>) {
        let marker = tkmm_core::paths::app_data_dir().join(".seeded");
        if marker.exists() {
            return;
        }
        let file = self.st.borrow().paths.used_mods_file.clone();
        let untouched = self.st.borrow().active().entries.iter().all(|e| !e.enabled);
        if let (Some(file), true) = (file, untouched) {
            if let Ok(imported) = ops::import_mod_list(&self.ctx, &file) {
                let keys: Vec<String> = imported.into_iter().filter_map(|i| i.key).collect();
                if !keys.is_empty() {
                    self.st.borrow_mut().update_active(|p| p.entries = profile_ops::enable_first(&p.entries, &keys));
                    self.mark(DIRTY_ALL);
                }
            }
        }
        let _ = std::fs::write(marker, "1");
    }

    unsafe fn refresh_header(self: &Rc<Self>) {
        let st = self.st.borrow();
        self.profile_combo.clear();
        let mut current = 0;
        for (i, p) in st.profiles.profiles.iter().enumerate() {
            let n = st.count_enabled(p);
            self.profile_combo.add_item_q_string_q_variant(&qs(format!("{} ({n})", p.name)), &qt_core::QVariant::from_q_string(&qs(&p.name)));
            if p.name == st.profiles.active {
                current = i as i32;
            }
        }
        self.profile_combo.set_current_index(current);
        self.profile_combo.set_enabled(!st.game_running);
        self.profile_btn.set_enabled(!st.game_running);
        let msg = if let Some(e) = &st.error {
            Some(e.clone())
        } else if st.paths.game_root.is_none() && !st.mods.is_empty() {
            Some(t!("app-game-not-found"))
        } else {
            None
        };
        self.banner.set_visible(msg.is_some());
        self.banner.set_text(&qs(msg.unwrap_or_default()));
        drop(st);
        self.tray.rebuild(self);
    }

    /// Drop profile entries whose pack is not installed. Only ever reached from an explicit user
    /// action - nothing prunes automatically, because `packs::scan` returns nothing for a folder
    /// it cannot read, and an offline drive looks exactly like an unsubscribe.
    pub unsafe fn purge_missing(self: &Rc<Self>) {
        let (name, here, total, no_workshop) = {
            let st = self.st.borrow();
            let active = st.active();
            let here = profile_ops::missing_keys(&active, &st.mods).len();
            let all: Vec<String> = st.profiles.profiles.iter().flat_map(|p| profile_ops::missing_keys(p, &st.mods)).collect();
            let no_workshop = st.paths.workshop_dir.is_none() && all.iter().any(|k| k.starts_with("ws:"));
            (active.name.clone(), here, all.len(), no_workshop)
        };
        if total == 0 {
            return;
        }
        if no_workshop {
            crate::dialogs::error(
                &self.window,
                &t!("app-purge-no-workshop"),
            );
            return;
        }
        let text = if total == here {
            t!("app-purge-text", count = here, profile = &name)
        } else {
            t!("app-purge-text-all", count = here, profile = &name, others = total - here)
        };
        if !self.ask_yes_no(&t!("app-purge-title"), &text) {
            return;
        }
        {
            let mut guard = self.st.borrow_mut();
            let st = &mut *guard;
            let mods = &st.mods;
            for p in &mut st.profiles.profiles {
                profile_ops::remove_missing(p, mods);
            }
            let by_key = &st.by_key;
            let kept = |k: &String| by_key.contains_key(k) || tkmm_core::groups::is_separator_key(k);
            st.selected.retain(kept);
            if st.focused.as_ref().map(|k| !kept(k)).unwrap_or(false) {
                st.focused = None;
            }
            st.save_profiles();
        }
        self.mark(DIRTY_ALL);
    }

    pub unsafe fn clipboard_set(&self, text: &str) {
        QGuiApplication::clipboard().set_text_1a(&qs(text));
    }

    pub unsafe fn ask_yes_no(&self, title: &str, text: &str) -> bool {
        QMessageBox::question_q_widget2_q_string(&self.window, &qs(title), &qs(text)) == StandardButton::Yes
    }
}

/// Start a fresh copy of the app and quit this one (after an update or a language change).
pub fn restart() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg(crate::single_instance::RESTART_FLAG).spawn();
    }
    unsafe { qt_core::QCoreApplication::quit() };
}
