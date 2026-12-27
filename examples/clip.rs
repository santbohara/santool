//! Development aid: copies from the real window and looks at what KDE's
//! clipboard history makes of it. Run it with packaging/cliptest.sh, which
//! gives it a private desktop, and never in your own.
use adw::prelude::*;
use gtk::{gio, glib};
use santool::clip::{MARK, Marked, x11};
use santool::ui::App;
use std::cell::Cell;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

const JWT: &str = "eyJ0eXAiOiJKV1QiLA0KICJhbGciOiJIUzI1NiJ9.eyJpc3MiOiJqb2UifQ.dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

async fn nap(ms: u64) {
    glib::timeout_future(Duration::from_millis(ms)).await
}

/// What a program prints, given some text to read.
async fn run(args: &[&str], input: Option<&str>) -> String {
    let args: Vec<_> = args.iter().map(OsStr::new).collect();
    let mut flags = gio::SubprocessFlags::STDOUT_PIPE;
    if input.is_some() {
        flags = gio::SubprocessFlags::STDIN_PIPE;
    }
    let p = gio::Subprocess::newv(&args, flags).unwrap();
    let out = p.communicate_utf8_future(input.map(String::from)).await;
    out.unwrap().0.unwrap_or_default().into()
}

/// What another program gets when it pastes.
async fn paste(kind: &str) -> String {
    run(&["timeout", "5", "wl-paste", "-n", "-t", kind], None).await
}

/// Presses keys the way a keyboard does. The desktop only lets a window copy
/// something in answer to that. KWin has a protocol for such tests.
struct Keys(UnixStream);

impl Keys {
    fn new() -> Self {
        let socket = Path::new(&std::env::var_os("XDG_RUNTIME_DIR").unwrap())
            .join(std::env::var_os("WAYLAND_DISPLAY").unwrap());
        let mut k = Keys(UnixStream::connect(socket).unwrap());
        k.send(1, 1, &[2], &[]);
        k.send(1, 0, &[3], &[]);
        loop {
            let mut head = [0; 8];
            k.0.read_exact(&mut head).unwrap();
            let word = |b: &[u8]| u32::from_ne_bytes(b[..4].try_into().unwrap());
            let mut body = vec![0; (word(&head[4..]) >> 16) as usize - 8];
            k.0.read_exact(&mut body).unwrap();
            assert_ne!(word(&head), 3, "this KWin has no input for tests");
            const NAME: &str = "org_kde_kwin_fake_input";
            if word(&head) == 2 && body[8..].starts_with(NAME.as_bytes()) {
                // Bind it, and say who we are.
                k.send(2, 0, &[word(&body)], &[NAME]);
                k.0.write_all(&[4u32, 4].map(u32::to_ne_bytes).concat())
                    .unwrap();
                k.send(4, 0, &[], &["clip", "test"]);
                return k;
            }
        }
    }

    fn send(&mut self, object: u32, code: u32, numbers: &[u32], texts: &[&str]) {
        let mut b: Vec<u8> = numbers.iter().flat_map(|n| n.to_ne_bytes()).collect();
        for t in texts {
            b.extend((t.len() as u32 + 1).to_ne_bytes());
            b.extend(t.as_bytes());
            b.resize((b.len() + 1).next_multiple_of(4), 0);
        }
        // The version and number of a new object follow its name.
        let more = if (object, code) == (2, 0) { 8 } else { 0 };
        let size = (b.len() as u32 + 8 + more) << 16 | code;
        let head = [object, size].map(u32::to_ne_bytes).concat();
        self.0.write_all(&[head, b].concat()).unwrap();
    }

    /// Holds Ctrl, and Shift if asked to, and presses one key.
    async fn ctrl(&mut self, shift: bool, key: u32) {
        let held = [Some(29), shift.then_some(42), Some(key)];
        let held: Vec<u32> = held.into_iter().flatten().collect();
        for k in &held {
            self.send(4, 10, &[*k, 1], &[]);
        }
        nap(60).await;
        for k in held.iter().rev() {
            self.send(4, 10, &[*k, 0], &[]);
        }
        nap(300).await
    }
}
const A: u32 = 30;
const C: u32 = 46;
const V: u32 = 47;

async fn history() -> Vec<String> {
    let bus = gio::bus_get_future(gio::BusType::Session).await.unwrap();
    let got = bus
        .call_future(
            Some("org.kde.klipper"),
            "/klipper",
            "org.kde.klipper.klipper",
            "getClipboardHistoryMenu",
            None,
            None,
            gio::DBusCallFlags::NONE,
            3000,
        )
        .await;
    got.ok()
        .and_then(|v| v.child_value(0).get())
        .unwrap_or_default()
}

async fn wait_for(text: &str) -> bool {
    for _ in 0..50 {
        if history().await.iter().any(|h| h == text) {
            return true;
        }
        nap(100).await
    }
    false
}

/// Whether anything the private desktop has written to disk contains the text.
fn on_disk(dir: &Path, text: &str) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().any(|f| {
        let (p, kind) = (f.path(), f.file_type().unwrap());
        if kind.is_dir() {
            return on_disk(&p, text);
        }
        kind.is_file()
            && std::fs::read(&p).is_ok_and(|b| b.windows(text.len()).any(|w| w == text.as_bytes()))
    })
}

fn all(w: &gtk::Widget, found: &mut Vec<gtk::Widget>) {
    found.push(w.clone());
    let mut c = w.first_child();
    while let Some(x) = c {
        all(&x, found);
        c = x.next_sibling()
    }
}

/// The text box that takes the input, or the one that shows the result.
fn text_box(ui: &App, input: bool) -> gtk::TextView {
    let mut found = vec![];
    all(ui.page().unwrap().root.upcast_ref(), &mut found);
    let mut views = found
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::TextView>().ok());
    views
        .find(|v| v.is_editable() == input && v.is_mapped())
        .unwrap()
}

fn text(v: &gtk::TextView) -> String {
    let b = v.buffer();
    b.text(&b.start_iter(), &b.end_iter(), true).into()
}

/// Has another program copy a token, with or without the marker. In the
/// background only a clipboard tool can do that on Wayland, but on X11 anyone.
/// (KWin would hand a Wayland copy on to X11 too, but only after the window looked.)
async fn copy_elsewhere(backend: &str, marked: bool) -> gio::Subprocess {
    let me = std::env::current_exe().unwrap();
    let mut args: Vec<&OsStr> = vec![];
    if backend == "x11" {
        args.extend([me.as_os_str(), "copy".as_ref()]);
    } else {
        args.extend(["wl-copy", "--foreground"].map(OsStr::new));
    }
    if marked {
        args.push("--sensitive".as_ref())
    }
    args.push(JWT.as_ref());
    gio::Subprocess::newv(&args, gio::SubprocessFlags::NONE).unwrap()
}

/// The other program on X11. It ends when it is told to.
fn other(args: &[String]) {
    let t = args.last().unwrap();
    if args[0] == "--sensitive" {
        x11::copy(&std::env::var("DISPLAY").unwrap(), Marked::text(t)).unwrap();
        return std::thread::sleep(Duration::from_secs(20));
    }
    gtk::init().unwrap();
    gtk::gdk::Display::default()
        .unwrap()
        .clipboard()
        .set_text(t);
    glib::MainLoop::new(None, false).run();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "copy") {
        return other(&args[2..]);
    }
    let private = std::env::var_os("SANTOOL_CLIPTEST").expect("run packaging/cliptest.sh instead");
    santool::isolation::lock().unwrap();
    santool::ui::prepare();
    let app = adw::Application::builder()
        .application_id("local.Santool.Clip")
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let ui = App::new(&app);
    let u = ui.clone();
    app.connect_activate(move |_| u.window.present());
    let (a, failed) = (app.clone(), Rc::new(Cell::new(false)));
    let bad = failed.clone();
    glib::spawn_future_local(async move {
        let check = |ok: bool, what: &str| {
            println!("{}: {what}", if ok { "ok" } else { "FAILED" });
            if !ok {
                bad.set(true)
            }
        };
        let private = Path::new(&private);
        let backend = std::env::var("GDK_BACKEND").unwrap_or_default();
        let plain = |n: u32| format!("plain-{backend}-{n}");
        // The desktop takes a while to start. An ordinary copy that is kept
        // shows that the history works, so that a missing one means something.
        for _ in 0..150 {
            if !history().await.is_empty() {
                break;
            }
            nap(100).await
        }
        nap(500).await;
        ui.copy(&plain(1), false);
        let kept = wait_for(&plain(1)).await;
        check(kept, "an ordinary copy is kept");
        if !kept {
            // Without a working history the rest would prove nothing.
            return a.quit();
        }

        // Every way to copy a password from the window.
        let mut keys = Keys::new();
        // The desktop came up after the window and took the focus.
        ui.window.set_visible(false);
        nap(200).await;
        ui.window.present();
        nap(700).await;
        check(ui.window.is_active(), "the window has the keyboard");
        for (n, way) in [(2, "Ctrl+Shift+C"), (3, "a selection and Ctrl+C")] {
            ui.open("password");
            nap(500).await;
            let view = text_box(&ui, false);
            let secret = if n == 2 {
                keys.ctrl(true, C).await;
                text(&view)
            } else {
                view.grab_focus();
                let b = view.buffer();
                let (s, e) = (b.start_iter(), b.iter_at_offset(12));
                b.select_range(&s, &e);
                keys.ctrl(false, C).await;
                b.text(&s, &e, true).into()
            };
            nap(300).await;
            let types = run(&["wl-paste", "-l"], None).await;
            check(
                types.lines().any(|t| t == MARK),
                &format!("{way}: the marker is offered"),
            );
            check(
                paste(MARK).await == "secret",
                &format!("{way}: the marker's content arrives"),
            );
            for t in ["text/plain;charset=utf-8", "text/plain"] {
                check(
                    !secret.is_empty() && paste(t).await == secret,
                    &format!("{way}: pastes elsewhere as {t}"),
                );
            }
            ui.open("hash");
            let input = text_box(&ui, true);
            input.buffer().set_text("");
            input.grab_focus();
            nap(300).await;
            keys.ctrl(false, V).await;
            let got = text(&input);
            check(got == secret, &format!("{way}: pastes in this window"));
            if got != secret {
                eprintln!("got {} bytes, not {}", got.len(), secret.len());
            }
            // Once a later copy is in the history, this one was dealt with.
            input.buffer().set_text(&plain(n));
            keys.ctrl(false, A).await;
            keys.ctrl(false, C).await;
            check(wait_for(&plain(n)).await, "a later ordinary copy is kept");
            check(
                !history().await.iter().any(|h| h.contains(&secret)),
                &format!("{way}: not in the history"),
            );
            check(
                !on_disk(private, &secret),
                &format!("{way}: in no file of the desktop"),
            );
        }
        check(
            on_disk(private, &plain(1)),
            "ordinary copies are in its files",
        );

        // A long text goes in many pieces, and so does its end.
        let long: String = (0..60_000).map(|n| format!("{n} line\n")).collect();
        ui.copy(&long, true);
        check(paste("text/plain").await == long, "a long secret arrives");
        check(paste(MARK).await == "secret", "a long secret is marked");

        // What others copy: a fitting tool is offered, but not for a secret.
        for marked in [true, false] {
            ui.window.set_visible(false);
            let other = copy_elsewhere(&backend, marked).await;
            nap(700).await;
            ui.window.present();
            nap(900).await;
            let what = if marked { "a secret" } else { "a token" };
            if backend == "x11" {
                let seen = x11::is_marked(&std::env::var("DISPLAY").unwrap());
                check(
                    seen.is_ok_and(|s| s == marked),
                    &format!("{what} copied elsewhere is recognised"),
                );
            }
            check(
                ui.offering() != marked,
                &format!("a tool is offered for {what} copied elsewhere: {}", !marked),
            );
            other.force_exit();
        }
        a.quit();
    });
    app.run_with_args::<&str>(&[]);
    if failed.get() {
        std::process::exit(1)
    }
}
