//! Reads the screen, to pick a color or to copy text from it.
//!
//! This is the only program of Santool that does so. It is kept apart from the
//! window, the tools and the Markdown viewer. All that ever leaves it is one
//! color, or the text in one box. `santool color` and `santool extract` start it.
//!
//! KDE Plasma up to 6.5 also insists on that: it lets a program read the screen
//! only if a desktop file with the program's path asks for it. Later versions
//! let every program do it.
use santool::isolation;
use santool::screen::{self, reader};
use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::process::ExitCode;

/// It can't be done on this desktop.
const NOT_HERE: u8 = 3;
/// Something has to be installed first. What that is was printed.
const MISSING: u8 = 4;

fn main() -> ExitCode {
    if let Err(e) = isolation::lock() {
        eprintln!("Santool won't start. {e}");
        return ExitCode::FAILURE;
    }
    // Pressing the shortcut twice would show the screen on top of the screen.
    let Some(_only) = only_one() else {
        return ExitCode::FAILURE;
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = args.get(1).map_or("", String::as_str);
    let found = match args.first().map(String::as_str) {
        Some("color") => screen::pick(option).map(|c| c.map(|c| c.hex())),
        Some("text") => {
            // Before the user takes the trouble of drawing a box.
            let reader = match reader::Reader::new(option) {
                Ok(r) => r,
                Err(e) => {
                    println!("{e}");
                    return ExitCode::from(MISSING);
                }
            };
            screen::select().map(|s| s.map(|(s, scale)| reader.read(&s, scale)))
        }
        _ => Err(
            "This is a part of Santool, started by “santool color” and “santool extract”.".into(),
        ),
    };
    match found {
        Ok(Some(text)) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(NOT_HERE)
        }
    }
}

/// None if this is already running. Not being able to tell is no reason to stop.
fn only_one() -> Option<Option<File>> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let Some(f) = folder.and_then(|f| File::create(f.join("santool-screen.lock")).ok()) else {
        return Some(None);
    };
    match f.try_lock() {
        Err(TryLockError::WouldBlock) => None,
        _ => Some(Some(f)),
    }
}
