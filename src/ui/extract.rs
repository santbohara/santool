//! Copies the text in a part of the screen: `santool extract`.
//!
//! This is a process of its own, which ends once the text is copied. The screen
//! is read by `santool-screen`, which hands over only the text in the box that
//! was drawn. The block on the network covers both.
use super::clipboard::{self, Copied};
use super::{launch, portal};
use crate::screen::reader;
use crate::settings::Settings;
use gtk::glib;
use std::process::ExitCode;
use std::time::Duration;

pub const EXTRACT_ID: &str = "local.Santool.Extract";

const NOT_HERE: &str = "Reading text from the screen only works on KDE Plasma so far";
const NOTHING: &str = "There was no text in that part of the screen";

const USAGE: &str = "Copy the text in a part of the screen. Draw a box around it with the mouse.

Usage: santool extract [OPTIONS]

  --language CODES  Languages to look for, such as eng+nep, instead of those
                    chosen in Preferences
  --print           Only print it, without copying
  --delay MS        Wait first, such as for a menu to close

Installed languages: ";

struct Options {
    languages: String,
    print: bool,
    delay: Duration,
}

fn options(args: &[String], s: &Settings) -> Result<Options, String> {
    let mut o = Options {
        languages: match s.text_languages.is_empty() {
            true => reader::USUAL.into(),
            false => s.text_languages.join("+"),
        },
        print: false,
        delay: Duration::ZERO,
    };
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let (name, value) = a
            .split_once('=')
            .map_or((&a[..], None), |(n, v)| (n, Some(v)));
        match name {
            "--print" => o.print = true,
            "--language" => {
                let v = value.or_else(|| args.next().map(String::as_str));
                let v = v.ok_or("--language needs a value.")?;
                let installed = reader::languages();
                if let Some(l) = v.split('+').find(|l| !installed.iter().any(|i| i == l)) {
                    return Err(format!(
                        "There is no language “{l}” here. Installed: {}",
                        installed_or_none()
                    ));
                }
                o.languages = v.into();
            }
            "--delay" => {
                let v = value.or_else(|| args.next().map(String::as_str));
                o.delay = launch::delay(v)?;
            }
            _ => return Err(format!("Unknown option {a}. Try: santool extract --help")),
        }
    }
    Ok(o)
}

fn installed_or_none() -> String {
    match reader::languages() {
        l if l.is_empty() => format!("none. {}", reader::MISSING),
        l => l.join(", "),
    }
}

pub fn run(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}{}", installed_or_none());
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
    let failed = |why: &str| {
        eprintln!("{why}");
        if !o.print {
            portal::notify(EXTRACT_ID, "No text was copied", why, None);
        }
        ExitCode::FAILURE
    };
    let read = launch::on_screen("text", &o.languages);
    let text = match glib::MainContext::default().block_on(read) {
        Some((0, t)) if t.trim().is_empty() => return failed(NOTHING),
        Some((0, t)) => t,
        // Changing your mind is no failure worth a message.
        Some((1, _)) => return ExitCode::FAILURE,
        Some((4, why)) => return failed(&why),
        _ => return failed(NOT_HERE),
    };
    if o.print {
        println!("{text}");
        return ExitCode::SUCCESS;
    }
    let mut copied = clipboard::without_window(&text, settings.private_copy);
    if copied == Copied::Failed && !settings.private_copy {
        copied = clipboard::without_window(&text, true);
    }
    match copied {
        Copied::Failed => return failed("The desktop didn't take it"),
        // What was read isn't shown either.
        Copied::Marked => portal::notify(EXTRACT_ID, "Text copied", "Marked as secret", None),
        _ => portal::notify(EXTRACT_ID, "Text copied", &beginning(&text), None),
    }
    clipboard::wait_until_replaced();
    ExitCode::SUCCESS
}

/// Enough of the text to see whether it was read well.
fn beginning(text: &str) -> String {
    const LONGEST: usize = 160;
    let lines: Vec<_> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let short: String = lines[..lines.len().min(4)].join("\n");
    match short.char_indices().nth(LONGEST) {
        Some((at, _)) => format!("{}…", short[..at].trim_end()),
        None if lines.len() > 4 => format!("{short}\n…"),
        None => short,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_beginning() {
        assert_eq!(beginning("a\n\nb"), "a\nb");
        assert_eq!(beginning("1\n2\n3\n4\n5"), "1\n2\n3\n4\n…");
        let long = beginning(&"नेपाल ".repeat(60));
        assert!(long.ends_with('…') && long.chars().count() <= 161);
    }

    #[test]
    fn reads_options() {
        let mut s = Settings::default();
        let go = |s: &Settings, a: &[&str]| {
            let a: Vec<_> = a.iter().map(|a| a.to_string()).collect();
            options(&a, s)
        };
        assert_eq!(go(&s, &[]).unwrap().languages, "eng+nep");
        s.text_languages = vec!["nep".into()];
        let o = go(&s, &["--print", "--delay=300"]).unwrap();
        assert_eq!((&o.languages[..], o.print), ("nep", true));
        assert_eq!(o.delay, Duration::from_millis(300));
        for bad in [
            &["--delay"][..],
            &["--delay", "x"],
            &["--language", "../x"],
            &["--language"],
            &["file"],
        ] {
            assert!(go(&s, bad).is_err(), "{bad:?}");
        }
    }
}
