//! Shows the color under the pointer, and prints the one that is clicked.
//!
//! This is the only program of Santool that reads the screen. It is kept apart
//! from the window, the tools and the Markdown viewer, which never do. All that
//! ever leaves it is one color. `santool color` starts it.
//!
//! KDE Plasma up to 6.5 also insists on that: it lets a program read the screen
//! only if a desktop file with the program's path asks for it. Later versions
//! let every program do it.
use santool::{isolation, preview};
use std::process::ExitCode;

/// Tells `santool color` to use the desktop's own picker instead.
const NOT_HERE: u8 = 3;

fn main() -> ExitCode {
    if let Err(e) = isolation::lock() {
        eprintln!("Santool won't start. {e}");
        return ExitCode::FAILURE;
    }
    let format = std::env::args().nth(1).unwrap_or_default();
    match preview::pick(&format) {
        Ok(Some(c)) => {
            println!("{}", c.hex());
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(NOT_HERE)
        }
    }
}
