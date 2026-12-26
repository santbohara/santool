//! Development aid: opens Markdown files in the reader, drives it, and saves
//! pictures of it. Usage: viewer FOLDER FILE   (run it as packaging/shots.sh does)
use adw::prelude::*;
use gtk::{gio, glib};
use santool::settings::Settings;
use santool::ui::viewer::{self, Viewer};
use std::time::Duration;

fn shot(w: &impl IsA<gtk::Widget>, f: String) {
    let p = gtk::WidgetPaintable::new(Some(w));
    let s = gtk::Snapshot::new();
    p.snapshot(&s, w.width() as f64, w.height() as f64);
    let (Some(n), Some(r)) = (s.to_node(), w.native().and_then(|n| n.renderer())) else {
        return eprintln!("nothing to save for {f}");
    };
    r.render_texture(n, None).save_to_png(&f).unwrap();
}

fn main() {
    santool::isolation::lock().unwrap();
    santool::ui::prepare();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (dir, file) = (a[0].clone(), gio::File::for_path(&a[1]));
    let app = adw::Application::builder()
        .application_id("local.Santool.Viewer.Shots")
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    app.connect_activate(|_| {});
    santool::ui::style(&Settings::load().theme);
    viewer::open(&app, &file);
    let b = app.clone();
    glib::spawn_future_local(async move {
        let nap = |ms| glib::timeout_future(Duration::from_millis(ms));
        let v = Viewer::latest().unwrap();
        let act =
            |v: &Viewer, name: &str| WidgetExt::activate_action(&v.window, name, None).unwrap();
        nap(1500).await;
        shot(&v.window, format!("{dir}/1-top.png"));
        for width in [600, 1000] {
            v.window.set_default_size(width, 820);
            nap(700).await;
            assert!(!v.outline_shown(), "the headings opened by themselves");
        }
        v.click("#images");
        nap(400).await;
        shot(&v.window, format!("{dir}/2-heading.png"));
        v.find_text("one");
        nap(500).await;
        act(&v, "win.outline");
        nap(500).await;
        shot(&v.window, format!("{dir}/3-find.png"));
        act(&v, "win.zoom-in");
        act(&v, "win.zoom-in");
        nap(500).await;
        shot(&v.window, format!("{dir}/4-zoom.png"));
        act(&v, "window.toggle-maximized");
        nap(700).await;
        println!("maximized: {}", v.window.is_maximized());
        shot(&v.window, format!("{dir}/5-maximized.png"));
        act(&v, "window.toggle-maximized");
        v.click("other.md");
        nap(500).await;
        println!("followed to: {}", v.window.title().unwrap());
        act(&v, "win.back");
        nap(500).await;
        println!("back at: {}", v.window.title().unwrap());
        for link in [
            "https://example.com/a?b=1&c=2",
            "javascript:alert(1)",
            "file:///usr/bin/ls",
        ] {
            v.click(link);
            nap(150).await;
        }
        b.quit();
    });
    app.run_with_args::<&str>(&[]);
}
