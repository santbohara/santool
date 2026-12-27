//! Starting Santool's other processes: the color picker, the text extractor and
//! the program that reads the screen for both.
use gtk::{gio, glib};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::Duration;

/// How long menus and windows take to fade away. The screen is shown as it is at
/// the start, and they would stay in the way.
pub const FADING: Duration = Duration::from_millis(400);

/// This very program, or the installed one if it was replaced by an update.
pub fn program() -> PathBuf {
    std::env::current_exe()
        .ok()
        .filter(|p| p.exists())
        .unwrap_or_else(|| "santool".into())
}

/// Starts `santool COMMAND` as its own process, for a shortcut or a menu.
pub fn start(command: &str, token: Option<String>, from_menu: bool) -> Result<(), glib::Error> {
    let l = gio::SubprocessLauncher::new(gio::SubprocessFlags::NONE);
    if let Some(t) = token {
        l.setenv("XDG_ACTIVATION_TOKEN", t, true);
    }
    let delay = if from_menu { FADING } else { Duration::ZERO };
    let delay = delay.as_millis().to_string();
    let program = program();
    let args = [command, "--delay", &delay].map(OsStr::new);
    let all: Vec<_> = [program.as_os_str()].into_iter().chain(args).collect();
    let p = l.spawn(&all)?;
    glib::spawn_future_local(async move {
        let _ = p.wait_future().await;
    });
    Ok(())
}

/// Reads the value of `--delay`.
pub fn delay(v: Option<&str>) -> Result<Duration, String> {
    v.and_then(|v| v.parse().ok())
        .filter(|v| *v <= 60_000)
        .map(Duration::from_millis)
        .ok_or("--delay needs milliseconds, up to 60000.".into())
}

/// Runs the program that reads the screen. Gives its exit code and what it
/// said, or None if it couldn't run.
pub async fn on_screen(what: &str, option: &str) -> Option<(i32, String)> {
    let program = screen_program()?;
    let all = [program.as_os_str(), what.as_ref(), option.as_ref()];
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let p = gio::Subprocess::newv(&all, flags).ok()?;
    let (said, _) = p.communicate_utf8_future(None).await.ok()?;
    let code = p.has_exited().then(|| p.exit_status())?;
    let said = said.map(|s| s.trim_end().to_string());
    Some((code, said.unwrap_or_default()))
}

/// Installed out of the way, as it is no command for people to run. Its desktop
/// file names this place.
fn screen_program() -> Option<PathBuf> {
    let program = program();
    let folder = program.parent()?;
    ["../libexec/santool-screen", "santool-screen"]
        .iter()
        .find_map(|p| folder.join(p).canonicalize().ok())
}
