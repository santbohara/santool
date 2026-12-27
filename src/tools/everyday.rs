//! Tools brought over from Sanly: Nepali dates, land area, units, calculator.
use super::nepali_table::{FIRST_YEAR, YEARS};
use super::*;
use crate::calc;
use chrono::{Datelike, Days, Local, NaiveDate};

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "nepali-date",
        name: "Nepali date",
        group: "Nepal & everyday",
        about: "Convert between Nepali (BS) and English (AD) dates. Leave empty for today.",
        keywords: "bikram sambat bs ad miti calendar converter nepal",
        inputs: &[Field {
            label: "Date, such as 2026-12-24",
            lang: "",
            file: false,
            color: false,
        }],
        opts: &[choice(
            "from",
            "The date is",
            &["English (AD)", "Nepali (BS)"],
        )],
        run: nepali_date,
        runs_empty: true,
        secret: false,
    },
    Tool {
        id: "land-area",
        name: "Nepal land area",
        group: "Nepal & everyday",
        about: "Convert land between the hill system, the Terai system and metric units.",
        keywords: "ropani aana anna paisa daam bigha kattha dhur sq ft feet metre acre hectare jagga",
        inputs: &[Field {
            label: "Amount, such as 5-3-2-1 or 1200",
            lang: "",
            file: false,
            color: false,
        }],
        opts: &[choice(
            "from",
            "The amount is in",
            &[
                "Ropani-Aana-Paisa-Daam",
                "Bigha-Kattha-Dhur",
                "Square metres",
                "Square feet",
                "Acres",
                "Hectares",
            ],
        )],
        run: land_area,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "units",
        name: "Units",
        group: "Nepal & everyday",
        about: "Type an amount with its unit to see it in every matching unit: length, weight, area, volume, data, speed, time and temperature.",
        keywords: "convert length mass weight volume data bytes speed temperature tola km mile kg celsius",
        inputs: &[Field {
            label: "Amount and unit, such as 10 km, 5 tola or 72 f",
            lang: "",
            file: false,
            color: false,
        }],
        opts: &[],
        run: units,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "calculator",
        name: "Calculator",
        group: "Nepal & everyday",
        about: "Work out one calculation per line, such as 15% of 2400 or sqrt(2) * 10.",
        keywords: "math calculate sum percent",
        inputs: &[input("Calculations", "")],
        opts: &[],
        run: calculator,
        runs_empty: false,
        secret: false,
    },
];

pub type Bs = (i32, u32, u32);

const MONTHS: [(&str, &str); 12] = [
    ("Baisakh", "बैशाख"),
    ("Jestha", "जेठ"),
    ("Asar", "असार"),
    ("Shrawan", "साउन"),
    ("Bhadra", "भदौ"),
    ("Ashwin", "असोज"),
    ("Kartik", "कात्तिक"),
    ("Mangsir", "मंसिर"),
    ("Poush", "पुस"),
    ("Magh", "माघ"),
    ("Falgun", "फागुन"),
    ("Chaitra", "चैत"),
];
const WEEKDAYS: [&str; 7] = [
    "आइतबार",
    "सोमबार",
    "मंगलबार",
    "बुधबार",
    "बिहीबार",
    "शुक्रबार",
    "शनिबार",
];
/// Month lengths after this year are calculated ahead of the official calendar.
const LAST_PUBLISHED: i32 = 2083;

fn month_days(bits: u32, month: u32) -> u32 {
    29 + ((bits >> (2 * (month - 1))) & 3)
}
fn year_days(bits: u32) -> u32 {
    (1..=12).map(|m| month_days(bits, m)).sum()
}
/// 1 Baisakh 2000 BS.
fn epoch() -> NaiveDate {
    NaiveDate::from_ymd_opt(1943, 4, 14).unwrap_or_default()
}

pub fn ad_to_bs(ad: NaiveDate) -> Option<Bs> {
    let mut left = u32::try_from(ad.signed_duration_since(epoch()).num_days()).ok()?;
    for (i, &bits) in YEARS.iter().enumerate() {
        if left >= year_days(bits) {
            left -= year_days(bits);
            continue;
        }
        for m in 1..=12 {
            if left < month_days(bits, m) {
                return Some((FIRST_YEAR + i as i32, m, left + 1));
            }
            left -= month_days(bits, m);
        }
    }
    None
}

pub fn bs_to_ad((y, m, d): Bs) -> Option<NaiveDate> {
    let n = usize::try_from(y.checked_sub(FIRST_YEAR)?).ok()?;
    let bits = *YEARS.get(n)?;
    if !(1..=12).contains(&m) || d == 0 || d > month_days(bits, m) {
        return None;
    }
    let days = YEARS[..n].iter().map(|&b| year_days(b)).sum::<u32>()
        + (1..m).map(|x| month_days(bits, x)).sum::<u32>()
        + d
        - 1;
    epoch().checked_add_days(Days::new(days.into()))
}

/// Accepts Devanagari digits as well.
fn latin(t: &str) -> String {
    t.chars()
        .map(|c| match c {
            '०'..='९' => (b'0' + (c as u32 - '०' as u32) as u8) as char,
            c => c,
        })
        .collect()
}
fn devanagari(t: impl ToString) -> String {
    t.to_string()
        .chars()
        .map(|c| {
            c.to_digit(10)
                .and_then(|d| char::from_u32('०' as u32 + d))
                .unwrap_or(c)
        })
        .collect()
}

fn nepali_date(i: &Input) -> Res {
    let t = latin(i.text()?.trim());
    let from_bs = i.get("from") == "Nepali (BS)";
    let ad = if t.is_empty() {
        Local::now().date_naive()
    } else {
        let p: Vec<u32> = t
            .split(['-', '/', '.', ' '])
            .filter(|s| !s.is_empty())
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| "Write the date as year-month-day, such as 2026-12-24.")?;
        let [y, m, d] = p[..] else {
            return Err("Write the date as year-month-day, such as 2026-12-24.".into());
        };
        if from_bs {
            let last = FIRST_YEAR + YEARS.len() as i32 - 1;
            if !(FIRST_YEAR..=last).contains(&(y as i32)) {
                return Err(format!(
                    "Nepali years from {FIRST_YEAR} to {last} are supported."
                ));
            }
            bs_to_ad((y as i32, m, d)).ok_or("That day doesn't exist in the Nepali calendar.")?
        } else {
            NaiveDate::from_ymd_opt(y as i32, m, d)
                .ok_or("That day doesn't exist in the English calendar.")?
        }
    };
    let last = epoch() + Days::new(YEARS.iter().map(|&b| u64::from(year_days(b))).sum::<u64>() - 1);
    let (y, m, d) = ad_to_bs(ad).ok_or_else(|| format!("English dates from {} to {last} are supported. For a Nepali date, change “The date is”.", epoch()))?;
    let (name, nep) = MONTHS[m as usize - 1];
    let away = ad
        .signed_duration_since(Local::now().date_naive())
        .num_days();
    let o = Output::rows(vec![
        ("Nepali date (BS)".into(), format!("{y:04}-{m:02}-{d:02}")),
        (
            "Nepali date in words".into(),
            format!("{}, {d} {name} {y}", ad.format("%A")),
        ),
        (
            "नेपाली मिति".into(),
            format!(
                "{} {nep} {}, {}",
                devanagari(y),
                devanagari(d),
                WEEKDAYS[ad.weekday().num_days_from_sunday() as usize]
            ),
        ),
        ("English date (AD)".into(), ad.to_string()),
        (
            "English date in words".into(),
            ad.format("%A, %-d %B %Y").to_string(),
        ),
        (
            "Days in this Nepali month".into(),
            month_days(YEARS[(y - FIRST_YEAR) as usize], m).to_string(),
        ),
        (
            "From today".into(),
            match away {
                0 => "today".into(),
                1 => "tomorrow".into(),
                -1 => "yesterday".into(),
                n if n > 0 => format!("in {n} days"),
                n => format!("{} days ago", -n),
            },
        ),
    ]);
    Ok(if y > LAST_PUBLISHED {
        o.note("Later Nepali years are estimates until the official calendar is published, and may be a day off")
    } else {
        o
    })
}

const SQFT: f64 = 0.092_903_04;
const ROPANI: f64 = 5476.0 * SQFT;
const BIGHA: f64 = 72_900.0 * SQFT;

/// Splits an amount of the smallest unit, carrying correctly after rounding.
fn split(total: f64, sizes: &[u64]) -> String {
    let hundredths = (total * 100.0).round() as u64;
    let (mut left, mut out) = (hundredths / 100, Vec::new());
    for &s in sizes {
        out.push((left / s).to_string());
        left %= s;
    }
    let f = hundredths % 100;
    let tail = if f == 0 {
        left.to_string()
    } else {
        format!("{left}.{f:02}").trim_end_matches('0').to_string()
    };
    out.push(tail);
    out.join("-")
}

fn land_area(i: &Input) -> Res {
    let t = latin(i.text()?.trim()).replace(',', "");
    let from = i.get("from");
    let parts: Vec<f64> = t
        .split('-')
        .map(|p| {
            p.trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n >= 0.0)
        })
        .collect::<Option<_>>()
        .ok_or("Write the amount as a number, or as parts joined with dashes, such as 5-3-2-1.")?;
    let sum = |sizes: &[f64]| {
        if parts.len() <= sizes.len() {
            Ok(parts.iter().zip(sizes).map(|(a, b)| a * b).sum::<f64>())
        } else {
            Err(format!(
                "There are too many parts: {from} has {}.",
                sizes.len()
            ))
        }
    };
    let m2 = match from {
        "Bigha-Kattha-Dhur" => sum(&[BIGHA, BIGHA / 20.0, BIGHA / 400.0])?,
        "Square metres" => sum(&[1.0])?,
        "Square feet" => sum(&[SQFT])?,
        "Acres" => sum(&[4_046.856_422_4])?,
        "Hectares" => sum(&[10_000.0])?,
        _ => sum(&[ROPANI, ROPANI / 16.0, ROPANI / 64.0, ROPANI / 256.0])?,
    };
    if m2 > 1e13 {
        return Err("That is larger than any piece of land.".into());
    }
    let n = |v: f64| calc::format((v * 1e4).round() / 1e4);
    Ok(Output::rows(vec![
        (
            "Ropani-Aana-Paisa-Daam".into(),
            split(m2 / ROPANI * 256.0, &[256, 16, 4]),
        ),
        (
            "Bigha-Kattha-Dhur".into(),
            split(m2 / BIGHA * 400.0, &[400, 20]),
        ),
        ("Square metres".into(), n(m2)),
        ("Square feet".into(), n(m2 / SQFT)),
        ("Ropani".into(), n(m2 / ROPANI)),
        ("Aana".into(), n(m2 / ROPANI * 16.0)),
        ("Bigha".into(), n(m2 / BIGHA)),
        ("Kattha".into(), n(m2 / BIGHA * 20.0)),
        ("Dhur".into(), n(m2 / BIGHA * 400.0)),
        ("Acres".into(), n(m2 / 4_046.856_422_4)),
        ("Hectares".into(), n(m2 / 10_000.0)),
    ]))
}

/// Each kind of quantity: its units, their size, and the names they can be typed as.
type Unit = (&'static str, f64, &'static [&'static str]);
const KINDS: &[&[Unit]] = &[
    &[
        ("Millimetres", 0.001, &["mm"]),
        ("Centimetres", 0.01, &["cm"]),
        ("Metres", 1.0, &["m", "meter", "meters", "metre", "metres"]),
        ("Kilometres", 1000.0, &["km", "kms"]),
        ("Inches", 0.0254, &["in", "inch", "inches"]),
        ("Feet", 0.3048, &["ft", "foot", "feet"]),
        ("Yards", 0.9144, &["yd", "yard", "yards"]),
        ("Miles", 1609.344, &["mi", "mile", "miles"]),
    ],
    &[
        ("Milligrams", 1e-6, &["mg"]),
        ("Grams", 0.001, &["g", "gram", "grams"]),
        ("Kilograms", 1.0, &["kg", "kgs"]),
        ("Tonnes", 1000.0, &["t", "tonne", "tonnes"]),
        ("Ounces", 0.028_349_523_125, &["oz", "ounce", "ounces"]),
        ("Pounds", 0.453_592_37, &["lb", "lbs", "pound", "pounds"]),
        ("Tola", 0.011_663_8, &["tola"]),
    ],
    &[
        ("Square metres", 1.0, &["m2", "sqm"]),
        ("Square kilometres", 1e6, &["km2", "sqkm"]),
        ("Square feet", SQFT, &["ft2", "sqft"]),
        ("Acres", 4_046.856_422_4, &["acre", "acres"]),
        ("Hectares", 1e4, &["ha", "hectare", "hectares"]),
        ("Ropani", ROPANI, &["ropani"]),
        ("Aana", ROPANI / 16.0, &["aana", "anna"]),
        ("Paisa", ROPANI / 64.0, &["paisa"]),
        ("Daam", ROPANI / 256.0, &["daam", "dam"]),
        ("Bigha", BIGHA, &["bigha"]),
        ("Kattha", BIGHA / 20.0, &["kattha"]),
        ("Dhur", BIGHA / 400.0, &["dhur"]),
    ],
    &[
        ("Millilitres", 0.001, &["ml"]),
        ("Litres", 1.0, &["l", "liter", "liters", "litre", "litres"]),
        ("US gallons", 3.785_411_784, &["gal", "gallon", "gallons"]),
        ("US cups", 0.236_588_236_5, &["cup", "cups"]),
        ("US fluid ounces", 0.029_573_529_562_5, &["floz"]),
    ],
    &[
        ("Bytes", 1.0, &["b", "byte", "bytes"]),
        ("Kilobytes (1000)", 1e3, &["kb"]),
        ("Megabytes (1000²)", 1e6, &["mb"]),
        ("Gigabytes (1000³)", 1e9, &["gb"]),
        ("Terabytes (1000⁴)", 1e12, &["tb"]),
        ("Kibibytes (1024)", 1024.0, &["kib"]),
        ("Mebibytes (1024²)", 1_048_576.0, &["mib"]),
        ("Gibibytes (1024³)", 1_073_741_824.0, &["gib"]),
        ("Tebibytes (1024⁴)", 1_099_511_627_776.0, &["tib"]),
    ],
    &[
        ("Metres per second", 1.0, &["m/s", "mps"]),
        ("Kilometres per hour", 1.0 / 3.6, &["km/h", "kmh", "kph"]),
        ("Miles per hour", 0.447_04, &["mph"]),
        ("Knots", 1852.0 / 3600.0, &["knot", "knots"]),
    ],
    &[
        ("Milliseconds", 0.001, &["ms"]),
        ("Seconds", 1.0, &["s", "sec", "secs", "second", "seconds"]),
        ("Minutes", 60.0, &["min", "mins", "minute", "minutes"]),
        ("Hours", 3600.0, &["h", "hr", "hrs", "hour", "hours"]),
        ("Days", 86_400.0, &["d", "day", "days"]),
        ("Weeks", 604_800.0, &["week", "weeks"]),
    ],
];

fn units(i: &Input) -> Res {
    let t = latin(i.text()?.trim())
        .to_lowercase()
        .replace('²', "2")
        .replace('°', " ");
    // "10 km to mi" is fine too; every unit is shown anyway.
    let t = t.split(" to ").next().unwrap_or("").trim();
    let help = "Type an amount and a unit, such as 10 km, 5 tola, 3 ropani or 72 f.";
    let amount = |name: &str| -> Option<f64> {
        let a = t.strip_suffix(name)?.trim_end();
        calc::evaluate(a)
            .or_else(|| a.replace(',', "").parse().ok())
            .filter(|v: &f64| v.is_finite())
    };
    let show = |v: f64| {
        let r = (v * 1e6).round() / 1e6;
        calc::format(if r == 0.0 { v } else { r })
    };
    for (names, k) in [
        (&["c", "celsius"][..], 0),
        (&["f", "fahrenheit"][..], 1),
        (&["k", "kelvin"][..], 2),
    ] {
        if let Some(v) = names.iter().find_map(|n| amount(n)) {
            let c = match k {
                1 => (v - 32.0) * 5.0 / 9.0,
                2 => v - 273.15,
                _ => v,
            };
            if c < -273.15 - 1e-9 {
                return Err("That is below absolute zero.".into());
            }
            return Ok(Output::rows(vec![
                ("Celsius".into(), show(c)),
                ("Fahrenheit".into(), show(c * 9.0 / 5.0 + 32.0)),
                ("Kelvin".into(), show(c + 273.15)),
            ]));
        }
    }
    // The longest name wins, so that "5 min" isn't read as "5 mi" and "n".
    let (_, kind, v) = KINDS
        .iter()
        .flat_map(|k| {
            k.iter()
                .flat_map(move |u| u.2.iter().map(move |n| (*n, *k, u.1)))
        })
        .filter_map(|(n, k, size)| Some((n.len(), k, amount(n)? * size)))
        .max_by_key(|x| x.0)
        .ok_or(help)?;
    Ok(Output::rows(
        kind.iter()
            .map(|(n, size, _)| (n.to_string(), show(v / size)))
            .collect(),
    ))
}

fn calculator(i: &Input) -> Res {
    let t = latin(&i.text()?);
    let lines: Vec<String> = t
        .lines()
        .map(|l| {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                return l.to_string();
            }
            match calc::evaluate(l).or_else(|| l.replace(',', "").parse().ok()) {
                Some(v) => calc::format(v),
                None => "?".into(),
            }
        })
        .collect();
    let bad = lines.iter().filter(|l| *l == "?").count();
    let sum: f64 = lines.iter().filter_map(|l| l.parse::<f64>().ok()).sum();
    let note = if bad > 0 {
        "Lines marked ? aren't calculations I can read".into()
    } else if lines.len() > 1 {
        format!("Total: {}", calc::format(sum))
    } else {
        String::new()
    };
    Ok(Output::text(lines.join("\n"), "").note(note))
}
