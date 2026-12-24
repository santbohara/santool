use super::convert::parse_json;
use super::*;
use serde_json::Value;

const INDENT: &[&str] = &["2 spaces", "4 spaces", "Tab", "Minified"];

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "json",
        name: "JSON formatter",
        group: "Format",
        about: "Check, indent or minify JSON. Numbers and repeated keys are kept exactly as written.",
        keywords: "pretty print validate minify beautify lint",
        inputs: &[input("JSON", "json")],
        opts: &[
            choice("indent", "Indent", INDENT),
            toggle("sort", "Sort keys", false),
        ],
        run: json,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "sql",
        name: "SQL formatter",
        group: "Format",
        about: "Lay out SQL queries so they are easy to read.",
        keywords: "query database postgres mysql pretty",
        inputs: &[input("SQL", "sql")],
        opts: &[
            choice(
                "dialect",
                "Dialect",
                &["Generic", "PostgreSQL", "SQL Server"],
            ),
            choice("indent", "Indent", &["2 spaces", "4 spaces", "Tab"]),
            toggle("uppercase", "Uppercase keywords", true),
        ],
        run: sql,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "xml",
        name: "XML formatter",
        group: "Format",
        about: "Check, indent or minify XML. Mixed text is left untouched so its meaning doesn't change.",
        keywords: "pretty print validate well-formed minify beautify soap svg",
        inputs: &[input("XML", "xml")],
        opts: &[choice("indent", "Indent", INDENT)],
        run: xml,
        runs_empty: false,
        secret: false,
    },
];

fn unit(s: &str) -> Option<&'static str> {
    match s {
        "4 spaces" => Some("    "),
        "Tab" => Some("\t"),
        "Minified" => None,
        _ => Some("  "),
    }
}

fn json(i: &Input) -> Res {
    let t = i.text()?;
    let t = t.trim_start_matches('\u{feff}');
    serde_json::from_str::<serde::de::IgnoredAny>(t).map_err(|e| format!("Not valid JSON: {e}"))?;
    let ind = unit(i.get("indent"));
    let out = if i.on("sort") {
        fn sort(v: &mut Value) {
            match v {
                Value::Object(m) => {
                    m.sort_keys();
                    m.values_mut().for_each(sort)
                }
                Value::Array(a) => a.iter_mut().for_each(sort),
                _ => {}
            }
        }
        let mut v = parse_json(t)?;
        sort(&mut v);
        layout(&v.to_string(), ind)
    } else {
        layout(t, ind)
    };
    Ok(Output::text(out, "json").note("Valid JSON"))
}

/// Re-indents valid JSON without interpreting its values.
fn layout(t: &str, ind: Option<&str>) -> String {
    let b = t.as_bytes();
    let (mut out, mut depth, mut i) = (String::with_capacity(t.len() * 2), 0usize, 0);
    let line = |out: &mut String, d: usize| {
        if let Some(u) = ind {
            out.push('\n');
            (0..d).for_each(|_| out.push_str(u));
        }
    };
    while i < b.len() {
        let start = i;
        match b[i] {
            b'"' => {
                i += 1;
                while b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                out.push_str(&t[start..=i]);
            }
            c @ (b'{' | b'[') => {
                out.push(c as char);
                let mut j = i + 1;
                while b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if matches!(b[j], b'}' | b']') {
                    out.push(b[j] as char);
                    i = j;
                } else {
                    depth += 1;
                    line(&mut out, depth);
                }
            }
            c @ (b'}' | b']') => {
                depth -= 1;
                line(&mut out, depth);
                out.push(c as char);
            }
            b',' => {
                out.push(',');
                line(&mut out, depth);
            }
            b':' => out.push_str(if ind.is_some() { ": " } else { ":" }),
            c if c.is_ascii_whitespace() => {}
            _ => {
                while i + 1 < b.len()
                    && !matches!(b[i + 1], b',' | b'}' | b']')
                    && !b[i + 1].is_ascii_whitespace()
                {
                    i += 1;
                }
                out.push_str(&t[start..=i]);
            }
        }
        i += 1;
    }
    out
}

fn sql(i: &Input) -> Res {
    use sqlformat::*;
    let o = FormatOptions {
        indent: match i.get("indent") {
            "4 spaces" => Indent::Spaces(4),
            "Tab" => Indent::Tabs,
            _ => Indent::Spaces(2),
        },
        uppercase: i.on("uppercase").then_some(true),
        dialect: match i.get("dialect") {
            "PostgreSQL" => Dialect::PostgreSql,
            "SQL Server" => Dialect::SQLServer,
            _ => Dialect::Generic,
        },
        ..Default::default()
    };
    Ok(Output::text(
        format(&i.text()?, &QueryParams::None, &o),
        "sql",
    ))
}

pub(crate) fn check_xml(t: &str) -> Res<()> {
    let o = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(t, o)
        .map(|_| ())
        .map_err(|e| format!("Not well-formed XML: {e}"))
}

enum Node<'a> {
    /// Comments, CDATA, processing instructions, doctype and self-closed tags.
    Raw(&'a str),
    Text(&'a str),
    Elem {
        open: &'a str,
        kids: Vec<Node<'a>>,
        close: &'a str,
    },
}

fn xml(i: &Input) -> Res {
    let t = i.text()?;
    let t = t.trim_start_matches('\u{feff}').trim();
    check_xml(t)?;
    let mut stack: Vec<(&str, Vec<Node>)> = vec![("", vec![])];
    let mut p = 0;
    let until = |from: usize, s: &str| {
        t[from..]
            .find(s)
            .map(|n| from + n + s.len())
            .ok_or("Unexpected end of the XML.".to_string())
    };
    while p < t.len() {
        let r = &t[p..];
        let end = if r.starts_with("<!--") {
            until(p + 4, "-->")?
        } else if r.starts_with("<![CDATA[") {
            until(p, "]]>")?
        } else if r.starts_with("<?") {
            until(p, "?>")?
        } else if r.starts_with('<') {
            tag_end(t, p)?
        } else {
            r.find('<').map_or(t.len(), |n| p + n)
        };
        let s = &t[p..end];
        p = end;
        let top = stack.last_mut().ok_or("Unbalanced tags.")?;
        if !s.starts_with('<') {
            top.1.push(Node::Text(s));
        } else if s.starts_with("</") {
            let (open, kids) = stack.pop().ok_or("Unbalanced tags.")?;
            stack
                .last_mut()
                .ok_or("Unbalanced tags.")?
                .1
                .push(Node::Elem {
                    open,
                    kids,
                    close: s,
                });
        } else if s.starts_with("<!") || s.starts_with("<?") || s.ends_with("/>") {
            top.1.push(Node::Raw(s));
        } else {
            stack.push((s, vec![]));
        }
    }
    let ind = unit(i.get("indent"));
    let mut out = String::new();
    for n in &stack[0].1 {
        if matches!(n, Node::Text(s) if s.trim().is_empty()) {
            continue;
        }
        if !out.is_empty() && ind.is_some() {
            out.push('\n');
        }
        write_node(n, 0, ind, false, &mut out);
    }
    Ok(Output::text(out, "xml").note("Well-formed XML"))
}

/// Finds the end of a tag, skipping ">" inside quotes and doctype brackets.
fn tag_end(t: &str, from: usize) -> Res<usize> {
    let (mut quote, mut depth) = (0u8, 0);
    for (n, &c) in t.as_bytes()[from..].iter().enumerate() {
        match c {
            _ if quote != 0 => {
                if c == quote {
                    quote = 0
                }
            }
            b'"' | b'\'' => quote = c,
            b'[' => depth += 1,
            b']' => depth -= 1,
            b'>' if depth <= 0 => return Ok(from + n + 1),
            _ => {}
        }
    }
    Err("Unexpected end of the XML.".into())
}

fn write_node(n: &Node, depth: usize, ind: Option<&str>, keep: bool, out: &mut String) {
    match n {
        Node::Raw(s) | Node::Text(s) => out.push_str(s),
        Node::Elem { open, kids, close } => {
            out.push_str(open);
            let mixed = keep
                || open.contains("xml:space=\"preserve\"")
                || kids.iter().any(|k| {
                    matches!(k, Node::Text(s) if !s.trim().is_empty())
                        || matches!(k, Node::Raw(s) if s.starts_with("<![CDATA["))
                })
                || (!kids.is_empty() && kids.iter().all(|k| matches!(k, Node::Text(_))));
            let mut any = false;
            for k in kids {
                if !mixed {
                    if matches!(k, Node::Text(_)) {
                        continue;
                    }
                    if let Some(u) = ind {
                        out.push('\n');
                        out.push_str(&u.repeat(depth + 1));
                    }
                }
                any = true;
                write_node(k, depth + 1, ind, mixed, out);
            }
            if any
                && !mixed
                && let Some(u) = ind
            {
                out.push('\n');
                out.push_str(&u.repeat(depth));
            }
            out.push_str(close);
        }
    }
}
