//! Styling, and keeping it right next to a personal GTK theme.
use crate::APP_ID;
use gtk::{gdk, gio, glib};

/// Text sizes of a document, in percent.
pub const ZOOM: [u32; 12] = [70, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400];

/// Above `~/.config/gtk-4.0/gtk.css`, which normally has the last word.
const ABOVE_PERSONAL: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;

/// What personal themes change, and what "Light" and "Dark" set back.
const COLOURS: &[&str] = &[
    "accent",
    "accent-bg",
    "accent-fg",
    "destructive",
    "destructive-bg",
    "destructive-fg",
    "error",
    "error-bg",
    "error-fg",
    "success",
    "success-bg",
    "success-fg",
    "warning",
    "warning-bg",
    "warning-fg",
    "window-bg",
    "window-fg",
    "view-bg",
    "view-fg",
    "headerbar-bg",
    "headerbar-fg",
    "headerbar-border",
    "headerbar-backdrop",
    "headerbar-shade",
    "sidebar-bg",
    "sidebar-fg",
    "sidebar-backdrop",
    "sidebar-border",
    "sidebar-shade",
    "secondary-sidebar-bg",
    "secondary-sidebar-fg",
    "secondary-sidebar-backdrop",
    "secondary-sidebar-border",
    "secondary-sidebar-shade",
    "card-bg",
    "card-fg",
    "card-shade",
    "dialog-bg",
    "dialog-fg",
    "popover-bg",
    "popover-fg",
    "popover-shade",
    "thumbnail-bg",
    "thumbnail-fg",
    "shade",
];

thread_local! {
    static OWN_COLOURS: gtk::CssProvider = gtk::CssProvider::new();
}

fn has_variables() -> bool {
    gtk::minor_version() >= 16
}

/// Must run once, after GTK has started.
pub fn load() {
    if let Ok(r) = gio::Resource::from_data(&glib::Bytes::from_static(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/app.gresource"
    )))) {
        gio::resources_register(&r);
    }
    gtk::Window::set_default_icon_name(APP_ID);
    let Some(d) = gdk::Display::default() else {
        return;
    };
    gtk::IconTheme::for_display(&d).add_resource_path("/local/Santool/icons");
    let add = |p: &gtk::CssProvider, at| gtk::style_context_add_provider_for_display(&d, p, at);
    let file = |name: &str| {
        let p = gtk::CssProvider::new();
        p.load_from_resource(&format!("/local/Santool/{name}"));
        p
    };
    let text = |css: &str| {
        let p = gtk::CssProvider::new();
        p.load_from_string(css);
        p
    };
    const APP: u32 = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
    if !has_variables() {
        // Newer versions work this out from the background colour.
        add(&text("@define-color accent_color #1b8ac4;"), APP);
    }
    add(&file("style.css"), APP);
    if has_variables() {
        add(&file("modern.css"), APP + 1);
    }
    let zoom: String = ZOOM
        .iter()
        .map(|z| format!(".zoom-{z} {{ font-size: {z}%; }}\n"))
        .collect();
    add(&text(&zoom), APP);
    add(&file("window-buttons.css"), ABOVE_PERSONAL);
    OWN_COLOURS.with(|p| add(p, ABOVE_PERSONAL));
}

/// "Follow system" keeps the colours of a personal theme. "Light" and "Dark"
/// replace them: a dark theme's window with light text fields can't be read.
pub fn theme(name: &str) {
    let scheme = match name {
        "light" => adw::ColorScheme::ForceLight,
        "dark" => adw::ColorScheme::ForceDark,
        _ => adw::ColorScheme::Default,
    };
    adw::StyleManager::default().set_color_scheme(scheme);
    let mut css = String::new();
    if scheme != adw::ColorScheme::Default && has_variables() {
        css += ":root {\n";
        for c in COLOURS {
            css += &format!("--{c}-color: @{}_color;\n", c.replace('-', "_"));
        }
        css += "}\n";
    }
    OWN_COLOURS.with(|p| p.load_from_string(&css));
}
