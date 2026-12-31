//! The Settings page (opened with the Settings button in the header).

use crate::app::{App, DIRTY_ALL, DIRTY_LIST, PAGE_DLLS, PAGE_LOGS};
use crate::details::{bold, colored, label};
use crate::dialogs::UpdateChoice;
use crate::events::{HashPurpose, UiEvent};
use crate::icons;
use qt_core::{qs, QBox, QDate, QListOfQString, QVariant, SlotNoArgs, SlotOfBool, SlotOfInt};
use qt_widgets::{
    q_header_view::ResizeMode, QCheckBox, QComboBox, QDateEdit, QFileDialog, QGridLayout, QGroupBox, QHBoxLayout, QLabel, QLineEdit, QListWidget,
    QPlainTextEdit, QProgressBar, QPushButton, QScrollArea, QSpinBox, QSplitter, QStackedWidget, QTreeWidget, QTreeWidgetItem, QVBoxLayout, QWidget,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use tkmm_core::coop::{self, CoopInstall, CoopRelease};
use tkmm_core::dll::{self, CatalogEntry, InstalledDll, RemoteDll};
use tkmm_core::fmt::{days_from_civil, format_bytes, ymd};
use tkmm_core::hash::{PackHash, Progress};
use tkmm_core::sync::{self, SyncStatus};
use tkmm_core::workshop::CollectionResult;
use tkmm_core::{ops, paths, profile_ops, workshop};

/// The sections of the Settings page, in list order.
#[derive(Clone, Copy)]
#[allow(dead_code)] // every section can be opened directly; not all have a caller yet
pub enum Section {
    General = 0,
    Game = 1,
    Updates = 2,
    Nexus = 3,
    Together = 4,
    Advanced = 5,
}

/// One section: an entry in the list and a scrolling page with a title and one line on what it
/// is for. Returns the page's layout for its groups.
unsafe fn section_page(nav: &QBox<QListWidget>, pages: &QBox<QStackedWidget>, title: &str, intro: &str) -> QBox<QVBoxLayout> {
    nav.add_item_q_string(&qs(title));
    let scroll = QScrollArea::new_0a();
    scroll.set_widget_resizable(true);
    scroll.set_frame_shape(qt_widgets::q_frame::Shape::NoFrame);
    let page = QWidget::new_0a();
    let v = QVBoxLayout::new_1a(&page);
    v.set_contents_margins_4a(8, 0, 8, 0);
    v.set_spacing(10);
    let head = label(title);
    let f = qt_gui::QFont::new_copy(head.font());
    f.set_bold(true);
    f.set_point_size(f.point_size() + 2);
    head.set_font(&f);
    v.add_widget(&head);
    let note = label(intro);
    colored(&note, &icons::grey());
    v.add_widget(&note);
    scroll.set_widget(&page);
    pages.add_widget(&scroll);
    v
}

pub struct SettingsUi {
    pub root: QBox<QSplitter>,
    nav: QBox<QListWidget>,
    // game
    installs: QBox<QComboBox>,
    game_root: QBox<QLabel>,
    pub game_change: QBox<QPushButton>,
    game_auto: QBox<QPushButton>,
    ws_title: QBox<QLabel>,
    ws_dir: QBox<QLabel>,
    ws_change: QBox<QPushButton>,
    ws_auto: QBox<QPushButton>,
    version: QBox<QLabel>,
    open_game: QBox<QPushButton>,
    refresh_mods: QBox<QPushButton>,
    folders: QBox<QListWidget>,
    folder_add: QBox<QPushButton>,
    folder_remove: QBox<QPushButton>,
    cutoff: QBox<QDateEdit>,
    cutoff_reset: QBox<QPushButton>,
    // behaviour
    tray: QBox<QCheckBox>,
    app_updates: QBox<QCheckBox>,
    app_channel: QBox<QComboBox>,
    dll_updates: QBox<QCheckBox>,
    ws_updates: QBox<QCheckBox>,
    cache_hours: QBox<QSpinBox>,
    density: QBox<QComboBox>,
    language: QBox<QComboBox>,
    // nexus
    nexus_key: QBox<QLineEdit>,
    nexus_save: QBox<QPushButton>,
    nexus_get_key: QBox<QPushButton>,
    nexus_user: QBox<QLabel>,
    nexus_handler: QBox<QLabel>,
    nexus_register: QBox<QPushButton>,
    nexus_archive: QBox<QPushButton>,
    nexus_check: QBox<QPushButton>,
    nexus_folder: QBox<QPushButton>,
    // script extender
    dll_game: QBox<QLabel>,
    dll_list: QBox<QTreeWidget>,
    dll_folder: QBox<QPushButton>,
    dll_pin: QBox<QPushButton>,
    dll_unpin: QBox<QPushButton>,
    dll_remove: QBox<QPushButton>,
    dll_check: QBox<QPushButton>,
    dll_channel: QBox<QComboBox>,
    dll_catalog: QBox<QPushButton>,
    dll_import: QBox<QPushButton>,
    dll_log: QBox<QPushButton>,
    dll_latest: QBox<QLabel>,
    dll_install: QBox<QPushButton>,
    dll_progress: QBox<QProgressBar>,
    dll_auto: QBox<QCheckBox>,
    /// The script extender's versions box, shown in the DLLs tab.
    pub dll_box: QBox<QGroupBox>,
    dll_open_tab: QBox<QPushButton>,
    /// Three Kingdoms Coop's install box, shown on its card in the DLLs tab.
    pub coop_box: QBox<QGroupBox>,
    // three kingdoms coop
    coop_status: QBox<QLabel>,
    coop_install: QBox<QPushButton>,
    coop_check: QBox<QPushButton>,
    coop_workshop: QBox<QPushButton>,
    coop_project: QBox<QPushButton>,
    coop_uninstall: QBox<QPushButton>,
    coop_latest: QBox<QLabel>,
    coop_progress: QBox<QProgressBar>,
    coop_updates: QBox<QCheckBox>,
    // mod list preview
    preview: QBox<QPlainTextEdit>,
    // profiles
    pub imp_ca: QBox<QPushButton>,
    pub imp_collection: QBox<QPushButton>,
    imp_text: QBox<QPushButton>,
    export: QBox<QPushButton>,
    verify: QBox<QPushButton>,
    profile_msg: QBox<QLabel>,
    // about
    about: QBox<QLabel>,
    open_data: QBox<QPushButton>,
    check_app: QBox<QPushButton>,

    remote: RefCell<Option<RemoteDll>>,
    /// Last `reg query` of the nxm handler: (when, command). Refreshes are frequent; reg.exe is not.
    nxm_seen: RefCell<Option<(std::time::Instant, Option<String>)>>,
    /// Version to pin once its download finishes ("Install and use" in the catalog).
    pending_pin: RefCell<Option<String>>,
    /// Newest Coop release from the last check.
    coop_remote: RefCell<Option<CoopRelease>>,
    /// "Install…" was pressed before a check had run: ask once the check answers.
    coop_install_pending: std::cell::Cell<bool>,
    /// A Coop Setup is downloading or running.
    coop_busy: std::cell::Cell<bool>,
}

/// Question shown before a Coop Setup is downloaded and run.
fn coop_install_text(r: &CoopRelease, installed: Option<&CoopInstall>) -> String {
    let what = match installed {
        Some(c) if c.active() => t!("settings-coop-update-question",
            from = c.version.as_deref().map(|v| format!("v{v}")).unwrap_or_else(|| t!("settings-coop-installed-version")),
            version = &r.version
        ),
        Some(_) => t!("settings-coop-repair-question", version = &r.version),
        None => t!("settings-coop-install-question", version = &r.version),
    };
    let text = format!(
        "{what}\n\n{}\n\n{}\n\n{}",
        t!("settings-coop-install-details", setup = &r.setup_name, repo = format!("{}/{}", coop::OWNER, coop::REPO)),
        t!("settings-coop-install-separate"),
        crate::dialogs::clip_notes(&r.notes)
    );
    text.trim_end().to_string()
}

/// Question shown before a DLL download. `pin`: the catalog's "Install and use".
fn dll_install_text(r: &RemoteDll, pin: bool, pinned: Option<&str>) -> String {
    let what = if pin {
        t!("settings-dll-will-pin")
    } else if let Some(p) = pinned.filter(|p| *p != r.version) {
        t!("settings-dll-other-pinned", pinned = p)
    } else {
        t!("settings-dll-next-launch")
    };
    let text = format!("{}\n\n{what}\n\n{}", t!("settings-dll-install-question", version = &r.version), crate::dialogs::clip_notes(&r.notes));
    text.trim_end().to_string()
}

unsafe fn row(grid: &QBox<QGridLayout>, r: i32, title: &str) {
    let l = QLabel::from_q_string(&qs(title));
    grid.add_widget_3a(&l, r, 0);
}

unsafe fn button(text: &str) -> QBox<QPushButton> {
    QPushButton::from_q_string(&qs(text))
}

impl SettingsUi {
    pub fn build() -> SettingsUi {
        unsafe {
            // Sections listed on the left, one page each on the right.
            let root = QSplitter::new();
            let nav = QListWidget::new_0a();
            nav.set_style_sheet(&qs(crate::dll_tab::CARD_STYLE));
            nav.set_minimum_width(150);
            nav.set_maximum_width(220);
            root.add_widget(&nav);
            let pages = QStackedWidget::new_0a();
            root.add_widget(&pages);
            root.set_stretch_factor(0, 0);
            root.set_stretch_factor(1, 1);
            root.set_children_collapsible(false);
            let general = section_page(&nav, &pages, &t!("settings-section-general"), &t!("settings-section-general-intro"));
            let game = section_page(&nav, &pages, &t!("settings-section-game"), &t!("settings-section-game-intro"));
            let updates = section_page(&nav, &pages, &t!("settings-section-updates"), &t!("settings-section-updates-intro"));
            let nexus = section_page(&nav, &pages, &t!("settings-section-nexus"), &t!("settings-section-nexus-intro"));
            let together = section_page(&nav, &pages, &t!("settings-section-together"), &t!("settings-section-together-intro"));
            let advanced = section_page(&nav, &pages, &t!("settings-section-advanced"), &t!("settings-section-advanced-intro"));
            nav.set_current_row_1a(0);
            let v = &game;

            // Game and mod folders.
            let g = QGroupBox::from_q_string(&qs(t!("settings-group-folders")));
            let grid = QGridLayout::new_1a(&g);
            grid.set_column_stretch(1, 1);
            row(&grid, 0, &t!("settings-game-copy"));
            let installs = QComboBox::new_0a();
            installs.set_tool_tip(&qs(t!("settings-game-copy-tip")));
            grid.add_widget_3a(&installs, 0, 1);
            let game_change = button(&t!("settings-change"));
            let game_auto = button(&t!("settings-auto-detect"));
            grid.add_widget_3a(&game_change, 0, 2);
            grid.add_widget_3a(&game_auto, 0, 3);
            row(&grid, 6, &t!("settings-game-folder"));
            let game_root = label("");
            grid.add_widget_5a(&game_root, 6, 1, 1, 3);
            let ws_title = QLabel::from_q_string(&qs(t!("settings-workshop-folder")));
            grid.add_widget_3a(&ws_title, 1, 0);
            let ws_dir = label("");
            grid.add_widget_3a(&ws_dir, 1, 1);
            let ws_change = button(&t!("settings-change"));
            let ws_auto = button(&t!("settings-auto-detect"));
            grid.add_widget_3a(&ws_change, 1, 2);
            grid.add_widget_3a(&ws_auto, 1, 3);
            row(&grid, 2, &t!("settings-game-version"));
            let version = label("");
            grid.add_widget_3a(&version, 2, 1);
            let open_game = button(&t!("settings-open-folder"));
            let refresh_mods = button(&t!("settings-refresh-mods"));
            grid.add_widget_3a(&open_game, 2, 2);
            grid.add_widget_3a(&refresh_mods, 2, 3);
            row(&grid, 3, &t!("settings-extra-folders"));
            let folders = QListWidget::new_0a();
            folders.set_maximum_height(90);
            grid.add_widget_3a(&folders, 3, 1);
            let folder_add = button(&t!("settings-add-folder"));
            let folder_remove = button(&t!("settings-remove"));
            grid.add_widget_3a(&folder_add, 3, 2);
            grid.add_widget_3a(&folder_remove, 3, 3);
            let hint = label(&t!("settings-extra-folders-hint"));
            grid.add_widget_5a(&hint, 4, 1, 1, 3);
            row(&grid, 5, &t!("settings-older-than-patch"));
            let cutoff = QDateEdit::new();
            cutoff.set_calendar_popup(true);
            cutoff.set_display_format(&qs("d MMM yyyy"));
            cutoff.set_tool_tip(&qs(t!("settings-cutoff-tip")));
            grid.add_widget_3a(&cutoff, 5, 1);
            let cutoff_reset = button(&t!("settings-cutoff-reset"));
            grid.add_widget_3a(&cutoff_reset, 5, 2);
            v.add_widget(&g);

            // General: how the app looks and behaves.
            let g = QGroupBox::from_q_string(&qs(t!("settings-group-behaviour")));
            let b = QVBoxLayout::new_1a(&g);
            let lr = QHBoxLayout::new_0a();
            b.add_layout_1a(&lr);
            lr.add_widget(QLabel::from_q_string(&qs(t!("settings-language"))).into_ptr());
            let language = crate::language::combo();
            language.set_tool_tip(&qs(t!("settings-language-tip")));
            lr.add_widget(&language);
            lr.add_stretch_1a(1);
            let dr = QHBoxLayout::new_0a();
            b.add_layout_1a(&dr);
            dr.add_widget(QLabel::from_q_string(&qs(t!("settings-row-size"))).into_ptr());
            let density = crate::mod_list::density_combo();
            dr.add_widget(&density);
            dr.add_stretch_1a(1);
            let tray = QCheckBox::from_q_string(&qs(t!("settings-tray")));
            b.add_widget(&tray);
            b.add_widget(&label(&t!("settings-theme-note")));
            general.add_widget(&g);

            // Updates.
            let g = QGroupBox::from_q_string(&qs(t!("settings-group-updates")));
            let b = QVBoxLayout::new_1a(&g);
            let app_updates = QCheckBox::from_q_string(&qs(t!("settings-app-updates")));
            let app_channel = QComboBox::new_0a();
            app_channel.add_item_q_string_q_variant(&qs(t!("settings-channel-stable")), &QVariant::from_q_string(&qs("stable")));
            app_channel.add_item_q_string_q_variant(&qs(t!("settings-channel-prerelease")), &QVariant::from_q_string(&qs("prerelease")));
            app_channel.set_tool_tip(&qs(t!("settings-app-channel-tip")));
            let ar = QHBoxLayout::new_0a();
            b.add_layout_1a(&ar);
            ar.add_widget(&app_updates);
            ar.add_widget(&app_channel);
            ar.add_stretch_1a(1);
            let dll_updates = QCheckBox::from_q_string(&qs(t!("settings-dll-updates")));
            b.add_widget(&dll_updates);
            let ws_updates = QCheckBox::from_q_string(&qs(t!("settings-ws-updates")));
            ws_updates.set_tool_tip(&qs(t!("settings-ws-updates-tip")));
            b.add_widget(&ws_updates);
            let hr = QHBoxLayout::new_0a();
            b.add_layout_1a(&hr);
            hr.add_widget(QLabel::from_q_string(&qs(t!("settings-cache-hours"))).into_ptr());
            let cache_hours = QSpinBox::new_0a();
            cache_hours.set_range(1, 24 * 14);
            cache_hours.set_suffix(&qs(t!("settings-cache-hours-suffix")));
            hr.add_widget(&cache_hours);
            hr.add_stretch_1a(1);
            updates.add_widget(&g);
            let v = &nexus;

            // Nexus Mods.
            let g = QGroupBox::from_q_string(&qs(t!("settings-group-nexus")));
            let n = QGridLayout::new_1a(&g);
            n.set_column_stretch(1, 1);
            row(&n, 0, &t!("settings-nexus-api-key"));
            let nexus_key = QLineEdit::new();
            nexus_key.set_echo_mode(qt_widgets::q_line_edit::EchoMode::Password);
            nexus_key.set_placeholder_text(&qs(t!("settings-nexus-key-placeholder")));
            n.add_widget_3a(&nexus_key, 0, 1);
            let nexus_save = button(&t!("settings-nexus-save"));
            let nexus_get_key = button(&t!("settings-nexus-get-key"));
            nexus_get_key.set_tool_tip(&qs(t!("settings-nexus-get-key-tip")));
            n.add_widget_3a(&nexus_save, 0, 2);
            n.add_widget_3a(&nexus_get_key, 0, 3);
            let nexus_user = label("");
            n.add_widget_5a(&nexus_user, 1, 1, 1, 3);
            row(&n, 2, &t!("settings-nexus-links"));
            let nexus_handler = label("");
            n.add_widget_3a(&nexus_handler, 2, 1);
            let nexus_register = button(&t!("settings-nexus-register"));
            nexus_register.set_tool_tip(&qs(t!("settings-nexus-register-tip")));
            n.add_widget_5a(&nexus_register, 2, 2, 1, 2);
            let nr = QHBoxLayout::new_0a();
            n.add_layout_5a(&nr, 3, 1, 1, 3);
            let nexus_archive = button(&t!("settings-nexus-archive"));
            let nexus_check = button(&t!("settings-check-updates"));
            let nexus_folder = button(&t!("settings-nexus-folder"));
            for w in [&nexus_archive, &nexus_check, &nexus_folder] {
                nr.add_widget(w);
            }
            nr.add_stretch_1a(1);
            let hint = label(&t!("settings-nexus-hint"));
            n.add_widget_5a(&hint, 4, 1, 1, 3);
            v.add_widget(&g);

            // Script extender.
            let g = QGroupBox::from_q_string(&qs(t!("settings-group-dll")));
            let s = QVBoxLayout::new_1a(&g);
            let dll_game = label("");
            s.add_widget(&dll_game);
            let dll_list = QTreeWidget::new_0a();
            let h = QListOfQString::new_0a();
            for t in [t!("settings-col-version"), t!("settings-col-game-build"), t!("settings-col-status")] {
                h.append_q_string(&qs(t));
            }
            dll_list.set_header_labels(&h);
            dll_list.set_root_is_decorated(false);
            dll_list.set_maximum_height(120);
            dll_list.header().set_section_resize_mode_2a(2, ResizeMode::Stretch);
            s.add_widget(&dll_list);
            let r1 = QHBoxLayout::new_0a();
            s.add_layout_1a(&r1);
            let dll_folder = button(&t!("settings-open-folder"));
            let dll_pin = button(&t!("settings-dll-pin"));
            dll_pin.set_tool_tip(&qs(t!("settings-dll-pin-tip")));
            let dll_unpin = button(&t!("settings-dll-unpin"));
            dll_unpin.set_tool_tip(&qs(t!("settings-dll-unpin-tip")));
            let dll_remove = button(&t!("settings-dll-remove"));
            let dll_log = button(&t!("settings-dll-log"));
            let dll_import = button(&t!("settings-dll-import"));
            for w in [&dll_folder, &dll_pin, &dll_unpin, &dll_remove, &dll_log, &dll_import] {
                r1.add_widget(w);
            }
            r1.add_stretch_1a(1);
            let r2 = QHBoxLayout::new_0a();
            s.add_layout_1a(&r2);
            let dll_check = button(&t!("settings-dll-check"));
            let dll_channel = QComboBox::new_0a();
            dll_channel.add_item_q_string_q_variant(&qs(t!("settings-channel-stable")), &QVariant::from_q_string(&qs("stable")));
            dll_channel.add_item_q_string_q_variant(&qs(t!("settings-channel-prerelease")), &QVariant::from_q_string(&qs("prerelease")));
            let dll_catalog = button(&t!("settings-dll-catalog"));
            dll_catalog.set_tool_tip(&qs(t!("settings-dll-catalog-tip")));
            let dll_latest = QLabel::new();
            let dll_install = button(&t!("settings-install"));
            dll_install.set_visible(false);
            r2.add_widget(&dll_check);
            r2.add_widget(&dll_channel);
            r2.add_widget(&dll_catalog);
            r2.add_widget_2a(&dll_latest, 1);
            r2.add_widget(&dll_install);
            let dll_progress = QProgressBar::new_0a();
            dll_progress.set_range(0, 100);
            dll_progress.set_visible(false);
            s.add_widget(&dll_progress);
            let dll_auto = QCheckBox::from_q_string(&qs(t!("settings-dll-auto")));
            s.add_widget(&dll_auto);
            // The box lives in the DLLs tab (dll_tab.rs adds it there); Settings points to it.
            let dll_box = g;
            let g = QGroupBox::from_q_string(&qs(t!("settings-group-dll")));
            let s = QHBoxLayout::new_1a(&g);
            s.add_widget_2a(&label(&t!("settings-dll-moved")), 1);
            let dll_open_tab = button(&t!("settings-dll-open-tab"));
            s.add_widget(&dll_open_tab);
            updates.add_widget(&g);
            let v = &together;

            // Three Kingdoms Coop.
            let coop_group = QGroupBox::from_q_string(&qs(t!("settings-group-coop")));
            let c = QVBoxLayout::new_1a(&coop_group);
            let coop_status = label("");
            c.add_widget(&coop_status);
            let cr = QHBoxLayout::new_0a();
            c.add_layout_1a(&cr);
            let coop_install = button(&t!("settings-coop-install"));
            coop_install.set_tool_tip(&qs(t!("settings-coop-install-tip")));
            let coop_check = button(&t!("settings-check-updates"));
            let coop_workshop = button(&t!("settings-coop-workshop"));
            coop_workshop.set_tool_tip(&qs(t!("settings-coop-workshop-tip")));
            let coop_project = button(&t!("settings-coop-project"));
            let coop_uninstall = button(&t!("settings-coop-uninstall"));
            coop_uninstall.set_tool_tip(&qs(t!("settings-coop-uninstall-tip")));
            for w in [&coop_install, &coop_check, &coop_workshop, &coop_project, &coop_uninstall] {
                cr.add_widget(w);
            }
            cr.add_stretch_1a(1);
            let coop_latest = label("");
            c.add_widget(&coop_latest);
            let coop_progress = QProgressBar::new_0a();
            coop_progress.set_range(0, 100);
            coop_progress.set_visible(false);
            c.add_widget(&coop_progress);
            let coop_updates = QCheckBox::from_q_string(&qs(t!("settings-coop-updates")));
            c.add_widget(&coop_updates);
            c.add_widget(&label(&t!("settings-coop-about")));

            // Profiles: sharing a mod list with a co-op partner, first on the page.
            let g = QGroupBox::from_q_string(&qs(t!("settings-group-profiles")));
            let p = QVBoxLayout::new_1a(&g);
            let r = QHBoxLayout::new_0a();
            let imp_ca = button(&t!("settings-import-ca"));
            let imp_collection = button(&t!("settings-import-collection"));
            let imp_text = button(&t!("settings-import-text"));
            let export = button(&t!("settings-export"));
            let verify = button(&t!("settings-verify"));
            for w in [&imp_ca, &imp_collection, &imp_text, &export, &verify] {
                r.add_widget(w);
            }
            r.add_stretch_1a(1);
            p.add_layout_1a(&r);
            let profile_msg = label("");
            p.add_widget(&profile_msg);
            v.add_widget(&g);
            // The Coop box lives in the DLLs tab, as its own card (dll_tab.rs adds it there).
            let coop_box = coop_group;
            coop_box.set_title(&qs(t!("dlls-install-updates")));

            // Generated mod list.
            let g = QGroupBox::from_q_string(&qs(t!("settings-group-modlist")));
            let p = QVBoxLayout::new_1a(&g);
            p.add_widget(&label(&t!("settings-modlist-hint")));
            let preview = QPlainTextEdit::new();
            preview.set_read_only(true);
            preview.set_minimum_height(220);
            let f = qt_gui::QFont::new_copy(preview.font());
            f.set_family(&qs("Consolas"));
            preview.set_font(&f);
            p.add_widget(&preview);
            advanced.add_widget(&g);

            // About.
            let g = QGroupBox::from_q_string(&qs(t!("settings-group-about")));
            let a = QHBoxLayout::new_1a(&g);
            let about = label("");
            a.add_widget_2a(&about, 1);
            let open_data = button(&t!("settings-open-data"));
            let check_app = button(&t!("settings-check-app"));
            a.add_widget(&open_data);
            a.add_widget(&check_app);
            advanced.add_widget(&g);
            for p in [&general, &game, &updates, &nexus, &together, &advanced] {
                p.add_stretch_1a(1);
            }
            let pp = pages.as_ptr();
            nav.current_row_changed().connect(&SlotOfInt::new(&root, move |i| pp.set_current_index(i)));

            SettingsUi {
                root,
                nav,
                installs,
                game_root,
                game_change,
                game_auto,
                ws_title,
                ws_dir,
                ws_change,
                ws_auto,
                version,
                open_game,
                refresh_mods,
                folders,
                folder_add,
                folder_remove,
                cutoff,
                cutoff_reset,
                tray,
                app_updates,
                app_channel,
                dll_updates,
                ws_updates,
                cache_hours,
                density,
                language,
                nexus_key,
                nexus_save,
                nexus_get_key,
                nexus_user,
                nexus_handler,
                nexus_register,
                nexus_archive,
                nexus_check,
                nexus_folder,
                dll_game,
                dll_list,
                dll_folder,
                dll_pin,
                dll_unpin,
                dll_remove,
                dll_check,
                dll_channel,
                dll_catalog,
                dll_import,
                dll_log,
                dll_latest,
                dll_install,
                dll_progress,
                dll_auto,
                dll_box,
                dll_open_tab,
                coop_box,
                coop_status,
                coop_install,
                coop_check,
                coop_workshop,
                coop_project,
                coop_uninstall,
                coop_latest,
                coop_progress,
                coop_updates,
                preview,
                imp_ca,
                imp_collection,
                imp_text,
                export,
                verify,
                profile_msg,
                about,
                open_data,
                check_app,
                remote: RefCell::new(None),
                nxm_seen: RefCell::new(None),
                pending_pin: RefCell::new(None),
                coop_remote: RefCell::new(None),
                coop_install_pending: std::cell::Cell::new(false),
                coop_busy: std::cell::Cell::new(false),
            }
        }
    }

    pub unsafe fn show_section(&self, s: Section) {
        self.nav.set_current_row_1a(s as i32);
    }

    /// Change settings through the context (persists) and redraw.
    unsafe fn update_settings(app: &Rc<App>, f: impl FnOnce(&mut tkmm_core::settings::Settings)) {
        let mut s = app.ctx.settings();
        let before = (s.game_root.clone(), s.workshop_dir.clone(), s.extra_mod_dirs.clone());
        f(&mut s);
        let changed_paths = before != (s.game_root.clone(), s.workshop_dir.clone(), s.extra_mod_dirs.clone());
        let tray = s.minimize_to_tray;
        if let Err(e) = app.ctx.set_settings(s) {
            crate::dialogs::error(&app.window, &e);
        }
        app.tray.set_visible(tray);
        if changed_paths {
            app.rescan();
            app.refresh_dll();
        }
        app.mark(DIRTY_ALL);
    }

    pub unsafe fn connect(&self, app: &Rc<App>) {
        let w = &app.window;
        macro_rules! on_click {
            ($btn:expr, $body:expr) => {{
                let this = app.clone();
                let f = $body;
                $btn.clicked().connect(&SlotNoArgs::new(w, move || f(&this)));
            }};
        }
        on_click!(self.game_change, |a: &Rc<App>| {
            let d = QFileDialog::get_existing_directory_2a(&a.window, &qs(t!("settings-pick-game-folder"))).to_std_string();
            if !d.is_empty() {
                SettingsUi::update_settings(a, |s| s.game_root = Some(d));
            }
        });
        on_click!(self.game_auto, |a: &Rc<App>| SettingsUi::update_settings(a, |s| s.game_root = None));
        let this = app.clone();
        self.installs.activated().connect(&SlotOfInt::new(w, move |_| {
            if this.suppress.get() {
                return;
            }
            let root = this.settings.installs.current_data_0a().to_string().to_std_string();
            if root.is_empty() || this.st.borrow().paths.game_root.as_deref() == Some(root.as_str()) {
                return;
            }
            this.set_game_root(&root);
        }));
        on_click!(self.ws_change, |a: &Rc<App>| {
            let d = QFileDialog::get_existing_directory_2a(&a.window, &qs(t!("settings-pick-workshop-folder"))).to_std_string();
            if !d.is_empty() {
                SettingsUi::update_settings(a, |s| s.workshop_dir = Some(d));
            }
        });
        on_click!(self.ws_auto, |a: &Rc<App>| SettingsUi::update_settings(a, |s| s.workshop_dir = None));
        on_click!(self.open_game, |a: &Rc<App>| {
            if let Some(r) = a.st.borrow().paths.game_root.clone() {
                crate::details::open_url(&format!("file:///{}", r.replace('\\', "/")));
            }
        });
        on_click!(self.refresh_mods, |a: &Rc<App>| a.rescan());
        on_click!(self.nexus_save, |a: &Rc<App>| {
            let key = a.settings.nexus_key.text().to_std_string().trim().to_string();
            SettingsUi::update_settings(a, |s| s.nexus_api_key = key.clone());
            if key.is_empty() {
                a.settings.nexus_user.set_text(&qs(t!("settings-nexus-no-key")));
                return;
            }
            a.settings.nexus_user.set_text(&qs(t!("settings-nexus-checking")));
            a.bus.spawn(move |_| Some(UiEvent::NexusUser(tkmm_core::nexus::validate(&key))));
        });
        on_click!(self.nexus_get_key, |_a: &Rc<App>| crate::details::open_url("https://next.nexusmods.com/settings/api-keys"));
        on_click!(self.nexus_register, |a: &Rc<App>| {
            let Ok(exe) = std::env::current_exe() else { return };
            let ours = tkmm_core::nexus::handler_command(&exe);
            let current = tkmm_core::nexus::nxm_handler();
            if current.as_deref() == Some(ours.as_str()) {
                return;
            }
            let text = match &current {
                Some(c) => format!("{}\n\n{c}\n\n{}", t!("settings-nexus-links-current"), t!("settings-nexus-links-switch")),
                None => t!("settings-nexus-links-take"),
            };
            if !crate::dialogs::confirm(&a.window, &t!("settings-nexus-links-title"), &text) {
                return;
            }
            if let Err(e) = tkmm_core::nexus::register_nxm_handler(&exe) {
                crate::dialogs::error(&a.window, &t!("settings-nexus-register-failed", error = e));
            }
            *a.settings.nxm_seen.borrow_mut() = None;
            a.mark(DIRTY_ALL);
        });
        on_click!(self.nexus_archive, |a: &Rc<App>| a.pick_archive());
        on_click!(self.nexus_check, |a: &Rc<App>| a.check_nexus_updates(true));
        on_click!(self.nexus_folder, |_a: &Rc<App>| {
            let dir = tkmm_core::nexus::root();
            let _ = std::fs::create_dir_all(&dir);
            crate::details::open_url(&format!("file:///{}", dir.to_string_lossy().replace('\\', "/")));
        });
        on_click!(self.folder_add, |a: &Rc<App>| {
            let d = QFileDialog::get_existing_directory_2a(&a.window, &qs(t!("settings-pick-pack-folder"))).to_std_string();
            if !d.is_empty() {
                SettingsUi::update_settings(a, |s| {
                    if !s.extra_mod_dirs.iter().any(|x| x.eq_ignore_ascii_case(&d)) {
                        s.extra_mod_dirs.push(d.replace('/', "\\"));
                    }
                });
            }
        });
        on_click!(self.folder_remove, |a: &Rc<App>| {
            let cur = a.settings.folders.current_item();
            if cur.is_null() {
                return;
            }
            let d = cur.text().to_std_string();
            SettingsUi::update_settings(a, |s| s.extra_mod_dirs.retain(|x| x != &d));
        });
        let this = app.clone();
        self.cutoff.editing_finished().connect(&SlotNoArgs::new(w, move || {
            if this.suppress.get() {
                return;
            }
            let d = this.settings.cutoff.date();
            let t = days_from_civil(d.year_0a() as i64, d.month_0a() as u32, d.day_0a() as u32);
            SettingsUi::update_settings(&this, |s| s.outdated_before = Some(t));
        }));
        on_click!(self.cutoff_reset, |a: &Rc<App>| SettingsUi::update_settings(a, |s| s.outdated_before = None));

        for (cb, which) in [(&self.tray, 0), (&self.app_updates, 1), (&self.dll_updates, 2), (&self.ws_updates, 4), (&self.dll_auto, 3)] {
            let this = app.clone();
            cb.clicked().connect(&SlotOfBool::new(w, move |on| {
                SettingsUi::update_settings(&this, |s| match which {
                    0 => s.minimize_to_tray = on,
                    1 => s.check_app_updates = on,
                    2 => s.check_dll_updates = on,
                    4 => s.update_workshop_on_launch = on,
                    _ => s.auto_inject_external = on,
                })
            }));
        }
        let this = app.clone();
        self.cache_hours.value_changed().connect(&SlotOfInt::new(w, move |h| {
            if !this.suppress.get() {
                SettingsUi::update_settings(&this, |s| s.workshop_cache_hours = h.max(1) as u32);
            }
        }));

        let this = app.clone();
        self.density.activated().connect(&SlotOfInt::new(w, move |_| {
            let v = this.settings.density.current_data_0a().to_string().to_std_string();
            crate::mod_list::set_density(&this, &v);
        }));

        on_click!(self.dll_folder, |a: &Rc<App>| {
            if let Some(d) = a.settings.selected_dll(a) {
                crate::details::reveal(&d.path);
            }
        });
        on_click!(self.dll_pin, |a: &Rc<App>| {
            let Some(d) = a.settings.selected_dll(a) else { return };
            if !d.compatible {
                crate::dialogs::error(&a.window, &t!("settings-dll-wrong-build", version = &d.version));
                return;
            }
            match dll::dll_set_pin(Some(&d.version)) {
                Ok(()) => a.refresh_dll(),
                Err(e) => crate::dialogs::error(&a.window, &e),
            }
        });
        on_click!(self.dll_unpin, |a: &Rc<App>| match dll::dll_set_pin(None) {
            Ok(()) => a.refresh_dll(),
            Err(e) => crate::dialogs::error(&a.window, &e),
        });
        on_click!(self.dll_catalog, |a: &Rc<App>| {
            a.settings.dll_catalog.set_enabled(false);
            a.settings.dll_latest.set_text(&qs(t!("settings-dll-loading-versions")));
            let ctx = a.ctx.clone();
            a.bus.spawn(move |_| Some(UiEvent::DllCatalog(dll::dll_catalog(&ctx))));
        });
        on_click!(self.dll_remove, |a: &Rc<App>| {
            let Some(d) = a.settings.selected_dll(a) else { return };
            if !crate::dialogs::confirm(&a.window, &t!("settings-dll-remove-title"), &t!("settings-dll-remove-question", version = &d.version)) {
                return;
            }
            match dll::dll_remove(d.version.clone()) {
                Ok(()) => a.refresh_dll(),
                Err(e) => crate::dialogs::error(&a.window, &e),
            }
        });
        on_click!(self.dll_log, |a: &Rc<App>| a.set_page(PAGE_LOGS));
        on_click!(self.dll_import, |a: &Rc<App>| {
            let file = QFileDialog::get_open_file_name_4a(&a.window, &qs(t!("settings-dll-pick-file")), &qs(""), &qs(t!("settings-dll-filter"))).to_std_string();
            if file.is_empty() {
                return;
            }
            let Some(version) = crate::dialogs::ask_text(&a.window, &t!("settings-dll-import-title"), &t!("settings-dll-import-version"), "") else { return };
            match dll::dll_import_local(&a.ctx, &file, &version) {
                Ok(d) => {
                    a.refresh_dll();
                    crate::dialogs::info(&a.window, &t!("settings-dll-imported-title"), &t!("settings-dll-imported", version = &d.version));
                }
                Err(e) => crate::dialogs::error(&a.window, &e),
            }
        });
        on_click!(self.dll_check, |a: &Rc<App>| a.settings.check_dll(a, false));
        let this = app.clone();
        self.app_channel.activated().connect(&SlotOfInt::new(w, move |_| {
            let v = this.settings.app_channel.current_data_0a().to_string().to_std_string();
            SettingsUi::update_settings(&this, |s| s.app_channel = v.clone());
            this.check_app_update(true);
        }));
        let this = app.clone();
        self.language.activated().connect(&SlotOfInt::new(w, move |_| {
            let v = this.settings.language.current_data_0a().to_string().to_std_string();
            if v == this.ctx.settings().language {
                return;
            }
            SettingsUi::update_settings(&this, |s| s.language = v.clone());
            // Every widget's text is set when it is built, so a new language needs a restart.
            if crate::dialogs::confirm(&this.window, &t!("language-restart-title"), &t!("language-restart-text")) {
                crate::app::restart();
            }
        }));
        let this = app.clone();
        self.dll_channel.activated().connect(&SlotOfInt::new(w, move |_| {
            let v = this.settings.dll_channel.current_data_0a().to_string().to_std_string();
            SettingsUi::update_settings(&this, |s| s.dll_channel = v);
            this.settings.check_dll(&this, false);
        }));
        on_click!(self.dll_install, |a: &Rc<App>| {
            let Some(r) = a.settings.remote.borrow().clone() else { return };
            if crate::dialogs::confirm(&a.window, &t!("settings-dll-install-title"), &dll_install_text(&r, false, a.settings.pinned(a).as_deref())) {
                a.settings.install_dll(a, r, false);
            }
        });
        on_click!(self.coop_check, |a: &Rc<App>| a.settings.check_coop(a, false));
        on_click!(self.coop_install, |a: &Rc<App>| {
            if a.settings.coop_remote.borrow().is_some() {
                a.settings.confirm_coop_install(a);
            } else {
                a.settings.coop_install_pending.set(true);
                a.settings.check_coop(a, false);
            }
        });
        on_click!(self.coop_workshop, |_a: &Rc<App>| crate::details::open_url(&coop::workshop_uri()));
        on_click!(self.coop_project, |_a: &Rc<App>| crate::details::open_url(&coop::repo_url()));
        on_click!(self.coop_uninstall, |_a: &Rc<App>| crate::details::open_url("ms-settings:appsfeatures"));
        let this = app.clone();
        self.coop_updates.clicked().connect(&SlotOfBool::new(w, move |on| SettingsUi::update_settings(&this, |s| s.check_coop_updates = on)));
        on_click!(self.dll_open_tab, |a: &Rc<App>| a.set_page(PAGE_DLLS));

        on_click!(self.imp_ca, |a: &Rc<App>| a.settings.import_ca(a));
        on_click!(self.imp_collection, |a: &Rc<App>| {
            let Some(input) = crate::dialogs::ask_text(&a.window, &t!("settings-collection-title"), &t!("settings-collection-input"), "") else { return };
            a.settings.profile_msg.set_text(&qs(t!("settings-collection-fetching")));
            a.bus.spawn(move |_| Some(UiEvent::Collection(workshop::workshop_collection(&input))));
        });
        on_click!(self.imp_text, |a: &Rc<App>| a.settings.import_text(a));
        on_click!(self.export, |a: &Rc<App>| {
            a.settings.profile_msg.set_text(&qs(t!("settings-hashing")));
            a.hash_enabled(HashPurpose::Export);
        });
        on_click!(self.verify, |a: &Rc<App>| {
            let Some(text) = crate::dialogs::ask_multiline(&a.window, &t!("settings-verify-title"), &t!("settings-verify-intro"), &t!("settings-verify-compare"))
            else {
                return;
            };
            *a.verify_text.borrow_mut() = text;
            a.settings.profile_msg.set_text(&qs(t!("settings-hashing")));
            a.hash_enabled(HashPurpose::Verify);
        });

        on_click!(self.open_data, |a: &Rc<App>| {
            let _ = a;
            crate::details::open_url(&format!("file:///{}", paths::app_data_dir().to_string_lossy().replace('\\', "/")));
        });
        on_click!(self.check_app, |a: &Rc<App>| a.check_app_update(true));
    }

    unsafe fn selected_dll(&self, app: &Rc<App>) -> Option<InstalledDll> {
        let cur = self.dll_list.current_item();
        if cur.is_null() {
            return None;
        }
        let version = cur.data(0, qt_core::ItemDataRole::UserRole.to_int()).to_string().to_std_string();
        app.st.borrow().dll.as_ref()?.installed.iter().find(|d| d.version == version).cloned()
    }

    /// `startup`: offer a found update in a popup instead of only showing the Install button.
    pub fn check_dll(&self, app: &Rc<App>, startup: bool) {
        unsafe {
            self.dll_latest.set_text(&qs(t!("settings-checking")));
        }
        let ctx = app.ctx.clone();
        app.bus.spawn(move |_| Some(UiEvent::DllRemote(dll::dll_check_update(&ctx), startup)));
    }

    fn pinned(&self, app: &Rc<App>) -> Option<String> {
        app.st.borrow().dll.as_ref().and_then(|d| d.pinned.clone())
    }

    /// Download and install `r` (no questions; callers have asked). `pin`: use it from now on.
    unsafe fn install_dll(&self, app: &Rc<App>, r: RemoteDll, pin: bool) {
        *self.pending_pin.borrow_mut() = pin.then(|| r.version.clone());
        self.dll_install.set_enabled(false);
        self.dll_catalog.set_enabled(false);
        self.dll_latest.set_text(&qs(t!("settings-dll-downloading", version = &r.version)));
        self.dll_progress.set_value(0);
        self.dll_progress.set_visible(true);
        let ctx = app.ctx.clone();
        app.bus.spawn(move |bus| {
            let b = bus.clone();
            Some(UiEvent::DllInstalled(dll::dll_install(&ctx, &r, &move |f| b.send(UiEvent::DllProgress(f)))))
        });
    }

    pub unsafe fn on_dll_remote(&self, app: &Rc<App>, r: Result<RemoteDll, String>, startup: bool) {
        match r {
            Ok(remote) => {
                let version = format!("v{}", remote.version);
                self.dll_latest.set_text(&qs(if remote.installed { t!("settings-latest-installed", version = version) } else { t!("settings-latest", version = version) }));
                self.dll_latest.set_tool_tip(&qs(&remote.notes));
                self.dll_install.set_visible(!remote.installed);
                self.dll_install.set_enabled(true);
                let offer = startup && !remote.installed && app.ctx.settings().skipped_dll_version != remote.version;
                *self.remote.borrow_mut() = Some(remote.clone());
                if offer {
                    self.offer_dll(app, remote);
                }
            }
            Err(e) => {
                self.dll_latest.set_text(&qs(e));
                self.dll_install.set_visible(false);
            }
        }
        if startup {
            app.after_dll_startup_check();
        }
    }

    /// `startup`: only for an installed Coop, and a newer release is offered in a popup.
    pub fn check_coop(&self, app: &Rc<App>, startup: bool) {
        if !startup {
            unsafe { self.coop_latest.set_text(&qs(t!("settings-checking-github"))) };
        }
        let ctx = app.ctx.clone();
        app.bus.spawn(move |_| {
            let installed = ctx.game_paths().game_root.and_then(|r| coop::detect(std::path::Path::new(&r)));
            if startup && installed.is_none() {
                return None;
            }
            // the same flavour as installed: a Debug build is only replaced by a Debug build
            let debug = installed.map(|c| c.debug).unwrap_or(false);
            Some(UiEvent::CoopRemote(coop::latest(false, debug), startup))
        });
    }

    pub unsafe fn on_coop_remote(&self, app: &Rc<App>, r: Result<Option<CoopRelease>, String>, startup: bool) {
        let pending = self.coop_install_pending.replace(false);
        let remote = match r {
            Ok(Some(r)) => r,
            Ok(None) => {
                self.coop_latest.set_text(&qs(t!("settings-coop-none-found")));
                return;
            }
            Err(e) => {
                self.coop_latest.set_text(&qs(t!("settings-coop-check-failed", error = e)));
                return;
            }
        };
        let installed = app.st.borrow().coop.clone();
        let newer = coop::is_newer(&remote.version, installed.as_ref().and_then(|c| c.version.as_deref()));
        let current = installed.as_ref().map(|c| c.active() && !newer).unwrap_or(false);
        // "v1.2" or "v1.2 (2026-09-30)": data, not text.
        let version = if remote.published.is_empty() { format!("v{}", remote.version) } else { format!("v{} ({})", remote.version, remote.published) };
        self.coop_latest.set_text(&qs(if current { t!("settings-coop-latest-installed", version = version) } else { t!("settings-latest", version = version) }));
        self.coop_latest.set_tool_tip(&qs(crate::dialogs::clip_notes(&remote.notes)));
        *self.coop_remote.borrow_mut() = Some(remote.clone());
        if pending {
            self.confirm_coop_install(app);
        } else if startup && newer && installed.is_some() && app.ctx.settings().skipped_coop_version != remote.version {
            match crate::dialogs::ask_update(&app.window, &t!("settings-coop-update-title"), &coop_install_text(&remote, installed.as_ref())) {
                UpdateChoice::Install => self.install_coop(app, remote),
                UpdateChoice::Skip => SettingsUi::update_settings(app, |s| s.skipped_coop_version = remote.version.clone()),
                UpdateChoice::Later => {}
            }
        }
    }

    /// Ask, then download and run the Setup of the last checked release.
    unsafe fn confirm_coop_install(&self, app: &Rc<App>) {
        let Some(remote) = self.coop_remote.borrow().clone() else { return };
        let installed = app.st.borrow().coop.clone();
        if crate::dialogs::confirm(&app.window, &t!("settings-coop-title"), &coop_install_text(&remote, installed.as_ref())) {
            self.install_coop(app, remote);
        }
    }

    /// Download, verify and run Setup (no questions; callers have asked).
    unsafe fn install_coop(&self, app: &Rc<App>, r: CoopRelease) {
        let Some(root) = app.st.borrow().paths.game_root.clone() else {
            return crate::dialogs::error(&app.window, &t!("settings-coop-no-game-folder"));
        };
        if app.st.borrow().game_running {
            return crate::dialogs::error(&app.window, &t!("settings-coop-close-game"));
        }
        self.coop_busy.set(true);
        self.coop_progress.set_value(0);
        self.coop_progress.set_visible(true);
        self.coop_latest.set_text(&qs(t!("settings-coop-downloading", file = &r.setup_name)));
        app.mark(DIRTY_ALL);
        app.bus.spawn(move |bus| {
            let b = bus.clone();
            let setup = match coop::download_setup(&r, &move |f| b.send(UiEvent::CoopProgress(f))) {
                Ok(p) => p,
                Err(e) => return Some(UiEvent::CoopSetupDone(Err(e))),
            };
            bus.send(UiEvent::CoopProgress(1.0));
            bus.send(UiEvent::Task(t!("settings-coop-setup-task")));
            Some(UiEvent::CoopSetupDone(coop::run_setup(&setup, std::path::Path::new(&root))))
        });
    }

    pub unsafe fn on_coop_progress(&self, f: f64) {
        self.coop_progress.set_value((f * 100.0) as i32);
        if f >= 1.0 {
            self.coop_latest.set_text(&qs(t!("settings-coop-setup-running")));
        }
    }

    pub unsafe fn on_coop_setup_done(&self, app: &Rc<App>, r: Result<u32, String>) {
        self.coop_busy.set(false);
        self.coop_progress.set_visible(false);
        app.set_task("");
        match r {
            Ok(code) => {
                let outcome = coop::setup_outcome(code);
                self.coop_latest.set_text(&qs(&outcome));
                if code == 0 && !app.st.borrow().coop_pack_enabled() {
                    crate::dialogs::info(
                        &app.window,
                        &t!("settings-coop-title"),
                        &format!("{outcome}\n\n{}", t!("settings-coop-needs-pack")),
                    );
                }
            }
            Err(e) => {
                self.coop_latest.set_text(&qs(t!("settings-coop-install-failed")));
                crate::dialogs::error(&app.window, &e);
            }
        }
        app.mark(DIRTY_ALL);
    }

    /// Startup offer: Install / Skip this version / Not now.
    unsafe fn offer_dll(&self, app: &Rc<App>, r: RemoteDll) {
        let text = dll_install_text(&r, false, self.pinned(app).as_deref());
        match crate::dialogs::ask_update(&app.window, &t!("settings-dll-update-title"), &text) {
            UpdateChoice::Install => self.install_dll(app, r, false),
            UpdateChoice::Skip => SettingsUi::update_settings(app, |s| s.skipped_dll_version = r.version.clone()),
            UpdateChoice::Later => {}
        }
    }

    /// "All versions…" result: list every release; the chosen one is installed (after asking)
    /// and pinned, or just pinned when it is already installed.
    pub unsafe fn on_dll_catalog(&self, app: &Rc<App>, r: Result<Vec<CatalogEntry>, String>) {
        self.dll_catalog.set_enabled(true);
        let entries = match r {
            Ok(e) => e,
            Err(e) => {
                self.dll_latest.set_text(&qs(t!("settings-dll-versions-failed", error = e)));
                return;
            }
        };
        self.dll_latest.set_text(&qs(t!("settings-dll-versions-count", count = entries.len())));
        let (in_use, pinned) = {
            let st = app.st.borrow();
            let d = st.dll.as_ref();
            (d.and_then(|d| d.selected.as_ref()).map(|s| s.version.clone()), d.and_then(|d| d.pinned.clone()))
        };
        let chosen: Rc<RefCell<Option<CatalogEntry>>> = Rc::new(RefCell::new(None));
        let intro = t!("settings-dll-versions-intro");
        crate::dialogs::custom(&app.window, &t!("settings-dll-versions-title"), 760, 460, |l, d| {
            l.add_widget(&label(&intro));
            let tree = QTreeWidget::new_0a();
            let h = QListOfQString::new_0a();
            for t in [t!("settings-col-version"), t!("settings-col-released"), t!("settings-col-made-for"), t!("settings-col-status")] {
                h.append_q_string(&qs(t));
            }
            tree.set_header_labels(&h);
            tree.set_root_is_decorated(false);
            tree.header().set_section_resize_mode_2a(3, ResizeMode::Stretch);
            l.add_widget(&tree);
            for e in &entries {
                let r = &e.remote;
                let it = QTreeWidgetItem::new();
                it.set_text(0, &qs(if r.prerelease { t!("settings-version-prerelease", version = format!("v{}", r.version)) } else { format!("v{}", r.version) }));
                it.set_text(1, &qs(&r.published));
                it.set_text(2, &qs(e.manifest.as_ref().map(|m| if m.game_exe_version.is_empty() { m.exe_timestamp.clone() } else { m.game_exe_version.clone() }).unwrap_or_else(|| "?".into())));
                let mut status = vec![match e.compatible {
                    Some(true) => t!("settings-status-matches"),
                    Some(false) => t!("settings-status-other-build"),
                    None => t!("settings-status-build-unknown"),
                }];
                if r.installed {
                    status.push(t!("settings-status-installed"));
                }
                if pinned.as_deref() == Some(r.version.as_str()) {
                    status.push(t!("settings-status-pinned"));
                }
                if in_use.as_deref() == Some(r.version.as_str()) {
                    status.push(t!("settings-status-will-inject"));
                }
                it.set_text(3, &qs(status.join(" · ")));
                it.set_tool_tip(0, &qs(crate::dialogs::clip_notes(&r.notes)));
                if let Some(ok) = e.compatible {
                    it.set_foreground(3, &qt_gui::QBrush::from_q_color(&if ok { icons::green() } else { icons::red() }));
                }
                tree.add_top_level_item(it.into_ptr());
            }
            let row = QHBoxLayout::new_0a();
            l.add_layout_1a(&row);
            let use_btn = button(&t!("settings-dll-pin"));
            row.add_widget(&use_btn);
            row.add_stretch_1a(1);
            let (tp, dp, entries, chosen) = (tree.as_ptr(), d.as_ptr(), entries.clone(), chosen.clone());
            use_btn.clicked().connect(&SlotNoArgs::new(d, move || {
                let i = tp.index_of_top_level_item(tp.current_item());
                if let Some(e) = usize::try_from(i).ok().and_then(|i| entries.get(i)) {
                    *chosen.borrow_mut() = Some(e.clone());
                    dp.accept();
                }
            }));
        });
        let Some(e) = chosen.borrow_mut().take() else { return };
        let v = e.remote.version.clone();
        if e.compatible == Some(false) {
            crate::dialogs::error(&app.window, &t!("settings-dll-wrong-build-short", version = &v));
            return;
        }
        if e.remote.installed {
            match dll::dll_set_pin(Some(&v)) {
                Ok(()) => {
                    self.dll_latest.set_text(&qs(t!("settings-dll-using", version = &v)));
                    app.refresh_dll();
                }
                Err(err) => crate::dialogs::error(&app.window, &err),
            }
        } else if crate::dialogs::confirm(&app.window, &t!("settings-dll-install-title"),&dll_install_text(&e.remote, true, pinned.as_deref())) {
            self.install_dll(app, e.remote, true);
        }
    }

    pub unsafe fn on_dll_progress(&self, f: f64) {
        self.dll_progress.set_value((f * 100.0) as i32);
    }

    pub unsafe fn on_dll_installed(&self, app: &Rc<App>, r: Result<InstalledDll, String>) {
        self.dll_progress.set_visible(false);
        self.dll_install.set_enabled(true);
        self.dll_catalog.set_enabled(true);
        let pin = self.pending_pin.borrow_mut().take();
        match r {
            Ok(d) => {
                // Installing an older version from the catalog leaves the latest on offer.
                if let Some(remote) = self.remote.borrow_mut().as_mut() {
                    if remote.version == d.version {
                        remote.installed = true;
                        self.dll_install.set_visible(false);
                    }
                }
                let mut pinned = false;
                if pin.as_deref() == Some(d.version.as_str()) {
                    match dll::dll_set_pin(Some(&d.version)) {
                        Ok(()) => pinned = true,
                        Err(e) => crate::dialogs::error(&app.window, &e),
                    }
                }
                let v = &d.version;
                self.dll_latest.set_text(&qs(match (d.compatible, pinned) {
                    (true, false) => t!("settings-dll-installed-match", version = v),
                    (false, false) => t!("settings-dll-installed-other", version = v),
                    (true, true) => t!("settings-dll-installed-match-pinned", version = v),
                    (false, true) => t!("settings-dll-installed-other-pinned", version = v),
                }));
            }
            Err(e) => {
                self.dll_latest.set_text(&qs(t!("settings-install-failed")));
                crate::dialogs::error(&app.window, &e)
            }
        }
    }

    pub unsafe fn on_hash_progress(&self, p: &Progress) {
        self.profile_msg.set_text(&qs(t!("settings-hashing-file", file = &p.file, done = format_bytes(p.done_bytes), total = format_bytes(p.total_bytes))));
    }

    pub unsafe fn on_hashed(&self, app: &Rc<App>, purpose: HashPurpose, r: Result<Vec<PackHash>, String>) {
        self.profile_msg.set_text(&qs(""));
        let hashes = match r {
            Ok(h) => h,
            Err(e) => return crate::dialogs::error(&app.window, &e),
        };
        match purpose {
            HashPurpose::Export => {
                let (name, date, se_sim, coop, game) = {
                    let st = app.st.borrow();
                    (st.profiles.active.clone(), today(), dll::se_config_for(&st.active(), &app.ctx.settings()).sim_values(), st.coop.as_ref().map(|c| c.sync_version()), st.game_build())
                };
                let text = sync::build_export(&name, &hashes, &date, &se_sim, coop.as_deref(), game.as_ref());
                crate::dialogs::show_text(&app.window, &t!("settings-export-title"), &t!("settings-export-intro"), &text);
            }
            HashPurpose::Verify => {
                let text = app.verify_text.borrow().clone();
                let rows = sync::parse_export(&text);
                let (result, st_mods) = {
                    let st = app.st.borrow();
                    let enabled: Vec<String> = st.active().entries.iter().filter(|e| e.enabled && !e.is_separator() && st.module(&e.key).is_some()).map(|e| e.key.clone()).collect();
                    let map: HashMap<String, String> = hashes.iter().map(|h| (h.key.clone(), h.sha256.clone())).collect();
                    (sync::verify_export(&rows, &st.mods, &enabled, &map), st.mods.len())
                };
                let _ = st_mods;
                // Script-extender simulation settings: a difference keeps you out of each other's lobby.
                let theirs_se = sync::parse_export_se(&text);
                let se_diffs = theirs_se
                    .as_ref()
                    .map(|t| tkmm_core::se_config::diff_sim(&dll::se_config_for(&app.st.borrow().active(), &app.ctx.settings()).sim_values(), t))
                    .unwrap_or_default();
                // Coop: every player needs the same runtime build.
                let ours_coop = app.st.borrow().coop.as_ref().map(|c| c.sync_version());
                let coop_diff = sync::coop_mismatch(sync::parse_export_coop(&text), ours_coop.as_deref());
                // Game build: a different patch or store keeps you out of each other's lobby.
                let theirs_game = sync::parse_export_game(&text);
                let game_diff = sync::game_mismatch(theirs_game.as_ref(), app.st.borrow().game_build().as_ref());
                let ok = result.ok && se_diffs.is_empty() && coop_diff.is_none() && game_diff.is_none();
                crate::dialogs::custom(&app.window, &t!("settings-sync-title"), 820, 560, |l, d| {
                    let head = label(&if ok { t!("settings-sync-ok") } else { t!("settings-sync-not-ok") });
                    bold(&head);
                    colored(&head, &if ok { icons::green() } else { icons::red() });
                    l.add_widget(&head);
                    let t = QTreeWidget::new_0a();
                    let h = QListOfQString::new_0a();
                    h.append_q_string(&qs(t!("settings-col-status")));
                    h.append_q_string(&qs(t!("settings-col-load-order")));
                    h.append_q_string(&qs(t!("settings-col-pack")));
                    t.set_header_labels(&h);
                    t.set_root_is_decorated(false);
                    t.header().set_section_resize_mode_2a(1, ResizeMode::ResizeToContents);
                    t.header().set_section_resize_mode_2a(2, ResizeMode::Stretch);
                    if let Some((theirs, mine)) = &game_diff {
                        let it = QTreeWidgetItem::new();
                        it.set_text(0, &qs(t!("settings-sync-game-differs")));
                        it.set_text(2, &qs(t!("settings-sync-game-detail", mine = mine, theirs = theirs)));
                        it.set_foreground(0, &qt_gui::QBrush::from_q_color(&icons::red()));
                        t.add_top_level_item(it.into_ptr());
                    }
                    for r in &result.rows {
                        let it = QTreeWidgetItem::new();
                        it.set_text(0, &qs(r.status.label()));
                        let order = match r.ours_pos {
                            Some(o) => t!("settings-sync-order-both", ours = o, theirs = r.theirs_pos),
                            None => t!("settings-sync-order-theirs", theirs = r.theirs_pos),
                        };
                        it.set_text(1, &qs(if r.moved { t!("settings-sync-order-moved", order = order) } else { order }));
                        if r.moved {
                            it.set_foreground(1, &qt_gui::QBrush::from_q_color(&icons::amber()));
                        }
                        it.set_text(2, &qs(&r.row.file));
                        let c = match r.status {
                            SyncStatus::Match => icons::green(),
                            SyncStatus::Unverified => icons::grey(),
                            SyncStatus::Disabled => icons::amber(),
                            _ => icons::red(),
                        };
                        it.set_foreground(0, &qt_gui::QBrush::from_q_color(&c));
                        t.add_top_level_item(it.into_ptr());
                    }
                    for (pos, m) in &result.extra {
                        let it = QTreeWidgetItem::new();
                        it.set_text(0, &qs(t!("settings-sync-only-yours")));
                        it.set_text(1, &qs(t!("settings-sync-order-yours", pos = pos)));
                        it.set_text(2, &qs(&m.file));
                        it.set_foreground(0, &qt_gui::QBrush::from_q_color(&icons::amber()));
                        t.add_top_level_item(it.into_ptr());
                    }
                    for (key, mine, theirs) in &se_diffs {
                        let name = tkmm_core::se_config::def(key).map(|d| d.label()).unwrap_or_else(|| key.to_string());
                        let it = QTreeWidgetItem::new();
                        it.set_text(0, &qs(t!("settings-sync-se-differs")));
                        it.set_text(2, &qs(t!("settings-sync-se-detail", name = name, key = key, mine = mine, theirs = theirs)));
                        it.set_foreground(0, &qt_gui::QBrush::from_q_color(&icons::red()));
                        t.add_top_level_item(it.into_ptr());
                    }
                    if let Some((theirs, mine)) = &coop_diff {
                        let it = QTreeWidgetItem::new();
                        it.set_text(0, &qs(t!("settings-sync-coop-differs")));
                        it.set_text(2, &qs(t!("settings-sync-coop-detail", mine = mine, theirs = theirs)));
                        it.set_foreground(0, &qt_gui::QBrush::from_q_color(&icons::red()));
                        t.add_top_level_item(it.into_ptr());
                    }
                    l.add_widget_2a(&t, 1);
                    if game_diff.is_some() {
                        l.add_widget(&label(&t!("settings-sync-game-note")));
                    } else if theirs_game.is_none() {
                        l.add_widget(&label(&t!("settings-sync-game-unknown")));
                    }
                    if coop_diff.is_some() {
                        l.add_widget(&label(&t!("settings-sync-coop-note")));
                    }
                    if result.order_differs {
                        let row = QHBoxLayout::new_0a();
                        let note = label(&t!("settings-sync-moved-note"));
                        note.set_word_wrap(true);
                        row.add_widget_2a(&note, 1);
                        let adopt = button(&t!("settings-sync-adopt"));
                        adopt.set_tool_tip(&qs(t!("settings-sync-adopt-tip")));
                        row.add_widget(&adopt);
                        l.add_layout_1a(&row);
                        let (this, order, dp) = (app.clone(), result.their_order.clone(), d.as_ptr());
                        adopt.clicked().connect(&SlotNoArgs::new(d, move || {
                            this.st.borrow_mut().update_active(|p| p.entries = profile_ops::adopt_order(&p.entries, &order));
                            this.mark(DIRTY_LIST);
                            crate::dialogs::info(&this.window, &t!("settings-sync-adopted-title"), &t!("settings-sync-adopted"));
                            dp.accept();
                        }));
                    }
                    if !se_diffs.is_empty() {
                        l.add_widget(&label(&t!("settings-sync-se-note")));
                    } else if theirs_se.is_none() {
                        l.add_widget(&label(&t!("settings-sync-se-unknown")));
                    }
                });
            }
        }
    }

    unsafe fn import_ca(&self, app: &Rc<App>) {
        let mut file = app.st.borrow().paths.used_mods_file.clone().unwrap_or_default();
        if file.is_empty() {
            file = QFileDialog::get_open_file_name_4a(&app.window, &qs(t!("settings-pick-used-mods")), &qs(""), &qs(t!("settings-modlist-filter"))).to_std_string();
            if file.is_empty() {
                return;
            }
        }
        let Some(name) = crate::dialogs::ask_text(&app.window, &t!("settings-import-ca-title"), &t!("settings-new-profile-name"), &t!("settings-import-ca-default-name")) else { return };
        match ops::import_mod_list(&app.ctx, &file) {
            Ok(imported) => {
                let keys: Vec<String> = imported.iter().filter_map(|i| i.key.clone()).collect();
                let missing: Vec<String> = imported.iter().filter(|i| i.key.is_none()).map(|i| i.file.clone()).collect();
                match self.make_profile(app, &name, &keys) {
                    Ok(()) => self.profile_msg.set_text(&qs(if missing.is_empty() {
                        t!("settings-imported", count = keys.len(), name = &name)
                    } else {
                        t!("settings-imported-not-installed", count = keys.len(), name = &name, missing = missing.join(", "))
                    })),
                    Err(e) => crate::dialogs::error(&app.window, &e),
                }
            }
            Err(e) => crate::dialogs::error(&app.window, &e),
        }
    }

    unsafe fn import_text(&self, app: &Rc<App>) {
        let Some(text) = crate::dialogs::ask_multiline(&app.window, &t!("settings-import-text-title"), &t!("settings-import-text-intro"), &t!("settings-next")) else { return };
        let rows = sync::parse_export(&text);
        if rows.is_empty() {
            return crate::dialogs::error(&app.window, &t!("settings-nothing-to-import"));
        }
        let Some(name) = crate::dialogs::ask_text(&app.window, &t!("settings-import-text-title"), &t!("settings-new-profile-name"), &t!("settings-import-text-default-name")) else { return };
        let keys: Vec<String> = {
            let st = app.st.borrow();
            rows.iter()
                .map(|r| {
                    if r.key.starts_with("ws:") {
                        r.key.clone()
                    } else {
                        sync::match_local(r, &st.mods).map(|m| m.key.clone()).unwrap_or_else(|| r.key.clone())
                    }
                })
                .collect()
        };
        let unknown = keys.iter().filter(|k| app.st.borrow().module(k).is_none()).count();
        match self.make_profile(app, &name, &keys) {
            Ok(()) => {
                self.profile_msg.set_text(&qs(if unknown > 0 {
                    t!("settings-imported-unknown", count = keys.len() - unknown, name = &name, unknown = unknown)
                } else {
                    t!("settings-imported", count = keys.len(), name = &name)
                }));
                self.offer_se_settings(app, &text, &name);
            }
            Err(e) => crate::dialogs::error(&app.window, &e),
        }
    }

    /// The new profile is active now; offer the partner's campaign settings with it.
    pub unsafe fn offer_se_settings(&self, app: &Rc<App>, text: &str, name: &str) {
        if let Some(theirs) = sync::parse_export_se(text) {
            let base = dll::default_se_config(&app.ctx.settings());
            let diffs = tkmm_core::se_config::diff_sim(&base.sim_values(), &theirs);
            if !diffs.is_empty()
                && crate::dialogs::confirm(
                    &app.window,
                    &t!("settings-se-import-title"),
                    &format!(
                        "{}\n\n{}\n\n{}",
                        t!("settings-se-import-differs", count = diffs.len()),
                        diffs.iter().map(|(k, a, b)| t!("settings-se-diff-line", key = k, mine = a, theirs = b)).collect::<Vec<_>>().join("\n"),
                        t!("settings-se-import-use", name = name)
                    ),
                )
            {
                let adopted = base.with_sim(&theirs);
                app.st.borrow_mut().update_active(|p| p.se_config = Some(adopted));
                app.mark(DIRTY_ALL);
            }
        }
    }

    pub unsafe fn on_collection(&self, app: &Rc<App>, r: Result<CollectionResult, String>) {
        let res = match r {
            Ok(r) => r,
            Err(e) => {
                self.profile_msg.set_text(&qs(""));
                return crate::dialogs::error(&app.window, &e);
            }
        };
        app.st.borrow_mut().workshop.extend(res.items.clone());
        let (keys, missing): (Vec<String>, Vec<String>) = {
            let st = app.st.borrow();
            let keys = res.children.iter().filter_map(|id| st.mods.iter().find(|m| m.workshop_id.as_deref() == Some(id.as_str())).map(|m| m.key.clone())).collect();
            let missing = res
                .children
                .iter()
                .filter(|id| !st.mods.iter().any(|m| m.workshop_id.as_deref() == Some(id.as_str())))
                .map(|id| res.items.get(id).map(|i| i.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| id.clone()))
                .collect();
            (keys, missing)
        };
        let default = if res.title.is_empty() { t!("settings-collection-default-name", id = &res.id) } else { res.title.clone() };
        let Some(name) = crate::dialogs::ask_text(&app.window, &t!("settings-collection-title"), &t!("settings-new-profile-name"), &default) else {
            self.profile_msg.set_text(&qs(""));
            return;
        };
        match self.make_profile(app, &name, &keys) {
            Ok(()) => {
                self.profile_msg.set_text(&qs(t!("settings-collection-result", name = &name, installed = keys.len(), total = res.children.len())));
                if !missing.is_empty() {
                    crate::dialogs::show_text(&app.window, &t!("settings-not-installed-title"), &t!("settings-not-installed-intro"), &missing.join("\n"));
                }
            }
            Err(e) => crate::dialogs::error(&app.window, &e),
        }
    }

    pub unsafe fn make_profile(&self, app: &Rc<App>, name: &str, keys: &[String]) -> Result<(), String> {
        {
            let mut st = app.st.borrow_mut();
            let mods = st.mods.clone();
            profile_ops::create(&mut st.profiles, name, None, &mods)?;
            st.update_active(|p| p.entries = profile_ops::enable_first(&p.entries, keys));
        }
        app.mark(DIRTY_ALL);
        Ok(())
    }

    /// Fill the page from the current settings / state.
    pub unsafe fn on_nexus_user(&self, _app: &Rc<App>, r: Result<tkmm_core::nexus::User, String>) {
        let text = match r {
            Ok(u) if u.premium => t!("settings-nexus-premium", name = &u.name),
            Ok(u) => t!("settings-nexus-signed-in", name = &u.name),
            Err(e) => e,
        };
        self.nexus_user.set_text(&qs(text));
    }

    pub unsafe fn refresh(&self, app: &Rc<App>) {
        let s = app.ctx.settings();
        if !self.nexus_key.has_focus() {
            self.nexus_key.set_text(&qs(&s.nexus_api_key));
        }
        if self.nexus_user.text().is_empty() {
            self.nexus_user.set_text(&qs(if s.nexus_api_key.is_empty() { t!("settings-nexus-no-key") } else { t!("settings-nexus-key-saved") }));
        }
        let ours = std::env::current_exe().ok().map(|e| tkmm_core::nexus::handler_command(&e));
        let fresh = self.nxm_seen.borrow().as_ref().filter(|(t, _)| t.elapsed() < std::time::Duration::from_secs(5)).map(|(_, h)| h.clone());
        let handler = fresh.unwrap_or_else(|| {
            let h = tkmm_core::nexus::nxm_handler();
            *self.nxm_seen.borrow_mut() = Some((std::time::Instant::now(), h.clone()));
            h
        });
        let is_ours = handler.is_some() && handler == ours;
        self.nexus_handler.set_text(&qs(match &handler {
            _ if is_ours => t!("settings-nexus-handled-ours"),
            Some(h) => t!("settings-nexus-handled-other", command = h),
            None => t!("settings-nexus-handled-none"),
        }));
        self.nexus_register.set_enabled(!is_ours);
        let st = app.st.borrow();
        let path = st.paths.game_root.clone().unwrap_or_else(|| t!("settings-not-found"));
        self.game_root.set_text(&qs(if s.game_root.is_some() { t!("settings-game-root-manual", path = path) } else { t!("settings-game-root-auto", path = path) }));
        // Every copy found, plus the current folder when it is somewhere else.
        self.installs.clear();
        let current = st.paths.game_root.clone().unwrap_or_default();
        let mut listed = false;
        for i in &st.installs {
            self.installs.add_item_q_string_q_variant(&qs(i.label()), &QVariant::from_q_string(&qs(&i.root)));
            listed |= i.root.eq_ignore_ascii_case(&current);
        }
        if !current.is_empty() && !listed {
            let store = st.paths.store.label();
            self.installs.add_item_q_string_q_variant(&qs(format!("{store} — {current}")), &QVariant::from_q_string(&qs(&current)));
        }
        if st.installs.is_empty() && current.is_empty() {
            self.installs.add_item_q_string_q_variant(&qs(t!("settings-no-copy-found")), &QVariant::from_q_string(&qs("")));
        }
        let ci = self.installs.find_data_1a(&QVariant::from_q_string(&qs(&current)));
        self.installs.set_current_index(ci.max(0));
        // Only Steam has a Workshop; the other stores keep downloaded mods in <game>\mods.
        let store = st.paths.store;
        let steam = store == paths::GameStore::Steam;
        self.ws_title.set_text(&qs(if steam { t!("settings-workshop-folder") } else { t!("settings-mods-folder") }));
        self.ws_dir.set_text(&qs(if steam {
            st.paths.workshop_dir.clone().unwrap_or_else(|| t!("settings-not-found"))
        } else {
            st.paths
                .mods_dir
                .clone()
                .map(|d| t!("settings-mods-folder-own", path = d, store = store.label()))
                .unwrap_or_else(|| t!("settings-mods-folder-none", store = store.label()))
        }));
        self.ws_change.set_enabled(steam);
        self.version.set_text(&qs(match (&st.paths.exe_version, st.paths.game_root.is_some()) {
            (Some(v), true) => t!("settings-game-version-store", version = v, store = store.label()),
            (Some(v), false) => v.clone(),
            (None, _) => "?".into(),
        }));
        self.game_auto.set_enabled(s.game_root.is_some());
        self.ws_auto.set_enabled(steam && s.workshop_dir.is_some());
        self.folders.clear();
        for d in &s.extra_mod_dirs {
            self.folders.add_item_q_string(&qs(d));
        }
        let cutoff = st.cutoff(s.outdated_before);
        if cutoff > 0 {
            let (y, m, d) = ymd(cutoff);
            self.cutoff.set_date(&QDate::new_3a(y as i32, m as i32, d as i32));
        }
        self.cutoff_reset.set_enabled(s.outdated_before.is_some());
        self.tray.set_checked(s.minimize_to_tray);
        self.app_updates.set_checked(s.check_app_updates);
        self.dll_updates.set_checked(s.check_dll_updates);
        self.ws_updates.set_checked(s.update_workshop_on_launch);
        self.cache_hours.set_value(s.workshop_cache_hours as i32);
        let di = self.density.find_data_1a(&QVariant::from_q_string(&qs(&s.list_density)));
        self.density.set_current_index(if di < 0 { 1 } else { di });
        let ac = self.app_channel.find_data_1a(&QVariant::from_q_string(&qs(&s.app_channel)));
        self.app_channel.set_current_index(ac.max(0));
        self.app_channel.set_enabled(s.check_app_updates);
        let li = self.language.find_data_1a(&QVariant::from_q_string(&qs(tkmm_core::i18n::current())));
        self.language.set_current_index(li.max(0));

        let profile = st.active();
        drop(st);
        self.preview.set_plain_text(&qs(ops::preview_mod_list(&app.ctx, &profile)));
        self.about.set_text(&qs(t!("settings-about", version = ops::APP_VERSION, path = paths::app_data_dir().display().to_string())));
        let _ = DIRTY_LIST;
    }

    /// Three Kingdoms Coop's install box (shown on its card in the DLLs tab).
    pub unsafe fn refresh_coop_box(&self, app: &Rc<App>) {
        let s = app.ctx.settings();
        let st = app.st.borrow();
        let store = st.paths.store;
        let steam = store == paths::GameStore::Steam;
        let supported = st.coop_supported();
        let pack = if st.coop_pack_enabled() {
            t!("settings-coop-pack-enabled")
        } else if st.mods.iter().any(|m| m.file.eq_ignore_ascii_case(coop::PACK)) {
            t!("settings-coop-pack-disabled")
        } else {
            t!("settings-coop-pack-missing")
        };
        let (status, color) = match (&st.coop, supported) {
            (_, false) if !steam => (t!("settings-coop-wrong-store", store = store.label()), icons::grey()),
            (Some(c), false) => (t!("settings-coop-inactive", summary = c.summary()), icons::amber()),
            (None, false) => (t!("settings-coop-unsupported"), icons::grey()),
            (Some(c), true) if c.active() => (t!("settings-coop-active", summary = c.summary(), pack = &pack), if c.debug { icons::amber() } else { icons::green() }),
            (Some(c), true) => (t!("settings-coop-broken", summary = c.summary()), icons::red()),
            (None, true) => (t!("settings-coop-not-installed", pack = &pack), icons::grey()),
        };
        self.coop_status.set_text(&qs(status));
        colored(&self.coop_status, &color);
        let busy = self.coop_busy.get();
        let can_install = supported && st.paths.game_root.is_some() && !st.game_running && !busy;
        self.coop_install.set_text(&qs(match &st.coop {
            Some(c) if c.active() => t!("settings-coop-update"),
            Some(_) => t!("settings-coop-repair"),
            None => t!("settings-coop-install"),
        }));
        self.coop_install.set_enabled(can_install);
        self.coop_install.set_tool_tip(&qs(if !supported {
            t!("settings-coop-steam-only")
        } else if st.game_running {
            t!("settings-close-game-first")
        } else {
            t!("settings-coop-install-tip")
        }));
        self.coop_check.set_enabled(!busy);
        self.coop_workshop.set_enabled(steam);
        self.coop_uninstall.set_enabled(st.coop.is_some());
        self.coop_updates.set_checked(s.check_coop_updates);
    }

    /// The script extender's versions box (shown in the DLLs tab).
    pub unsafe fn refresh_dll_box(&self, app: &Rc<App>) {
        let s = app.ctx.settings();
        self.dll_auto.set_checked(s.auto_inject_external);
        let ch = self.dll_channel.find_data_1a(&QVariant::from_q_string(&qs(&s.dll_channel)));
        self.dll_channel.set_current_index(ch.max(0));
        let st = app.st.borrow();
        self.dll_list.clear();
        if let Some(d) = &st.dll {
            self.dll_game.set_text(&qs(t!("settings-dll-game-build",
                timestamp = d.game_timestamp_hex.clone().unwrap_or_else(|| "?".into()),
                size = d.game_size_hex.clone().unwrap_or_else(|| "?".into())
            )));
            for i in &d.installed {
                let it = QTreeWidgetItem::new();
                it.set_text(0, &qs(format!("v{}", i.version)));
                it.set_data(0, qt_core::ItemDataRole::UserRole.to_int(), &QVariant::from_q_string(&qs(&i.version)));
                it.set_text(1, &qs(i.manifest.as_ref().map(|m| if m.game_exe_version.is_empty() { m.exe_timestamp.clone() } else { m.game_exe_version.clone() }).unwrap_or_else(|| t!("settings-no-manifest"))));
                let selected = d.selected.as_ref().map(|s| s.version == i.version).unwrap_or(false);
                let mut status = vec![if i.compatible { t!("settings-status-matches") } else { t!("settings-status-other-build") }];
                if d.pinned.as_deref() == Some(i.version.as_str()) {
                    status.push(if i.compatible { t!("settings-status-pinned") } else { t!("settings-status-pinned-blocked") });
                }
                if selected {
                    status.push(t!("settings-status-will-inject"));
                }
                it.set_text(2, &qs(status.join(" · ")));
                it.set_foreground(2, &qt_gui::QBrush::from_q_color(&if i.compatible { icons::green() } else { icons::red() }));
                self.dll_list.add_top_level_item(it.into_ptr());
            }
            self.dll_unpin.set_enabled(d.pinned.is_some());
        }
    }
}

#[allow(dead_code)]
fn unused(_: QHBoxLayout) {}

/// Labels of the keys that differ from the script extender's defaults.
pub fn se_changed(c: &tkmm_core::se_config::SeConfig) -> Vec<String> {
    let mut out: Vec<String> = tkmm_core::se_config::KEYS.iter().filter(|k| !c.is_default(k.key)).map(|k| k.label()).collect();
    out.extend(c.unknown().map(|(k, _)| k.clone()));
    out
}

/// Today as `2026-12-31`, for an export's first line.
pub fn today() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, m, d) = ymd(now);
    format!("{y}-{m:02}-{d:02}")
}
