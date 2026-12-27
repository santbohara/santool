//! The window.
mod clipboard;
mod doc;
pub mod extract;
mod launch;
mod page;
mod parts;
pub mod picker;
mod portal;
mod shortcut;
mod style;
mod tray;
pub mod viewer;
mod wrap;

use crate::color::FORMATS;
use crate::screen::reader;
use crate::settings::{self, Settings};
use crate::tool::Tool;
use crate::{APP_ID, APP_NAME, detect, tools};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use page::Page;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub enum Start {
    Show,
    Hidden,
    Toggle,
    Tool(String),
}

pub enum Msg {
    Toggle(Option<String>),
    Show(Option<String>),
    /// Lets the user pick a color from the screen; true if a menu is just closing.
    Pick(Option<String>, bool),
    /// The same to copy text from it.
    Extract(Option<String>, bool),
    Clear,
    Quit,
    TrayReady(bool),
}

/// What to do when a preference changes.
type OnChange<T> = Box<dyn Fn(&Rc<App>, T)>;

pub struct App {
    app: adw::Application,
    pub window: adw::ApplicationWindow,
    pub settings: RefCell<Settings>,
    toasts: adw::ToastOverlay,
    stack: gtk::Stack,
    split: adw::OverlaySplitView,
    title: adw::WindowTitle,
    star: gtk::ToggleButton,
    list: gtk::ListBox,
    search: gtk::SearchEntry,
    banner: adw::Banner,
    pages: RefCell<HashMap<&'static str, Rc<Page>>>,
    current: Cell<Option<&'static Tool>>,
    /// The tool and text the banner is offering.
    offer: RefCell<Option<(&'static Tool, String)>>,
    seen: Cell<u64>,
    used: Cell<Instant>,
    narrow: Cell<bool>,
    /// Whether there is a tray icon; None while the desktop is still answering.
    tray: Cell<Option<bool>>,
    tx: async_channel::Sender<Msg>,
    shortcuts: RefCell<Option<shortcut::Bound>>,
    /// Counts changes to the shortcuts; an answer to an earlier one is dropped.
    asked: Cell<u64>,
}

/// Loads the styling, for a window that is shown without `App`.
pub fn style(theme: &str) {
    style::load();
    style::theme(theme);
}

/// Must be called before GTK starts, while there is only one thread.
pub fn prepare() {
    // SAFETY: no other thread is running yet.
    unsafe {
        // Keep file access direct, instead of through helpers that can fetch from networks.
        std::env::set_var("GIO_USE_VFS", "local");
        // A forced GTK theme would switch off the styling this window relies on.
        std::env::remove_var("GTK_THEME");
    }
}

pub fn run(start: Start) -> ExitCode {
    prepare();
    glib::set_application_name(APP_NAME);
    let app = adw::Application::builder().application_id(APP_ID).build();
    if let Err(e) = app.register(gio::Cancellable::NONE) {
        eprintln!("Santool couldn't start: {e}");
        return ExitCode::FAILURE;
    }
    if app.is_remote() {
        // Already running: hand over to that window.
        match &start {
            Start::Show => app.activate_action("show", None),
            Start::Toggle => app.activate_action("toggle", None),
            Start::Tool(t) => app.activate_action("open", Some(&t.to_variant())),
            Start::Hidden => {}
        }
        if let Some(c) = app.dbus_connection() {
            let _ = c.flush_sync(gio::Cancellable::NONE);
        }
        // GLib complains when an app ends without having been run.
        std::mem::forget(app);
        return ExitCode::SUCCESS;
    }
    let ui = App::new(&app);
    ui.start_services();
    if let Start::Tool(t) = &start {
        ui.open(t);
    }
    let hidden = Cell::new(matches!(start, Start::Hidden));
    let u = ui.clone();
    app.connect_activate(move |_| {
        if !hidden.replace(false) {
            u.show(None)
        }
    });
    let code = app.run_with_args::<&str>(&[]);
    ExitCode::from(code.get())
}

fn action(app: &adw::Application, name: &str, keys: &[&str], f: impl Fn() + 'static) {
    let a = gio::SimpleAction::new(name, None);
    a.connect_activate(move |_, _| f());
    app.add_action(&a);
    app.set_accels_for_action(&format!("app.{name}"), keys);
}

/// Keeps a sidebar that was hidden from coming back when the window gets wider,
/// as it otherwise would. One that was open still makes way for a narrow window.
fn stay_hidden(split: &adw::OverlaySplitView) {
    let pin = |s: &adw::OverlaySplitView| {
        if !s.is_collapsed() {
            s.set_pin_sidebar(!s.shows_sidebar())
        }
    };
    pin(split);
    split.connect_show_sidebar_notify(pin);
}

impl App {
    /// Builds the window. `app` must already be registered.
    pub fn new(app: &adw::Application) -> Rc<Self> {
        style::load();

        let settings = Settings::load();
        let (tx, rx) = async_channel::unbounded();

        // Sidebar
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search tools")
            .margin_start(10)
            .margin_end(10)
            .margin_bottom(6)
            .build();
        let list = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        let empty = gtk::Label::builder()
            .label("No tool matches")
            .margin_top(24)
            .css_classes(["dim-label"])
            .build();
        list.set_placeholder(Some(&empty));
        let menu = gio::Menu::new();
        for (l, a) in [
            ("Preferences", "app.preferences"),
            ("Clear everything", "app.clear"),
            ("Keyboard shortcuts", "app.keys"),
            ("About Santool", "app.about"),
            ("Quit", "app.quit"),
        ] {
            menu.append(Some(l), Some(a));
        }
        let menu_btn = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&menu)
            .primary(true)
            .tooltip_text("Menu")
            .build();
        let shead = adw::HeaderBar::new();
        shead.set_title_widget(Some(&adw::WindowTitle::new(APP_NAME, "")));
        shead.pack_end(&menu_btn);
        let side = adw::ToolbarView::new();
        side.add_top_bar(&shead);
        side.add_top_bar(&search);
        side.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .build(),
        ));

        // Tool area
        let title = adw::WindowTitle::new("", "");
        let star = gtk::ToggleButton::builder()
            .icon_name("st-star-symbolic")
            .tooltip_text("Favourite")
            .build();
        star.add_css_class("star");
        let side_button = gtk::ToggleButton::builder()
            .icon_name("st-sidebar-symbolic")
            .tooltip_text("Show or hide the tools (F9)")
            .build();
        let chead = adw::HeaderBar::new();
        chead.pack_start(&side_button);
        chead.set_title_widget(Some(&title));
        chead.pack_end(&star);
        let stack = gtk::Stack::builder().vexpand(true).hexpand(true).build();
        let banner = adw::Banner::new("");
        let content = adw::ToolbarView::new();
        content.add_top_bar(&chead);
        content.add_top_bar(&banner);
        content.set_content(Some(&stack));

        let split = adw::OverlaySplitView::builder()
            .min_sidebar_width(220.0)
            .max_sidebar_width(270.0)
            .show_sidebar(settings.sidebar)
            .sidebar(&side)
            .content(&content)
            .build();
        stay_hidden(&split);
        split
            .bind_property("show-sidebar", &side_button, "active")
            .sync_create()
            .build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&split));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(APP_NAME)
            .default_width(1120)
            .default_height(740)
            .width_request(360)
            .height_request(320)
            .content(&toasts)
            .build();

        let ui = Rc::new(App {
            app: app.clone(),
            window,
            settings: RefCell::new(settings),
            toasts,
            stack,
            split,
            title,
            star,
            list,
            search,
            banner,
            pages: Default::default(),
            current: Cell::new(None),
            offer: Default::default(),
            seen: Cell::new(0),
            used: Cell::new(Instant::now()),
            narrow: Cell::new(false),
            tray: Cell::new(Some(false)),
            tx,
            shortcuts: Default::default(),
            asked: Default::default(),
        });
        let w = Rc::downgrade(&ui);
        side_button.connect_clicked(move |_| {
            if let Some(u) = w.upgrade() {
                u.toggle_sidebar()
            }
        });
        // Only a window on the screen can say what is typed into, so that waits.
        let (w, first) = (Rc::downgrade(&ui), Cell::new(true));
        ui.window.connect_map(move |_| {
            if let (true, Some(u)) = (first.replace(false), w.upgrade()) {
                glib::idle_add_local_once(move || {
                    if let Some(p) = u.page() {
                        p.focus()
                    }
                });
            }
        });
        ui.wire(rx);
        ui.fill_list();
        ui.theme();
        ui.open("json");
        ui
    }

    fn wire(self: &Rc<Self>, rx: async_channel::Receiver<Msg>) {
        macro_rules! with {
            ($u:ident, $b:expr) => {{
                let w = Rc::downgrade(self);
                move || {
                    if let Some($u) = w.upgrade() {
                        $b
                    }
                }
            }};
        }
        let app = &self.app;
        action(app, "show", &[], with!(u, u.show(None)));
        action(app, "toggle", &[], with!(u, u.toggle(None)));
        action(app, "quit", &["<Ctrl>q"], with!(u, u.app.quit()));
        action(
            app,
            "clear",
            &["<Ctrl><Shift>Delete"],
            with!(u, {
                u.clear();
                u.toast("Everything is cleared")
            }),
        );
        action(
            app,
            "preferences",
            &["<Ctrl>comma"],
            with!(u, u.preferences()),
        );
        action(app, "about", &[], with!(u, about(&u.window)));
        action(app, "keys", &["<Ctrl>question"], with!(u, u.keys()));
        action(
            app,
            "search",
            &["<Ctrl>k", "<Ctrl>f"],
            with!(u, {
                u.show_sidebar(true);
                u.search.grab_focus();
            }),
        );
        action(
            app,
            "sidebar",
            &["F9", "<Ctrl>b"],
            with!(u, u.toggle_sidebar()),
        );
        action(
            app,
            "copy-result",
            &["<Ctrl><Shift>c"],
            with!(
                u,
                if let Some(p) = u.page() {
                    p.copy_result()
                }
            ),
        );
        action(app, "close", &["<Ctrl>w"], with!(u, u.window.close()));
        let open = gio::SimpleAction::new("open", Some(glib::VariantTy::STRING));
        let w = Rc::downgrade(self);
        open.connect_activate(move |_, v| {
            if let (Some(u), Some(t)) = (w.upgrade(), v.and_then(|v| v.str())) {
                u.open(t);
                u.show(None)
            }
        });
        app.add_action(&open);

        let w = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, r| {
            if let Some(u) = w.upgrade() {
                u.open(&r.widget_name())
            }
        });
        let w = Rc::downgrade(self);
        self.list
            .set_filter_func(move |r| w.upgrade().is_none_or(|u| u.matches(r)));
        let w = Rc::downgrade(self);
        self.search.connect_search_changed(move |_| {
            if let Some(u) = w.upgrade() {
                u.list.invalidate_filter();
                u.list.invalidate_headers()
            }
        });
        let w = Rc::downgrade(self);
        self.search.connect_activate(move |s| {
            if let Some(u) = w.upgrade() {
                let mut n = 0;
                while let Some(r) = u.list.row_at_index(n) {
                    if u.matches(&r) {
                        u.open(&r.widget_name());
                        s.set_text("");
                        break;
                    }
                    n += 1;
                }
            }
        });
        let w = Rc::downgrade(self);
        self.search.connect_stop_search(move |_| {
            if let Some(u) = w.upgrade() {
                u.search.set_text("");
                u.settle()
            }
        });
        let w = Rc::downgrade(self);
        self.star.connect_clicked(move |b| {
            if let (Some(u), true) = (w.upgrade(), true) {
                let Some(t) = u.current.get() else { return };
                u.change(|s| {
                    s.favourites.retain(|f| f != t.id);
                    if b.is_active() {
                        s.favourites.push(t.id.into())
                    }
                });
                u.fill_list();
            }
        });
        let w = Rc::downgrade(self);
        self.banner.connect_button_clicked(move |b| {
            if let Some(u) = w.upgrade() {
                b.set_revealed(false);
                if let Some((t, text)) = u.offer.take() {
                    u.open(t.id);
                    if let Some(p) = u.page() {
                        p.set_text(0, &text)
                    }
                }
            }
        });
        let w = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            let Some(u) = w.upgrade() else {
                return glib::Propagation::Proceed;
            };
            // While undecided, hide: if no tray appears, the window comes back.
            if u.tray.get() != Some(false) && u.settings.borrow().close_to_tray {
                u.hide()
            } else {
                u.app.quit()
            }
            glib::Propagation::Stop
        });
        let w = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |x| {
            if let (Some(u), true) = (w.upgrade(), x.is_active()) {
                u.look_at_clipboard()
            }
        });
        let w = Rc::downgrade(self);
        adw::StyleManager::default().connect_dark_notify(move |_| {
            if let Some(u) = w.upgrade() {
                u.pages.borrow().values().for_each(|p| p.colours(u.dark()))
            }
        });

        for (cond, tool_only) in [("max-width: 900px", true), ("max-width: 620px", false)] {
            let b = adw::Breakpoint::new(match adw::BreakpointCondition::parse(cond) {
                Ok(c) => c,
                Err(_) => continue,
            });
            // When both fit, the later one wins, so it repeats the first one's effect.
            for on in [true, false] {
                let w = Rc::downgrade(self);
                let f = move |_: &adw::Breakpoint| {
                    if let Some(u) = w.upgrade() {
                        u.set_narrow(on)
                    }
                };
                if on {
                    b.connect_apply(f);
                } else {
                    b.connect_unapply(f);
                }
            }
            if !tool_only {
                b.add_setter(&self.split, "collapsed", Some(&true.to_value()));
            }
            self.window.add_breakpoint(b);
        }

        let w = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(m) = rx.recv().await {
                let Some(u) = w.upgrade() else { break };
                match m {
                    Msg::Toggle(t) => u.toggle(t),
                    Msg::Show(t) => u.show(t),
                    Msg::Pick(t, menu) => u.launch("color", t, menu),
                    Msg::Extract(t, menu) => u.launch("extract", t, menu),
                    Msg::Clear => u.clear(),
                    Msg::Quit => u.app.quit(),
                    Msg::TrayReady(on) => {
                        u.tray.set(Some(on));
                        // Never leave the app hidden with no way back.
                        if !on && !u.window.is_visible() {
                            u.show(None)
                        }
                    }
                }
            }
        });
        let w = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_secs(20), move || {
            let Some(u) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let m = u.settings.borrow().clear_after as u64;
            if m > 0 && u.used.get().elapsed() >= Duration::from_secs(m * 60) {
                u.clear()
            }
            glib::ControlFlow::Continue
        });
    }

    /// The tray icon and the system-wide shortcut.
    pub fn start_services(self: &Rc<Self>) {
        self.tray.set(None);
        let (tray, tx) = (tray::Tray::new(self.tx.clone()), self.tx.clone());
        let u = self.clone();
        glib::spawn_future_local(async move {
            let h = gio::spawn_blocking(move || {
                use ksni::blocking::TrayMethods;
                tray.assume_sni_available(false).spawn().ok()
            })
            .await
            .ok()
            .flatten();
            let _ = tx.try_send(Msg::TrayReady(h.is_some()));
            // Dropping the handle would not end the icon, but keep it for the app's lifetime.
            std::mem::forget(h);
            drop(u);
        });
        self.bind_shortcuts(None)
    }

    /// Asks the desktop for the shortcuts that are switched on. `tell` is the
    /// one that was switched on just now, if any.
    fn bind_shortcuts(self: &Rc<Self>, tell: Option<&'static str>) {
        let (u, turn) = (self.clone(), self.asked.get() + 1);
        self.asked.set(turn);
        glib::spawn_future_local(async move {
            // The old ones go first: two of the same would both answer to a key.
            let old = u.shortcuts.take();
            if let Some(old) = old {
                old.close().await
            }
            let on: Vec<_> = {
                let s = u.settings.borrow();
                let all = [
                    (s.global_shortcut, shortcut::TOGGLE),
                    (s.color_shortcut, shortcut::PICK),
                    (s.text_shortcut, shortcut::EXTRACT),
                ];
                all.iter().filter(|s| s.0).map(|s| s.1).collect()
            };
            if u.asked.get() != turn || on.is_empty() {
                return;
            }
            let got = shortcut::bind(u.tx.clone(), &on).await;
            if u.asked.get() != turn {
                if let Ok(b) = got {
                    b.close().await
                }
                return;
            }
            match (got, tell) {
                (Ok(b), tell) => {
                    let keys = tell.and_then(|t| b.keys.iter().find(|k| k.0 == t));
                    let keys = keys.map(|k| k.1.clone()).unwrap_or_default();
                    u.shortcuts.replace(Some(b));
                    if tell.is_some() {
                        u.toast(&if keys.is_empty() {
                            "Choose the keys in your system's shortcut settings".into()
                        } else {
                            format!("Shortcut: {keys}")
                        })
                    }
                }
                (Err(_), Some(_)) => u.toast("The desktop didn't allow a shortcut"),
                (Err(_), None) => {}
            }
        });
    }

    fn launch(&self, command: &str, token: Option<String>, from_menu: bool) {
        if let Err(e) = launch::start(command, token, from_menu) {
            self.toast(&format!("Couldn't start this: {e}"))
        }
    }

    fn set_narrow(&self, on: bool) {
        self.narrow.set(on);
        for p in self.pages.borrow().values() {
            self.orient(p)
        }
    }

    fn orient(&self, p: &Page) {
        if let Some(x) = p.paned.as_ref().filter(|_| p.tool.inputs.len() == 1) {
            x.set_orientation(if self.narrow.get() {
                gtk::Orientation::Vertical
            } else {
                gtk::Orientation::Horizontal
            });
        }
    }

    pub fn dark(&self) -> bool {
        adw::StyleManager::default().is_dark()
    }

    fn theme(&self) {
        style::theme(&self.settings.borrow().theme)
    }

    fn change(&self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings.borrow_mut());
        if let Err(e) = self.settings.borrow().save() {
            self.toast(&format!("Couldn't save the preferences: {e}"))
        }
    }

    fn matches(&self, r: &gtk::ListBoxRow) -> bool {
        let q = self.search.text().to_lowercase();
        tools::find(&r.widget_name()).is_some_and(|t| {
            let hay = format!("{} {} {} {}", t.name, t.id, t.group, t.keywords).to_lowercase();
            q.split_whitespace().all(|w| hay.contains(w))
        })
    }

    fn fill_list(self: &Rc<Self>) {
        self.list.set_header_func(|_, _| {});
        while let Some(c) = self.list.row_at_index(0) {
            self.list.remove(&c);
        }
        let fav = self.settings.borrow().favourites.clone();
        let is_fav = |t: &Tool| fav.iter().any(|f| f == t.id);
        let (a, b): (Vec<&'static Tool>, Vec<_>) = tools::all().partition(|t| is_fav(t));
        let mut group = HashMap::new();
        for (n, t) in a.iter().chain(&b).enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.append(
                &gtk::Image::builder()
                    .icon_name(format!("st-{}-symbolic", t.id))
                    .css_classes(["tool-icon"])
                    .build(),
            );
            row.append(
                &gtk::Label::builder()
                    .label(t.name)
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .build(),
            );
            let r = gtk::ListBoxRow::builder()
                .child(&row)
                .name(t.id)
                .tooltip_text(t.about)
                .build();
            self.list.append(&r);
            group.insert(n as i32, if is_fav(t) { "Favourites" } else { t.group });
        }
        self.list.set_header_func(move |r, before| {
            let g = group.get(&r.index());
            if before.and_then(|b| group.get(&b.index())) == g {
                return r.set_header(gtk::Widget::NONE);
            }
            r.set_header(Some(
                &gtk::Label::builder()
                    .label(*g.unwrap_or(&""))
                    .xalign(0.0)
                    .margin_start(12)
                    .margin_top(12)
                    .margin_bottom(4)
                    .css_classes(["caption-heading", "dim-label"])
                    .build(),
            ));
        });
        self.select();
    }

    fn select(&self) {
        let Some(t) = self.current.get() else { return };
        let mut n = 0;
        while let Some(r) = self.list.row_at_index(n) {
            if r.widget_name() == t.id {
                self.list.select_row(Some(&r));
                // Once the list has been laid out, bring the row into view.
                glib::idle_add_local_once(move || {
                    if let Some(v) = r
                        .ancestor(gtk::Viewport::static_type())
                        .and_downcast::<gtk::Viewport>()
                    {
                        v.scroll_to(&r, None)
                    }
                });
                break;
            }
            n += 1;
        }
    }

    pub fn page(&self) -> Option<Rc<Page>> {
        self.pages.borrow().get(self.current.get()?.id).cloned()
    }

    pub fn open(self: &Rc<Self>, id: &str) {
        let Some(t) = tools::find(id) else { return };
        let old = self.pages.borrow().get(t.id).cloned();
        let p = old.unwrap_or_else(|| {
            let p = Page::new(self, t);
            self.orient(&p);
            self.stack.add_named(&p.root, Some(t.id));
            self.pages.borrow_mut().insert(t.id, p.clone());
            p
        });
        self.current.set(Some(t));
        self.stack.set_visible_child(&p.root);
        self.title.set_title(t.name);
        self.star
            .set_active(self.settings.borrow().favourites.iter().any(|f| f == t.id));
        self.settle();
        self.select();
        p.focus();
    }

    /// Shows or hides the list of tools. In a wide window this is remembered.
    fn toggle_sidebar(&self) {
        let on = !self.split.shows_sidebar();
        self.show_sidebar(on);
        if !self.split.is_collapsed() {
            self.change(|s| s.sidebar = on)
        }
    }

    fn show_sidebar(&self, on: bool) {
        // Typing must not go on in a list that can't be seen.
        let inside = self
            .split
            .sidebar()
            .zip(gtk::prelude::RootExt::focus(&self.window))
            .is_some_and(|(s, f)| f.is_ancestor(&s));
        self.split.set_show_sidebar(on);
        if !on {
            self.search.set_text("");
            if let Some(p) = self.page().filter(|_| inside) {
                p.focus()
            }
        }
    }

    /// Puts the list away again if it was only opened to choose a tool.
    fn settle(&self) {
        if self.split.is_collapsed() || !self.settings.borrow().sidebar {
            self.show_sidebar(false)
        }
    }

    pub fn sidebar_shown(&self) -> bool {
        self.split.shows_sidebar()
    }

    pub fn show(&self, token: Option<String>) {
        if let Some(t) = token {
            self.window.set_startup_id(&t)
        }
        self.touch();
        self.window.present();
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
        if self.settings.borrow().clear_on_hide {
            self.clear_later()
        }
    }

    fn toggle(&self, token: Option<String>) {
        if self.window.is_visible() && self.window.is_active() {
            if self.tray.get() == Some(true) {
                self.hide()
            } else {
                self.window.minimize()
            }
        } else {
            self.show(token)
        }
    }

    fn clear_later(&self) {
        let _ = self.tx.try_send(Msg::Clear);
    }

    /// Throws away every page, with its text, results and undo history.
    pub fn clear(self: &Rc<Self>) {
        self.offer.replace(None);
        self.banner.set_revealed(false);
        for (_, p) in self.pages.borrow_mut().drain() {
            self.stack.remove(&p.root)
        }
        if let Some(t) = self.current.get() {
            let side = self.split.shows_sidebar();
            self.open(t.id);
            self.split.set_show_sidebar(side);
        }
        self.touch();
    }

    pub fn touch(&self) {
        self.used.set(Instant::now())
    }

    pub fn toast(&self, t: &str) {
        let x = adw::Toast::builder()
            .title(t)
            .use_markup(false)
            .timeout(2)
            .build();
        self.toasts.add_toast(x);
    }

    pub fn copy(&self, t: &str, secret: bool) {
        let hidden = secret || self.settings.borrow().private_copy;
        self.toast(clipboard::text(&self.window.clipboard(), t, hidden).message())
    }

    pub fn copy_image(&self, t: &gdk::Texture, secret: bool) {
        let hidden = secret || self.settings.borrow().private_copy;
        self.toast(clipboard::image(&self.window.clipboard(), t, hidden).message())
    }

    /// Copies selected text if it needs a marker, and says whether it did.
    /// Everything else is left to GTK.
    fn copy_selected(&self, t: &str, secret: bool) -> bool {
        let hidden = secret || self.settings.borrow().private_copy;
        if hidden {
            self.copy(t, true)
        }
        hidden
    }

    /// Offers a fitting tool for what was copied elsewhere. Only runs when the window gains focus.
    fn look_at_clipboard(self: &Rc<Self>) {
        let c = self.window.clipboard();
        if !self.settings.borrow().detect_clipboard || c.is_local() {
            return;
        }
        if !c.formats().contains_type(glib::Type::STRING)
            && !c.formats().contain_mime_type("text/plain;charset=utf-8")
        {
            return;
        }
        let u = self.clone();
        glib::spawn_future_local(async move {
            if clipboard::is_marked(&c).await {
                return;
            }
            let Ok(Some(t)) = c.read_text_future().await else {
                return;
            };
            // Remembered as a number only, to avoid offering the same text twice.
            let h = {
                use std::hash::*;
                let mut h = DefaultHasher::new();
                t.hash(&mut h);
                h.finish()
            };
            if u.seen.replace(h) == h {
                return;
            }
            match detect::detect(&t).and_then(tools::find) {
                Some(tool) => {
                    u.banner
                        .set_title(&format!("The clipboard fits {}", tool.name));
                    u.banner.set_button_label(Some("Paste there"));
                    u.offer.replace(Some((tool, t.into())));
                    u.banner.set_revealed(true);
                }
                None => {
                    u.offer.replace(None);
                    u.banner.set_revealed(false);
                }
            }
        });
    }

    /// Whether a tool is being offered for what was copied elsewhere.
    pub fn offering(&self) -> bool {
        self.offer.borrow().is_some()
    }

    /// Which languages to look for in text on the screen. They come with the
    /// packages of Tesseract, so only what is installed can be chosen.
    fn languages(self: &Rc<Self>) -> adw::ExpanderRow {
        let row = adw::ExpanderRow::builder().title("Languages").build();
        let installed = reader::languages();
        let chosen = self.settings.borrow().text_languages.clone();
        let on = |l: &String| match chosen.is_empty() {
            true => reader::USUAL.split('+').any(|u| u == l),
            false => chosen.contains(l),
        };
        if installed.is_empty() {
            row.set_subtitle(reader::MISSING);
            row.set_enable_expansion(false);
            return row;
        }
        let switches: Rc<Vec<(String, adw::SwitchRow)>> = Rc::new(
            installed
                .iter()
                .map(|l| {
                    let r = adw::SwitchRow::builder().title(reader::name(l));
                    (l.clone(), r.active(on(l)).build())
                })
                .collect(),
        );
        let used = |all: &[(String, adw::SwitchRow)]| -> Vec<String> {
            let on = all.iter().filter(|s| s.1.is_active());
            on.map(|s| s.0.clone()).collect()
        };
        let tell = |row: &adw::ExpanderRow, used: &[String]| {
            let names: Vec<_> = used.iter().map(|l| reader::name(l)).collect();
            row.set_subtitle(&names.join(", "))
        };
        tell(&row, &used(&switches));
        for (_, r) in switches.iter() {
            row.add_row(r);
            let (u, all) = (Rc::downgrade(self), Rc::downgrade(&switches));
            let row = row.downgrade();
            r.connect_active_notify(move |r| {
                let (Some(u), Some(all), Some(row)) = (u.upgrade(), all.upgrade(), row.upgrade())
                else {
                    return;
                };
                let now = used(&all);
                if now.is_empty() {
                    // Without any there would be nothing to look for.
                    return r.set_active(true);
                }
                tell(&row, &now);
                u.change(|s| s.text_languages = now);
            });
        }
        if !installed.iter().any(|l| l == "nep") {
            row.add_row(
                &adw::ActionRow::builder()
                    .title("Nepali")
                    .subtitle("Not installed. The package is tesseract-langpack-nep on Fedora, and tesseract-ocr-nep on Ubuntu and Debian")
                    .build(),
            );
        }
        // Keeps the list of switches for as long as the row.
        row.connect_destroy(move |_| {
            let _ = &switches;
        });
        row
    }

    pub fn preferences(self: &Rc<Self>) {
        let s = self.settings.borrow().clone();
        let d = adw::PreferencesDialog::new();
        let page = adw::PreferencesPage::new();
        let switch = |t: &str, sub: &str, on: bool, f: OnChange<bool>| {
            let r = adw::SwitchRow::builder()
                .title(t)
                .subtitle(sub)
                .active(on)
                .build();
            let w = Rc::downgrade(self);
            r.connect_active_notify(move |r| {
                if let Some(u) = w.upgrade() {
                    f(&u, r.is_active())
                }
            });
            r
        };
        let combo = |t: &str, sub: &str, items: &[&str], at: u32, f: OnChange<u32>| {
            let r = adw::ComboRow::builder()
                .title(t)
                .subtitle(sub)
                .model(&gtk::StringList::new(items))
                .selected(at)
                .build();
            let w = Rc::downgrade(self);
            r.connect_selected_notify(move |r| {
                if let Some(u) = w.upgrade() {
                    f(&u, r.selected())
                }
            });
            r
        };
        let g = adw::PreferencesGroup::builder().title("Window").build();
        g.add(&combo(
            "Theme",
            "Light and Dark replace the colors of a personal GTK theme",
            &["Follow system", "Light", "Dark"],
            match s.theme.as_str() {
                "light" => 1,
                "dark" => 2,
                _ => 0,
            },
            Box::new(|u, n| {
                u.change(|s| s.theme = ["system", "light", "dark"][n.min(2) as usize].into());
                u.theme()
            }),
        ));
        g.add(&switch(
            "Wrap long lines",
            "",
            s.wrap,
            Box::new(|u, on| {
                u.change(|s| s.wrap = on);
                u.pages.borrow().values().for_each(|p| p.wrap(on))
            }),
        ));
        g.add(&switch(
            "Keep running in the tray",
            "Closing the window hides it. Quit from the tray icon or with Ctrl+Q",
            s.close_to_tray,
            Box::new(|u, on| u.change(|s| s.close_to_tray = on)),
        ));
        g.add(&switch(
            "Start at login",
            "Starts hidden in the tray",
            settings::autostart(),
            Box::new(|u, on| {
                if let Err(e) = settings::set_autostart(on) {
                    u.toast(&format!("Couldn't change this: {e}"))
                }
            }),
        ));
        g.add(&switch(
            "Shortcut from anywhere",
            "Shows or hides the window. Your desktop asks which keys to use",
            s.global_shortcut,
            Box::new(|u, on| {
                u.change(|s| s.global_shortcut = on);
                u.bind_shortcuts(on.then_some(shortcut::TOGGLE))
            }),
        ));
        page.add(&g);
        let g = adw::PreferencesGroup::builder()
            .title("Color picker")
            .description("Copies the color of any point on the screen. Start it with a shortcut, from the tray icon, or with “santool color”.")
            .build();
        let names: Vec<_> = FORMATS.iter().map(|f| f.1).collect();
        let at = FORMATS.iter().position(|f| f.0 == s.color_format);
        g.add(&combo(
            "Copy as",
            "",
            &names,
            at.unwrap_or(0) as u32,
            Box::new(|u, n| {
                if let Some(f) = FORMATS.get(n as usize) {
                    u.change(|s| s.color_format = f.0.into())
                }
            }),
        ));
        g.add(&switch(
            "Show the color while picking",
            "On KDE Plasma. A separate program reads the screen while you pick, and keeps no picture. Off uses the desktop's own picker",
            s.color_preview,
            Box::new(|u, on| u.change(|s| s.color_preview = on)),
        ));
        g.add(&switch(
            "Show every format afterwards",
            "Opens a small window with the color",
            s.color_details,
            Box::new(|u, on| u.change(|s| s.color_details = on)),
        ));
        g.add(&switch(
            "Shortcut to pick a color",
            "Works while Santool is in the tray. Your desktop asks which keys to use",
            s.color_shortcut,
            Box::new(|u, on| {
                u.change(|s| s.color_shortcut = on);
                u.bind_shortcuts(on.then_some(shortcut::PICK))
            }),
        ));
        page.add(&g);
        let g = adw::PreferencesGroup::builder()
            .title("Text from the screen")
            .description("Draw a box on the screen, and the text in it is copied. Works on KDE Plasma. Start it with a shortcut, from the tray icon, or with “santool extract”.")
            .build();
        g.add(&self.languages());
        g.add(&switch(
            "Shortcut to copy text",
            "Works while Santool is in the tray. Your desktop asks which keys to use",
            s.text_shortcut,
            Box::new(|u, on| {
                u.change(|s| s.text_shortcut = on);
                u.bind_shortcuts(on.then_some(shortcut::EXTRACT))
            }),
        ));
        page.add(&g);
        let g = adw::PreferencesGroup::builder()
            .title("Privacy")
            .description("Santool can't reach any network, and never saves what you enter.")
            .build();
        g.add(&switch(
            "Suggest a tool for copied text",
            "Looks at the clipboard when the window gains focus",
            s.detect_clipboard,
            Box::new(|u, on| {
                u.change(|s| s.detect_clipboard = on);
                if !on {
                    u.offer.replace(None);
                    u.banner.set_revealed(false)
                }
            }),
        ));
        g.add(&switch(
            "Mark all copies as secret",
            if clipboard::can_mark(&WidgetExt::display(&self.window)) {
                "Clipboard histories that know the marker, such as KDE's, leave them out. What you copy from the Password and JWT tools is always marked"
            } else {
                "This desktop has no way to mark copies, so a clipboard history can keep them, passwords and tokens too"
            },
            s.private_copy,
            Box::new(|u, on| u.change(|s| s.private_copy = on)),
        ));
        g.add(&switch(
            "Clear everything when hidden",
            "",
            s.clear_on_hide,
            Box::new(|u, on| u.change(|s| s.clear_on_hide = on)),
        ));
        const MIN: [u32; 5] = [0, 5, 15, 30, 60];
        g.add(&combo(
            "Clear when not used",
            "",
            &[
                "Never",
                "After 5 minutes",
                "After 15 minutes",
                "After 30 minutes",
                "After 1 hour",
            ],
            MIN.iter().position(|m| *m == s.clear_after).unwrap_or(0) as u32,
            Box::new(|u, n| u.change(|s| s.clear_after = MIN[n.min(4) as usize])),
        ));
        page.add(&g);
        d.add(&page);
        d.present(Some(&self.window));
    }

    fn keys(&self) {
        let d = adw::PreferencesDialog::builder()
            .title("Keyboard shortcuts")
            .build();
        let g = adw::PreferencesGroup::new();
        for (t, k) in [
            ("Search tools", "Ctrl+K"),
            ("Show or hide the tools", "F9 or Ctrl+B"),
            ("Copy result", "Ctrl+Shift+C"),
            ("Clear everything", "Ctrl+Shift+Delete"),
            ("Preferences", "Ctrl+,"),
            ("Close window", "Ctrl+W"),
            ("Quit", "Ctrl+Q"),
        ] {
            let r = adw::ActionRow::builder().title(t).build();
            r.add_suffix(
                &gtk::Label::builder()
                    .label(k)
                    .css_classes(["value", "dim-label"])
                    .build(),
            );
            g.add(&r);
        }
        let p = adw::PreferencesPage::new();
        p.add(&g);
        d.add(&p);
        d.present(Some(&self.window));
    }
}

fn about(w: &impl IsA<gtk::Widget>) {
    adw::AboutDialog::builder()
        .application_name(APP_NAME)
        .application_icon(APP_ID)
        .version(crate::VERSION)
        .comments("Developer tools that stay on this computer. The system blocks this app from every network.")
        .build()
        .present(Some(w));
}

fn texture(p: crate::picture::Pixels) -> gdk::Texture {
    gdk::MemoryTexture::new(
        p.width as i32,
        p.height as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(p.rgba),
        p.width as usize * 4,
    )
    .upcast()
}
