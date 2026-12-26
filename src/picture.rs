//! Decodes pictures with libraries compiled into the app, within fixed limits.
//!
//! The system's own loaders aren't used: they run in a sandbox that can't be
//! set up once the network is blocked, and they accept far more formats.
use percent_encoding::percent_decode_str;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// The largest file read for a picture.
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_SIDE: u32 = 12_000;

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// Four bytes a pixel, with straight alpha.
    pub rgba: Vec<u8>,
}

/// PNG, JPEG, WebP, GIF or BMP.
pub fn decode(bytes: &[u8]) -> Option<Pixels> {
    let mut r = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(MAX_SIDE);
    lim.max_image_height = Some(MAX_SIDE);
    r.limits(lim);
    Some(pixels(r.decode().ok()?))
}

fn pixels(i: image::DynamicImage) -> Pixels {
    let i = i.to_rgba8();
    Pixels {
        width: i.width(),
        height: i.height(),
        rgba: i.into_raw(),
    }
}

/// As `decode`, and SVG too. Pictures wider than `widest` are made smaller.
pub fn decode_for_page(bytes: &[u8], widest: u32) -> Option<Pixels> {
    let Some(p) = decode(bytes) else {
        return svg(bytes, widest);
    };
    if p.width <= widest {
        return Some(p);
    }
    let height = (p.height as u64 * widest as u64 / p.width as u64).max(1) as u32;
    let i = image::RgbaImage::from_raw(p.width, p.height, p.rgba)?;
    Some(pixels(
        image::DynamicImage::from(i).thumbnail_exact(widest, height),
    ))
}

fn svg(bytes: &[u8], widest: u32) -> Option<Pixels> {
    use resvg::{render, tiny_skia, usvg};
    // A drawing may not pull in other files, nor pictures inside itself.
    let nothing = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default(), &nothing).ok()?;
    let (w, h) = (tree.size().width(), tree.size().height());
    // Drawn at twice its size, to stay sharp on dense screens.
    let scale = 2f32
        .min(widest as f32 / w)
        .min(MAX_SIDE as f32 / h)
        .min((16_000_000.0 / (w * h)).sqrt());
    let mut map = tiny_skia::Pixmap::new(
        (w * scale).ceil().max(1.0) as u32,
        (h * scale).ceil().max(1.0) as u32,
    )?;
    render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut map.as_mut(),
    );
    Some(Pixels {
        width: map.width(),
        height: map.height(),
        rgba: map
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect(),
    })
}

/// The natural width of an SVG, whose pixels are drawn larger than that.
pub fn svg_width(bytes: &[u8]) -> Option<u32> {
    let t = std::str::from_utf8(bytes).ok()?;
    let o = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let d = roxmltree::Document::parse_with_options(t, o).ok()?;
    let r = d.root_element();
    if r.tag_name().name() != "svg" {
        return None;
    }
    let number = |s: &str| s.trim().trim_end_matches("px").parse::<f32>().ok();
    r.attribute("width")
        .and_then(number)
        .or_else(|| {
            r.attribute("viewBox")?
                .split([' ', ','])
                .filter(|s| !s.is_empty())
                .nth(2)
                .and_then(number)
        })
        .map(|w| w.max(1.0) as u32)
}

/// Where a picture or link in a document points.
#[derive(Debug, PartialEq)]
pub enum Place {
    /// A file, and the part of it after `#`.
    File(PathBuf, String),
    /// A picture written into the document itself.
    Inside(Vec<u8>),
    /// Somewhere on the internet, or a kind of address with its own app.
    Address(String),
    /// A heading in the same document.
    Here(String),
}

/// Works out what `to` means in a document that is in `folder`.
pub fn place(to: &str, folder: &Path) -> Place {
    let to = to.trim();
    let decode = |s: &str| percent_decode_str(s).decode_utf8_lossy().into_owned();
    if let Some(h) = to.strip_prefix('#') {
        return Place::Here(decode(h));
    }
    if to.starts_with("//") {
        return Place::Address(format!("https:{to}"));
    }
    let mut path = to;
    if let Some((scheme, rest)) = to.split_once(':')
        && scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    {
        if scheme.eq_ignore_ascii_case("data") {
            use base64::Engine;
            return Place::Inside(
                rest.split_once(";base64,")
                    .and_then(|(_, b)| {
                        base64::engine::general_purpose::STANDARD
                            .decode(b.trim())
                            .ok()
                    })
                    .unwrap_or_default(),
            );
        }
        match rest.strip_prefix("//") {
            Some(p) if scheme.eq_ignore_ascii_case("file") && p.starts_with('/') => path = p,
            _ => return Place::Address(to.into()),
        }
    }
    let (path, part) = path.split_once('#').unwrap_or((path, ""));
    // Web pages add things such as ?raw=true, which files don't have.
    let named = folder.join(decode(path));
    let file = match path.split_once('?') {
        Some((p, _)) if !named.exists() => folder.join(decode(p)),
        _ => named,
    };
    Place::File(file, decode(part))
}

/// Reads a picture. Only ordinary files, never devices or pipes.
pub fn read(file: &Path) -> Option<Vec<u8>> {
    let m = std::fs::metadata(file).ok()?;
    if !m.is_file() || m.len() > MAX_BYTES {
        return None;
    }
    let mut b = Vec::new();
    std::fs::File::open(file)
        .ok()?
        .take(MAX_BYTES)
        .read_to_end(&mut b)
        .ok()?;
    Some(b)
}
