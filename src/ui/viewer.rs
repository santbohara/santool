//! Reads Markdown files, one window each: `santool view FILE`.
//!
//! This runs as a process of its own, apart from the tools. A file that came
//! from someone else never shares memory with passwords or tokens entered
//! there. The block on the network covers it just the same.
use super::doc::{Live, Render, Shown};
use super::{clipboard, portal, style, texture};
use crate::picture::{self, Place};
use crate::settings::Settings;
use crate::tool::{Block, Image};
use crate::{APP_ID, APP_NAME, markdown};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub const VIEWER_ID: &str = "local.Santool.Viewer";

/// The largest document opened.
const MAX_DOCUMENT: u64 = 8 * 1024 * 1024;
/// The widest a text column gets, at normal size.
const COLUMN: i32 = 860;
/// Pictures are kept at twice the column, for dense screens.
const WIDEST: u32 = COLUMN as u32 * 2;
/// The memory all pictures of one document may use together.
const PICTURES: usize = 384 * 1024 * 1024;

thread_local! {
    static OPEN: RefCell<Vec<Rc<Viewer>>> = const { RefCell::new(Vec::new()) };
}

/// Where to be in the document once it is shown.
enum At {
    Top,
    Position(f64),
    Heading(String),
}

pub struct Viewer {
    pub window: adw::ApplicationWindow,
    title: adw::WindowTitle,
    toasts: adw::ToastOverlay,
    pages: gtk::Stack,
    problem: adw::StatusPage,
    scroll: gtk::ScrolledWindow,
    column: adw::Clamp,
    doc: gtk::Box,
    split: adw::OverlaySplitView,
    outline: gtk::ListBox,
    outline_button: gtk::ToggleButton,
    back: gtk::Button,
    find_bar: gtk::SearchBar,
    find: gtk::SearchEntry,
    count: gtk::Label,
    zoom: Cell<u32>,
    zoom_toast: RefCell<Option<adw::Toast>>,
    path: RefCell<Option<PathBuf>>,
    source: RefCell<String>,
    history: RefCell<Vec<(PathBuf, f64)>>,
    shown: RefCell<Shown>,
    /// Pictures by file, with the time it was changed, so reloading doesn't flicker.
    pictures: RefCell<HashMap<PathBuf, (Option<std::time::SystemTime>, Pic)>>,
    monitor: RefCell<Option<gio::FileMonitor>>,
    /// Counts what was opened; slower work for an earlier document is dropped.
    turn: Cell<u64>,
    /// The same for drawing, which also happens again when the theme changes.
    drawing: Cell<u64>,
    found: RefCell<Vec<(usize, i32, i32)>>,
    at: Cell<usize>,
}

#[derive(Clone)]
struct Pic {
    texture: gdk::Texture,
    /// How wide it is on the page, unless the document says otherwise.
    width: i32,
}

pub fn run(files: &[OsString]) -> ExitCode {
    super::prepare();
    glib::set_application_name(APP_NAME);
    let app = adw::Application::builder()
        .application_id(VIEWER_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_startup(|app| {
        super::style(&Settings::load().theme);
        shortcuts(app);
    });
    app.connect_open(|app, files, _| {
        for f in files {
            open(app, f)
        }
    });
    app.connect_activate(|app| match app.active_window() {
        Some(w) => w.present(),
        None => Viewer::new(app).window.present(),
    });
    if let Err(e) = app.register(gio::Cancellable::NONE) {
        eprintln!("Santool couldn't start: {e}");
        return ExitCode::FAILURE;
    }
    if !files.is_empty() {
        let files: Vec<_> = files.iter().map(gio::File::for_commandline_arg).collect();
        app.open(&files, "");
    } else if app.is_remote() {
        app.activate();
    }
    if app.is_remote() {
        // Already running: that process opens the window.
        if let Some(c) = app.dbus_connection() {
            let _ = c.flush_sync(gio::Cancellable::NONE);
        }
        // GLib complains when an app ends without having been run.
        std::mem::forget(app);
        return ExitCode::SUCCESS;
    }
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}

fn shortcuts(app: &adw::Application) {
    for (action, keys) in [
        ("win.open", &["<Ctrl>o"][..]),
        ("win.find", &["<Ctrl>f"]),
        ("win.find-next", &["<Ctrl>g", "F3"]),
        ("win.find-previous", &["<Ctrl><Shift>g", "<Shift>F3"]),
        (
            "win.zoom-in",
            &["<Ctrl>plus", "<Ctrl>equal", "<Ctrl>KP_Add"],
        ),
        ("win.zoom-out", &["<Ctrl>minus", "<Ctrl>KP_Subtract"]),
        ("win.zoom-normal", &["<Ctrl>0", "<Ctrl>KP_0"]),
        ("win.outline", &["F9"]),
        ("win.full-screen", &["F11"]),
        ("win.back", &["<Alt>Left"]),
        ("win.reload", &["<Ctrl>r", "F5"]),
        ("win.close", &["<Ctrl>w", "<Ctrl>q"]),
    ] {
        app.set_accels_for_action(action, keys);
    }
}

/// Opens a file in a new window, or brings forward the one it is already in.
pub fn open(app: &adw::Application, f: &gio::File) {
    let path = f.path().map(|p| p.canonicalize().unwrap_or(p));
    let same = OPEN.with_borrow(|all| {
        all.iter()
            .find(|v| path.is_some() && *v.path.borrow() == path)
            .cloned()
    });
    if let Some(v) = same {
        return v.window.present();
    }
    let v = Viewer::new(app);
    match path {
        Some(p) => v.load(p, At::Top),
        None => v.fail("Only files on this computer can be opened."),
    }
    v.window.present();
}

fn read(path: &Path) -> Result<String, String> {
    let m = std::fs::metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "This file doesn't exist.".to_string(),
        _ => format!("This file can't be read: {e}"),
    })?;
    if !m.is_file() {
        return Err("This isn't a file.".into());
    }
    if m.len() > MAX_DOCUMENT {
        return Err("This file is larger than 8 MB, which is the limit for documents.".into());
    }
    let b = std::fs::read(path).map_err(|e| format!("This file can't be read: {e}"))?;
    if b.iter().take(4096).any(|b| *b == 0) {
        return Err("This file isn't text.".into());
    }
    let t = String::from_utf8_lossy(&b);
    Ok(t.trim_start_matches('\u{feff}').to_string())
}

fn is_markdown(p: &Path) -> bool {
    p.extension().is_some_and(|e| {
        ["md", "markdown", "mdown", "mkd", "mkdn"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

/// Runs `f` once new content has been given its place.
fn after_layout(w: &impl IsA<gtk::Widget>, f: impl FnOnce() + 'static) {
    let (frames, f) = (Cell::new(0), Cell::new(Some(f)));
    w.add_tick_callback(move |_, _| {
        frames.set(frames.get() + 1);
        if frames.get() < 3 {
            return glib::ControlFlow::Continue;
        }
        if let Some(f) = f.take() {
            f()
        }
        glib::ControlFlow::Break
    });
}

fn button(icon: &str, tip: &str, action: &str) -> gtk::Button {
    let b = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tip)
        .action_name(action)
        .build();
    b.update_property(&[gtk::accessible::Property::Label(tip)]);
    b
}

impl Viewer {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        let title = adw::WindowTitle::new("Markdown", "");
        let menu = gio::Menu::new();
        for part in [
            &[
                ("Zoom in", "win.zoom-in"),
                ("Zoom out", "win.zoom-out"),
                ("Normal size", "win.zoom-normal"),
                ("Full screen", "win.full-screen"),
            ][..],
            &[
                ("Copy Markdown source", "win.copy-source"),
                ("Open with…", "win.open-with"),
                ("Show in folder", "win.show-in-folder"),
            ],
            &[("About Santool", "win.about")],
        ] {
            let s = gio::Menu::new();
            for (l, a) in part {
                s.append(Some(l), Some(a))
            }
            menu.append_section(None, &s);
        }
        let outline_button = gtk::ToggleButton::builder()
            .icon_name("view-list-symbolic")
            .tooltip_text("Headings (F9)")
            .build();
        let back = button("go-previous-symbolic", "Back", "win.back");
        back.set_visible(false);
        let head = adw::HeaderBar::builder().title_widget(&title).build();
        head.pack_start(&outline_button);
        head.pack_start(&back);
        head.pack_start(&button("document-open-symbolic", "Open a file", "win.open"));
        head.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .menu_model(&menu)
                .primary(true)
                .tooltip_text("Menu")
                .build(),
        );
        head.pack_end(&button("edit-find-symbolic", "Find", "win.find"));

        let find = gtk::SearchEntry::builder()
            .placeholder_text("Find in this document")
            .width_chars(28)
            .build();
        let count = gtk::Label::builder()
            .css_classes(["dim-label", "numeric"])
            .width_chars(9)
            .build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&find);
        row.append(&count);
        for (i, t, a) in [
            ("go-up-symbolic", "Previous match", "win.find-previous"),
            ("go-down-symbolic", "Next match", "win.find-next"),
        ] {
            let b = button(i, t, a);
            b.add_css_class("flat");
            row.append(&b);
        }
        let find_bar = gtk::SearchBar::builder()
            .child(&row)
            .show_close_button(true)
            .build();
        find_bar.connect_entry(&find);

        let doc = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .css_classes(["doc", "reader", "zoom-100"])
            .build();
        let column = adw::Clamp::builder()
            .maximum_size(COLUMN)
            .tightening_threshold(COLUMN)
            .child(&doc)
            .build();
        let scroll = gtk::ScrolledWindow::builder()
            .child(&column)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .css_classes(["reader-page"])
            .focusable(true)
            .build();
        let choose = gtk::Button::builder()
            .label("Open a file")
            .action_name("win.open")
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let problem = adw::StatusPage::builder()
            .icon_name("st-markdown-symbolic")
            .title("Read a Markdown file")
            .description("Open one, or drop it here.")
            .child(&choose)
            .build();
        let pages = gtk::Stack::new();
        pages.add_named(&problem, Some("problem"));
        pages.add_named(&scroll, Some("doc"));

        let outline = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar", "outline"])
            .build();
        let split = adw::OverlaySplitView::builder()
            .show_sidebar(false)
            .max_sidebar_width(300.0)
            .sidebar(
                &gtk::ScrolledWindow::builder()
                    .child(&outline)
                    .hscrollbar_policy(gtk::PolicyType::Never)
                    .build(),
            )
            .content(&pages)
            .build();
        super::stay_hidden(&split);
        split
            .bind_property("show-sidebar", &outline_button, "active")
            .bidirectional()
            .sync_create()
            .build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&split));
        let all = adw::ToolbarView::new();
        all.add_top_bar(&head);
        all.add_top_bar(&find_bar);
        all.set_content(Some(&toasts));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Markdown")
            .icon_name(APP_ID)
            .default_width(1000)
            .default_height(820)
            .width_request(360)
            .height_request(300)
            .content(&all)
            .build();
        if let Ok(c) = adw::BreakpointCondition::parse("max-width: 760px") {
            let b = adw::Breakpoint::new(c);
            b.add_setter(&split, "collapsed", Some(&true.to_value()));
            window.add_breakpoint(b);
        }

        let v = Rc::new(Viewer {
            window,
            title,
            toasts,
            pages,
            problem,
            scroll,
            column,
            doc,
            split,
            outline,
            outline_button,
            back,
            find_bar,
            find,
            count,
            zoom: Cell::new(100),
            zoom_toast: Default::default(),
            path: Default::default(),
            source: Default::default(),
            history: Default::default(),
            shown: Default::default(),
            pictures: Default::default(),
            monitor: Default::default(),
            turn: Cell::new(0),
            drawing: Cell::new(0),
            found: Default::default(),
            at: Cell::new(0),
        });
        v.wire();
        v.has_document(false);
        OPEN.with_borrow_mut(|all| all.push(v.clone()));
        v
    }

    fn wire(self: &Rc<Self>) {
        let act = |name: &str, f: fn(&Rc<Self>)| {
            let a = gio::SimpleAction::new(name, None);
            let w = Rc::downgrade(self);
            a.connect_activate(move |_, _| {
                if let Some(v) = w.upgrade() {
                    f(&v)
                }
            });
            self.window.add_action(&a);
        };
        act("open", |v| v.choose());
        act("find", |v| {
            v.find_bar.set_search_mode(true);
            v.doc.add_css_class("finding");
            v.find.grab_focus();
        });
        act("find-next", |v| v.step(1));
        act("find-previous", |v| v.step(-1));
        act("zoom-in", |v| v.zoom_by(1));
        act("zoom-out", |v| v.zoom_by(-1));
        act("zoom-normal", |v| v.zoom_to(100));
        act("outline", |v| {
            if v.outline_button.is_sensitive() {
                v.split.set_show_sidebar(!v.split.shows_sidebar())
            }
        });
        act("full-screen", |v| {
            v.window.set_fullscreened(!v.window.is_fullscreen())
        });
        act("back", |v| {
            let last = v.history.borrow_mut().pop();
            v.back.set_visible(!v.history.borrow().is_empty());
            if let Some((p, y)) = last {
                v.load(p, At::Position(y))
            }
        });
        act("reload", |v| v.reload());
        act("close", |v| v.window.close());
        act("copy-source", |v| v.copy(&v.source.borrow()));
        act("open-with", |v| {
            v.ask_desktop(|v, p| async move { portal::open_with(&v.window, &p).await })
        });
        act("show-in-folder", |v| {
            v.ask_desktop(|v, p| async move { portal::show_in_folder(&v.window, &p).await })
        });
        act("about", |v| super::about(&v.window));

        let w = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(v) = w.upgrade() {
                v.turn.set(v.turn.get() + 1);
                v.drawing.set(v.drawing.get() + 1);
                OPEN.with_borrow_mut(|all| all.retain(|x| !Rc::ptr_eq(x, &v)))
            }
            glib::Propagation::Proceed
        });
        let w = Rc::downgrade(self);
        self.outline.connect_row_activated(move |_, r| {
            if let Some(v) = w.upgrade() {
                let l = v.shown.borrow().headings.get(r.index() as usize).cloned();
                if let Some((_, l)) = l {
                    v.scroll_to(&l)
                }
                if v.split.is_collapsed() {
                    v.split.set_show_sidebar(false)
                }
            }
        });
        let w = Rc::downgrade(self);
        self.find.connect_search_changed(move |_| {
            if let Some(v) = w.upgrade() {
                v.search()
            }
        });
        for (signal, by) in [("next-match", 1), ("previous-match", -1), ("activate", 1)] {
            let w = Rc::downgrade(self);
            self.find.connect_local(signal, false, move |_| {
                if let Some(v) = w.upgrade() {
                    v.step(by)
                }
                None
            });
        }
        let w = Rc::downgrade(self);
        self.find_bar.connect_search_mode_enabled_notify(move |b| {
            if let (Some(v), false) = (w.upgrade(), b.is_search_mode()) {
                v.find.set_text("");
                v.doc.remove_css_class("finding");
                v.scroll.grab_focus();
            }
        });
        let w = Rc::downgrade(self);
        adw::StyleManager::default().connect_dark_notify(move |_| {
            // The colours of code belong to the theme.
            if let Some(v) = w.upgrade().filter(|v| v.path.borrow().is_some()) {
                let y = v.scroll.vadjustment().value();
                v.show(markdown::document(&v.source.borrow()), At::Position(y))
            }
        });

        let keys = gtk::EventControllerKey::new();
        let w = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, k, _, m| {
            let Some(v) = w.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if m.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) {
                return glib::Propagation::Proceed;
            }
            let a = v.scroll.vadjustment();
            let page = a.page_size() * 0.9;
            let to = match k {
                gdk::Key::Down | gdk::Key::j => a.value() + 60.0,
                gdk::Key::Up | gdk::Key::k => a.value() - 60.0,
                gdk::Key::space if m.contains(gdk::ModifierType::SHIFT_MASK) => a.value() - page,
                gdk::Key::space | gdk::Key::Page_Down => a.value() + page,
                gdk::Key::Page_Up => a.value() - page,
                gdk::Key::Home => 0.0,
                gdk::Key::End => a.upper(),
                _ => return glib::Propagation::Proceed,
            };
            a.set_value(to);
            glib::Propagation::Stop
        });
        self.scroll.add_controller(keys);

        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        let turned = Cell::new(0.0);
        wheel.connect_scroll(move |c, _, dy| {
            let held = c.current_event_state();
            if !held.contains(gdk::ModifierType::CONTROL_MASK) {
                return glib::Propagation::Proceed;
            }
            // Touchpads send many small steps.
            turned.set(turned.get() + dy);
            if let (Some(v), true) = (w.upgrade(), turned.get().abs() >= 1.0) {
                v.zoom_by(if turned.get() < 0.0 { 1 } else { -1 });
                turned.set(0.0);
            }
            glib::Propagation::Stop
        });
        self.scroll.add_controller(wheel);

        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let w = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            let files = value.get::<gdk::FileList>().map(|l| l.files());
            let (Some(v), Ok(files)) = (w.upgrade(), files) else {
                return false;
            };
            let Some(app) = v.window.application().and_downcast::<adw::Application>() else {
                return false;
            };
            for f in &files {
                v.open_here_or(&app, f)
            }
            true
        });
        self.window.add_controller(drop);
    }

    /// The window that was opened last. For the development aid that takes pictures.
    pub fn latest() -> Option<Rc<Self>> {
        OPEN.with_borrow(|all| all.last().cloned())
    }

    pub fn outline_shown(&self) -> bool {
        self.split.shows_sidebar()
    }

    /// Follows a link, as a click on it does.
    pub fn click(self: &Rc<Self>, to: &str) {
        self.follow(to)
    }

    pub fn find_text(&self, t: &str) {
        let _ = WidgetExt::activate_action(&self.window, "win.find", None);
        self.find.set_text(t);
    }

    /// An empty window is used for the first file; others get their own.
    fn open_here_or(self: &Rc<Self>, app: &adw::Application, f: &gio::File) {
        match f.path().filter(|_| self.path.borrow().is_none()) {
            Some(p) => self.load(p.canonicalize().unwrap_or(p), At::Top),
            None => open(app, f),
        }
    }

    fn choose(self: &Rc<Self>) {
        let v = self.clone();
        glib::spawn_future_local(async move {
            let kind = gtk::FileFilter::new();
            kind.set_name(Some("Markdown"));
            for s in ["md", "markdown", "mdown", "mkd", "mkdn"] {
                kind.add_suffix(s)
            }
            let any = gtk::FileFilter::new();
            any.set_name(Some("All files"));
            any.add_pattern("*");
            let d = gtk::FileDialog::builder()
                .title("Open a Markdown file")
                .default_filter(&kind)
                .filters(&gio::ListStore::from_iter([kind.clone(), any]))
                .build();
            let app = v.window.application().and_downcast::<adw::Application>();
            if let (Ok(f), Some(app)) = (d.open_future(Some(&v.window)).await, app) {
                v.open_here_or(&app, &f)
            }
        });
    }

    /// The preference is that of the tools, which run apart and may have changed it.
    fn copy(&self, t: &str) {
        let hidden = Settings::load().private_copy;
        self.toast(clipboard::text(&self.window.clipboard(), t, hidden).message())
    }

    fn toast(&self, t: &str) {
        self.add_toast(t);
    }

    fn add_toast(&self, t: &str) -> adw::Toast {
        let x = adw::Toast::builder()
            .title(t)
            .use_markup(false)
            .timeout(3)
            .build();
        self.toasts.add_toast(x.clone());
        x
    }

    fn ask_desktop<F>(self: &Rc<Self>, f: fn(Rc<Self>, PathBuf) -> F)
    where
        F: Future<Output = Result<(), glib::Error>> + 'static,
    {
        let Some(p) = self.path.borrow().clone() else {
            return;
        };
        let v = self.clone();
        glib::spawn_future_local(async move {
            if f(v.clone(), p).await.is_err() {
                v.toast("The desktop didn't open it")
            }
        });
    }

    fn has_document(&self, on: bool) {
        for a in [
            "find",
            "reload",
            "copy-source",
            "open-with",
            "show-in-folder",
        ] {
            if let Some(a) = self
                .window
                .lookup_action(a)
                .and_downcast::<gio::SimpleAction>()
            {
                a.set_enabled(on)
            }
        }
        self.pages
            .set_visible_child_name(if on { "doc" } else { "problem" });
        if !on {
            self.outline_button.set_sensitive(false);
            self.split.set_show_sidebar(false);
        }
    }

    fn fail(&self, why: &str) {
        self.has_document(false);
        self.problem.set_title("This can't be shown");
        self.problem
            .set_description(Some(&glib::markup_escape_text(why)));
    }

    fn load(self: &Rc<Self>, path: PathBuf, at: At) {
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.title.set_title(&name);
        self.window.set_title(Some(&name));
        let folder = path.parent().unwrap_or(Path::new("/"));
        let home = glib::home_dir();
        self.title.set_subtitle(&match folder.strip_prefix(&home) {
            Ok(p) if p.as_os_str().is_empty() => "~".into(),
            Ok(p) => format!("~/{}", p.display()),
            Err(_) => folder.display().to_string(),
        });
        self.path.replace(Some(path.clone()));
        self.watch(&path);
        let v = self.clone();
        glib::spawn_future_local(async move {
            // Off the main thread, so the window never freezes.
            let r = gio::spawn_blocking(move || {
                read(&path).map(|t| {
                    let b = markdown::document(&t);
                    (t, b)
                })
            })
            .await
            .unwrap_or_else(|_| Err("Something in this file made reading it fail.".into()));
            if v.turn.get() != turn {
                return;
            }
            match r {
                Ok((t, blocks)) => {
                    v.source.replace(t);
                    v.has_document(true);
                    v.show(blocks, at);
                    v.scroll.grab_focus();
                }
                Err(e) => v.fail(&e),
            }
        });
    }

    /// Shows changes made by an editor, staying at the same place.
    fn reload(self: &Rc<Self>) {
        let Some(p) = self.path.borrow().clone() else {
            return;
        };
        let v = self.clone();
        let turn = self.turn.get();
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(move || read(&p)).await;
            if v.turn.get() != turn {
                return;
            }
            // While being saved, a file can be missing for a moment.
            let Ok(Ok(t)) = r else { return };
            if t != *v.source.borrow() || v.pages.visible_child_name().as_deref() != Some("doc") {
                let blocks = markdown::document(&t);
                v.source.replace(t);
                v.has_document(true);
                let y = v.scroll.vadjustment().value();
                v.show(blocks, At::Position(y));
            }
        });
    }

    fn watch(self: &Rc<Self>, path: &Path) {
        let m = gio::File::for_path(path)
            .monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
            .ok();
        if let Some(m) = &m {
            let w = Rc::downgrade(self);
            let waiting = Rc::new(Cell::new(false));
            m.connect_changed(move |_, _, _, _| {
                if waiting.replace(true) {
                    return;
                }
                let (w, waiting) = (w.clone(), waiting.clone());
                glib::timeout_add_local_once(Duration::from_millis(250), move || {
                    waiting.set(false);
                    if let Some(v) = w.upgrade() {
                        v.reload()
                    }
                });
            });
        }
        self.monitor.replace(m);
    }

    fn show(self: &Rc<Self>, blocks: Vec<Block>, at: At) {
        let (w, c) = (Rc::downgrade(self), Rc::downgrade(self));
        let live = Live {
            follow: Rc::new(move |to| {
                if let Some(v) = w.upgrade() {
                    v.follow(to)
                }
            }),
            copy: Rc::new(move |t| {
                if let Some(v) = c.upgrade() {
                    v.copy(t)
                }
            }),
            dark: adw::StyleManager::default().is_dark(),
        };
        let turn = self.drawing.get() + 1;
        self.drawing.set(turn);
        self.shown.take();
        self.found.take();
        let mut r = Render::new(&self.doc, Some(live));
        if matches!(at, At::Top) {
            self.scroll.vadjustment().set_value(0.0)
        }
        let w = Rc::downgrade(self);
        let keep: Rc<dyn Fn(&str) -> bool> = Rc::new(move |t| {
            let hidden = Settings::load().private_copy;
            if let (Some(v), true) = (w.upgrade(), hidden) {
                v.copy(t)
            }
            hidden
        });
        let v = self.clone();
        glib::spawn_future_local(async move {
            // A long document is drawn in slices, so its start is there at
            // once and the window keeps answering. A short one takes one slice.
            let (mut start, mut slice) = (Instant::now(), 80);
            for b in &blocks {
                r.add(b);
                if let Some(w) = v.doc.last_child() {
                    clipboard::guard(&w, &keep)
                }
                if start.elapsed() > Duration::from_millis(slice) {
                    glib::timeout_future_with_priority(
                        glib::Priority::DEFAULT_IDLE,
                        Duration::from_millis(1),
                    )
                    .await;
                    if v.drawing.get() != turn {
                        return;
                    }
                    (start, slice) = (Instant::now(), 12);
                }
            }
            v.drawn(r.shown, at)
        });
    }

    /// What can only be done once the whole document is there.
    fn drawn(self: &Rc<Self>, shown: Shown, at: At) {
        self.outline.remove_all();
        for (n, l) in &shown.headings {
            let name = l.text();
            self.outline.append(
                &gtk::Label::builder()
                    .label(name.as_str())
                    .tooltip_text(name.as_str())
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .margin_start((*n as i32 - 1) * 14)
                    .css_classes(if *n == 1 { &["heading"][..] } else { &[] })
                    .build(),
            );
        }
        self.outline_button
            .set_sensitive(!shown.headings.is_empty());
        if shown.headings.is_empty() {
            self.split.set_show_sidebar(false)
        }

        let images = shown.images.clone();
        self.shown.replace(shown);
        if self.find_bar.is_search_mode() {
            self.search()
        }
        let v = self.clone();
        after_layout(&self.scroll, move || match at {
            At::Top => {}
            At::Position(y) => v.scroll.vadjustment().set_value(y),
            At::Heading(h) => v.go_to(&h),
        });
        self.load_pictures(images);
    }

    fn load_pictures(self: &Rc<Self>, images: Vec<(Image, gtk::Box)>) {
        let path = self.path.borrow().clone().unwrap_or_default();
        let folder = path.parent().unwrap_or(Path::new("/")).to_path_buf();
        let mut old = self.pictures.take();
        let mut wanted = Vec::new();
        for (i, slot) in images {
            let place = picture::place(&i.src, &folder);
            if let Place::File(p, _) = &place {
                let time = std::fs::metadata(p).and_then(|m| m.modified()).ok();
                if let Some(x) = old.remove(p).filter(|x| x.0 == time) {
                    put(&slot, &i, &x.1);
                    self.pictures.borrow_mut().insert(p.clone(), x);
                    continue;
                }
            }
            chip(
                &slot,
                &i,
                match place {
                    Place::Address(_) => "On the internet, so it isn't loaded",
                    _ => "Loading",
                },
            );
            if !matches!(place, Place::Address(_)) {
                wanted.push((i, slot, place))
            }
        }
        let v = self.clone();
        let turn = self.turn.get();
        glib::spawn_future_local(async move {
            let mut used = 0;
            // One at a time, which keeps the memory needed for decoding small.
            for (i, slot, place) in wanted {
                let file = match &place {
                    Place::File(p, _) => Some(p.clone()),
                    _ => None,
                };
                let r = gio::spawn_blocking(move || {
                    let b = match place {
                        Place::File(p, _) => picture::read(&p)?,
                        Place::Inside(b) => b,
                        _ => return None,
                    };
                    let natural = picture::svg_width(&b);
                    picture::decode_for_page(&b, WIDEST).map(|p| (p, natural))
                })
                .await
                .ok()
                .flatten();
                // The document may have changed, or its window closed, meanwhile.
                if v.turn.get() != turn || slot.root().is_none() {
                    return;
                }
                let Some((p, natural)) = r else {
                    let missing = file.is_some_and(|f| !f.exists());
                    chip(
                        &slot,
                        &i,
                        if missing {
                            "Not found"
                        } else {
                            "Can't be shown"
                        },
                    );
                    continue;
                };
                used += p.rgba.len();
                if used > PICTURES {
                    chip(&slot, &i, "Too many large pictures in this document");
                    continue;
                }
                let pic = Pic {
                    width: natural.unwrap_or(p.width) as i32,
                    texture: texture(p),
                };
                put(&slot, &i, &pic);
                if let Some(f) = file {
                    let time = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
                    v.pictures.borrow_mut().insert(f, (time, pic));
                }
            }
        });
    }

    fn follow(self: &Rc<Self>, to: &str) {
        let path = self.path.borrow().clone().unwrap_or_default();
        let folder = path.parent().unwrap_or(Path::new("/"));
        match picture::place(to, folder) {
            Place::Here(h) => self.go_to(&h),
            Place::Address(a) if portal::may_open(&a) => {
                let v = self.clone();
                glib::spawn_future_local(async move {
                    if portal::open_address(&v.window, &a).await.is_err() {
                        v.toast("The desktop didn't open this link")
                    }
                });
            }
            Place::Address(_) | Place::Inside(_) => self.toast("This kind of link isn't opened"),
            Place::File(f, part) => {
                let f = f.canonicalize().unwrap_or(f);
                if f == path {
                    self.go_to(&part)
                } else if f.is_file() && is_markdown(&f) {
                    let y = self.scroll.vadjustment().value();
                    self.history.borrow_mut().push((path, y));
                    self.back.set_visible(true);
                    self.load(
                        f,
                        if part.is_empty() {
                            At::Top
                        } else {
                            At::Heading(part)
                        },
                    )
                } else if f.exists() {
                    // Never run or open it: a document must not be able to start things.
                    let v = self.clone();
                    glib::spawn_future_local(async move {
                        if portal::show_in_folder(&v.window, &f).await.is_err() {
                            v.toast("The desktop didn't open the folder")
                        }
                    });
                } else {
                    self.toast("The linked file doesn't exist")
                }
            }
        }
    }

    /// Goes to the heading a link names.
    fn go_to(&self, name: &str) {
        if name.is_empty() {
            return self.scroll.vadjustment().set_value(0.0);
        }
        let want = markdown::anchor(name);
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut target = None;
        for (_, l) in &self.shown.borrow().headings {
            // Repeated headings are told apart with a number, as on GitHub.
            let a = markdown::anchor(&l.text());
            let n = seen.entry(a.clone()).or_default();
            let a = if *n == 0 { a } else { format!("{a}-{n}") };
            *n += 1;
            if a == want {
                target = Some(l.clone());
                break;
            }
        }
        match target {
            Some(l) => self.scroll_to(&l),
            None => self.toast("There is no such heading"),
        }
    }

    fn scroll_to(&self, w: &impl IsA<gtk::Widget>) {
        if let Some(p) = w.compute_point(&self.column, &gtk::graphene::Point::zero()) {
            self.scroll.vadjustment().set_value(p.y() as f64 - 16.0)
        }
    }

    fn zoom_by(&self, steps: i32) {
        let at = style::ZOOM
            .iter()
            .position(|z| *z == self.zoom.get())
            .unwrap_or(3) as i32;
        let n = (at + steps).clamp(0, style::ZOOM.len() as i32 - 1);
        self.zoom_to(style::ZOOM[n as usize])
    }

    fn zoom_to(&self, z: u32) {
        let old = self.zoom.replace(z);
        if old == z {
            return;
        }
        let a = self.scroll.vadjustment();
        let part = a.value() / a.upper().max(1.0);
        self.doc.remove_css_class(&format!("zoom-{old}"));
        self.doc.add_css_class(&format!("zoom-{z}"));
        // The column grows with the text, so lines keep their length.
        let wide = COLUMN * z.max(100) as i32 / 100;
        self.column.set_maximum_size(wide);
        self.column.set_tightening_threshold(wide);
        after_layout(&self.scroll, move || a.set_value(part * a.upper()));
        // Only the latest size is of interest, not a queue of them.
        let now = self.add_toast(&format!("{z}%"));
        if let Some(before) = self.zoom_toast.replace(Some(now)) {
            before.dismiss()
        }
    }

    fn search(&self) {
        let q = self.find.text();
        let shown = self.shown.borrow();
        for l in &shown.labels {
            l.select_region(0, 0)
        }
        let found: Vec<_> = shown
            .labels
            .iter()
            .enumerate()
            .flat_map(|(n, l)| {
                matches(&l.text(), &q)
                    .into_iter()
                    .map(move |(a, b)| (n, a, b))
            })
            .collect();
        drop(shown);
        self.found.replace(found);
        self.at.set(0);
        self.mark();
    }

    fn step(&self, by: isize) {
        let n = self.found.borrow().len() as isize;
        if n > 0 {
            self.at
                .set((self.at.get() as isize + by).rem_euclid(n) as usize)
        }
        self.mark()
    }

    fn mark(&self) {
        let found = self.found.borrow();
        self.count.set_text(&match found.len() {
            _ if self.find.text().is_empty() => String::new(),
            0 => "No match".into(),
            n => format!("{} of {n}", self.at.get() + 1),
        });
        let Some(&(n, a, b)) = found.get(self.at.get()) else {
            return;
        };
        let shown = self.shown.borrow();
        for l in &shown.labels {
            if l.selection_bounds().is_some() {
                l.select_region(0, 0)
            }
        }
        let l = &shown.labels[n];
        l.select_region(a, b);
        // Within a long paragraph, the match itself has to be in view.
        let index = l
            .text()
            .chars()
            .take(a as usize)
            .map(char::len_utf8)
            .sum::<usize>();
        let y = l.layout().index_to_pos(index as i32).y() / gtk::pango::SCALE;
        let point = gtk::graphene::Point::new(0.0, y as f32);
        if let Some(p) = l.compute_point(&self.column, &point) {
            let v = self.scroll.vadjustment();
            let y = p.y() as f64;
            if y < v.value() + 40.0 || y > v.value() + v.page_size() - 60.0 {
                v.set_value(y - v.page_size() / 3.0)
            }
        }
    }
}

/// Where `q` occurs in `t`, in characters, without regard to case.
pub fn matches(t: &str, q: &str) -> Vec<(i32, i32)> {
    let (t, q): (Vec<char>, Vec<char>) = (t.chars().collect(), q.chars().collect());
    let mut found = Vec::new();
    let mut at = 0;
    while !q.is_empty() && at + q.len() <= t.len() {
        let same = q
            .iter()
            .zip(&t[at..])
            .all(|(a, b)| a == b || a.to_lowercase().eq(b.to_lowercase()));
        if same {
            found.push((at as i32, (at + q.len()) as i32));
            at += q.len()
        } else {
            at += 1
        }
    }
    found
}

fn fill(slot: &gtk::Box, w: &impl IsA<gtk::Widget>) {
    while let Some(c) = slot.first_child() {
        slot.remove(&c)
    }
    slot.append(w)
}

fn put(slot: &gtk::Box, i: &Image, p: &Pic) {
    let width = i.width.map_or(p.width, |w| w as i32).clamp(1, COLUMN);
    let pic = gtk::Picture::builder()
        .paintable(&p.texture)
        .can_shrink(true)
        .content_fit(gtk::ContentFit::Contain)
        .alternative_text(&i.alt)
        .build();
    if !i.alt.is_empty() && i.link.is_empty() {
        slot.set_tooltip_text(Some(&i.alt))
    }
    // A Clamp gives the picture its width, and so the height that belongs to it.
    fill(
        slot,
        &adw::Clamp::builder()
            .maximum_size(width)
            .tightening_threshold(width)
            .unit(adw::LengthUnit::Px)
            .child(&pic)
            .build(),
    );
}

/// Stands in for a picture that isn't there.
fn chip(slot: &gtk::Box, i: &Image, why: &str) {
    let b = gtk::Box::builder()
        .spacing(8)
        .css_classes(["chip"])
        .valign(gtk::Align::Center)
        .tooltip_text(format!(
            "{why}: {}",
            i.src.chars().take(300).collect::<String>()
        ))
        .build();
    b.append(&gtk::Image::from_icon_name("st-base64-image-symbolic"));
    let name = if i.alt.trim().is_empty() {
        i.src.rsplit('/').next().unwrap_or("Picture")
    } else {
        i.alt.trim()
    };
    b.append(
        &gtk::Label::builder()
            .label(name)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(48)
            .build(),
    );
    fill(slot, &b);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_text_without_regard_to_case() {
        assert_eq!(matches("One done, ONE", "one"), [(0, 3), (5, 8), (10, 13)]);
        assert_eq!(matches("नेपाल é É", "é"), [(6, 7), (8, 9)]);
        assert_eq!(matches("aaa", "aa"), [(0, 2)]);
        assert!(matches("abc", "").is_empty());
        assert!(matches("", "a").is_empty());
    }

    #[test]
    fn reads_only_ordinary_text_files() {
        let d = std::env::temp_dir().join(format!("santool-read-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a.md");
        std::fs::write(&f, "\u{feff}# A").unwrap();
        assert_eq!(read(&f).unwrap(), "# A");
        // Text in another encoding is still readable, apart from some letters.
        std::fs::write(&f, b"caf\xe9").unwrap();
        assert_eq!(read(&f).unwrap(), "caf\u{fffd}");
        std::fs::write(&f, b"a\0b").unwrap();
        assert!(read(&f).is_err());
        assert!(read(&d).is_err());
        assert!(
            read(&d.join("none.md"))
                .unwrap_err()
                .contains("doesn't exist")
        );
        // Reading a device such as this one would never end.
        assert!(read(Path::new("/dev/zero")).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn knows_markdown_by_name() {
        assert!(is_markdown(Path::new("/a/README.MD")));
        assert!(!is_markdown(Path::new("/a/run.sh")) && !is_markdown(Path::new("/a/md")));
    }
}
