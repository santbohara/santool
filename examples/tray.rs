//! Development check: closing hides to the tray, and the tray brings the window back.
use adw::prelude::*;
use gtk::{gio, glib};
use std::time::Duration;

fn main() {
    santool::isolation::lock().unwrap();
    santool::ui::prepare();
    let app = adw::Application::builder()
        .application_id("local.Santool.Tray")
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let ui = santool::ui::App::new(&app);
    ui.start_services();
    let u = ui.clone();
    app.connect_activate(move |_| u.window.present());
    let a = app.clone();
    glib::spawn_future_local(async move {
        let wait = async |what: &str, visible: bool| {
            for _ in 0..80 {
                if ui.window.is_visible() == visible {
                    return println!("ok: {what}");
                }
                glib::timeout_future(Duration::from_millis(100)).await;
            }
            println!("FAILED: {what}");
            std::process::exit(1);
        };
        wait("window opens", true).await;
        glib::timeout_future(Duration::from_millis(1500)).await;
        ui.window.close();
        wait("closing hides the window", false).await;
        println!("click");
        wait("the tray icon brings it back", true).await;
        println!("done");
        a.quit();
    });
    app.run_with_args::<&str>(&[]);
}
