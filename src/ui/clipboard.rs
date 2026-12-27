//! Copying from a window, and keeping it out of clipboard histories.
use super::portal;
use crate::clip::{MARK, Marked, is_held, wayland, x11};
use gtk::{gdk, gio, glib, prelude::*};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// What became of a copy.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Copied {
    Plain,
    /// The marker went with it, so a history that knows it leaves the copy out.
    Marked,
    /// It should have been marked, but this desktop has no way to do that.
    Unmarked,
    Failed,
}

impl Copied {
    /// What to tell the user. Nothing is promised that the desktop can't keep.
    pub fn message(self) -> &'static str {
        match self {
            Copied::Plain => "Copied",
            Copied::Marked => "Copied, marked to stay out of clipboard history",
            Copied::Unmarked => "Copied, but a clipboard history can keep it",
            Copied::Failed => "Couldn't copy",
        }
    }
}

/// Copies text, with the marker of password managers if it is to stay `hidden`.
pub fn text(c: &gdk::Clipboard, t: &str, hidden: bool) -> Copied {
    put(c, &t.to_value(), hidden.then(|| Marked::text(t)))
}

pub fn image(c: &gdk::Clipboard, t: &gdk::Texture, hidden: bool) -> Copied {
    let marked = hidden.then(|| Marked::png(&t.save_to_png_bytes()));
    put(c, &t.to_value(), marked)
}

fn put(c: &gdk::Clipboard, value: &glib::Value, marked: Option<Marked>) -> Copied {
    let hidden = marked.is_some();
    if marked.is_some_and(|m| copy_marked(&c.display(), m)) {
        return Copied::Marked;
    }
    let mut p = gdk::ContentProvider::for_value(value);
    if hidden {
        // GTK delivers only the name of the marker. That promises nothing, but
        // costs nothing either, should a history go by the name alone.
        let mark = gdk::ContentProvider::for_bytes(MARK, &glib::Bytes::from_static(b"secret"));
        p = gdk::ContentProvider::new_union(&[p, mark]);
    }
    match (c.set_content(Some(&p)), hidden) {
        (Err(_), _) => Copied::Failed,
        (Ok(()), true) => Copied::Unmarked,
        (Ok(()), false) => Copied::Plain,
    }
}

/// Copies text from a program that has no window, right away. Most desktops
/// ignore that, but for the two ways that clipboard managers use: KDE's own
/// clipboard, and the protocol that also carries the marker.
pub fn without_window(t: &str, hidden: bool) -> Copied {
    if !hidden {
        return match portal::copy_without_window(t) {
            true => Copied::Plain,
            false => Copied::Failed,
        };
    }
    let Some(name) = std::env::var_os("WAYLAND_DISPLAY") else {
        return Copied::Failed;
    };
    match wayland::copy(&runtime().join(name), Marked::text(t)) {
        Ok(()) => Copied::Marked,
        Err(_) => Copied::Failed,
    }
}

/// A marked copy is gone once this process ends, so it stays until something
/// else is copied.
pub fn wait_until_replaced() {
    while is_held() {
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn runtime() -> PathBuf {
    let run = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    run.unwrap_or_default()
}

/// How the window reaches the desktop.
enum Desktop {
    Wayland(PathBuf),
    X11(String),
}

fn desktop(d: &gdk::Display) -> Option<Desktop> {
    let name = d.name();
    match d.type_().name() {
        "GdkWaylandDisplay" => Some(Desktop::Wayland(runtime().join(name))),
        "GdkX11Display" => Some(Desktop::X11(name.into())),
        _ => None,
    }
}

fn copy_marked(d: &gdk::Display, m: Marked) -> bool {
    match desktop(d) {
        Some(Desktop::Wayland(socket)) => wayland::copy(&socket, m).is_ok(),
        Some(Desktop::X11(name)) => x11::copy(&name, m).is_ok(),
        None => false,
    }
}

/// Whether copies can be marked on this desktop.
pub fn can_mark(d: &gdk::Display) -> bool {
    match desktop(d) {
        Some(Desktop::Wayland(socket)) => wayland::works(&socket),
        Some(Desktop::X11(_)) => true,
        None => false,
    }
}

/// Whether what another program copied is marked as secret. If that can't be
/// found out, it is taken to be.
pub async fn is_marked(c: &gdk::Clipboard) -> bool {
    if c.formats().contain_mime_type(MARK) {
        return true;
    }
    // On X11, GTK leaves out every type without a slash in its name.
    let Some(Desktop::X11(name)) = desktop(&c.display()) else {
        return false;
    };
    let found = gio::spawn_blocking(move || x11::is_marked(&name)).await;
    !matches!(found, Ok(Ok(false)))
}

/// Takes care of selected text that is copied with Ctrl+C or from the menu, in
/// everything within `w`. GTK would copy it without a marker. `keep` gets the
/// text, and says whether it dealt with it.
pub fn guard(w: &impl IsA<gtk::Widget>, keep: &Rc<dyn Fn(&str) -> bool>) {
    let w = w.upcast_ref::<gtk::Widget>();
    let names: &[&'static str] = if w.is::<gtk::TextView>() || w.is::<gtk::Text>() {
        &["copy-clipboard", "cut-clipboard"]
    } else if w.is::<gtk::Label>() {
        &["copy-clipboard"]
    } else {
        &[]
    };
    for &name in names {
        let keep = keep.clone();
        w.connect_local(name, false, move |v| {
            let w = v[0].get::<gtk::Widget>().ok()?;
            if selected(&w).is_some_and(|t| !t.is_empty() && keep(&t)) {
                w.stop_signal_emission_by_name(name);
                if name == "cut-clipboard" {
                    delete_selected(&w)
                }
            }
            None
        });
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        guard(&c, keep);
        child = c.next_sibling();
    }
}

fn selected(w: &gtk::Widget) -> Option<glib::GString> {
    if let Some(v) = w.downcast_ref::<gtk::TextView>() {
        let (s, e) = v.buffer().selection_bounds()?;
        return Some(v.buffer().text(&s, &e, true));
    }
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        let (s, e) = l.selection_bounds()?;
        let (s, e) = (s.min(e) as usize, s.max(e) as usize);
        return Some(
            l.text()
                .chars()
                .skip(s)
                .take(e - s)
                .collect::<String>()
                .into(),
        );
    }
    // GTK refuses to copy a password that is shown as dots, and still does.
    let t = w.downcast_ref::<gtk::Text>()?;
    let (s, e) = t.selection_bounds().filter(|_| t.property("visibility"))?;
    Some(t.chars(s, e))
}

fn delete_selected(w: &gtk::Widget) {
    if let Some(v) = w.downcast_ref::<gtk::TextView>() {
        v.buffer().delete_selection(true, v.is_editable());
    } else if let Some(t) = w.downcast_ref::<gtk::Text>()
        && t.is_editable()
    {
        t.delete_selection()
    }
}
