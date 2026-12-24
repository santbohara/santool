use super::convert::parse_json;
use super::*;
use std::collections::HashSet;

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "regex",
        name: "Regex tester",
        group: "Text & test",
        about: "Try a regular expression, including look-ahead, look-behind and back-references.",
        keywords: "regular expression pattern match replace",
        inputs: &[input("Text", "")],
        opts: &[
            entry("pattern", "Pattern", "", r"(\w+)@(\w+)"),
            entry("replace", "Replace with", "", "$2 at $1"),
            toggle("ignore-case", "Ignore case", false),
            toggle("multiline", "^ and $ match lines", false),
            toggle("dot-all", "Dot matches newline", false),
        ],
        run: regex,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "jsonpath",
        name: "JSONPath tester",
        group: "Text & test",
        about: "Pick values out of JSON with a JSONPath query.",
        keywords: "query select filter jq",
        inputs: &[input("JSON", "json")],
        opts: &[entry("path", "Path", "$", "$.items[?@.price < 10].name")],
        run: jsonpath,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "diff",
        name: "Compare text",
        group: "Text & test",
        about: "Show the lines that differ between two texts.",
        keywords: "difference patch merge",
        inputs: &[input("Original", ""), input("Changed", "")],
        opts: &[
            number("context", "Unchanged lines around changes", 3, 0, 1000),
            toggle("ignore-space", "Ignore spaces at line ends", false),
        ],
        run: diff,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "list-compare",
        name: "Compare lists",
        group: "Text & test",
        about: "Find the lines two lists share, or the ones only one of them has.",
        keywords: "set intersection union difference unique",
        inputs: &[input("List A", ""), input("List B", "")],
        opts: &[
            choice(
                "show",
                "Show",
                &["In both", "Only in A", "Only in B", "In either"],
            ),
            toggle("ignore-case", "Ignore case", false),
        ],
        run: list_compare,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "escape",
        name: "Escape text",
        group: "Text & test",
        about: "Escape text for use inside code, or undo it.",
        keywords: "unescape string backslash quote shell",
        inputs: &[input("Input", "")],
        opts: &[
            choice("mode", "Mode", &["Escape", "Unescape"]),
            choice(
                "for",
                "For",
                &["JSON and C-style strings", "Regex", "Shell"],
            ),
        ],
        run: escape,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "text",
        name: "Case and lines",
        group: "Text & test",
        about: "Change case, tidy lines and count characters, words and lines.",
        keywords: "camel snake kebab pascal upper lower sort unique count statistics words",
        inputs: &[input("Text", "")],
        opts: &[choice(
            "action",
            "Change to",
            &[
                "camelCase",
                "PascalCase",
                "snake_case",
                "CONSTANT_CASE",
                "kebab-case",
                "Title Case",
                "lowercase",
                "UPPERCASE",
                "Sort lines",
                "Reverse lines",
                "Remove duplicate lines",
                "Remove empty lines",
                "Trim lines",
            ],
        )],
        run: text,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "xml-check",
        name: "XML validator",
        group: "Text & test",
        about: "Check that XML is well-formed and show where it breaks.",
        keywords: "validate well-formed check error",
        inputs: &[input("XML", "xml")],
        opts: &[],
        run: |i| {
            let t = i.text()?;
            super::format::check_xml(t.trim_start_matches('\u{feff}').trim_end())?;
            Ok(Output::default().note("Well-formed XML"))
        },
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "markdown",
        name: "Markdown preview",
        group: "Text & test",
        about: "Write Markdown on one side and read it on the other. Links and images are never loaded.",
        keywords: "md readme render view html",
        inputs: &[input("Markdown", "markdown")],
        opts: &[choice("view", "Show", &["Preview", "HTML source"])],
        run: markdown,
        runs_empty: false,
        secret: false,
    },
];

fn regex(i: &Input) -> Res {
    let p = i.get("pattern");
    if p.is_empty() {
        return Ok(Output::default().note("Enter a pattern"));
    }
    let re = fancy_regex::RegexBuilder::new(p)
        .case_insensitive(i.on("ignore-case"))
        .multi_line(i.on("multiline"))
        .dot_matches_new_line(i.on("dot-all"))
        .backtrack_limit(1_000_000)
        .build()
        .map_err(|e| format!("Not a valid pattern: {e}"))?;
    let t = i.text()?;
    let names: Vec<Option<String>> = re.capture_names().map(|n| n.map(str::to_string)).collect();
    let (mut out, mut marks, mut n) = (String::new(), Vec::new(), 0);
    const SHOWN: usize = 1000;
    for c in re.captures_iter(&t) {
        let c = c.map_err(|e| format!("The pattern took too long or failed: {e}"))?;
        n += 1;
        let Some(m) = c.get(0) else { continue };
        if n > SHOWN {
            continue;
        }
        marks.push((m.start(), m.end()));
        out += &format!("{n}: {:?}\n", m.as_str());
        for (k, name) in names.iter().enumerate().skip(1) {
            if let Some(g) = c.get(k) {
                out += &format!(
                    "     {} = {:?}\n",
                    name.clone().unwrap_or(format!("${k}")),
                    g.as_str()
                );
            }
        }
    }
    let more = if n > SHOWN {
        format!(", showing the first {SHOWN}")
    } else {
        String::new()
    };
    let note = match n {
        0 => "No matches".into(),
        1 => "1 match".into(),
        _ => format!("{n} matches{more}"),
    };
    if !i.get("replace").is_empty() {
        out = re
            .try_replacen(&t, 0, i.get("replace"))
            .map_err(|e| format!("Can't replace: {e}"))?
            .into_owned();
    }
    Ok(Output {
        text: out.trim_end_matches('\n').into(),
        marks,
        note,
        ..Default::default()
    })
}

fn jsonpath(i: &Input) -> Res {
    let v = parse_json(&i.text()?)?;
    let p = serde_json_path::JsonPath::parse(i.get("path"))
        .map_err(|e| format!("Not a valid path: {e}"))?;
    let l = p.query(&v).all();
    let n = l.len();
    Ok(Output::text(
        serde_json::to_string_pretty(&l).map_err(|e| e.to_string())?,
        "json",
    )
    .note(if n == 1 {
        "1 result".into()
    } else {
        format!("{n} results")
    }))
}

fn diff(i: &Input) -> Res {
    let trim = i.on("ignore-space");
    let prep = |s: String| -> String {
        s.lines()
            .map(|l| format!("{}\n", if trim { l.trim_end() } else { l }))
            .collect()
    };
    let (a, b) = (prep(i.text()?), prep(i.text_b()?));
    let d = similar::TextDiff::configure()
        .timeout(std::time::Duration::from_secs(5))
        .diff_lines(&a, &b);
    let (mut add, mut del) = (0, 0);
    for c in d.iter_all_changes() {
        match c.tag() {
            similar::ChangeTag::Insert => add += 1,
            similar::ChangeTag::Delete => del += 1,
            _ => {}
        }
    }
    if add + del == 0 {
        return Ok(Output::default().note("No differences"));
    }
    let t = d
        .unified_diff()
        .context_radius(i.num("context").max(0) as usize)
        .header("Original", "Changed")
        .to_string();
    Ok(Output::text(t, "diff").note(format!("{add} added, {del} removed")))
}

fn list_compare(i: &Input) -> Res {
    let (a, b) = (i.text()?, i.text_b()?);
    let ci = i.on("ignore-case");
    let key = |s: &str| if ci { s.to_lowercase() } else { s.to_string() };
    let split = |s: &str| -> Vec<String> {
        s.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()
    };
    let (a, b) = (split(&a), split(&b));
    let (ka, kb): (HashSet<_>, HashSet<_>) = (
        a.iter().map(|s| key(s)).collect(),
        b.iter().map(|s| key(s)).collect(),
    );
    let mut seen = HashSet::new();
    let out: Vec<String> = match i.get("show") {
        "Only in A" => a
            .into_iter()
            .filter(|x| !kb.contains(&key(x)))
            .collect::<Vec<_>>(),
        "Only in B" => b.into_iter().filter(|x| !ka.contains(&key(x))).collect(),
        "In either" => a.into_iter().chain(b).collect(),
        _ => a.into_iter().filter(|x| kb.contains(&key(x))).collect(),
    }
    .into_iter()
    .filter(|x| seen.insert(key(x)))
    .collect();
    let n = out.len();
    Ok(Output::text(out.join("\n"), "").note(if n == 1 {
        "1 line".into()
    } else {
        format!("{n} lines")
    }))
}

fn escape(i: &Input) -> Res {
    let t = i.text()?;
    let un = i.get("mode") == "Unescape";
    Ok(Output::text(
        match (i.get("for"), un) {
            ("Regex", false) => fancy_regex::escape(&t).into_owned(),
            ("Regex", true) => {
                let mut c = t.chars().peekable();
                let mut o = String::new();
                while let Some(x) = c.next() {
                    if x == '\\' && c.peek().is_some_and(|n| !n.is_alphanumeric()) {
                        o.extend(c.next());
                    } else {
                        o.push(x);
                    }
                }
                o
            }
            ("Shell", false) => format!("'{}'", t.replace('\'', r"'\''")),
            ("Shell", true) => shell_unquote(&t)?,
            (_, false) => {
                let s = serde_json::Value::from(t).to_string();
                s[1..s.len() - 1].to_string()
            }
            (_, true) => unescape(&t)?,
        },
        "",
    ))
}

fn shell_unquote(t: &str) -> Res<String> {
    let (mut o, mut c) = (String::new(), t.chars());
    while let Some(x) = c.next() {
        match x {
            '\'' => loop {
                match c.next() {
                    Some('\'') => break,
                    Some(y) => o.push(y),
                    None => return Err("A single quote is never closed.".into()),
                }
            },
            '"' => loop {
                match c.next() {
                    Some('"') => break,
                    Some('\\') => match c.next() {
                        Some(y @ ('"' | '\\' | '$' | '`')) => o.push(y),
                        Some('\n') => {}
                        Some(y) => {
                            o.push('\\');
                            o.push(y)
                        }
                        None => return Err("A double quote is never closed.".into()),
                    },
                    Some(y) => o.push(y),
                    None => return Err("A double quote is never closed.".into()),
                }
            },
            '\\' => match c.next() {
                Some('\n') | None => {}
                Some(y) => o.push(y),
            },
            y => o.push(y),
        }
    }
    Ok(o)
}

fn unescape(t: &str) -> Res<String> {
    let c: Vec<char> = t.chars().collect();
    let (mut o, mut n) = (String::new(), 0);
    let hexn = |from: usize, len: usize| -> Res<u32> {
        c.get(from..from + len)
            .and_then(|s| u32::from_str_radix(&s.iter().collect::<String>(), 16).ok())
            .ok_or_else(|| format!("Bad escape at character {}.", from))
    };
    while n < c.len() {
        if c[n] != '\\' {
            o.push(c[n]);
            n += 1;
            continue;
        }
        n += 2;
        o.push(match c.get(n - 1) {
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('0') => '\0',
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some('v') => '\u{b}',
            Some('a') => '\u{7}',
            Some('x') => {
                n += 2;
                char::from_u32(hexn(n - 2, 2)?).unwrap_or('\u{fffd}')
            }
            Some('u') => {
                let mut v = hexn(n, 4)?;
                n += 4;
                if (0xd800..0xdc00).contains(&v)
                    && c.get(n) == Some(&'\\')
                    && c.get(n + 1) == Some(&'u')
                {
                    let lo = hexn(n + 2, 4)?;
                    if (0xdc00..0xe000).contains(&lo) {
                        v = 0x10000 + ((v - 0xd800) << 10) + (lo - 0xdc00);
                        n += 6;
                    }
                }
                char::from_u32(v).unwrap_or('\u{fffd}')
            }
            Some(&x) => x,
            None => return Err("The text ends in the middle of an escape.".into()),
        });
    }
    Ok(o)
}

fn words(s: &str) -> Vec<String> {
    let c: Vec<char> = s.chars().collect();
    let (mut v, mut w) = (Vec::new(), String::new());
    for (n, &x) in c.iter().enumerate() {
        if !x.is_alphanumeric() {
            if !w.is_empty() {
                v.push(std::mem::take(&mut w));
            }
            continue;
        }
        let prev = n.checked_sub(1).map(|p| c[p]);
        let lower_next = c.get(n + 1).is_some_and(|y| y.is_lowercase());
        if x.is_uppercase()
            && !w.is_empty()
            && prev.is_some_and(|p| {
                p.is_lowercase() || p.is_numeric() || (p.is_uppercase() && lower_next)
            })
        {
            v.push(std::mem::take(&mut w));
        }
        w.push(x);
    }
    if !w.is_empty() {
        v.push(w);
    }
    v
}

fn cap(w: &str) -> String {
    let mut c = w.chars();
    c.next().map_or(String::new(), |f| {
        f.to_uppercase()
            .chain(c.flat_map(char::to_lowercase))
            .collect()
    })
}

fn text(i: &Input) -> Res {
    let t = i.text()?;
    let each = |f: &dyn Fn(Vec<String>) -> String| {
        t.lines()
            .map(|l| f(words(l)))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let lines = || t.lines().map(str::to_string).collect::<Vec<_>>();
    let low = |w: Vec<String>, s: &str| {
        w.iter()
            .map(|x| x.to_lowercase())
            .collect::<Vec<_>>()
            .join(s)
    };
    let out = match i.get("action") {
        "PascalCase" => each(&|w| w.iter().map(|x| cap(x)).collect()),
        "snake_case" => each(&|w| low(w, "_")),
        "CONSTANT_CASE" => each(&|w| low(w, "_").to_uppercase()),
        "kebab-case" => each(&|w| low(w, "-")),
        "Title Case" => each(&|w| w.iter().map(|x| cap(x)).collect::<Vec<_>>().join(" ")),
        "lowercase" => t.to_lowercase(),
        "UPPERCASE" => t.to_uppercase(),
        "Sort lines" => {
            let mut l = lines();
            l.sort();
            l.join("\n")
        }
        "Reverse lines" => {
            let mut l = lines();
            l.reverse();
            l.join("\n")
        }
        "Remove duplicate lines" => {
            let mut s = HashSet::new();
            t.lines()
                .filter(|l| s.insert(*l))
                .collect::<Vec<_>>()
                .join("\n")
        }
        "Remove empty lines" => t
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        "Trim lines" => t.lines().map(str::trim).collect::<Vec<_>>().join("\n"),
        _ => each(&|w| {
            w.iter()
                .enumerate()
                .map(|(n, x)| if n == 0 { x.to_lowercase() } else { cap(x) })
                .collect()
        }),
    };
    Ok(Output::text(out, "").note(format!(
        "{} characters, {} words, {} lines, {} bytes",
        t.chars().count(),
        t.split_whitespace().count(),
        t.lines().count(),
        t.len()
    )))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn markdown(i: &Input) -> Res {
    use pulldown_cmark::*;
    let t = i.text()?;
    let o = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    if i.get("view") == "HTML source" {
        let mut h = String::new();
        html::push_html(&mut h, Parser::new_ext(&t, o));
        return Ok(Output::text(h, "html"));
    }
    let mut blocks = Vec::new();
    let mut cur = String::new();
    let (mut quote, mut marker) = (0, String::new());
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut code: Option<(String, String)> = None;
    let mut table: Vec<Vec<String>> = Vec::new();
    let mut links: Vec<String> = Vec::new();
    macro_rules! flush {
        () => {
            if !cur.trim().is_empty() || !marker.is_empty() {
                blocks.push(Block::Para {
                    quote,
                    depth: lists.len(),
                    marker: std::mem::take(&mut marker),
                    markup: std::mem::take(&mut cur).trim().to_string(),
                });
            }
        };
    }
    for e in Parser::new_ext(&t, o) {
        match e {
            Event::Start(Tag::CodeBlock(k)) => {
                flush!();
                code = Some((
                    String::new(),
                    if let CodeBlockKind::Fenced(l) = k {
                        l.to_string()
                    } else {
                        String::new()
                    },
                ));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((c, l)) = code.take() {
                    blocks.push(Block::Code(c.trim_end_matches('\n').into(), l));
                }
            }
            Event::Text(s) => match &mut code {
                Some(c) => c.0.push_str(&s),
                None => cur += &esc(&s),
            },
            Event::Code(s) => cur += &format!("<tt>{}</tt>", esc(&s)),
            Event::Html(s) | Event::InlineHtml(s) => cur += &esc(&s),
            Event::SoftBreak => cur.push(' '),
            Event::HardBreak => cur.push('\n'),
            Event::Rule => {
                flush!();
                blocks.push(Block::Rule);
            }
            Event::TaskListMarker(d) => marker = if d { "☑" } else { "☐" }.into(),
            Event::Start(Tag::Heading { .. }) => {
                flush!();
            }
            Event::End(TagEnd::Heading(l)) => {
                blocks.push(Block::Heading(l as u8, std::mem::take(&mut cur)))
            }
            Event::Start(Tag::Paragraph) if lists.is_empty() => {
                flush!();
            }
            Event::End(TagEnd::Paragraph) => {
                flush!();
            }
            Event::Start(Tag::BlockQuote(_)) => {
                flush!();
                quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                flush!();
                quote -= 1;
            }
            Event::Start(Tag::List(n)) => {
                flush!();
                lists.push(n);
            }
            Event::End(TagEnd::List(_)) => {
                flush!();
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                marker = match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{}.", *n - 1)
                    }
                    _ => "•".into(),
                }
            }
            Event::End(TagEnd::Item) => {
                flush!();
            }
            Event::Start(Tag::Emphasis) => cur += "<i>",
            Event::End(TagEnd::Emphasis) => cur += "</i>",
            Event::Start(Tag::Strong) => cur += "<b>",
            Event::End(TagEnd::Strong) => cur += "</b>",
            Event::Start(Tag::Strikethrough) => cur += "<s>",
            Event::End(TagEnd::Strikethrough) => cur += "</s>",
            Event::Start(Tag::Link { dest_url, .. }) => {
                links.push(dest_url.to_string());
                cur += "<u>";
            }
            Event::End(TagEnd::Link) => {
                let u = links.pop().unwrap_or_default();
                cur += "</u>";
                if !cur.ends_with(&format!("<u>{}</u>", esc(&u))) {
                    cur += &format!(" <small>({})</small>", esc(&u));
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                links.push(dest_url.to_string());
                cur += "<i>[Image: ";
            }
            Event::End(TagEnd::Image) => {
                cur += &format!(
                    "]</i> <small>({})</small>",
                    esc(&links.pop().unwrap_or_default())
                )
            }
            Event::Start(Tag::Table(_)) => {
                flush!();
                table.clear();
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => table.push(vec![]),
            Event::End(TagEnd::TableCell) => {
                if let Some(r) = table.last_mut() {
                    r.push(std::mem::take(&mut cur));
                }
            }
            Event::End(TagEnd::Table) => blocks.push(Block::Table(std::mem::take(&mut table))),
            _ => {}
        }
    }
    flush!();
    Ok(Output {
        blocks,
        ..Default::default()
    })
}
