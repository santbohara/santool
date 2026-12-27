//! The command line: `santool json --indent tab file.json`.
use crate::tool::*;
use crate::tools;
use std::io::{IsTerminal, Read, Write};

pub fn slug(s: &str) -> String {
    let mut o = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_alphanumeric() {
            o.push(c)
        } else if !o.ends_with('-') && !o.is_empty() {
            o.push('-')
        }
    }
    o.trim_end_matches('-').to_string()
}

pub fn usage() -> String {
    let mut s = String::from(
        "Santool: offline developer tools\n\nUsage:\n  santool                      Open the window\n  santool gui [TOOL]           Open the window at a tool\n  santool toggle               Show or hide the window\n  santool view [FILE...]       Read Markdown files, with their pictures\n  santool color [OPTIONS]      Pick a color from the screen, and copy it\n  santool extract [OPTIONS]    Copy the text in a part of the screen\n  santool TOOL [OPTIONS] [FILE]  Run a tool here (reads standard input without FILE)\n  santool TOOL --help          Show the options of a tool\n",
    );
    for g in tools::GROUPS {
        s += &format!("\n{g}\n");
        for t in tools::all().filter(|t| t.group == *g) {
            s += &format!("  {:<15} {}\n", t.id, t.about);
        }
    }
    s
}

pub fn tool_help(t: &Tool) -> String {
    let files = match t.inputs.len() {
        0 => "",
        1 if t.inputs[0].color => " [COLOR]",
        _ if t.inputs[0].color => " COLOR COLOR",
        1 => " [FILE]",
        _ => " FILE FILE",
    };
    let mut s = format!(
        "{}: {}\n\nUsage: santool {} [OPTIONS]{files}\n",
        t.name, t.about, t.id
    );
    if !t.opts.is_empty() {
        s += "\nOptions (the first choice is the default):\n";
    }
    for o in t.opts {
        let (arg, d) = match &o.kind {
            Kind::Choice(c) => (
                format!("--{} VALUE", o.id),
                format!(
                    "{}: {}",
                    o.label,
                    c.iter().map(|c| slug(c)).collect::<Vec<_>>().join(", ")
                ),
            ),
            Kind::Toggle(b) => (
                format!("--{}[=no]", o.id),
                format!("{} (default {})", o.label, if *b { "yes" } else { "no" }),
            ),
            Kind::Number { default, min, max } => (
                format!("--{} N", o.id),
                format!("{}, {min} to {max} (default {default})", o.label),
            ),
            Kind::Text { default, .. } => (
                format!("--{} TEXT", o.id),
                if default.is_empty() {
                    o.label.into()
                } else {
                    format!("{} (default {default})", o.label)
                },
            ),
            Kind::Secret => (
                format!("--{}-file FILE", o.id),
                format!(
                    "{}, read from a file so it stays out of your shell history",
                    o.label
                ),
            ),
        };
        s += &format!("  {arg:<28} {d}\n");
    }
    s
}

/// Reads arguments into an input. Returns the files that were named.
pub fn parse(t: &'static Tool, args: &[String]) -> Res<(Input, Vec<String>)> {
    let mut i = Input::new(t, "", "");
    let mut files = Vec::new();
    let mut it = args.iter();
    let mut only_files = false;
    while let Some(a) = it.next() {
        let Some(body) = a.strip_prefix("--").filter(|_| !only_files) else {
            files.push(a.clone());
            continue;
        };
        if body.is_empty() {
            only_files = true;
            continue;
        }
        let (k, v) = body
            .split_once('=')
            .map_or((body, None), |(k, v)| (k, Some(v.to_string())));
        let o = t
            .opts
            .iter()
            .find(|o| match o.kind {
                Kind::Secret => k.strip_suffix("-file") == Some(o.id),
                _ => o.id == k,
            })
            .ok_or_else(|| format!("Unknown option --{k}. Try: santool {} --help", t.id))?;
        if let Kind::Toggle(_) = o.kind {
            let on = match v.as_deref() {
                None | Some("yes" | "true") => "true",
                Some("no" | "false") => "false",
                _ => return Err(format!("--{k} takes yes or no.")),
            };
            i.opts.insert(o.id, on.into());
            continue;
        }
        let v = v
            .or_else(|| it.next().cloned())
            .ok_or_else(|| format!("--{k} needs a value."))?;
        let v = match &o.kind {
            Kind::Choice(c) => c
                .iter()
                .find(|c| slug(c) == slug(&v))
                .or_else(|| {
                    // An unambiguous start is enough, such as "4" or "hex".
                    let m: Vec<_> = c
                        .iter()
                        .filter(|c| !slug(&v).is_empty() && slug(c).starts_with(&slug(&v)))
                        .collect();
                    (m.len() == 1).then(|| m[0])
                })
                .ok_or_else(|| {
                    format!(
                        "--{k} must be one of: {}",
                        c.iter().map(|c| slug(c)).collect::<Vec<_>>().join(", ")
                    )
                })?
                .to_string(),
            Kind::Number { min, max, .. } => v
                .parse::<i64>()
                .ok()
                .filter(|n| (min..=max).contains(&n))
                .ok_or_else(|| format!("--{k} must be a number from {min} to {max}."))?
                .to_string(),
            Kind::Secret => std::fs::read_to_string(&v)
                .map_err(|e| format!("Can't read {v}: {e}"))?
                .trim_end_matches(['\r', '\n'])
                .to_string(),
            _ => v,
        };
        i.opts.insert(o.id, v);
    }
    if files.len() > t.inputs.len() {
        return Err(format!("Too many files. Try: santool {} --help", t.id));
    }
    Ok((i, files))
}

pub fn plain(o: &Output) -> String {
    let mut s = String::new();
    let w = o
        .rows
        .iter()
        .map(|r| r.0.chars().count())
        .max()
        .unwrap_or(0);
    for (k, v) in &o.rows {
        s += &format!("{k:<w$}  {v}\n");
    }
    if !o.rows.is_empty() && !o.text.is_empty() {
        s.push('\n');
    }
    s += &o.text;
    if o.rows.is_empty() && o.text.is_empty() {
        s += &o.note;
    }
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

fn stdin() -> Res<Data> {
    if std::io::stdin().is_terminal() {
        eprintln!("Reading from the terminal. Press Ctrl+D when you're done.");
    }
    let mut b = Vec::new();
    std::io::stdin()
        .take(MAX_FILE + 1)
        .read_to_end(&mut b)
        .map_err(|e| e.to_string())?;
    if b.len() as u64 > MAX_FILE {
        return Err("The input is larger than 64 MB. Give the file name instead.".into());
    }
    Ok(Data::Text(String::from_utf8(b).map_err(
        |_| "Standard input isn't text. Give the file name instead.",
    )?))
}

pub fn run(t: &'static Tool, args: &[String]) -> Res<()> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{}", tool_help(t));
        return Ok(());
    }
    let (mut i, files) = parse(t, args)?;
    let get = |n: usize| -> Res<Data> {
        match files.get(n).map(String::as_str) {
            Some("-") => stdin(),
            // Colors are short enough to be given right here.
            Some(c) if t.inputs[n].color => Ok(Data::Text(c.into())),
            None if n == 0 && !t.runs_empty => stdin(),
            None if n == 0 && !t.inputs.is_empty() && !std::io::stdin().is_terminal() => stdin(),
            None if n == 0 => Ok(Data::default()),
            Some(f) => {
                let d = Data::File(f.into());
                // Tools without file support get the contents as text.
                if t.inputs[n].file {
                    Ok(d)
                } else {
                    Ok(Data::Text(
                        Input {
                            a: d,
                            ..Default::default()
                        }
                        .text()?,
                    ))
                }
            }
            None => Err(format!(
                "This tool needs two {}. Try: santool {} --help",
                if t.inputs[n].color { "colors" } else { "files" },
                t.id
            )),
        }
    };
    if !t.inputs.is_empty() {
        i.a = get(0)?;
    }
    if t.inputs.len() > 1 {
        i.b = get(1)?;
    }
    // For the terminal, Markdown is most useful as HTML.
    if t.id == "markdown" {
        i.opts.insert("view", "HTML source".into());
    }
    let o = (t.run)(&i)?;
    let out = std::io::stdout();
    let r = match &o.bytes {
        // Redirected binary results are written as they are.
        Some(b) if !out.is_terminal() => out.lock().write_all(b),
        Some(_) if o.text.is_empty() => {
            eprintln!("{} (redirect the output to a file to keep it)", o.note);
            Ok(())
        }
        _ => out.lock().write_all(plain(&o).as_bytes()),
    };
    match r {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(e.to_string()),
        _ => Ok(()),
    }
}
