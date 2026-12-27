//! Guesses which tool suits a piece of text. Runs locally on the given text only.
use crate::tools::{convert::parse_json, encode::b64_decode, format::check_xml};

pub fn detect(t: &str) -> Option<&'static str> {
    let t = t.trim();
    if t.is_empty() || t.len() > 2_000_000 {
        return None;
    }
    let one_line = !t.contains('\n');
    let jwt = t.strip_prefix("Bearer ").unwrap_or(t);
    if jwt.starts_with("eyJ") && jwt.split('.').count() == 3 && !jwt.contains(char::is_whitespace) {
        return Some("jwt");
    }
    if t.contains("-----BEGIN CERTIFICATE-----") {
        return Some("certificate");
    }
    if t.starts_with("data:image/") {
        return Some("base64-image");
    }
    if t.starts_with(['{', '[']) && parse_json(t).is_ok() {
        return Some("json");
    }
    if t.starts_with('<') && check_xml(t).is_ok() {
        return Some("xml");
    }
    if t.starts_with("H4sI") && b64_decode(t).is_ok() {
        return Some("gzip");
    }
    if one_line {
        // HEX needs its #, and a short one a letter: "#123" is mostly a number of something.
        let css = t.trim_end_matches(';');
        let hex = css.strip_prefix('#').is_some_and(|h| {
            matches!(h.len(), 6 | 8)
                || (matches!(h.len(), 3 | 4) && h.contains(|c: char| c.is_ascii_alphabetic()))
        });
        if (hex || (css.contains('(') && css.ends_with(')'))) && crate::color::read(css).is_some() {
            return Some("color-convert");
        }
        let digits = t.bytes().all(|b| b.is_ascii_digit());
        if (digits && matches!(t.len(), 10 | 13))
            || (t.len() >= 19 && chrono::DateTime::parse_from_rfc3339(t).is_ok())
        {
            return Some("timestamp");
        }
        if t.len() > 2
            && (t.starts_with("0x") || t.starts_with("0b"))
            && t[2..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some("number-base");
        }
        if t.contains(['*', '/'])
            && matches!(t.split_whitespace().count(), 5 | 6)
            && t.parse::<croner::Cron>().is_ok()
        {
            return Some("cron");
        }
        let pct = t
            .as_bytes()
            .windows(3)
            .filter(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
            .count();
        if pct >= 2 && !t.contains(' ') {
            return Some("url");
        }
    }
    let first = t.split_whitespace().next()?.to_ascii_uppercase();
    let upper = t
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_uppercase();
    if (first == "SELECT" && upper.contains(" FROM "))
        || (first == "WITH" && upper.contains(" AS (") && upper.contains("SELECT "))
        || upper.starts_with("INSERT INTO ")
        || upper.starts_with("CREATE TABLE ")
        || (first == "UPDATE" && upper.contains(" SET "))
        || upper.starts_with("DELETE FROM ")
    {
        return Some("sql");
    }
    // Ordinary words are often valid Base64 too, so ask for length and readable contents.
    if t.len() >= 16
        && !t.contains(' ')
        && t.contains(|c: char| c.is_ascii_digit() || c == '=')
        && t.contains(|c: char| c.is_ascii_uppercase())
        && b64_decode(t)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .is_some_and(|s| s.chars().all(|c| !c.is_control() || c.is_whitespace()))
    {
        return Some("base64");
    }
    None
}
