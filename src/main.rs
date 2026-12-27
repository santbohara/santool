use santool::{cli, isolation, tools, ui};
use std::process::ExitCode;

fn main() -> ExitCode {
    // Before anything else, and before any thread starts. Never run unprotected.
    if let Err(e) = isolation::lock() {
        eprintln!("Santool won't start. {e}");
        return ExitCode::FAILURE;
    }
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    // File names needn't be readable text, so these are passed on as they are.
    if let Some((_, files)) = args.split_first().filter(|(a, _)| *a == "view")
        && !files.iter().any(|f| f == "--help" || f == "-h")
    {
        return ui::viewer::run(files);
    }
    let args: Vec<String> = args
        .into_iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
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
        Some("color") => ui::picker::run(&args[1..]),
        Some("extract") => ui::extract::run(&args[1..]),
        Some("help" | "--help" | "-h" | "view") => {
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
