use santool::{cli, isolation, tools, ui};
use std::process::ExitCode;

fn main() -> ExitCode {
    // Before anything else, and before any thread starts. Never run unprotected.
    if let Err(e) = isolation::lock() {
        eprintln!("Santool won't start. {e}");
        return ExitCode::FAILURE;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => ui::run(ui::Start::Show),
        Some("gui") => match args.get(1).map(String::as_str) {
            None => ui::run(ui::Start::Show),
            Some("--hidden") => ui::run(ui::Start::Hidden),
            Some(t) if tools::find(t).is_some() => ui::run(ui::Start::Tool(t.into())),
            Some(t) => {
                eprintln!("There is no tool called “{t}”.");
                ExitCode::from(2)
            }
        },
        Some("toggle") => ui::run(ui::Start::Toggle),
        Some("help" | "--help" | "-h") => {
            print!("{}", cli::usage());
            ExitCode::SUCCESS
        }
        Some("--version" | "-V") => {
            println!("Santool {}", santool::VERSION);
            ExitCode::SUCCESS
        }
        Some(t) => match tools::find(t) {
            Some(t) => match cli::run(t, &args[1..]) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            },
            None => {
                eprintln!("There is no tool called “{t}”. Try: santool --help");
                ExitCode::from(2)
            }
        },
    }
}
