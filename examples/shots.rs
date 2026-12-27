//! Development aid: drives the real window and saves pictures of it.
//! Usage: shots FOLDER   (run it inside a nested desktop, see packaging/shots.sh)
use adw::prelude::*;
use gtk::{gio, glib};
use santool::ui::App;
use std::time::Duration;

fn shot(w: &impl IsA<gtk::Widget>, f: String) {
    let p = gtk::WidgetPaintable::new(Some(w));
    let s = gtk::Snapshot::new();
    p.snapshot(&s, w.width() as f64, w.height() as f64);
    let (Some(n), Some(r)) = (s.to_node(), w.native().and_then(|n| n.renderer())) else {
        return eprintln!("nothing to save for {f}");
    };
    r.render_texture(n, None).save_to_png(&f).unwrap();
    println!("{f}");
}

fn main() {
    santool::isolation::lock().unwrap();
    santool::ui::prepare();
    let dir = std::env::args().nth(1).unwrap();
    let app = adw::Application::builder()
        .application_id("local.Santool.Shots")
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let ui = App::new(&app);
    let u = ui.clone();
    app.connect_activate(move |_| u.window.present());
    let a = app.clone();
    glib::spawn_future_local(async move {
        let nap = |ms| glib::timeout_future(Duration::from_millis(ms));
        nap(1200).await;
        let md = "# Release notes\n\nSome **bold**, *italic* and `code`, with a [link](https://example.com).\n\n- first\n  - nested\n- [x] done\n- [ ] to do\n\n> Quoted text\n\n```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n\n| Tool | Offline |\n|------|---------|\n| JSON | yes |\n| JWT | yes |\n";
        for (id, a, b) in [
            ("json", "{\"name\":\"Santool\",\"offline\":true,\"tools\":[1,2.50,null]}", ""),
            ("json", "{\"name\": }", ""),
            ("markdown", md, ""),
            ("jwt", "eyJ0eXAiOiJKV1QiLA0KICJhbGciOiJIUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ.dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk", ""),
            ("qr", "https://example.com", ""),
            ("diff", "alpha\nbeta\ngamma", "alpha\nBETA\ngamma\ndelta"),
            ("timestamp", "1700000000", ""),
            ("password", "", ""),
            ("hash", "abc", ""),
            ("nepali-date", "", ""),
            ("land-area", "5-3-2-1", ""),
            ("color-convert", "#1b8ac4", ""),
            ("contrast", "#1b8ac4", "white"),
            ("palette", "#1b8ac4", ""),
        ].into_iter().enumerate().map(|(n, x)| { let _ = n; x }) {
            ui.open(id);
            let p = ui.page().unwrap();
            if !a.is_empty() { p.set_text(0, a) }
            if !b.is_empty() { p.set_text(1, b) }
            nap(900).await;
            let n = std::fs::read_dir(&dir).unwrap().count();
            shot(&ui.window, format!("{dir}/{n:02}-{id}.png"));
        }
        let mark = |s: &str| format!("{dir}/{s}.png");
        let sunset = image::RgbImage::from_fn(480, 320, |x, y| {
            let (dx, dy) = (x as f32 - 330.0, y as f32 - 150.0);
            image::Rgb(match y {
                _ if dx.hypot(dy) < 46.0 => [255, 214, 102],
                0..110 => [38, 70, 126],
                110..200 => [231, 111, 81],
                200..240 => [244, 162, 97],
                _ => [24, 40, 62],
            })
        });
        let picture =
            std::env::temp_dir().join(format!("santool-shots-{}.png", std::process::id()));
        sunset.save(&picture).unwrap();
        ui.open("image-palette");
        ui.page()
            .unwrap()
            .set_file(0, gio::File::for_path(&picture));
        nap(900).await;
        shot(&ui.window, mark("image-palette"));
        std::fs::remove_file(&picture).unwrap();
        ui.open("markdown");
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
        nap(700).await;
        shot(&ui.window, mark("dark"));
        ui.window.set_default_size(560, 700);
        nap(900).await;
        shot(&ui.window, mark("narrow"));
        ui.window.set_default_size(1120, 740);
        nap(700).await;
        // The list of tools: hidden until asked for, and never in the way when narrow.
        let press = |name: &str| a.activate_action(name, None);
        let side = |want: bool, when: &str| {
            assert_eq!(ui.sidebar_shown(), want, "the list of tools, {when}")
        };
        side(true, "at the start");
        press("sidebar");
        nap(700).await;
        side(false, "after hiding it");
        shot(&ui.window, mark("sidebar-hidden"));
        ui.window.set_default_size(560, 700);
        nap(700).await;
        side(false, "hidden, then narrow");
        ui.window.set_default_size(1120, 740);
        nap(700).await;
        side(false, "hidden, then wide again");
        press("search");
        nap(500).await;
        side(true, "while searching");
        ui.open("jwt");
        nap(500).await;
        side(false, "after choosing a tool");
        press("sidebar");
        nap(500).await;
        side(true, "after showing it");
        ui.window.set_default_size(560, 700);
        nap(700).await;
        side(false, "narrow");
        press("sidebar");
        nap(700).await;
        side(true, "opened while narrow");
        shot(&ui.window, mark("sidebar-narrow"));
        ui.open("markdown");
        nap(500).await;
        side(false, "narrow, after choosing a tool");
        ui.window.set_default_size(1120, 740);
        nap(700).await;
        side(true, "shown, then wide again");
        println!("the list of tools behaves");
        ui.preferences();
        nap(900).await;
        shot(&ui.window, mark("preferences"));
        // Everything entered must be gone after clearing.
        ui.clear();
        nap(300).await;
        ui.open("json");
        assert!(
            ui.page().unwrap().is_blank(),
            "clearing left something behind"
        );
        println!("cleared");
        for t in santool::tools::all() {
            ui.open(t.id);
            nap(60).await;
        }
        println!("opened every tool");
        a.quit();
    });
    app.run_with_args::<&str>(&[]);
}
