//! Colors: read in every common way of writing them, converted and compared.
//!
//! The arithmetic is that of CSS Color 4. Everything is kept as sRGB, which is
//! what a picked pixel is, and what a HEX code means.

/// sRGB with every part from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

/// A name for settings and commands, the name people see, and how to write it.
type Format = (&'static str, &'static str, fn(&Color) -> String);

/// The ways a color can be written. The first is the default.
pub const FORMATS: &[Format] = &[
    ("hex", "HEX", |c| c.hex()),
    ("hex-upper", "HEX, upper case", |c| c.hex().to_uppercase()),
    ("hex-bare", "HEX without #", |c| c.hex()[1..].into()),
    ("rgb", "RGB", |c| {
        let [r, g, b, _] = c.bytes();
        c.old_style("rgb", &format!("{r}, {g}, {b}"))
    }),
    ("hsl", "HSL", |c| {
        let (h, s, l) = c.hsl();
        let text = format!("{}, {}, {}", n(h, 1), pct(s), pct(l));
        c.old_style("hsl", &text)
    }),
    ("hwb", "HWB", |c| {
        let (h, w, b) = c.hwb();
        c.new_style("hwb", &format!("{} {} {}", n(h, 1), pct(w), pct(b)))
    }),
    ("hsv", "HSV", |c| {
        let (h, s, v) = c.hsv();
        format!("hsv({}, {}, {})", n(h, 1), pct(s), pct(v))
    }),
    ("cmyk", "CMYK", |c| {
        let p = c.cmyk().map(|x| format!("{}%", n(x * 100.0, 0)));
        format!("cmyk({})", p.join(", "))
    }),
    ("lab", "Lab", |c| {
        let (l, a, b) = c.lab();
        c.new_style("lab", &format!("{}% {} {}", n(l, 2), n(a, 2), n(b, 2)))
    }),
    ("lch", "LCH", |c| {
        let (l, a, b) = c.lab();
        let (ch, h) = polar(a, b, 0.02);
        c.new_style("lch", &format!("{}% {} {}", n(l, 2), n(ch, 2), n(h, 2)))
    }),
    ("oklab", "OKLab", |c| {
        let (l, a, b) = c.oklab();
        let text = format!("{}% {} {}", n(l * 100.0, 2), n(a, 4), n(b, 4));
        c.new_style("oklab", &text)
    }),
    ("oklch", "OKLCH", |c| {
        let (l, ch, h) = c.oklch();
        let text = format!("{}% {} {}", n(l * 100.0, 2), n(ch, 4), n(h, 2));
        c.new_style("oklch", &text)
    }),
];

/// Writes a color in the named format, or as HEX if there is no such format.
pub fn write(c: &Color, format: &str) -> String {
    let f = FORMATS
        .iter()
        .find(|f| f.0 == format)
        .unwrap_or(&FORMATS[0]);
    (f.2)(c)
}

/// A number with at most this many decimals, and no zeros at the end.
fn n(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    let s = match s.contains('.') {
        true => s.trim_end_matches('0').trim_end_matches('.'),
        false => &s,
    };
    if s == "-0" { "0".into() } else { s.into() }
}

fn pct(v: f64) -> String {
    format!("{}%", n(v * 100.0, 1))
}

/// Strength and angle. The angle of a grey is only rounding noise, so it is 0.
fn polar(a: f64, b: f64, grey: f64) -> (f64, f64) {
    let c = a.hypot(b);
    if c < grey {
        return (0.0, 0.0);
    }
    (c, b.atan2(a).to_degrees().rem_euclid(360.0))
}

type Matrix = [[f64; 3]; 3];
const RGB_TO_XYZ: Matrix = [
    [0.41239079926595934, 0.357584339383878, 0.1804807884018343],
    [0.21263900587151027, 0.715168678767756, 0.07219231536073371],
    [0.01933081871559182, 0.11919477979462598, 0.9505321522496607],
];
/// Lab is defined for the light of a print booth (D50), not of a screen (D65).
const D65_TO_D50: Matrix = [
    [
        1.0479298208405488,
        0.022946793341019088,
        -0.05019222954313557,
    ],
    [
        0.029627815688159344,
        0.990434484573249,
        -0.01707382502938514,
    ],
    [
        -0.009243058152591178,
        0.015055144896577895,
        0.7518742899580008,
    ],
];
const D50: [f64; 3] = [0.3457 / 0.3585, 1.0, (1.0 - 0.3457 - 0.3585) / 0.3585];
const RGB_TO_LMS: Matrix = [
    [0.4122214708, 0.5363325363, 0.0514459929],
    [0.2119034982, 0.6806995451, 0.1073969566],
    [0.0883024619, 0.2817188376, 0.6299787005],
];
const LMS_TO_OKLAB: Matrix = [
    [0.2104542553, 0.7936177850, -0.0040720468],
    [1.9779984951, -2.4285922050, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.8086757660],
];

fn mul(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

/// Solves m · x = v, so that each matrix is only written down once.
fn undo(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    let det = |m: &Matrix| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let all = det(m);
    std::array::from_fn(|column| {
        let mut with = *m;
        for (row, v) in with.iter_mut().zip(v) {
            row[column] = v
        }
        det(&with) / all
    })
}

fn to_linear(v: f64) -> f64 {
    if v.abs() <= 0.04045 {
        v / 12.92
    } else {
        ((v.abs() + 0.055) / 1.055).powf(2.4).copysign(v)
    }
}

fn from_linear(v: f64) -> f64 {
    if v.abs() <= 0.0031308 {
        v * 12.92
    } else {
        (1.055 * v.abs().powf(1.0 / 2.4) - 0.055).copysign(v)
    }
}

impl Color {
    pub const BLACK: Color = Color::new(0.0, 0.0, 0.0);
    pub const WHITE: Color = Color::new(1.0, 1.0, 1.0);

    pub const fn new(r: f64, g: f64, b: f64) -> Self {
        Color { r, g, b, a: 1.0 }
    }

    pub fn from_bytes([r, g, b]: [u8; 3]) -> Self {
        let f = |v: u8| v as f64 / 255.0;
        Color::new(f(r), f(g), f(b))
    }

    pub fn bytes(&self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    pub fn hex(&self) -> String {
        let b = self.bytes();
        let shown = if b[3] == 255 { &b[..3] } else { &b[..] };
        format!("#{}", crate::tool::hex(shown))
    }

    /// With commas, which every program understands.
    fn old_style(&self, name: &str, parts: &str) -> String {
        match self.bytes()[3] {
            255 => format!("{name}({parts})"),
            _ => format!("{name}a({parts}, {})", n(self.a, 3)),
        }
    }

    fn new_style(&self, name: &str, parts: &str) -> String {
        match self.bytes()[3] {
            255 => format!("{name}({parts})"),
            _ => format!("{name}({parts} / {})", n(self.a, 3)),
        }
    }

    /// Hue in degrees, with the largest and smallest part.
    fn hue(&self) -> (f64, f64, f64) {
        let (r, g, b) = (self.r, self.g, self.b);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        let h = if d < 1e-9 {
            0.0
        } else if max == r {
            (g - b) / d
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        ((h * 60.0).rem_euclid(360.0), max, min)
    }

    pub fn hsl(&self) -> (f64, f64, f64) {
        let (h, max, min) = self.hue();
        let l = (max + min) / 2.0;
        let d = max - min;
        let s = if d < 1e-9 {
            0.0
        } else {
            d / (1.0 - (2.0 * l - 1.0).abs())
        };
        (h, s, l)
    }

    pub fn hsv(&self) -> (f64, f64, f64) {
        let (h, max, min) = self.hue();
        (h, if max > 0.0 { (max - min) / max } else { 0.0 }, max)
    }

    pub fn hwb(&self) -> (f64, f64, f64) {
        let (h, max, min) = self.hue();
        (h, min, 1.0 - max)
    }

    /// The plain formula. What a printer does also depends on ink and paper.
    pub fn cmyk(&self) -> [f64; 4] {
        let max = self.r.max(self.g).max(self.b);
        if max <= 0.0 {
            return [0.0, 0.0, 0.0, 1.0];
        }
        let part = |v: f64| (max - v) / max;
        [part(self.r), part(self.g), part(self.b), 1.0 - max]
    }

    fn from_hsv(h: f64, s: f64, v: f64) -> Self {
        let part = |shift: f64| {
            let k = (shift + h / 60.0).rem_euclid(6.0);
            v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
        };
        Color::new(part(5.0), part(3.0), part(1.0))
    }

    fn from_hsl(h: f64, s: f64, l: f64) -> Self {
        let v = l + s * l.min(1.0 - l);
        let s = if v > 0.0 { 2.0 * (1.0 - l / v) } else { 0.0 };
        Self::from_hsv(h, s, v)
    }

    fn linear(&self) -> [f64; 3] {
        [self.r, self.g, self.b].map(to_linear)
    }

    fn from_linear(v: [f64; 3]) -> Self {
        let [r, g, b] = v.map(from_linear);
        Color::new(r, g, b)
    }

    pub fn lab(&self) -> (f64, f64, f64) {
        let xyz = mul(&D65_TO_D50, mul(&RGB_TO_XYZ, self.linear()));
        let f = |v: f64| {
            if v > 216.0 / 24389.0 {
                v.cbrt()
            } else {
                (24389.0 / 27.0 * v + 16.0) / 116.0
            }
        };
        let [x, y, z] = [0, 1, 2].map(|i| f(xyz[i] / D50[i]));
        (116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z))
    }

    fn from_lab(l: f64, a: f64, b: f64) -> Self {
        let y = (l + 16.0) / 116.0;
        let f = |v: f64| {
            if v.powi(3) > 216.0 / 24389.0 {
                v.powi(3)
            } else {
                (116.0 * v - 16.0) * 27.0 / 24389.0
            }
        };
        let t = [y + a / 500.0, y, y - b / 200.0];
        let xyz = [0, 1, 2].map(|i| f(t[i]) * D50[i]);
        Self::from_linear(undo(&RGB_TO_XYZ, undo(&D65_TO_D50, xyz)))
    }

    pub fn oklab(&self) -> (f64, f64, f64) {
        let lms = mul(&RGB_TO_LMS, self.linear()).map(f64::cbrt);
        let [l, a, b] = mul(&LMS_TO_OKLAB, lms);
        (l, a, b)
    }

    fn from_oklab(l: f64, a: f64, b: f64) -> Self {
        let lms = undo(&LMS_TO_OKLAB, [l, a, b]).map(|v| v.powi(3));
        Self::from_linear(undo(&RGB_TO_LMS, lms))
    }

    /// Lightness from 0 to 1, strength, and hue in degrees, as the eye sees them.
    pub fn oklch(&self) -> (f64, f64, f64) {
        let (l, a, b) = self.oklab();
        let (c, h) = polar(a, b, 0.0002);
        (l, c, h)
    }

    /// The color with this lightness and hue, as strong as a screen can show it.
    pub fn from_oklch(l: f64, c: f64, h: f64) -> Self {
        let at = |c: f64| {
            let (s, k) = h.to_radians().sin_cos();
            Color::from_oklab(l, c * k, c * s)
        };
        if l <= 0.0 {
            return Color::BLACK;
        }
        if l >= 1.0 {
            return Color::WHITE;
        }
        let whole = at(c);
        if whole.fits() {
            return whole.clipped();
        }
        let (mut low, mut high) = (0.0, c);
        for _ in 0..30 {
            let mid = (low + high) / 2.0;
            if at(mid).fits() {
                low = mid
            } else {
                high = mid
            }
        }
        at(low).clipped()
    }

    /// Whether a screen can show this, but for what rounding a written number does.
    fn fits(&self) -> bool {
        let parts = [self.r, self.g, self.b];
        parts.iter().all(|v| (-0.0005..=1.0005).contains(v))
            || self.distance(&self.clipped()) < 0.002
    }

    fn clipped(&self) -> Self {
        let f = |v: f64| if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
        Color {
            r: f(self.r),
            g: f(self.g),
            b: f(self.b),
            a: f(self.a),
        }
    }

    /// How different two colors look. Below 0.02 they are hard to tell apart.
    pub fn distance(&self, other: &Color) -> f64 {
        let (a, b) = (self.oklab(), other.oklab());
        ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt()
    }

    /// The CSS name closest to this color, and whether it is exactly that color.
    pub fn name(&self) -> (&'static str, bool) {
        let mut best = ("black", f64::MAX);
        for (name, rgb) in NAMES {
            let d = self.distance(&named(*rgb));
            if d < best.1 {
                best = (name, d)
            }
        }
        (best.0, best.1 < 1e-6)
    }

    /// What someone would call this color. CSS has too few names for greys: the
    /// closest to a dark one can be "midnightblue".
    pub fn words(&self) -> String {
        const GREY: f64 = 0.025;
        let (l, c, _) = self.oklch();
        if c < GREY {
            let words = [
                (0.995, "White"),
                (0.95, "Off-white"),
                (0.80, "Light gray"),
                (0.55, "Gray"),
                (0.32, "Dark gray"),
                (0.15, "Very dark gray"),
            ];
            let word = words.iter().find(|w| l >= w.0);
            return word.map_or("Black", |w| w.1).into();
        }
        let strong = NAMES.iter().filter(|n| named(n.1).oklch().1 >= GREY);
        let away = |n: &(&str, u32)| self.distance(&named(n.1));
        let best = strong.min_by(|a, b| away(a).total_cmp(&away(b)));
        best.map(|n| spoken(n.0)).unwrap_or_default()
    }

    /// This color on top of a solid one.
    pub fn over(&self, back: &Color) -> Color {
        let mix = |f: f64, b: f64| f * self.a + b * (1.0 - self.a);
        Color::new(
            mix(self.r, back.r),
            mix(self.g, back.g),
            mix(self.b, back.b),
        )
    }

    fn luminance(&self) -> f64 {
        mul(&[[0.2126, 0.7152, 0.0722]; 3], self.linear())[0]
    }

    /// From 1 (the same) to 21 (black and white), as WCAG defines it.
    pub fn contrast(&self, other: &Color) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Black or white, whichever is easier to read on this color.
    pub fn ink(&self) -> Color {
        if self.contrast(&Color::BLACK) >= self.contrast(&Color::WHITE) {
            Color::BLACK
        } else {
            Color::WHITE
        }
    }

    /// The nearest shade of this color that reaches a contrast on `back`.
    pub fn readable_on(&self, back: &Color, ratio: f64) -> Option<Color> {
        let (l, c, h) = self.oklch();
        // Judged as it will be written down, in whole steps of 1/255.
        let at = |l: f64| {
            let [r, g, b, _] = Color::from_oklch(l, c, h).bytes();
            Color::from_bytes([r, g, b])
        };
        let good = |c: &Color| c.contrast(back) >= ratio;
        if good(self) {
            return Some(*self);
        }
        (1..=1000)
            .flat_map(|i| [l - i as f64 / 1000.0, l + i as f64 / 1000.0])
            .filter(|l| (0.0..=1.0).contains(l))
            .map(at)
            .find(good)
    }

    /// Eleven steps from light to dark, with this color as one of them.
    pub fn shades(&self) -> [(u16, Color); 11] {
        const STEPS: [u16; 11] = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950];
        const LIGHT: [f64; 11] = [
            0.975, 0.945, 0.895, 0.825, 0.73, 0.645, 0.565, 0.485, 0.41, 0.345, 0.255,
        ];
        const STRENGTH: [f64; 11] = [
            0.10, 0.22, 0.42, 0.66, 0.90, 1.0, 0.97, 0.86, 0.72, 0.58, 0.42,
        ];
        let (l, c, h) = self.oklch();
        let own = (0..11)
            .min_by(|a, b| (LIGHT[*a] - l).abs().total_cmp(&(LIGHT[*b] - l).abs()))
            .unwrap_or(5);
        std::array::from_fn(|i| {
            if i == own {
                return (STEPS[i], Color { a: 1.0, ..*self });
            }
            // Stretched, so that the steps stay even around the given color.
            let light = if i < own {
                1.0 - (1.0 - LIGHT[i]) * (1.0 - l) / (1.0 - LIGHT[own])
            } else {
                LIGHT[i] * l / LIGHT[own]
            };
            let strong = c * STRENGTH[i] / STRENGTH[own].max(0.4);
            (STEPS[i], Color::from_oklch(light, strong, h))
        })
    }

    /// The same lightness and strength in another hue.
    pub fn turned(&self, degrees: f64) -> Color {
        let (l, c, h) = self.oklch();
        Color::from_oklch(l, c, h + degrees)
    }
}

/// One number of a color, and what follows it.
fn part(t: &str) -> Option<(f64, &str)> {
    if t == "none" {
        return Some((0.0, ""));
    }
    let end = t
        .find(|c: char| c == '%' || (c.is_ascii_alphabetic() && c != 'e'))
        .unwrap_or(t.len());
    let v: f64 = t[..end].parse().ok()?;
    v.is_finite().then_some((v, &t[end..]))
}

/// Reads HEX, a CSS name, or any of the notations in `FORMATS`. The second value
/// tells whether the color had to be changed to one a normal screen can show.
pub fn read(s: &str) -> Option<(Color, bool)> {
    let s = s
        .trim()
        .trim_end_matches(';')
        .trim_matches(['"', '\'', '`']);
    // A line of CSS, such as "color: red".
    let s = s.rsplit_once(':').map_or(s, |p| p.1).trim().to_lowercase();
    if s.is_empty() || s.len() > 200 {
        return None;
    }
    if s == "transparent" {
        return Some((
            Color {
                a: 0.0,
                ..Color::BLACK
            },
            false,
        ));
    }
    if let Some((_, rgb)) = NAMES.iter().find(|n| n.0 == s) {
        return Some((named(*rgb), false));
    }
    let digits = s.strip_prefix('#').or(s.strip_prefix("0x")).unwrap_or(&s);
    if digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        let wide = match digits.len() {
            3 | 4 => digits.chars().flat_map(|c| [c, c]).collect(),
            6 | 8 => digits.to_string(),
            _ => return None,
        };
        let byte = |i: usize| u8::from_str_radix(wide.get(i..i + 2)?, 16).ok();
        let mut c = Color::from_bytes([byte(0)?, byte(2)?, byte(4)?]);
        if wide.len() == 8 {
            c.a = byte(6)? as f64 / 255.0;
        }
        return Some((c, false));
    }

    let (name, inside) = match s.split_once('(') {
        Some((name, rest)) => (name.trim(), rest.strip_suffix(')')?),
        None => ("rgb", s.as_str()),
    };
    let mut parts: Vec<&str> = inside
        .split([',', '/', ' ', '\t', '\n'])
        .filter(|p| !p.is_empty())
        .collect();
    if name == "color" {
        if parts.first() != Some(&"srgb") {
            return None;
        }
        parts.remove(0);
    }
    let inks = name == "cmyk" || name == "device-cmyk";
    let needed = if inks { 4 } else { 3 };
    if parts.len() != needed && parts.len() != needed + 1 {
        return None;
    }
    let p: Vec<(f64, &str)> = parts.iter().map(|t| part(t)).collect::<Option<_>>()?;
    // A part as a share of `whole`, or as the number that it is.
    let share = |i: usize, whole: f64, plain: f64| match p[i].1 {
        "%" => Some(p[i].0 / 100.0 * whole),
        "" => Some(p[i].0 * plain),
        _ => None,
    };
    let angle = |i: usize| {
        let turn = match p[i].1 {
            "" | "deg" => 1.0,
            "turn" => 360.0,
            "grad" => 0.9,
            "rad" => 180.0 / std::f64::consts::PI,
            _ => return None,
        };
        Some((p[i].0 * turn).rem_euclid(360.0))
    };
    let limited = |i: usize| Some(share(i, 1.0, 0.01)?.clamp(0.0, 1.0));
    let mut c = match name {
        "rgb" | "rgba" => {
            let f = |i| share(i, 1.0, 1.0 / 255.0);
            Color::new(f(0)?, f(1)?, f(2)?)
        }
        "color" => {
            let f = |i| share(i, 1.0, 1.0);
            Color::new(f(0)?, f(1)?, f(2)?)
        }
        "hsl" | "hsla" => Color::from_hsl(angle(0)?, limited(1)?, limited(2)?),
        "hsv" | "hsb" | "hsva" => Color::from_hsv(angle(0)?, limited(1)?, limited(2)?),
        "hwb" => {
            let (w, b) = (limited(1)?, limited(2)?);
            let sum = (w + b).max(1.0);
            let v = 1.0 - b / sum;
            let s = if v > 0.0 { 1.0 - w / sum / v } else { 0.0 };
            Color::from_hsv(angle(0)?, s, v)
        }
        "cmyk" | "device-cmyk" => {
            let plain = if name == "cmyk" { 0.01 } else { 1.0 };
            let f = |i| Some(1.0 - share(i, 1.0, plain)?.clamp(0.0, 1.0));
            let k = f(3)?;
            Color::new(f(0)? * k, f(1)? * k, f(2)? * k)
        }
        "lab" => Color::from_lab(
            share(0, 100.0, 1.0)?,
            share(1, 125.0, 1.0)?,
            share(2, 125.0, 1.0)?,
        ),
        "lch" => {
            let (s, k) = angle(2)?.to_radians().sin_cos();
            let c = share(1, 150.0, 1.0)?;
            Color::from_lab(share(0, 100.0, 1.0)?, c * k, c * s)
        }
        "oklab" => Color::from_oklab(
            share(0, 1.0, 1.0)?,
            share(1, 0.4, 1.0)?,
            share(2, 0.4, 1.0)?,
        ),
        "oklch" => {
            let (s, k) = angle(2)?.to_radians().sin_cos();
            let c = share(1, 0.4, 1.0)?;
            Color::from_oklab(share(0, 1.0, 1.0)?, c * k, c * s)
        }
        _ => return None,
    };
    let changed = !c.fits();
    if changed && matches!(name, "lab" | "lch" | "oklab" | "oklch") {
        let (l, ch, h) = c.oklch();
        c = Color::from_oklch(l, ch, h);
    }
    if p.len() > needed {
        c.a = share(needed, 1.0, 1.0)?;
    }
    Some((c.clipped(), changed))
}

/// A CSS name as people write it: "lightsteelblue" becomes "Light steel blue".
pub fn spoken(name: &str) -> String {
    // The words that CSS puts together. "gray" and the like also stand alone.
    const FIRST: &[&str] = &[
        "alice",
        "antique",
        "blanched",
        "blue",
        "burly",
        "cadet",
        "corn",
        "cornflower",
        "dark",
        "deep",
        "dim",
        "dodger",
        "fire",
        "floral",
        "forest",
        "ghost",
        "golden",
        "goldenrod",
        "green",
        "hot",
        "indian",
        "lavender",
        "lawn",
        "lemon",
        "light",
        "lime",
        "medium",
        "midnight",
        "mint",
        "misty",
        "navajo",
        "old",
        "olive",
        "orange",
        "pale",
        "papaya",
        "peach",
        "powder",
        "rebecca",
        "rosy",
        "royal",
        "saddle",
        "sandy",
        "sea",
        "sky",
        "slate",
        "spring",
        "steel",
        "violet",
        "white",
        "yellow",
    ];
    const WHOLE: &[&str] = &[
        "cornsilk",
        "goldenrod",
        "seashell",
        "olive",
        "orange",
        "violet",
    ];
    let mut words = Vec::new();
    let mut rest = name;
    while !rest.is_empty() && !WHOLE.contains(&rest) {
        let word = FIRST.iter().filter(|w| rest.starts_with(**w));
        let Some(word) = word.max_by_key(|w| w.len()) else {
            break;
        };
        words.push(*word);
        rest = &rest[word.len()..];
    }
    if !rest.is_empty() {
        words.push(rest);
    }
    let mut s = words.join(" ");
    if let Some(c) = s.get_mut(..1) {
        c.make_ascii_uppercase();
    }
    s
}

fn named(rgb: u32) -> Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color::from_bytes([r, g, b])
}

/// The names CSS gives to colors.
const NAMES: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
    ("cyan", 0x00ffff),
    ("darkgrey", 0xa9a9a9),
    ("darkslategrey", 0x2f4f4f),
    ("dimgrey", 0x696969),
    ("grey", 0x808080),
    ("lightgrey", 0xd3d3d3),
    ("lightslategrey", 0x778899),
    ("magenta", 0xff00ff),
    ("slategrey", 0x708090),
];
