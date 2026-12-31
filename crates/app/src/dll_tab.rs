//! The DLLs tab: the DLLs that add to the game, as cards on the left (like a workshop), and the
//! selected one's page on the right.
//! - Script extender: whether this profile uses it, its versions (the box Settings used to hold)
//!   and its features.
//! - Three Kingdoms Coop: Thom-Ernst's multiplayer DLL, installed by its own Setup (the Coop box
//!   Settings used to hold).
//! - Three Kingdoms For All: simultaneous turns. Its pack loads its DLL, so the switch is the pack.

use crate::app::{App, DIRTY_DETAILS, DIRTY_LAUNCH, DIRTY_LIST};
use crate::details::{bold, colored, label};
use crate::events::UiEvent;
use crate::icons;
use crate::se_settings::Features;
use qt_core::{qs, QBox, SlotNoArgs, SlotOfBool, SlotOfInt};
use qt_gui::QBrush;
use qt_widgets::{QCheckBox, QGroupBox, QHBoxLayout, QLabel, QListWidget, QListWidgetItem, QProgressBar, QPushButton, QScrollArea, QSplitter, QStackedWidget, QVBoxLayout, QWidget};
use std::rc::Rc;

/// Card lists: roomy rows, and a quiet selection (the Windows accent can be red, which reads as
/// an error on a whole card).
pub const CARD_STYLE: &str = "QListWidget::item { padding: 8px 6px; } \
    QListWidget::item:selected { background: palette(midlight); color: palette(window-text); border-left: 3px solid palette(highlight); }";

/// The cards, in list order.
#[derive(Clone, Copy)]
pub enum Card {
    ScriptExtender = 0,
    Coop = 1,
    ForAll = 2,
}

pub struct DllTabUi {
    pub root: QBox<QSplitter>,
    cards: QBox<QListWidget>,
    pages: QBox<QStackedWidget>,
    status: QBox<QLabel>,
    use_se: QBox<QCheckBox>,
    tkfa_status: QBox<QLabel>,
    use_tkfa: QBox<QCheckBox>,
    tkfa_get: QBox<QPushButton>,
    tkfa_note: QBox<QLabel>,
    tkfa_progress: QBox<QProgressBar>,
    tkfa_busy: std::cell::Cell<bool>,
    tkfa_folder: QBox<QPushButton>,
    tkfa_log: QBox<QPushButton>,
    pub features: Rc<Features>,
}

/// A card's page: scrolls, starts with the DLL's name, who made it and what it does.
unsafe fn card_page(pages: &QBox<QStackedWidget>, name: &str, author: &str, about: &str) -> QBox<QVBoxLayout> {
    let scroll = QScrollArea::new_0a();
    scroll.set_widget_resizable(true);
    scroll.set_frame_shape(qt_widgets::q_frame::Shape::NoFrame);
    let body = QWidget::new_0a();
    let v = QVBoxLayout::new_1a(&body);
    v.set_contents_margins_4a(8, 0, 8, 0);
    v.set_spacing(10);
    let title = label(name);
    bold(&title);
    let f = qt_gui::QFont::new_copy(title.font());
    f.set_point_size(f.point_size() + 2);
    title.set_font(&f);
    v.add_widget(&title);
    let by = label(author);
    colored(&by, &icons::grey());
    v.add_widget(&by);
    v.add_widget(&label(about));
    scroll.set_widget(&body);
    pages.add_widget(&scroll);
    v
}

impl DllTabUi {
    /// `versions` and `coop` are Settings' script-extender and Coop boxes, shown here.
    pub fn build(versions: &QBox<QGroupBox>, coop: &QBox<QGroupBox>) -> DllTabUi {
        unsafe {
            let root = QSplitter::new();
            let cards = QListWidget::new_0a();
            cards.set_minimum_width(200);
            cards.set_maximum_width(300);
            cards.set_style_sheet(&qs(CARD_STYLE));
            root.add_widget(&cards);
            for name in [t!("dlls-se-name"), t!("dlls-coop-name"), t!("dlls-tkfa-name")] {
                cards.add_item_q_list_widget_item(QListWidgetItem::from_q_string(&qs(name)).into_ptr());
            }
            let pages = QStackedWidget::new_0a();
            root.add_widget(&pages);
            root.set_stretch_factor(0, 0);
            root.set_stretch_factor(1, 1);
            root.set_children_collapsible(false);

            // Script extender.
            let v = card_page(&pages, &t!("dlls-se-name"), &t!("dlls-se-author"), &t!("dlls-se-about"));
            let status = label("");
            v.add_widget(&status);
            let use_se = QCheckBox::from_q_string(&qs(t!("dlls-se-use")));
            use_se.set_tool_tip(&qs(t!("launch-panel-se-tip")));
            v.add_widget(&use_se);
            versions.set_title(&qs(t!("dlls-se-versions")));
            v.add_widget(versions);
            let features = Rc::new(Features::build());
            v.add_widget(&features.root);
            v.add_stretch_1a(1);

            // Three Kingdoms Coop.
            let v = card_page(&pages, &t!("dlls-coop-name"), &t!("dlls-coop-author"), &t!("dlls-coop-about"));
            v.add_widget(coop);
            v.add_stretch_1a(1);

            // Three Kingdoms For All.
            let v = card_page(&pages, &t!("dlls-tkfa-name"), &t!("dlls-tkfa-author"), &t!("dlls-tkfa-about"));
            let tkfa_status = label("");
            v.add_widget(&tkfa_status);
            let use_tkfa = QCheckBox::from_q_string(&qs(t!("dlls-tkfa-use")));
            use_tkfa.set_tool_tip(&qs(t!("dlls-tkfa-use-tip")));
            v.add_widget(&use_tkfa);
            let row = QHBoxLayout::new_0a();
            let tkfa_get = QPushButton::from_q_string(&qs(t!("dlls-tkfa-download")));
            row.add_widget(&tkfa_get);
            let tkfa_folder = QPushButton::from_q_string(&qs(t!("dlls-tkfa-folder")));
            let tkfa_log = QPushButton::from_q_string(&qs(t!("dlls-tkfa-log")));
            tkfa_log.set_tool_tip(&qs(t!("dlls-tkfa-log-tip")));
            row.add_widget(&tkfa_folder);
            row.add_widget(&tkfa_log);
            row.add_stretch_1a(1);
            v.add_layout_1a(&row);
            let tkfa_note = label("");
            v.add_widget(&tkfa_note);
            let tkfa_progress = QProgressBar::new_0a();
            tkfa_progress.set_range(0, 100);
            tkfa_progress.set_visible(false);
            v.add_widget(&tkfa_progress);
            v.add_stretch_1a(1);

            cards.set_current_row_1a(0);
            let pp = pages.as_ptr();
            cards.current_row_changed().connect(&SlotOfInt::new(&root, move |i| {
                if i >= 0 {
                    pp.set_current_index(i)
                }
            }));
            DllTabUi { root, cards, pages, status, use_se, tkfa_status, use_tkfa, tkfa_get, tkfa_note, tkfa_progress, tkfa_busy: std::cell::Cell::new(false), tkfa_folder, tkfa_log, features }
        }
    }

    pub unsafe fn show_card(&self, card: Card) {
        self.cards.set_current_row_1a(card as i32);
        self.pages.set_current_index(card as i32);
    }

    pub unsafe fn connect(&self, app: &Rc<App>) {
        let this = app.clone();
        self.use_se.clicked().connect(&SlotOfBool::new(&app.window, move |on| {
            if this.suppress.get() {
                return;
            }
            this.st.borrow_mut().update_active(|p| p.dll = on);
            this.mark(DIRTY_LAUNCH | DIRTY_LIST | DIRTY_DETAILS);
        }));
        let this = app.clone();
        self.use_tkfa.clicked().connect(&SlotOfBool::new(&app.window, move |on| {
            if this.suppress.get() {
                return;
            }
            let mut st = this.st.borrow_mut();
            if let Some(t) = st.tkfa() {
                let mods = st.mods.clone();
                st.update_active(|p| tkmm_core::tkfa::set_enabled(&mut p.entries, &t.key, on, &mods));
            }
            drop(st);
            this.mark(DIRTY_LAUNCH | DIRTY_LIST | DIRTY_DETAILS);
        }));
        let this = app.clone();
        self.tkfa_get.clicked().connect(&SlotNoArgs::new(&app.window, move || this.dll_tab.download_tkfa(&this)));
        let this = app.clone();
        self.tkfa_folder.clicked().connect(&SlotNoArgs::new(&app.window, move || {
            if let Some(t) = this.st.borrow().tkfa() {
                crate::details::reveal(&if t.dll_present { t.dll.to_string_lossy().replace('/', "\\") } else { t.pack_path });
            }
        }));
        let this = app.clone();
        self.tkfa_log.clicked().connect(&SlotNoArgs::new(&app.window, move || {
            if let Some(log) = tkfa_start_log(&this) {
                crate::details::reveal(&log.to_string_lossy());
            }
        }));
        self.features.connect(app);
    }

    pub unsafe fn refresh(&self, app: &Rc<App>) {
        let (on, running, selected, installed) = {
            let st = app.st.borrow();
            let d = st.dll.as_ref();
            (st.active().dll, st.game_running, d.and_then(|d| d.selected.as_ref()).map(|s| s.version.clone()), d.map(|d| !d.installed.is_empty()).unwrap_or(false))
        };
        self.use_se.set_checked(on);
        self.use_se.set_enabled(!running);
        let (text, color) = match (&selected, on) {
            (Some(v), true) => (t!("dlls-se-status-on", version = v), icons::green()),
            (Some(v), false) => (t!("dlls-se-status-off", version = v), icons::grey()),
            (None, _) if installed => (t!("dlls-se-status-no-match"), icons::red()),
            (None, _) => (t!("dlls-se-status-none"), icons::amber()),
        };
        self.status.set_text(&qs(&text));
        colored(&self.status, &color);
        let se_sub = match (&selected, on) {
            (Some(v), true) => t!("dlls-card-on", version = v),
            (Some(v), false) => t!("dlls-card-off", version = v),
            (None, _) => t!("dlls-card-not-installed"),
        };
        let (coop_sub, coop_color) = {
            let st = app.st.borrow();
            match (&st.coop, st.coop_supported()) {
                (_, false) => (t!("dlls-card-steam-only"), None),
                (Some(c), true) if c.active() => (t!("dlls-card-installed", version = c.version.clone().unwrap_or_else(|| "?".into())), None),
                (Some(_), true) => (t!("dlls-card-needs-repair"), Some(icons::red())),
                (None, true) => (t!("dlls-card-not-installed"), None),
            }
        };
        let (tkfa_sub, tkfa_color) = self.refresh_tkfa(app, running);
        for (i, name, sub, color) in [
            (0, t!("dlls-se-name"), se_sub, None),
            (1, t!("dlls-coop-name"), coop_sub, coop_color),
            (2, t!("dlls-tkfa-name"), tkfa_sub, tkfa_color),
        ] {
            if let Some(item) = self.cards.item(i).as_ref() {
                item.set_text(&qs(format!("{name}\n{sub}")));
                match color {
                    Some(c) => item.set_foreground(&QBrush::from_q_color(&c)),
                    None => item.set_foreground(&QBrush::new()),
                }
            }
        }
        app.settings.refresh_dll_box(app);
        app.settings.refresh_coop_box(app);
        self.features.load(app);
    }

    /// Get Three Kingdoms For All's newest DLL (also after importing a profile that uses it).
    pub unsafe fn download_tkfa(&self, app: &Rc<App>) {
        if self.tkfa_busy.replace(true) {
            return;
        }
        self.tkfa_get.set_enabled(false);
        self.tkfa_note.set_text(&qs(t!("settings-checking-github")));
        self.tkfa_progress.set_value(0);
        self.tkfa_progress.set_visible(true);
        app.bus.spawn(move |bus| {
            let b = bus.clone();
            Some(UiEvent::TkfaDone(tkmm_core::tkfa::download(&move |f| b.send(UiEvent::TkfaProgress(f)))))
        });
    }

    pub unsafe fn on_tkfa_progress(&self, f: f64) {
        self.tkfa_progress.set_value((f * 100.0) as i32);
    }

    pub unsafe fn on_tkfa_done(&self, app: &Rc<App>, r: Result<bool, String>) {
        self.tkfa_busy.set(false);
        self.tkfa_progress.set_visible(false);
        match r {
            Ok(new) => self.tkfa_note.set_text(&qs(if new { t!("dlls-tkfa-downloaded") } else { t!("dlls-tkfa-newest") })),
            Err(e) => {
                self.tkfa_note.set_text(&qs(t!("dlls-tkfa-download-failed")));
                crate::dialogs::error(&app.window, &e);
            }
        }
    }

    /// The Three Kingdoms For All page. Returns its card's second line and colour.
    unsafe fn refresh_tkfa(&self, app: &Rc<App>, running: bool) -> (String, Option<cpp_core::CppBox<qt_gui::QColor>>) {
        let (tkfa, supported) = {
            let st = app.st.borrow();
            (st.tkfa(), st.coop_supported())
        };
        let usable = tkfa.is_some() && supported;
        self.use_tkfa.set_enabled(usable && !running);
        let have = tkmm_core::tkfa::downloaded();
        self.tkfa_get.set_text(&qs(if have { t!("dlls-tkfa-check") } else { t!("dlls-tkfa-download") }));
        self.tkfa_get.set_enabled(supported && !running && !self.tkfa_busy.get());
        self.tkfa_folder.set_enabled(tkfa.is_some());
        self.tkfa_log.set_enabled(tkfa_start_log(app).is_some());
        self.use_tkfa.set_checked(tkfa.as_ref().is_some_and(|t| t.enabled));
        let version = |t: &tkmm_core::tkfa::Tkfa| t.version.clone().unwrap_or_else(|| "?".into());
        let (text, color, sub, sub_color) = match &tkfa {
            None => (t!("dlls-tkfa-status-none"), icons::amber(), t!("dlls-card-not-installed"), None),
            Some(_) if !supported => (t!("coop-problem-unsupported-build"), icons::red(), t!("dlls-card-steam-only"), None),
            Some(t) if !t.problems.is_empty() => {
                let text = t.problems.iter().map(|p| p.text()).collect::<Vec<_>>().join("\n");
                (text, icons::red(), t!("dlls-card-needs-attention"), Some(icons::red()))
            }
            Some(t) if t.enabled => (t!("dlls-tkfa-status-on", version = version(t), file = &t.file), icons::green(), t!("dlls-card-on", version = version(t)), None),
            Some(t) if !t.dll_present => (t!("tkfa-problem-dll-missing"), icons::red(), t!("dlls-card-needs-attention"), Some(icons::red())),
            Some(t) => (t!("dlls-tkfa-status-off", version = version(t), file = &t.file), icons::grey(), t!("dlls-card-off", version = version(t)), None),
        };
        self.tkfa_status.set_text(&qs(&text));
        colored(&self.tkfa_status, &color);
        (sub, sub_color)
    }
}

/// The start log the mod's script leaves in the game folder.
fn tkfa_start_log(app: &Rc<App>) -> Option<std::path::PathBuf> {
    let root = app.st.borrow().paths.game_root.clone()?;
    Some(std::path::Path::new(&root).join(tkmm_core::tkfa::START_LOG)).filter(|p| p.is_file())
}
