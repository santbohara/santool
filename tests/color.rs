//! Colors, checked against the values the CSS specification and WCAG publish.
use santool::color::{Color, FORMATS, read, write};
use santool::detect::detect;
use santool::tool::*;
use santool::tools;

fn c(s: &str) -> Color {
    read(s).unwrap_or_else(|| panic!("can't read {s}")).0
}
fn near(a: (f64, f64, f64), b: (f64, f64, f64), by: f64) {
    let far = [(a.0, b.0), (a.1, b.1), (a.2, b.2)];
    assert!(far.iter().all(|(x, y)| (x - y).abs() <= by), "{a:?} {b:?}");
}
fn run(id: &str, a: &str, b: &str, opts: &[(&'static str, &str)]) -> Res {
    let t = tools::find(id).unwrap();
    let mut i = Input::new(t, a, b);
    for (k, v) in opts {
        assert!(t.opts.iter().any(|o| o.id == *k), "{id} has no option {k}");
        i = i.with(k, v);
    }
    (t.run)(&i)
}
fn row(o: &Output, k: &str) -> String {
    let found = o.rows.iter().find(|r| r.0 == k);
    found
        .unwrap_or_else(|| panic!("no {k}: {:?}", o.rows))
        .1
        .clone()
}

#[test]
fn published_values() {
    // CSS Color 4, sections 9 and 10.
    near(c("#ff0000").lab(), (54.29, 80.80, 69.89), 0.02);
    near(c("green").lab(), (46.2775, -47.5621, 48.5837), 0.02);
    near(c("#ff0000").oklch(), (0.62796, 0.25768, 29.234), 0.001);
    near(c("green").oklch(), (0.51975, 0.17686, 142.495), 0.01);
    near(c("#0000ff").oklch(), (0.45201, 0.31321, 264.052), 0.01);
    near(c("white").oklch(), (1.0, 0.0, 0.0), 0.0001);
    near(c("#ff0000").hsl(), (0.0, 1.0, 0.5), 1e-9);
    near(c("#808000").hsl(), (60.0, 1.0, 0.251), 0.001);
    assert_eq!(c("rebeccapurple").hex(), "#663399");
    assert_eq!(c("hwb(90 20% 40%)").hex(), "#669933");
}

#[test]
fn every_notation_reads_back() {
    let mut seen = 0;
    for r in (0..=255).step_by(17) {
        for g in (0..=255).step_by(15) {
            for b in [0u8, 1, 27, 128, 200, 254, 255] {
                let color = Color::from_bytes([r as u8, g as u8, b]);
                for (id, _, f) in FORMATS.iter().filter(|f| f.0 != "cmyk") {
                    let text = f(&color);
                    let (back, changed) = read(&text).unwrap_or_else(|| panic!("{id}: {text}"));
                    // The last decimal of these can be worth one step of 255.
                    let by = u8::from(id.contains("lab") || id.contains("lch"));
                    let far = back
                        .bytes()
                        .iter()
                        .zip(color.bytes())
                        .any(|(a, b)| a.abs_diff(b) > by);
                    assert!(
                        !far,
                        "{id}: {text} became {}, not {}",
                        back.hex(),
                        color.hex()
                    );
                    assert!(!changed, "{id}: {text}");
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 10_000);
}

#[test]
fn ways_of_writing() {
    let want = [27, 138, 196, 255];
    for s in [
        "#1B8AC4",
        "1b8ac4",
        "0x1b8ac4",
        "#1b8ac4ff",
        "rgb(27, 138, 196)",
        "rgb(27 138 196)",
        "RGB( 27 , 138 , 196 )",
        "27, 138, 196",
        "27 138 196",
        "color: #1b8ac4;",
        "  '#1b8ac4' ",
        "color(srgb 0.105882 0.541176 0.768627)",
    ] {
        assert_eq!(c(s).bytes(), want, "{s}");
    }
    assert_eq!(c("#fa0").hex(), "#ffaa00");
    assert_eq!(c("#fa08").hex(), "#ffaa0088");
    assert_eq!(c("rgba(255, 0, 0, 0.5)").hex(), "#ff000080");
    assert_eq!(c("rgb(100% 0% 0% / 50%)").hex(), "#ff000080");
    assert_eq!(c("hsl(0.5turn 100% 50%)").hex(), "#00ffff");
    assert_eq!(c("hsl(-120, 100%, 50%)").hex(), "#0000ff");
    assert_eq!(c("cmyk(0%, 100%, 100%, 0%)").hex(), "#ff0000");
    assert_eq!(c("cmyk(0, 50, 100, 20)").hex(), "#cc6600");
    assert_eq!(c("transparent").bytes(), [0, 0, 0, 0]);
    assert_eq!(c("oklch(none none none)").hex(), "#000000");
    for s in [
        "",
        "#",
        "#12",
        "#12345",
        "#gggggg",
        "blurple",
        "rgb(1, 2)",
        "rgb(1, 2, 3",
        "rgb(1, 2, 3, 4, 5)",
        "rgb(a, b, c)",
        "hsl(10px, 1%, 1%)",
        "rgb(nan, inf, 0)",
        "url(#fff)",
        "é(1,2,3)",
        "#ééé",
    ] {
        assert!(read(s).is_none(), "{s}");
    }
    let half = Color {
        a: 0.5,
        ..c("#1b8ac4")
    };
    assert_eq!(write(&half, "rgb"), "rgba(27, 138, 196, 0.5)");
    assert_eq!(write(&half, "hex"), "#1b8ac480");
    assert_eq!(write(&half, "hex-bare"), "1b8ac480");
    assert_eq!(write(&c("#1b8ac4"), "hex-upper"), "#1B8AC4");
    assert_eq!(write(&c("#1b8ac4"), "no such format"), "#1b8ac4");
}

#[test]
fn colors_no_screen_shows() {
    let (green, changed) = read("oklch(70% 0.4 150)").unwrap();
    assert!(changed);
    let (l, _, h) = green.oklch();
    // Weaker, but still as light, and still the same green.
    assert!((l - 0.7).abs() < 0.01 && (h - 150.0).abs() < 1.5, "{l} {h}");
    assert!(
        run("color-convert", "oklch(70% 0.4 150)", "", &[])
            .unwrap()
            .note
            .contains("nearest")
    );
    assert!(
        run("color-convert", "#1b8ac4", "", &[])
            .unwrap()
            .note
            .is_empty()
    );
}

#[test]
fn converter() {
    let o = run("color-convert", "#1b8ac4", "", &[]).unwrap();
    assert_eq!(row(&o, "HEX"), "#1b8ac4");
    assert_eq!(row(&o, "RGB"), "rgb(27, 138, 196)");
    assert_eq!(row(&o, "HSL"), "hsl(200.6, 75.8%, 43.7%)");
    assert_eq!(row(&o, "CMYK"), "cmyk(86%, 30%, 0%, 23%)");
    assert_eq!(o.swatches[0].color, [27, 138, 196, 255]);
    let o = run("color-convert", "tomato", "", &[]).unwrap();
    assert_eq!(row(&o, "CSS name"), "tomato");
    assert_eq!(
        row(
            &run("color-convert", "#ff6348", "", &[]).unwrap(),
            "Nearest CSS name"
        ),
        "tomato"
    );
    assert!(
        run("color-convert", "nonsense", "", &[])
            .unwrap_err()
            .contains("nonsense")
    );
}

#[test]
fn contrast_by_the_rules() {
    fn ratio(a: &str, b: &str) -> f64 {
        c(a).contrast(&c(b))
    }
    assert!((ratio("black", "white") - 21.0).abs() < 1e-9);
    // The best known edge: #767676 passes on white, #777777 does not.
    assert!(ratio("#767676", "white") >= 4.5 && ratio("#777777", "white") < 4.5);
    let o = run("contrast", "#777", "white", &[]).unwrap();
    assert_eq!(row(&o, "Contrast"), "4.47 : 1");
    assert_eq!(row(&o, "Text (AA)"), "Fails, needs 4.5");
    assert_eq!(row(&o, "Large text (AA)"), "Passes, needs 3");
    for (text, back) in [
        ("#777", "white"),
        ("#1b8ac4", "white"),
        ("#1b8ac4", "#222"),
        ("yellow", "#eee"),
    ] {
        let o = run("contrast", text, back, &[]).unwrap();
        for (level, needed) in [("AA", 4.5), ("AAA", 7.0)] {
            let label = format!("Nearest text color for {level}");
            if let Some((_, hex)) = o.rows.iter().find(|r| r.0 == label) {
                assert!(ratio(hex, back) >= needed, "{text} on {back}: {hex}");
            }
        }
    }
    // Nothing reaches 7 on a middle grey.
    let o = run("contrast", "red", "#808080", &[]).unwrap();
    assert_eq!(
        row(&o, "Nearest text color for AAA"),
        "None on this background"
    );
    // What is seen through half transparent black on white is grey.
    let o = run("contrast", "#00000080", "white", &[]).unwrap();
    assert!(row(&o, "Contrast").starts_with("4.0"), "{:?}", o.rows);
    assert_eq!(
        run("contrast", "red", "", &[]).unwrap().note,
        "Enter both colors"
    );
}

#[test]
fn palettes() {
    for base in [
        "#1b8ac4", "tomato", "#ffff00", "#000080", "white", "black", "#777",
    ] {
        let o = run("palette", base, "", &[]).unwrap();
        let list: Vec<&str> = o.text.lines().collect();
        assert_eq!(list.len(), 11, "{base}");
        assert!(
            list.contains(&c(base).hex().as_str()),
            "{base} is missing: {list:?}"
        );
        let light: Vec<f64> = list.iter().map(|s| c(s).oklch().0).collect();
        assert!(
            light.windows(2).all(|w| w[0] >= w[1] - 0.004),
            "{base}: {light:?}"
        );
    }
    let o = run("palette", "red", "", &[("scheme", "Triadic")]).unwrap();
    assert_eq!(o.swatches.len(), 3);
    assert_eq!(o.text.lines().next(), Some("#ff0000"));

    let css = run(
        "palette",
        "#1b8ac4",
        "",
        &[("export", "CSS variables"), ("name", "My Brand!")],
    )
    .unwrap();
    assert!(
        css.text.starts_with(":root {\n  --my-brand-50: #"),
        "{}",
        css.text
    );
    assert!(css.text.ends_with(";\n}"));
    let digits = run(
        "palette",
        "red",
        "",
        &[("export", "SCSS variables"), ("name", "2024")],
    )
    .unwrap();
    assert!(
        digits.text.starts_with("$color-2024-50: #"),
        "{}",
        digits.text
    );
    let tw = run(
        "palette",
        "red",
        "",
        &[("export", "Tailwind theme"), ("values", "OKLCH")],
    )
    .unwrap();
    assert!(
        tw.text.starts_with("@theme {\n  --color-brand-50: oklch("),
        "{}",
        tw.text
    );
    let json = run("palette", "red", "", &[("export", "JSON")])
        .unwrap()
        .text;
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["brand"].as_object().unwrap().len(), 11);
    let gimp = run("palette", "red", "", &[("export", "GIMP palette")])
        .unwrap()
        .text;
    assert!(
        gimp.starts_with("GIMP Palette\nName: brand\n") && gimp.contains("255   0   0\tbrand-")
    );

    // Without a color it makes one up, another one each time.
    let some: std::collections::HashSet<_> = (0..8)
        .map(|_| run("palette", "", "", &[]).unwrap().text)
        .collect();
    assert!(some.len() > 5);
}

#[test]
fn colors_of_a_picture() {
    let mut i = image::RgbaImage::new(100, 100);
    for (x, _, p) in i.enumerate_pixels_mut() {
        *p = image::Rgba(match x {
            0..60 => [27, 138, 196, 255],
            60..90 => [255, 99, 71, 255],
            90..95 => [255, 255, 255, 255],
            _ => [0, 0, 0, 0],
        });
    }
    let mut png = std::io::Cursor::new(Vec::new());
    i.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let path = std::env::temp_dir().join(format!("santool-colors-{}.png", std::process::id()));
    std::fs::write(&path, png.into_inner()).unwrap();
    let t = tools::find("image-palette").unwrap();
    let mut input = Input::new(t, "", "");
    input.a = Data::File(path.clone());
    let o = (t.run)(&input).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(o.text, "#1b8ac4\n#ff6347\n#ffffff");
    assert_eq!(
        o.swatches
            .iter()
            .map(|s| s.title.as_str())
            .collect::<Vec<_>>(),
        ["63%", "32%", "5%"]
    );
    assert!(run("image-palette", "not a picture", "", &[]).is_err());
}

#[test]
fn copied_colors_are_recognised() {
    for s in [
        "#1b8ac4",
        "#fa0",
        "#1b8ac4;",
        "rgb(1, 2, 3)",
        "oklch(60% 0.1 200)",
        "hsl(1 2% 3%)",
    ] {
        assert_eq!(detect(s), Some("color-convert"), "{s}");
    }
    for s in [
        "#123",
        "#1",
        "red",
        "print(1, 2, 3)",
        "f(1)",
        "123456",
        "# title",
    ] {
        assert_ne!(detect(s), Some("color-convert"), "{s}");
    }
}

#[test]
fn names_as_people_write_them() {
    for (css, name) in [
        ("lightsteelblue", "Light steel blue"),
        ("lightgoldenrodyellow", "Light goldenrod yellow"),
        ("darkolivegreen", "Dark olive green"),
        ("mediumspringgreen", "Medium spring green"),
        ("cornflowerblue", "Cornflower blue"),
        ("cornsilk", "Cornsilk"),
        ("whitesmoke", "White smoke"),
        ("palevioletred", "Pale violet red"),
        ("violet", "Violet"),
        ("orangered", "Orange red"),
        ("tomato", "Tomato"),
        ("limegreen", "Lime green"),
        ("lime", "Lime"),
        ("navajowhite", "Navajo white"),
        ("seashell", "Seashell"),
        ("blueviolet", "Blue violet"),
    ] {
        assert_eq!(santool::color::spoken(css), name);
    }
}

#[test]
fn greys_are_called_grey() {
    for (hex, words) in [
        ("#ffffff", "White"),
        ("#faf9fa", "Off-white"),
        ("#d6d6d8", "Light gray"),
        ("#808080", "Gray"),
        ("#4a4a4d", "Dark gray"),
        ("#1d1d20", "Very dark gray"),
        ("#000000", "Black"),
        ("#ff6348", "Tomato"),
        ("#000080", "Navy"),
        ("#a8c7d2", "Light steel blue"),
    ] {
        assert_eq!(c(hex).words(), words, "{hex}");
    }
}
