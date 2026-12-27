//! What the desktop does for this program: opening things in other programs,
//! picking a color, copying and telling the user something without a window.
//!
//! Programs started from here would inherit the block on the network, so a
//! browser wouldn't work. The desktop's portal starts them instead.
use crate::color::Color;
use gtk::{gio, glib, prelude::*};
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::path::Path;

async fn ask(
    w: &impl IsA<gtk::Widget>,
    method: &str,
    what: glib::Variant,
    file: Option<&Path>,
    choose: bool,
) -> Result<(), glib::Error> {
    let fds = gio::UnixFDList::new();
    if let Some(p) = file {
        let failed = |e: std::io::Error| glib::Error::new(gio::IOErrorEnum::Failed, &e.to_string());
        fds.append(OwnedFd::from(std::fs::File::open(p).map_err(failed)?))?;
    }
    let mut options = HashMap::new();
    if choose {
        options.insert("ask", true.to_variant());
    }
    // Lets the other program's window come to the front. Before GLib 2.82 this
    // could only be asked for a program known by name, and the portal picks it.
    if glib::check_version(2, 82, 0).is_none() {
        let context = w.display().app_launch_context();
        if let Some(t) = context.startup_notify_id(gio::AppInfo::NONE, &[]) {
            options.insert("activation_token", t.to_variant());
        }
    }
    gio::bus_get_future(gio::BusType::Session)
        .await?
        .call_with_unix_fd_list_future(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.OpenURI",
            method,
            Some(&glib::Variant::tuple_from_iter([
                "".to_variant(),
                what,
                options.to_variant(),
            ])),
            None,
            gio::DBusCallFlags::NONE,
            -1,
            Some(&fds),
        )
        .await
        .map(drop)
}

/// Whether an address in a document may be passed on.
pub fn may_open(address: &str) -> bool {
    let kinds = ["http", "https", "mailto"];
    address
        .split_once(':')
        .is_some_and(|(s, _)| kinds.iter().any(|k| s.eq_ignore_ascii_case(k)))
}

pub async fn open_address(w: &impl IsA<gtk::Widget>, to: &str) -> Result<(), glib::Error> {
    ask(w, "OpenURI", to.to_variant(), None, false).await
}

/// Lets the user pick the program.
pub async fn open_with(w: &impl IsA<gtk::Widget>, f: &Path) -> Result<(), glib::Error> {
    let first = glib::variant::Handle(0).to_variant();
    ask(w, "OpenFile", first, Some(f), true).await
}

/// Shows a file in the file manager. The file itself isn't opened.
pub async fn show_in_folder(w: &impl IsA<gtk::Widget>, f: &Path) -> Result<(), glib::Error> {
    let first = glib::variant::Handle(0).to_variant();
    ask(w, "OpenDirectory", first, Some(f), false).await
}

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
const NO_PICKER: &str = "This desktop has no color picker that other programs can use";

/// Lets the user click on any point of the screen. None if they cancelled.
pub async fn pick_color() -> Result<Option<Color>, String> {
    let said = |e: glib::Error| match e.kind::<gio::DBusError>() {
        Some(
            gio::DBusError::ServiceUnknown
            | gio::DBusError::UnknownMethod
            | gio::DBusError::UnknownInterface
            | gio::DBusError::UnknownObject,
        ) => NO_PICKER.to_string(),
        _ => format!("The desktop's color picker failed: {}", e.message()),
    };
    let bus = gio::bus_get_future(gio::BusType::Session)
        .await
        .map_err(said)?;
    // The answer arrives as a signal, so listen before asking.
    let token = format!("santool{}", std::process::id());
    let me = bus.unique_name().unwrap_or_default();
    let me = me.trim_start_matches(':').replace('.', "_");
    let path = format!("/org/freedesktop/portal/desktop/request/{me}/{token}");
    let (tx, rx) = async_channel::unbounded();
    let _listening = bus.subscribe_to_signal(
        Some(PORTAL),
        Some(REQUEST),
        Some("Response"),
        Some(&path),
        None,
        gio::DBusSignalFlags::NONE,
        move |s| {
            let _ = tx.try_send(s.parameters.clone());
        },
    );
    let options = HashMap::from([("handle_token", token.to_variant())]);
    bus.call_future(
        Some(PORTAL),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
        "PickColor",
        Some(&("", options).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        -1,
    )
    .await
    .map_err(said)?;
    let answer = rx.recv().await.map_err(|e| e.to_string())?;
    let (code, results) = answer
        .get::<(u32, HashMap<String, glib::Variant>)>()
        .ok_or(NO_PICKER)?;
    match (code, results.get("color").and_then(|c| c.get())) {
        (0, Some((r, g, b))) => {
            // The desktop calculates with fractions, but a pixel has whole steps.
            let [r, g, b, _] = Color::new(r, g, b).bytes();
            Ok(Some(Color::from_bytes([r, g, b])))
        }
        _ => Ok(None),
    }
}

fn call(
    name: &str,
    path: &str,
    interface: &str,
    method: &str,
    what: Option<&glib::Variant>,
) -> Result<glib::Variant, glib::Error> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?.call_sync(
        Some(name),
        path,
        interface,
        method,
        what,
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        1500,
        gio::Cancellable::NONE,
    )
}

fn klipper(method: &str, what: Option<&glib::Variant>) -> Result<glib::Variant, glib::Error> {
    let i = "org.kde.klipper.klipper";
    call("org.kde.klipper", "/klipper", i, method, what)
}

/// Whether what was copied stays after the program it came from has ended.
pub fn keeps_clipboard() -> bool {
    klipper("getClipboardContents", None).is_ok()
}

/// Copies text through KDE's clipboard, the only one that takes it from a
/// program that has no window. False if that didn't work.
pub fn copy_without_window(text: &str) -> bool {
    klipper("setClipboardContents", Some(&(text,).to_variant())).is_ok()
        && klipper("getClipboardContents", None)
            .is_ok_and(|v| v.get::<(String,)>().is_some_and(|v| v.0 == text))
}

/// Shows a short message of the desktop, with a piece of color if there is one.
/// `from` is the desktop file of the sender. The message isn't kept anywhere.
pub fn notify(from: &str, title: &str, text: &str, color: Option<[u8; 4]>) {
    // Desktops take this part for a kind of HTML.
    let text = glib::markup_escape_text(text);
    let mut hints = HashMap::from([
        ("desktop-entry", from.to_variant()),
        ("transient", true.to_variant()),
    ]);
    if let Some([r, g, b, _]) = color {
        const SIDE: i32 = 64;
        let edge = |i: i32| i == 0 || i == SIDE - 1;
        // A grey line around it, or white would vanish on a white message.
        let pixels: Vec<u8> = (0..SIDE * SIDE)
            .flat_map(|i| match edge(i % SIDE) || edge(i / SIDE) {
                true => [128, 128, 128],
                false => [r, g, b],
            })
            .collect();
        let picture = (SIDE, SIDE, SIDE * 3, false, 8, 3, pixels);
        hints.insert("image-data", picture.to_variant());
    }
    let what = (
        crate::APP_NAME,
        0u32,
        crate::APP_ID,
        title,
        text.as_str(),
        Vec::<String>::new(),
        hints,
        2500,
    );
    let i = "org.freedesktop.Notifications";
    let path = "/org/freedesktop/Notifications";
    // Not being able to tell is no reason to fail: the copy is made.
    let _ = call(i, path, i, "Notify", Some(&what.to_variant()));
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_passes_on_ordinary_addresses() {
        for a in ["https://a.b/c", "HTTP://a.b", "mailto:a@b.c"] {
            assert!(super::may_open(a), "{a}");
        }
        for a in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ssh://a",
            "smb://a/b",
            "a.b",
            "",
        ] {
            assert!(!super::may_open(a), "{a}");
        }
    }
}
