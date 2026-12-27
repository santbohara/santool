use super::*;
use crate::color::{self, Color, FORMATS};

const fn color_field(label: &'static str) -> Field {
    Field {
        label,
        lang: "",
        file: false,
        color: true,
    }
}

const WRITE_AS: &[&str] = &["HEX", "RGB", "HSL", "OKLCH"];
const EXPORT: &[&str] = &[
    "List",
    "CSS variables",
    "SCSS variables",
    "Tailwind theme",
    "JSON",
    "GIMP palette",
];

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "color-convert",
        name: "Color converter",
        group: "Color",
        about: "Read a color in any notation and see it in all the others.",
        keywords: "colour hex rgb hsl hsv hwb cmyk lab lch oklab oklch css name picker eyedropper",
        inputs: &[color_field(
            "Color, such as #1b8ac4, rgb(27, 138, 196) or tomato",
        )],
        opts: &[],
        run: convert,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "palette",
        name: "Color palette",
        group: "Color",
        about: "Make a palette from one color, or from a random one if you leave it empty.",
        keywords: "colour generator random shades tints harmony complementary analogous triadic tailwind scss css gimp",
        inputs: &[color_field("Color to start from")],
        opts: &[
            choice(
                "scheme",
                "Palette",
                &[
                    "Shades",
                    "Complementary",
                    "Analogous",
                    "Triadic",
                    "Split complementary",
                    "Square",
                ],
            ),
            choice("export", "Export as", EXPORT),
            choice("values", "Written as", WRITE_AS),
            entry("name", "Name", "brand", "brand"),
        ],
        run: palette,
        runs_empty: true,
        secret: false,
    },
    Tool {
        id: "contrast",
        name: "Color contrast",
        group: "Color",
        about: "Check whether text can be read on a background, by the rules of WCAG 2.",
        keywords: "colour accessibility a11y wcag aa aaa ratio readable",
        inputs: &[color_field("Text"), color_field("Background")],
        opts: &[],
        run: contrast,
        runs_empty: false,
        secret: false,
    },
    Tool {
        id: "image-palette",
        name: "Colors of a picture",
        group: "Color",
        about: "Find the main colors of a PNG, JPEG, WebP, GIF or BMP picture.",
        keywords: "colour palette image extract dominant photo logo",
        inputs: &[input("Picture", "")],
        opts: &[
            number("count", "How many", 6, 2, 16),
            choice("export", "Export as", EXPORT),
            choice("values", "Written as", WRITE_AS),
            entry("name", "Name", "picture", "picture"),
        ],
        run: from_picture,
        runs_empty: false,
        secret: false,
    },
];

const CHANGED: &str = "Ordinary screens can't show this color, so this is the nearest one they can";

fn read(s: &str) -> Res<(Color, bool)> {
    color::read(s).ok_or_else(|| {
        let s: String = s.trim().chars().take(40).collect();
        format!(
            "“{s}” isn't a color. Try #1b8ac4, rgb(27, 138, 196), hsl(201, 76%, 44%) or a CSS name."
        )
    })
}

fn tile(c: &Color, title: impl Into<String>, value: impl Into<String>) -> Swatch {
    Swatch {
        color: c.bytes(),
        ink: c.over(&Color::WHITE).ink().bytes(),
        title: title.into(),
        value: value.into(),
    }
}

fn convert(i: &Input) -> Res {
    let (c, changed) = read(&i.text()?)?;
    let mut rows: Vec<_> = FORMATS
        .iter()
        // The same six digits need not be listed three times.
        .filter(|f| !f.0.starts_with("hex-"))
        .map(|f| (f.1.to_string(), (f.2)(&c)))
        .collect();
    let (name, exact) = c.name();
    let label = if exact {
        "CSS name"
    } else {
        "Nearest CSS name"
    };
    rows.push((label.into(), name.into()));
    let mut o = Output::rows(rows);
    o.swatches.push(tile(&c, "", c.hex()));
    Ok(o.note(if changed { CHANGED } else { "" }))
}

fn random_color() -> Res<Color> {
    let b: [u8; 3] = super::generate::random()?;
    let share = |v: u8| v as f64 / 255.0;
    // Middle tones: strong enough to be a color, and neither black nor white.
    let c = Color::from_oklch(
        0.55 + 0.17 * share(b[0]),
        0.10 + 0.10 * share(b[1]),
        360.0 * share(b[2]),
    );
    let [r, g, b, _] = c.bytes();
    Ok(Color::from_bytes([r, g, b]))
}

fn palette(i: &Input) -> Res {
    let text = i.text()?;
    let (base, note) = if text.trim().is_empty() {
        let c = random_color()?;
        (
            c,
            format!("A random color, {}. Refresh for another one", c.hex()),
        )
    } else {
        let (c, changed) = read(&text)?;
        (
            c,
            if changed {
                CHANGED.into()
            } else {
                String::new()
            },
        )
    };
    let base = Color { a: 1.0, ..base };
    let turns: &[f64] = match i.get("scheme") {
        "Complementary" => &[0.0, 180.0],
        "Analogous" => &[-60.0, -30.0, 0.0, 30.0, 60.0],
        "Triadic" => &[0.0, 120.0, 240.0],
        "Split complementary" => &[0.0, 150.0, 210.0],
        "Square" => &[0.0, 90.0, 180.0, 270.0],
        _ => &[],
    };
    let list: Vec<(String, Color)> = if turns.is_empty() {
        let s = base.shades();
        s.iter().map(|(n, c)| (n.to_string(), *c)).collect()
    } else {
        let one = |(n, d): (usize, &f64)| {
            // The given color stays exactly as it was given.
            let c = if *d == 0.0 { base } else { base.turned(*d) };
            ((n + 1).to_string(), c)
        };
        turns.iter().enumerate().map(one).collect()
    };
    let titles = list.iter().map(|c| c.0.clone()).collect();
    Ok(export(i, &list, titles).note(note))
}

/// Writes a palette in the chosen way, and shows it.
fn export(i: &Input, list: &[(String, Color)], titles: Vec<String>) -> Output {
    let format = crate::cli::slug(i.get("values"));
    let write = |c: &Color| color::write(c, &format);
    let mut name = crate::cli::slug(i.get("name"));
    // Names of variables can't start with a digit.
    if !name.starts_with(char::is_alphabetic) {
        name = format!("color-{name}").trim_end_matches('-').into();
    }
    let lines = |start: &str, sep: &str, end: &str| -> String {
        list.iter()
            .map(|(n, c)| format!("{start}{name}-{n}{sep}{}{end}\n", write(c)))
            .collect()
    };
    let (text, lang) = match i.get("export") {
        "CSS variables" => (format!(":root {{\n{}}}", lines("  --", ": ", ";")), "css"),
        "SCSS variables" => (lines("$", ": ", ";"), "scss"),
        "Tailwind theme" => (
            format!("@theme {{\n{}}}", lines("  --color-", ": ", ";")),
            "css",
        ),
        "JSON" => {
            let all: serde_json::Map<_, _> = list
                .iter()
                .map(|(n, c)| (n.clone(), write(c).into()))
                .collect();
            let v = serde_json::json!({ name: all });
            (format!("{v:#}"), "json")
        }
        "GIMP palette" => {
            let mut s = format!("GIMP Palette\nName: {name}\nColumns: {}\n#\n", list.len());
            for (n, c) in list {
                let [r, g, b, _] = c.bytes();
                s += &format!("{r:3} {g:3} {b:3}\t{name}-{n}\n");
            }
            (s, "")
        }
        _ => (list.iter().map(|c| write(&c.1) + "\n").collect(), ""),
    };
    let mut o = Output::text(text.trim_end(), lang);
    o.swatches = list
        .iter()
        .zip(titles)
        .map(|((_, c), t)| tile(c, t, write(c)))
        .collect();
    o
}

fn contrast(i: &Input) -> Res {
    let (a, b) = (i.text()?, i.text_b()?);
    if a.trim().is_empty() || b.trim().is_empty() {
        return Ok(Output::default().note("Enter both colors"));
    }
    let back = read(&b)?.0.over(&Color::WHITE);
    let text = read(&a)?.0.over(&back);
    let ratio = text.contrast(&back);
    let verdict = |needed: f64| {
        let word = if ratio >= needed { "Passes" } else { "Fails" };
        format!("{word}, needs {needed}")
    };
    // Rounded down: 4.499 must not look like a pass.
    let mut rows = vec![
        (
            "Contrast".into(),
            format!("{:.2} : 1", (ratio * 100.0).floor() / 100.0),
        ),
        ("Text (AA)".into(), verdict(4.5)),
        ("Text, strict (AAA)".into(), verdict(7.0)),
        ("Large text (AA)".into(), verdict(3.0)),
        ("Large text, strict (AAA)".into(), verdict(4.5)),
        ("Icons and borders (AA)".into(), verdict(3.0)),
    ];
    let sample = |c: &Color, title: &str| Swatch {
        color: back.bytes(),
        ink: c.bytes(),
        title: title.into(),
        value: c.hex(),
    };
    let mut tiles = vec![sample(&text, "Sample text")];
    for (needed, level) in [(4.5, "AA"), (7.0, "AAA")] {
        if ratio >= needed {
            continue;
        }
        let label = format!("Nearest text color for {level}");
        match text.readable_on(&back, needed) {
            Some(c) => {
                tiles.push(sample(&c, &format!("Passes {level}")));
                rows.push((label, c.hex()));
            }
            None => rows.push((label, "None on this background".into())),
        }
    }
    let mut o = Output::rows(rows);
    o.swatches = tiles;
    Ok(o)
}

fn from_picture(i: &Input) -> Res {
    let p = crate::picture::decode(&i.bytes()?)
        .ok_or("This isn't a picture that can be read. Open a PNG, JPEG, WebP, GIF or BMP file.")?;
    let found = main_colors(&p, i.num("count").clamp(2, 16) as usize);
    if found.is_empty() {
        return Err("This picture is completely transparent.".into());
    }
    let titles = found
        .iter()
        .map(|(_, share)| match (share * 100.0).round() {
            0.0 => "Under 1%".into(),
            p => format!("{p}%"),
        })
        .collect();
    let list: Vec<_> = found
        .iter()
        .enumerate()
        .map(|(n, c)| ((n + 1).to_string(), c.0))
        .collect();
    let size = format!("{} × {} pixels", p.width, p.height);
    Ok(export(i, &list, titles).note(size))
}

/// The colors that cover most of a picture, and how much each one covers.
fn main_colors(p: &crate::picture::Pixels, count: usize) -> Vec<(Color, f64)> {
    struct Group {
        lab: [f64; 3],
        color: Color,
        weight: f64,
    }
    // Similar pixels are counted together first, which keeps large photos fast.
    let step = ((p.width as f64 * p.height as f64 / 250_000.0).sqrt() as usize).max(1);
    let mut near = std::collections::BTreeMap::<u16, [f64; 4]>::new();
    for y in (0..p.height as usize).step_by(step) {
        for x in (0..p.width as usize).step_by(step) {
            let at = (y * p.width as usize + x) * 4;
            let [r, g, b, a] = [0, 1, 2, 3].map(|i| p.rgba[at + i]);
            if a < 128 {
                continue;
            }
            let key = (r as u16 >> 3) << 10 | (g as u16 >> 3) << 5 | b as u16 >> 3;
            let sum = near.entry(key).or_default();
            for (s, v) in sum.iter_mut().zip([r, g, b, 1]) {
                *s += v as f64
            }
        }
    }
    let groups: Vec<Group> = near
        .into_values()
        .map(|[r, g, b, n]| {
            let color = Color::from_bytes([r, g, b].map(|v| (v / n).round() as u8));
            let (l, x, y) = color.oklab();
            Group {
                lab: [l, x, y],
                color,
                weight: n,
            }
        })
        .collect();
    let apart =
        |a: &[f64; 3], b: &[f64; 3]| -> f64 { a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum() };
    let nearest = |centers: &[[f64; 3]], g: &Group| -> (usize, f64) {
        let all = centers.iter().map(|c| apart(c, &g.lab)).enumerate();
        all.min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, f64::MAX))
    };

    // Start from colors that are both common and unlike the ones already chosen.
    let mut centers: Vec<[f64; 3]> = Vec::new();
    while centers.len() < count.min(groups.len()) {
        let score = |g: &Group| g.weight.sqrt() * nearest(&centers, g).1.min(1.0);
        let Some(best) = groups.iter().max_by(|a, b| score(a).total_cmp(&score(b))) else {
            break;
        };
        // Everything left looks the same as something that was already found.
        if !centers.is_empty() && nearest(&centers, best).1 < 0.02 * 0.02 {
            break;
        }
        centers.push(best.lab);
    }
    for _ in 0..12 {
        let mut sums = vec![[0.0; 4]; centers.len()];
        for g in &groups {
            let s = &mut sums[nearest(&centers, g).0];
            for (s, v) in s.iter_mut().zip([g.lab[0], g.lab[1], g.lab[2], 1.0]) {
                *s += v * g.weight
            }
        }
        for (c, [l, a, b, n]) in centers.iter_mut().zip(sums) {
            if n > 0.0 {
                *c = [l / n, a / n, b / n]
            }
        }
    }
    // Show colors that are in the picture, not averages that may not be.
    let mut found = vec![(Color::BLACK, 0.0, 0.0); centers.len()];
    let total: f64 = groups.iter().map(|g| g.weight).sum();
    for g in &groups {
        let (n, d) = nearest(&centers, g);
        let fit = g.weight / (1.0 + d / 0.002);
        let f = &mut found[n];
        if fit > f.1 {
            (f.0, f.1) = (g.color, fit)
        }
        f.2 += g.weight / total;
    }
    found.retain(|f| f.2 > 0.0);
    found.sort_by(|a, b| b.2.total_cmp(&a.2));
    found.into_iter().map(|f| (f.0, f.2)).collect()
}
