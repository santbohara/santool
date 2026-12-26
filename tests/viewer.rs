//! What the Markdown reader makes of a file, without opening a window.
use santool::markdown::{anchor, document, plain};
use santool::picture::{self, Place, place};
use santool::tool::{Block, Image};
use std::path::Path;

fn para(markup: &str) -> Block {
    Block::Para {
        quote: 0,
        depth: 0,
        marker: String::new(),
        markup: markup.into(),
    }
}

fn image(src: &str, alt: &str) -> Image {
    Image {
        src: src.into(),
        alt: alt.into(),
        ..Default::default()
    }
}

fn link(to: &str, text: &str) -> String {
    format!("<a href=\"{to}\" title=\"{to}\">{text}</a>")
}

#[test]
fn links() {
    assert_eq!(
        document("a [b](c.md)"),
        [para(&format!("a {}", link("c.md", "b")))]
    );
    // The title is markup of its own, so it is escaped twice.
    assert_eq!(
        document("[x](http://a/?b=1&c=\"2\")"),
        [para(
            "<a href=\"http://a/?b=1&amp;c=&quot;2&quot;\" title=\"http://a/?b=1&amp;amp;c=&quot;2&quot;\">x</a>"
        )]
    );
    // Bare addresses, without the punctuation after them.
    assert_eq!(
        document("(see https://a.b/c_(d)), or http://."),
        [para(&format!(
            "(see {}), or http://.",
            link("https://a.b/c_(d)", "https://a.b/c_(d)")
        ))]
    );
    assert_eq!(document("`https://a.b`").len(), 1);
    assert!(!format!("{:?}", document("`https://a.b`")).contains("href"));
}

#[test]
fn pictures() {
    assert_eq!(
        document("![a *b* `c`](d.png)"),
        [Block::Images(vec![image("d.png", "a b c")])]
    );
    // Badges stay in one row, and remember where they lead.
    let badge = |s: &str, to: &str| Image {
        link: to.into(),
        ..image(s, "x")
    };
    assert_eq!(
        document("[![x](1.svg)](http://a) [![x](2.svg)](b.md)"),
        [Block::Images(vec![
            badge("1.svg", "http://a"),
            badge("2.svg", "b.md")
        ])]
    );
    // Text and pictures keep their order.
    let one = Block::Images(vec![image("p.png", "")]);
    assert_eq!(document("t ![](p.png)"), [para("t"), one.clone()]);
    assert_eq!(document("![](p.png) t"), [one, para("t")]);
}

#[test]
fn html() {
    let centre = |b| Block::Center(Box::new(b));
    assert_eq!(
        document(
            "<p align=\"center\"><img src='l.svg' width=\"96\" alt=\"a &amp; b\"></p>\n\n<h1 align=center>T &lt;x&gt;</h1>\n\nafter"
        ),
        [
            centre(Block::Images(vec![Image {
                width: Some(96),
                ..image("l.svg", "a & b")
            }])),
            centre(Block::Heading(1, "T &lt;x&gt;".into())),
            para("after"),
        ]
    );
    assert_eq!(document("a <b>b</b> c<br>d"), [para("a <b>b</b> c\nd")]);
    // Nothing of a script, a style or a comment is left.
    assert_eq!(
        document("<script>alert('<b>')</script>\n\n<style>p{}</style>\n\n<!-- a > b -->\n\nok"),
        [para("ok")]
    );
    // Whatever is written, the result is balanced.
    assert_eq!(document("*a <b>b* c"), [para("<i>a <b>b</b></i> c")]);
    assert_eq!(
        document("a </b> <i> </i> b < c <"),
        [para("a  <i> </i> b &lt; c &lt;")]
    );
    assert_eq!(document("<a href=\"x.md\">y"), [para(&link("x.md", "y"))]);
    assert_eq!(document("<img alt=\"no source\">"), []);
    document("<p align=\"center");
    document("<img src=\"");
    document("<");
}

#[test]
fn notes_and_metadata() {
    assert_eq!(
        document("---\na: b\n---\n\nt[^1]\n\n[^1]: note"),
        [
            Block::Code("a: b".into(), "yaml".into()),
            para("t<sup>[1]</sup>"),
            Block::Para {
                quote: 0,
                depth: 0,
                marker: "[1]".into(),
                markup: "note".into(),
            },
        ]
    );
}

#[test]
fn heading_names() {
    assert_eq!(anchor("Getting started: A & B_c"), "getting-started-a--b_c");
    assert_eq!(anchor("नेपाली मिति"), anchor("नेपाली मिति"));
    assert_eq!(plain("a <b>b</b> &lt;c&gt; &amp;"), "a b <c> &");
}

#[test]
fn where_links_lead() {
    let d = Path::new("/docs/a");
    let file = |p: &str, h: &str| Place::File(p.into(), h.into());
    for (to, want) in [
        ("b%20c.md#x%20y", file("/docs/a/b c.md", "x y")),
        ("../i.png?raw=true", file("/docs/a/../i.png", "")),
        ("/etc/x", file("/etc/x", "")),
        ("file:///a/b.md", file("/a/b.md", "")),
        ("#top", Place::Here("top".into())),
        ("https://a.b/c", Place::Address("https://a.b/c".into())),
        ("//a.b/c", Place::Address("https://a.b/c".into())),
        (
            "javascript:alert(1)",
            Place::Address("javascript:alert(1)".into()),
        ),
        (
            "file://server/share",
            Place::Address("file://server/share".into()),
        ),
        ("data:image/png;base64,AAEC", Place::Inside(vec![0, 1, 2])),
        ("data:nonsense", Place::Inside(vec![])),
        ("notes: today.md", Place::Address("notes: today.md".into())),
    ] {
        assert_eq!(place(to, d), want, "{to}");
    }
}

#[test]
fn drawings() {
    let svg = |inner: &str| {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"10\" height=\"20\">{inner}</svg>"
        )
    };
    let red = svg("<rect width=\"10\" height=\"20\" fill=\"#f00\"/>");
    let p = picture::decode_for_page(red.as_bytes(), 1000).unwrap();
    assert_eq!((p.width, p.height), (20, 40));
    assert_eq!(p.rgba[..4], [255, 0, 0, 255]);
    assert_eq!(picture::svg_width(red.as_bytes()), Some(10));
    assert_eq!(
        picture::svg_width(b"<svg viewBox=\"0 0 128 64\"/>"),
        Some(128)
    );
    assert_eq!(picture::svg_width(b"\x89PNG"), None);

    // A drawing can't show other files on this computer.
    let f = std::env::temp_dir().join(format!("santool-secret-{}.png", std::process::id()));
    image::RgbaImage::from_pixel(10, 20, image::Rgba([0, 0, 255, 255]))
        .save(&f)
        .unwrap();
    let other = svg(&format!(
        "<image width=\"10\" height=\"20\" xlink:href=\"{}\"/>",
        f.display()
    ));
    let p = picture::decode_for_page(other.as_bytes(), 1000).unwrap();
    assert!(p.rgba.iter().all(|b| *b == 0), "the other file was read");
    std::fs::remove_file(f).unwrap();

    // Enormous drawings are scaled down instead of filling the memory.
    let big = red.replace(
        "width=\"10\" height=\"20\">",
        "width=\"900000\" height=\"900000\">",
    );
    let p = picture::decode_for_page(big.as_bytes(), 1720).unwrap();
    assert!(p.width <= 1720 && p.height <= 12_000);
    assert!(picture::decode_for_page(b"not a picture", 1000).is_none());
}

#[test]
fn photos_are_made_to_fit() {
    let mut png = Vec::new();
    image::RgbaImage::new(400, 100)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let p = picture::decode_for_page(&png, 200).unwrap();
    assert_eq!((p.width, p.height, p.rgba.len()), (200, 50, 200 * 50 * 4));
    assert!(picture::read(Path::new("/dev/zero")).is_none());
}

/// Whatever a file holds, reading it must end and must not crash.
#[test]
fn strange_input() {
    let parts = [
        "<",
        ">",
        "</",
        "<b",
        "<a href=",
        "\"",
        "'",
        "&",
        "&#0;",
        "![",
        "](",
        ")",
        "*",
        "_",
        "`",
        "\n",
        "\n\n",
        "<p align=center>",
        "</p>",
        "<pre>",
        "<!--",
        "-->",
        "|",
        "|-|",
        "- ",
        "> ",
        "#",
        "http://",
        "https://a",
        "é",
        "\0",
        "[^1]",
        "<script>",
        "<li>",
        "</ul>",
        "<img src=x>",
    ];
    let mut n = 12345u64;
    for _ in 0..4000 {
        let mut s = String::new();
        for _ in 0..12 {
            n = n
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            s += parts[(n >> 33) as usize % parts.len()];
        }
        for b in document(&s) {
            let markup = match b {
                Block::Para { markup, .. } | Block::Heading(_, markup) => markup,
                _ => continue,
            };
            let open = markup.matches('<').count() - markup.matches("</").count();
            assert_eq!(open, markup.matches("</").count(), "{s:?} gave {markup:?}");
        }
    }
}
