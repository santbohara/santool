use super::*;
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use num_bigint::BigInt;
use serde_json::{Map, Value};

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "json-yaml",
        name: "JSON and YAML",
        group: "Convert",
        about: "Convert JSON to YAML, or YAML to JSON.",
        keywords: "yml convert config",
        inputs: &[input("JSON or YAML", "")],
        opts: &[choice(
            "direction",
            "Direction",
            &["Auto", "JSON to YAML", "YAML to JSON"],
        )],
        run: json_yaml,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "json-csv",
        name: "JSON and CSV",
        group: "Convert",
        about: "Turn an array of JSON objects into a table, or a table into JSON.",
        keywords: "table tsv spreadsheet excel",
        inputs: &[input("JSON or CSV", "")],
        opts: &[
            choice(
                "direction",
                "Direction",
                &["Auto", "JSON to CSV", "CSV to JSON"],
            ),
            choice(
                "separator",
                "Separator",
                &["Comma", "Semicolon", "Tab", "Pipe"],
            ),
            toggle("types", "Detect numbers and booleans", true),
        ],
        run: json_csv,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "timestamp",
        name: "Timestamp",
        group: "Convert",
        about: "Read a Unix timestamp or a date in every common format. Leave empty for the current time.",
        keywords: "date time epoch unix iso 8601 timezone utc",
        inputs: &[Field {
            label: "Timestamp or date",
            lang: "",
            file: false,
            color: false,
        }],
        opts: &[entry(
            "zone",
            "Time zone",
            "Local",
            "Local, UTC or Asia/Kathmandu",
        )],
        run: timestamp,
        runs_empty: true,
        secret: false,
    },
    Tool {
        id: "number-base",
        name: "Number base",
        group: "Convert",
        about: "Convert whole numbers of any size between hexadecimal, decimal, octal and binary.",
        keywords: "hex decimal octal binary radix",
        inputs: &[Field {
            label: "Number",
            lang: "",
            file: false,
            color: false,
        }],
        opts: &[
            choice(
                "base",
                "Input base",
                &["Auto", "Decimal", "Hexadecimal", "Octal", "Binary"],
            ),
            toggle("group", "Group digits", true),
        ],
        run: number_base,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "cron",
        name: "Cron schedule",
        group: "Convert",
        about: "Explain a cron expression and list the next times it runs.",
        keywords: "crontab schedule job",
        inputs: &[Field {
            label: "Cron expression",
            lang: "",
            file: false,
            color: false,
        }],
        opts: &[
            number("count", "Upcoming runs", 10, 1, 100),
            entry("zone", "Time zone", "Local", "Local, UTC or Asia/Kathmandu"),
        ],
        run: cron,
        runs_empty: false,
        secret: false,
    },
];

pub(crate) fn parse_json(t: &str) -> Res<Value> {
    serde_json::from_str(t).map_err(|e| format!("Not valid JSON: {e}"))
}

fn json_yaml(i: &Input) -> Res {
    let t = i.text()?;
    let to_yaml = match i.get("direction") {
        "JSON to YAML" => true,
        "YAML to JSON" => false,
        _ => {
            serde_json::from_str::<serde::de::IgnoredAny>(&t).is_ok()
                || t.trim_start().starts_with(['{', '['])
        }
    };
    if to_yaml {
        let mut out = String::new();
        yaml_value(&parse_json(&t)?, 0, false, &mut out);
        return Ok(Output::text(out.trim_start_matches([' ', '\n']), "yaml"));
    }
    let mut docs = Vec::new();
    for d in serde_yaml_ng::Deserializer::from_str(&t) {
        let mut v = <serde_yaml_ng::Value as serde::Deserialize>::deserialize(d)
            .map_err(|e| format!("Not valid YAML: {e}"))?;
        v.apply_merge()
            .map_err(|e| format!("Not valid YAML: {e}"))?;
        docs.push(yaml_to_json(v)?);
    }
    let many = docs.len() > 1;
    let v = if many {
        Value::Array(docs)
    } else {
        docs.pop().unwrap_or(Value::Null)
    };
    let o = Output::text(
        serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?,
        "json",
    );
    Ok(if many {
        o.note("Several YAML documents, shown as one JSON array")
    } else {
        o
    })
}

/// Written out by hand so that numbers keep exactly the digits they had.
fn yaml_value(v: &Value, depth: usize, in_list: bool, out: &mut String) {
    let pad = "  ".repeat(depth);
    match v {
        Value::Object(m) if !m.is_empty() => {
            for (n, (k, v)) in m.iter().enumerate() {
                if !(n == 0 && in_list) {
                    out.push('\n');
                    out.push_str(&pad);
                }
                out.push_str(&if k.contains('\n') {
                    Value::from(k.as_str()).to_string()
                } else {
                    yaml_scalar(k, "")
                });
                out.push(':');
                if !is_block(v) {
                    out.push(' ');
                }
                yaml_value(v, depth + 1, false, out);
            }
        }
        Value::Array(a) if !a.is_empty() => {
            for (n, v) in a.iter().enumerate() {
                if !(n == 0 && in_list) {
                    out.push('\n');
                    out.push_str(&pad);
                }
                out.push_str("- ");
                yaml_value(v, depth + 1, true, out);
            }
        }
        Value::Object(_) => out.push_str("{}"),
        Value::Array(_) => out.push_str("[]"),
        // Block text is indented relative to its parent, one level up.
        Value::String(s) => out.push_str(&yaml_scalar(s, &"  ".repeat(depth.saturating_sub(1)))),
        other => out.push_str(&other.to_string()),
    }
}

fn is_block(v: &Value) -> bool {
    matches!(v, Value::Object(m) if !m.is_empty()) || matches!(v, Value::Array(a) if !a.is_empty())
}

fn yaml_scalar(s: &str, pad: &str) -> String {
    let y = serde_yaml_ng::to_string(s).unwrap_or_default();
    let y = y.strip_suffix('\n').unwrap_or(&y);
    if s.contains('\n') {
        // Quoting is unambiguous where block text would be fragile.
        if s.starts_with([' ', '\n', '\t']) || s.ends_with("\n\n") || s.contains('\r') {
            return Value::from(s).to_string();
        }
        let mut l = y.lines();
        let mut r = l.next().unwrap_or("").to_string();
        for line in l {
            r.push('\n');
            if !line.is_empty() {
                r.push_str(pad);
                r.push_str(line);
            }
        }
        return r;
    }
    y.to_string()
}

fn yaml_to_json(v: serde_yaml_ng::Value) -> Res<Value> {
    use serde_yaml_ng::Value as Y;
    Ok(match v {
        Y::Null => Value::Null,
        Y::Bool(b) => b.into(),
        Y::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(x), _, _) => x.into(),
            (_, Some(x), _) => x.into(),
            (_, _, Some(f)) if f.is_finite() => Value::from(f),
            _ => return Err(format!("JSON has no way to write the number {n}.")),
        },
        Y::String(s) => s.into(),
        Y::Sequence(s) => Value::Array(s.into_iter().map(yaml_to_json).collect::<Res<_>>()?),
        Y::Tagged(t) => yaml_to_json(t.value)?,
        Y::Mapping(m) => {
            let mut o = Map::new();
            for (k, v) in m {
                let k = match yaml_to_json(k)? {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                o.insert(k, yaml_to_json(v)?);
            }
            Value::Object(o)
        }
    })
}

fn json_csv(i: &Input) -> Res {
    let t = i.text()?;
    let sep = match i.get("separator") {
        "Semicolon" => b';',
        "Tab" => b'\t',
        "Pipe" => b'|',
        _ => b',',
    };
    let to_csv = match i.get("direction") {
        "JSON to CSV" => true,
        "CSV to JSON" => false,
        _ => t.trim_start().starts_with(['[', '{']),
    };
    let err = |e: csv::Error| format!("Not a valid table: {e}");
    if to_csv {
        let list = match parse_json(&t)? {
            Value::Array(a) => a,
            o @ Value::Object(_) => vec![o],
            _ => return Err("The JSON must be an array of objects.".into()),
        };
        let mut heads: Vec<&str> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for v in &list {
            let o = v
                .as_object()
                .ok_or("Every item in the array must be an object.")?;
            heads.extend(o.keys().map(String::as_str).filter(|k| seen.insert(*k)));
        }
        if heads.is_empty() {
            return Err("There are no fields to write.".into());
        }
        let mut w = csv::WriterBuilder::new()
            .delimiter(sep)
            .from_writer(Vec::new());
        w.write_record(&heads).map_err(err)?;
        for v in &list {
            w.write_record(heads.iter().map(|h| match &v[*h] {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                other => other.to_string(),
            }))
            .map_err(err)?;
        }
        let b = w.into_inner().map_err(|e| e.to_string())?;
        return Ok(Output::text(String::from_utf8_lossy(&b), "").note(format!(
            "{} rows, {} columns",
            list.len(),
            heads.len()
        )));
    }
    let t = t.trim_start_matches('\u{feff}');
    let mut r = csv::ReaderBuilder::new()
        .delimiter(sep)
        .from_reader(t.as_bytes());
    let heads = r.headers().map_err(err)?.clone();
    let mut names = std::collections::HashSet::new();
    if let Some(d) = heads.iter().find(|h| !names.insert(*h)) {
        return Err(format!("The column name “{d}” appears more than once."));
    }
    let types = i.on("types");
    let mut list = Vec::new();
    for rec in r.records() {
        let rec = rec.map_err(err)?;
        list.push(Value::Object(
            heads
                .iter()
                .zip(rec.iter())
                .map(|(h, v)| (h.to_string(), if types { typed(v) } else { v.into() }))
                .collect(),
        ));
    }
    let n = list.len();
    Ok(Output::text(
        serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?,
        "json",
    )
    .note(format!("{n} rows")))
}

/// Values such as 007 are not JSON numbers, so they stay text.
fn typed(v: &str) -> Value {
    match serde_json::from_str::<Value>(v) {
        Ok(x @ (Value::Bool(_) | Value::Number(_))) if v.trim() == v => x,
        _ => v.into(),
    }
}

enum Zone {
    Local,
    Named(chrono_tz::Tz),
}

fn zone(s: &str) -> Res<Zone> {
    match s.trim() {
        "" => Ok(Zone::Local),
        l if l.eq_ignore_ascii_case("local") => Ok(Zone::Local),
        n => chrono_tz::TZ_VARIANTS
            .iter()
            .find(|t| t.name().eq_ignore_ascii_case(n))
            .map(|t| Zone::Named(*t))
            .ok_or_else(|| {
                format!("Unknown time zone “{n}”. Use Local, UTC or a name like Asia/Kathmandu.")
            }),
    }
}

fn parse_date(s: &str, z: &Zone) -> Res<DateTime<Utc>> {
    let bad =
        || "Not a timestamp or date I can read. Try 1700000000 or 2024-05-01 13:45.".to_string();
    if let Ok(n) = s.parse::<i64>() {
        let a = n.unsigned_abs();
        return match a {
            0..=99_999_999_999 => DateTime::from_timestamp(n, 0),
            100_000_000_000..=99_999_999_999_999 => DateTime::from_timestamp_millis(n),
            100_000_000_000_000..=99_999_999_999_999_999 => DateTime::from_timestamp_micros(n),
            _ => Some(DateTime::from_timestamp_nanos(n)),
        }
        .ok_or_else(bad);
    }
    if let Some((w, f)) = s.split_once('.')
        && let (Ok(secs), true) = (
            w.parse::<i64>(),
            !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()),
        )
    {
        let nanos: i64 = format!("{f:0<9}")[..9].parse().map_err(|_| bad())?;
        let nanos = if w.starts_with('-') { -nanos } else { nanos };
        return DateTime::from_timestamp(secs, 0)
            .and_then(|d| d.checked_add_signed(chrono::Duration::nanoseconds(nanos)))
            .ok_or_else(bad);
    }
    if let Ok(d) = DateTime::parse_from_rfc3339(s)
        .or_else(|_| DateTime::parse_from_rfc2822(s))
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S %z"))
    {
        return Ok(d.to_utc());
    }
    let naive = [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
    ]
    .iter()
    .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
    .or_else(|| {
        ["%Y-%m-%d", "%Y/%m/%d"]
            .iter()
            .find_map(|f| NaiveDate::parse_from_str(s, f).ok())
            .and_then(|d| d.and_hms_opt(0, 0, 0))
    })
    .ok_or_else(bad)?;
    match z {
        Zone::Local => Local
            .from_local_datetime(&naive)
            .earliest()
            .map(|d| d.to_utc()),
        Zone::Named(t) => t.from_local_datetime(&naive).earliest().map(|d| d.to_utc()),
    }
    .ok_or_else(|| "That time doesn't exist in this time zone, because the clocks changed.".into())
}

fn timestamp(i: &Input) -> Res {
    let z = zone(i.get("zone"))?;
    let t = i.text()?;
    let u = if t.trim().is_empty() {
        Utc::now()
    } else {
        parse_date(t.trim(), &z)?
    };
    let mut rows = match &z {
        Zone::Local => date_rows(u.with_timezone(&Local), "local time"),
        Zone::Named(n) => date_rows(u.with_timezone(n), n.name()),
    };
    let d = u.signed_duration_since(Utc::now());
    let a = d.num_seconds().unsigned_abs();
    let (n, unit) = match a {
        0..60 => (a, "second"),
        60..3600 => (a / 60, "minute"),
        3600..86400 => (a / 3600, "hour"),
        _ => (a / 86400, "day"),
    };
    let s = if n == 1 { "" } else { "s" };
    rows.extend([
        ("UTC".into(), u.to_rfc3339_opts(SecondsFormat::AutoSi, true)),
        ("Unix seconds".into(), u.timestamp().to_string()),
        ("Unix milliseconds".into(), u.timestamp_millis().to_string()),
        (
            "Unix nanoseconds".into(),
            u.timestamp_nanos_opt()
                .map_or("Out of range".into(), |n| n.to_string()),
        ),
        (
            "Relative".into(),
            if a == 0 {
                "now".into()
            } else if d.num_seconds() < 0 {
                format!("{n} {unit}{s} ago")
            } else {
                format!("in {n} {unit}{s}")
            },
        ),
    ]);
    Ok(Output::rows(rows))
}

fn date_rows<T: TimeZone>(d: DateTime<T>, name: &str) -> Vec<(String, String)>
where
    T::Offset: std::fmt::Display,
{
    vec![
        (
            "Date".into(),
            format!("{} ({name})", d.format("%A, %-d %B %Y, %H:%M:%S %:z")),
        ),
        (
            "ISO 8601".into(),
            d.to_rfc3339_opts(SecondsFormat::AutoSi, false),
        ),
        ("RFC 2822".into(), d.to_rfc2822()),
        (
            "Week and day of year".into(),
            d.format("Week %V, day %-j").to_string(),
        ),
    ]
}

fn number_base(i: &Input) -> Res {
    let t: String = i
        .text()?
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != ',')
        .collect();
    let (neg, body) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(&t)),
    };
    let l = body.to_ascii_lowercase();
    let (radix, digits) = match i.get("base") {
        "Hexadecimal" => (16, l.strip_prefix("0x").unwrap_or(&l)),
        "Octal" => (8, l.strip_prefix("0o").unwrap_or(&l)),
        "Binary" => (2, l.strip_prefix("0b").unwrap_or(&l)),
        "Decimal" => (10, l.as_str()),
        _ => match l.get(..2) {
            Some("0x") => (16, &l[2..]),
            Some("0o") => (8, &l[2..]),
            Some("0b") => (2, &l[2..]),
            _ if l.bytes().any(|b| (b'a'..=b'f').contains(&b)) => (16, l.as_str()),
            _ => (10, l.as_str()),
        },
    };
    if digits.len() > 20_000 {
        return Err("That number is too long.".into());
    }
    let n = (!digits.starts_with(['-', '+']))
        .then(|| BigInt::parse_bytes(digits.as_bytes(), radix))
        .flatten()
        .ok_or_else(|| format!("Not a whole number in base {radix}."))?;
    let n = if neg { -n } else { n };
    let show = |r: u32, size: usize, sep: &str| {
        let s = n.to_str_radix(r);
        let (sign, d) = s.strip_prefix('-').map_or(("", s.as_str()), |d| ("-", d));
        if !i.on("group") {
            return s.clone();
        }
        let first = d.len() % size;
        let mut parts: Vec<&str> = if first > 0 { vec![&d[..first]] } else { vec![] };
        parts.extend(
            d.as_bytes()[first..]
                .chunks(size)
                .map(|c| std::str::from_utf8(c).unwrap_or("")),
        );
        format!("{sign}{}", parts.join(sep))
    };
    Ok(Output::rows(vec![
        ("Decimal".into(), show(10, 3, ",")),
        ("Hexadecimal".into(), show(16, 4, " ").to_uppercase()),
        ("Octal".into(), show(8, 3, " ")),
        ("Binary".into(), show(2, 4, " ")),
        ("Bits needed".into(), n.bits().to_string()),
    ]))
}

fn cron(i: &Input) -> Res {
    let t = i.text()?;
    let c: croner::Cron = t
        .trim()
        .parse()
        .map_err(|e| format!("Not a valid cron expression: {e}"))?;
    let n = i.num("count") as usize;
    fn times<T>(c: &croner::Cron, from: DateTime<T>, n: usize) -> Vec<String>
    where
        T: TimeZone + 'static,
        T::Offset: std::fmt::Display,
        DateTime<T>: croner::CronDateTime,
    {
        c.iter_after(from)
            .take(n)
            .map(|d| d.format("%a %Y-%m-%d %H:%M:%S %:z").to_string())
            .collect()
    }
    let list = match zone(i.get("zone"))? {
        Zone::Local => times(&c, Local::now(), n),
        Zone::Named(z) => times(&c, Utc::now().with_timezone(&z), n),
    };
    let note = if list.is_empty() {
        "This schedule never runs".to_string()
    } else {
        c.describe()
    };
    Ok(Output::text(list.join("\n"), "").note(note))
}
