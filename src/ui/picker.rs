//! Picks a color from anywhere on the screen: `santool color`.
//!
//! This is a process of its own, which ends once the color is copied. On KDE
//! Plasma another small program, `santool-color`, shows the color under the
//! pointer and hands over the one that is clicked. That is the only part of
//! Santool that reads the screen. Everywhere else, and if the preview is
//! switched off, the desktop does the picking. The block on the network covers
//! every one of these processes.
use super::clipboard::{self, Copied};
use super::{parts, portal};
use crate::clip;
use crate::color::{self, Color, FORMATS};
use crate::settings::Settings;
use crate::tool::Swatch;
use crate::{APP_ID, APP_NAME};
use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

/// How long menus and windows take to fade away. The preview shows the screen
/// as it is when it starts, and they would stay in the way.
const FADING: Duration = Duration::from_millis(400);

pub const PICKER_ID: &str = "local.Santool.Color";

const USAGE: &str = "Pick a color from anywhere on the screen, and copy it.

Usage: santool color [OPTIONS]

  --format FORMAT   How to write it, instead of the way chosen in Preferences
  --details         Show the color in every format afterwards
  --print           Only print it, without copying
  --delay MS        Wait first, such as for a menu to close

Formats: ";

struct Options {
    format: String,
    details: bool,
    print: bool,
    preview: bool,
    delay: Duration,
}

fn options(args: &[String], s: &Settings) -> Result<Options, String> {
    let mut o = Options {
        format: s.color_format.clone(),
        details: s.color_details,
        print: false,
        preview: s.color_preview,
        delay: Duration::ZERO,
    };
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let (name, value) = a
            .split_once('=')
            .map_or((&a[..], None), |(n, v)| (n, Some(v)));
        match name {
            "--print" => o.print = true,
            "--details" => o.details = true,
            "--format" => {
                let v = value.or_else(|| args.next().map(String::as_str));
                let v = v.ok_or("--format needs a value.")?.to_lowercase();
                if !FORMATS.iter().any(|f| f.0 == v) {
                    return Err(format!("--format must be one of: {}", formats()));
                }
                o.format = v;
            }
            "--delay" => {
                let v = value.or_else(|| args.next().map(String::as_str));
                let v = v.and_then(|v| v.parse().ok()).filter(|v| *v <= 60_000);
                let v = v.ok_or("--delay needs milliseconds, up to 60000.")?;
                o.delay = Duration::from_millis(v);
            }
            _ => return Err(format!("Unknown option {a}. Try: santool color --help")),
        }
    }
    Ok(o)
}

fn formats() -> String {
    let ids: Vec<_> = FORMATS.iter().map(|f| f.0).collect();
    ids.join(", ")
}

pub fn run(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}{}", formats());
        return ExitCode::SUCCESS;
    }
    let settings = Settings::load();
    let o = match options(args, &settings) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    super::prepare();
    std::thread::sleep(o.delay);
    // GTK isn't started yet: it takes longer than everything else together,
    // and is only needed to show a window.
    let c = match glib::MainContext::default().block_on(choose(o.preview, &o.format)) {
        Ok(Some(c)) => c,
        // Changing your mind is no failure worth a message.
        Ok(None) => return ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            if !o.print {
                portal::notify("No color was picked", &e, None);
            }
            return ExitCode::FAILURE;
        }
    };
    let text = color::write(&c, &o.format);
    if o.print {
        println!("{text}");
        return ExitCode::SUCCESS;
    }
    // Copying this way can't keep the color out of the clipboard history.
    let copied = !settings.private_copy && portal::copy_without_window(&text);
    if copied && !o.details {
        portal::notify(&text, "Copied", Some(c.bytes()));
        return ExitCode::SUCCESS;
    }
    window(c, o.format, copied, settings)
}

/// Lets the user click on a color. None if they changed their mind.
async fn choose(preview: bool, format: &str) -> Result<Option<Color>, String> {
    if preview && let Some(answer) = with_preview(format).await {
        return Ok(answer);
    }
    portal::pick_color().await
}

/// The same with a preview beside the pointer. None if that can't be done here.
async fn with_preview(format: &str) -> Option<Option<Color>> {
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let p = gio::Subprocess::newv(&[previewer()?.as_os_str(), format.as_ref()], flags).ok()?;
    let (said, _) = p.communicate_utf8_future(None).await.ok()?;
    match p.has_exited().then(|| p.exit_status())? {
        0 => color::read(&said?).map(|c| Some(c.0)),
        1 => Some(None),
        _ => None,
    }
}

/// Installed out of the way, as it is no command for people to run. Its desktop
/// file names this place.
fn previewer() -> Option<std::path::PathBuf> {
    let program = program();
    let folder = program.parent()?;
    ["../libexec/santool-color", "santool-color"]
        .iter()
        .find_map(|p| folder.join(p).canonicalize().ok())
}

/// Shows the color in every format. Most desktops only let a program copy
/// something in answer to a key or a click in its window, so this is also the
/// way to do that. They refuse anything else without a word, so the window
/// never claims to have copied something before that.
fn window(c: Color, format: String, copied: bool, settings: Settings) -> ExitCode {
    glib::set_application_name(APP_NAME);
    let app = adw::Application::builder()
        .application_id(PICKER_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        super::style(&settings.theme);
        Details::show(app, c, format.clone(), copied, settings.private_copy);
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}

struct Details {
    app: adw::Application,
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    toast: RefCell<Option<adw::Toast>>,
    body: gtk::Box,
    format: String,
    /// Whether to keep copies out of the clipboard history.
    private: bool,
    color: Cell<Color>,
}

impl Details {
    fn show(app: &adw::Application, c: Color, format: String, copied: bool, private: bool) {
        let again = parts::icon_button("st-pick-symbolic", "Pick another color");
        let head = adw::HeaderBar::new();
        head.pack_start(&again);
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_start(12)
            .margin_end(12)
            .margin_top(6)
            .margin_bottom(12)
            .build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(
            &gtk::ScrolledWindow::builder()
                .child(&body)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .build(),
        ));
        let all = adw::ToolbarView::new();
        all.add_top_bar(&head);
        all.set_content(Some(&toasts));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Color picker")
            .icon_name(APP_ID)
            .default_width(400)
            .default_height(640)
            .width_request(300)
            .height_request(240)
            .content(&all)
            .build();
        let d = Rc::new(Details {
            app: app.clone(),
            window,
            toasts,
            toast: Default::default(),
            body,
            format,
            private,
            color: Cell::new(c),
        });
        // Before anything else sees the key: a message on show would take it.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = d.window.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| match w.upgrade() {
            Some(w) if key == gtk::gdk::Key::Escape => {
                w.close();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        d.window.add_controller(keys);
        let u = d.clone();
        again.connect_clicked(move |_| u.pick());
        let u = d.clone();
        d.window.connect_close_request(move |_| u.leave());
        d.fill(copied);
        d.window.present();
        if copied {
            d.toast(&format!("Copied {}", color::write(&c, &d.format)));
        }
    }

    fn fill(self: &Rc<Self>, copied: bool) {
        let c = self.color.get();
        while let Some(w) = self.body.first_child() {
            self.body.remove(&w);
        }
        let copy = |d: &Rc<Self>| {
            let w = Rc::downgrade(d);
            move |t: &str| {
                if let Some(d) = w.upgrade() {
                    d.copy(t)
                }
            }
        };
        let s = Swatch {
            color: c.bytes(),
            ink: c.ink().bytes(),
            title: if copied { "" } else { "Press Enter to copy" }.into(),
            value: color::write(&c, &self.format),
        };
        let tile = parts::tile(&s, &s.value, copy(self));
        tile.set_height_request(96);
        self.body.append(&tile);
        let rows = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["rows", "pane"])
            .overflow(gtk::Overflow::Hidden)
            .build();
        for (_, label, f) in FORMATS.iter().filter(|f| !f.0.starts_with("hex-")) {
            rows.append(&parts::value_row(label, &f(&c), copy(self)));
        }
        self.body.append(&rows);
        if self.private {
            // Selected text would be copied by GTK, which can't mark it.
            let copy = copy(self);
            let keep = move |t: &str| {
                copy(t);
                true
            };
            clipboard::guard(&self.body, &(Rc::new(keep) as _));
        }
        self.window.set_focus_visible(!copied);
        tile.grab_focus();
    }

    fn toast(&self, t: &str) {
        let new = adw::Toast::builder()
            .title(t)
            .use_markup(false)
            .timeout(2)
            .build();
        // Only the newest one is worth reading.
        if let Some(old) = self.toast.replace(Some(new.clone())) {
            old.dismiss()
        }
        self.toasts.add_toast(new);
    }

    fn copy(self: &Rc<Self>, t: &str) {
        if !self.private && portal::copy_without_window(t) {
            return self.toast(&format!("Copied {t}"));
        }
        match clipboard::text(&self.window.clipboard(), t, self.private) {
            Copied::Plain => self.toast(&format!("Copied {t}")),
            // The full message doesn't fit in this window.
            Copied::Marked => self.toast("Copied, marked as secret"),
            other => self.toast(other.message()),
        }
    }

    fn pick(self: &Rc<Self>) {
        let d = self.clone();
        // Out of the way, since the color may be behind it.
        d.window.set_visible(false);
        glib::spawn_future_local(async move {
            let _open = d.app.hold();
            glib::timeout_future(FADING).await;
            let preview = Settings::load().color_preview;
            let got = choose(preview, &d.format).await;
            d.window.present();
            match got {
                Ok(Some(c)) => {
                    d.color.set(c);
                    let text = color::write(&c, &d.format);
                    let copied = !d.private && portal::copy_without_window(&text);
                    d.fill(copied);
                    if copied {
                        d.toast(&format!("Copied {text}"));
                    }
                }
                Ok(None) => {}
                Err(e) => d.toast(&e),
            }
        });
    }

    /// Without a clipboard manager, what was copied is gone once this process
    /// ends. So it waits, out of sight, until something else is copied.
    fn leave(&self) -> glib::Propagation {
        let c = self.window.clipboard();
        // GTK doesn't count a marked copy as its own.
        let ours = move || c.is_local() || clip::is_held();
        if !ours() || (!self.private && portal::keeps_clipboard()) {
            return glib::Propagation::Proceed;
        }
        self.window.set_visible(false);
        let app = self.app.clone();
        glib::timeout_add_local(Duration::from_millis(500), move || {
            if ours() {
                return glib::ControlFlow::Continue;
            }
            app.quit();
            glib::ControlFlow::Break
        });
        glib::Propagation::Stop
    }
}

/// Starts the picker as its own process, for a shortcut or a menu.
pub fn start(token: Option<String>, from_menu: bool) -> Result<(), glib::Error> {
    let l = gio::SubprocessLauncher::new(gio::SubprocessFlags::NONE);
    if let Some(t) = token {
        l.setenv("XDG_ACTIVATION_TOKEN", t, true);
    }
    let delay = if from_menu { FADING } else { Duration::ZERO };
    let delay = delay.as_millis().to_string();
    let program = program();
    let args = ["color", "--delay", &delay].map(std::ffi::OsStr::new);
    let all: Vec<_> = [program.as_os_str()].into_iter().chain(args).collect();
    let p = l.spawn(&all)?;
    glib::spawn_future_local(async move {
        let _ = p.wait_future().await;
    });
    Ok(())
}

/// Picks a color for a tool. None if the user changed their mind.
pub async fn pick_for_tool() -> Result<Option<String>, String> {
    let args = ["color", "--print", "--format", "hex"].map(std::ffi::OsStr::new);
    let program = program();
    let all: Vec<_> = [program.as_os_str()].into_iter().chain(args).collect();
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE;
    let said = |s: Option<glib::GString>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let p = gio::Subprocess::newv(&all, flags).map_err(|e| e.to_string())?;
    let (out, err) = p
        .communicate_utf8_future(None)
        .await
        .map_err(|e| e.to_string())?;
    match (said(out), said(err)) {
        (Some(c), _) if p.is_successful() => Ok(Some(c)),
        (_, Some(e)) => Err(e),
        _ => Ok(None),
    }
}

/// This very program, or the installed one if it was replaced by an update.
fn program() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .filter(|p| p.exists())
        .unwrap_or_else(|| "santool".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_options() {
        let s = Settings::default();
        let go = |a: &[&str]| {
            let a: Vec<String> = a.iter().map(|a| a.to_string()).collect();
            options(&a, &s).map(|o| (o.format, o.details, o.print))
        };
        assert_eq!(go(&[]), Ok(("hex".into(), false, false)));
        assert_eq!(go(&["--format", "RGB"]), Ok(("rgb".into(), false, false)));
        assert_eq!(
            go(&["--format=oklch", "--print", "--details"]),
            Ok(("oklch".into(), true, true))
        );
        for bad in [
            &["--format"][..],
            &["--delay"],
            &["--delay", "soon"],
            &["--delay=-1"],
            &["--format", "no"],
            &["--no"],
            &["red"],
        ] {
            assert!(go(bad).is_err(), "{bad:?}");
        }
    }
}
