//! Asks the desktop to open things in other programs.
//!
//! Programs started from here would inherit the block on the network, so a
//! browser wouldn't work. The desktop's portal starts them instead.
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
