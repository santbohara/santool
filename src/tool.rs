//! The shared description of a tool. Both the window and the command line are
//! generated from these descriptions, so a tool only has to be written once.
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;

/// Files larger than this are refused by tools that must hold them in memory.
/// (Hashing streams its input and has no limit.)
pub const MAX_FILE: u64 = 64 * 1024 * 1024;

pub type Res<T = Output> = Result<T, String>;

pub enum Kind {
    Choice(&'static [&'static str]),
    Toggle(bool),
    Number {
        default: i64,
        min: i64,
        max: i64,
    },
    Text {
        default: &'static str,
        hint: &'static str,
    },
    Secret,
}

pub struct Opt {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: Kind,
}

impl Opt {
    pub fn default_value(&self) -> String {
        match &self.kind {
            Kind::Choice(c) => c[0].to_string(),
            Kind::Toggle(b) => b.to_string(),
            Kind::Number { default, .. } => default.to_string(),
            Kind::Text { default, .. } => default.to_string(),
            Kind::Secret => String::new(),
        }
    }
}

pub struct Field {
    pub label: &'static str,
    /// GtkSourceView language id, or "" for plain text.
    pub lang: &'static str,
    /// Whether a file can be given instead of text.
    pub file: bool,
    /// Whether this is a color, which can also be picked from the screen.
    pub color: bool,
}

pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub about: &'static str,
    pub keywords: &'static str,
    pub inputs: &'static [Field],
    pub opts: &'static [Opt],
    pub run: fn(&Input) -> Res,
    /// Produces a result without any input (generators, "now").
    pub runs_empty: bool,
    /// Results are secrets: copies are hidden from the clipboard history.
    pub secret: bool,
}

#[derive(Clone, Debug)]
pub enum Data {
    Text(String),
    File(PathBuf),
}

impl Default for Data {
    fn default() -> Self {
        Data::Text(String::new())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    pub a: Data,
    pub b: Data,
    pub opts: BTreeMap<&'static str, String>,
}

fn read_data(d: &Data) -> Res<Vec<u8>> {
    match d {
        Data::Text(t) => Ok(t.clone().into_bytes()),
        Data::File(p) => {
            let f = std::fs::File::open(p).map_err(|e| format!("Can't open the file: {e}"))?;
            let mut buf = Vec::new();
            f.take(MAX_FILE + 1)
                .read_to_end(&mut buf)
                .map_err(|e| format!("Can't read the file: {e}"))?;
            if buf.len() as u64 > MAX_FILE {
                return Err(
                    "This file is larger than 64 MB, which is the limit for this tool.".into(),
                );
            }
            Ok(buf)
        }
    }
}

fn read_text(d: &Data) -> Res<String> {
    match d {
        Data::Text(t) => Ok(t.clone()),
        Data::File(_) => {
            String::from_utf8(read_data(d)?).map_err(|_| "This file isn't UTF-8 text.".to_string())
        }
    }
}

impl Input {
    /// Input for a tool with every option at its default.
    pub fn new(tool: &Tool, a: &str, b: &str) -> Self {
        Input {
            a: Data::Text(a.into()),
            b: Data::Text(b.into()),
            opts: tool
                .opts
                .iter()
                .map(|o| (o.id, o.default_value()))
                .collect(),
        }
    }
    pub fn with(mut self, id: &'static str, v: &str) -> Self {
        self.opts.insert(id, v.into());
        self
    }
    pub fn text(&self) -> Res<String> {
        read_text(&self.a)
    }
    pub fn text_b(&self) -> Res<String> {
        read_text(&self.b)
    }
    pub fn bytes(&self) -> Res<Vec<u8>> {
        read_data(&self.a)
    }
    pub fn get(&self, id: &str) -> &str {
        self.opts.get(id).map(String::as_str).unwrap_or("")
    }
    pub fn on(&self, id: &str) -> bool {
        self.get(id) == "true"
    }
    pub fn num(&self, id: &str) -> i64 {
        self.get(id).parse().unwrap_or(0)
    }
    pub fn is_empty(&self) -> bool {
        let e = |d: &Data| matches!(d, Data::Text(t) if t.is_empty());
        e(&self.a) && e(&self.b)
    }
}

/// One piece of a rendered document. Strings are Pango markup unless noted.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading(u8, String),
    Para {
        quote: usize,
        depth: usize,
        marker: String,
        markup: String,
    },
    /// Plain text and the language it was labelled with.
    Code(String, String),
    /// Rows of cells; the first row is the heading.
    Table(Vec<Vec<String>>),
    Rule,
    /// Pictures next to each other, as in a row of badges.
    Images(Vec<Image>),
    Center(Box<Block>),
}

/// A picture named in a document. All plain text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Image {
    pub src: String,
    pub alt: String,
    /// Where clicking it leads, or "".
    pub link: String,
    pub width: Option<u32>,
}

/// A color to look at. Clicking it copies `value`.
#[derive(Debug, Clone, PartialEq)]
pub struct Swatch {
    /// Red, green, blue and opacity.
    pub color: [u8; 4],
    /// The color of the text on it.
    pub ink: [u8; 4],
    pub title: String,
    pub value: String,
}

#[derive(Default, Debug)]
pub struct Output {
    pub text: String,
    pub lang: &'static str,
    /// Label and value pairs, each of which can be copied on its own.
    pub rows: Vec<(String, String)>,
    /// Shown above everything else. What they say is also in the rows or the text.
    pub swatches: Vec<Swatch>,
    /// PNG, JPEG, WebP, GIF or BMP bytes to show.
    pub image: Option<Vec<u8>>,
    /// A rendered document, used by the Markdown preview.
    pub blocks: Vec<Block>,
    /// Binary result, offered through "Save".
    pub bytes: Option<Vec<u8>>,
    /// One line about the result, such as "3 matches".
    pub note: String,
    /// Byte ranges to highlight in the first input.
    pub marks: Vec<(usize, usize)>,
}

impl Output {
    pub fn text(t: impl Into<String>, lang: &'static str) -> Self {
        Output {
            text: t.into(),
            lang,
            ..Default::default()
        }
    }
    pub fn rows(rows: Vec<(String, String)>) -> Self {
        Output {
            rows,
            ..Default::default()
        }
    }
    pub fn note(mut self, n: impl Into<String>) -> Self {
        self.note = n.into();
        self
    }
    /// Text if the bytes are readable text, otherwise a binary result.
    pub fn from_bytes(b: Vec<u8>) -> Self {
        match String::from_utf8(b) {
            Ok(t) if !t.contains('\0') => Output::text(t, ""),
            Ok(t) => Self::binary(t.into_bytes()),
            Err(e) => Self::binary(e.into_bytes()),
        }
    }
    fn binary(b: Vec<u8>) -> Self {
        let shown = b.len().min(512);
        let mut hex = String::new();
        for (i, c) in b[..shown].chunks(16).enumerate() {
            let h: Vec<String> = c.iter().map(|x| format!("{x:02x}")).collect();
            let a: String = c
                .iter()
                .map(|&x| {
                    if (32..127).contains(&x) {
                        x as char
                    } else {
                        '.'
                    }
                })
                .collect();
            hex += &format!("{:08x}  {:<47}  {a}\n", i * 16, h.join(" "));
        }
        let more = if b.len() > shown {
            ", showing the first 512"
        } else {
            ""
        };
        Output {
            text: hex,
            note: format!(
                "Binary data, {} bytes{more}. Save it to keep the full result.",
                b.len()
            ),
            bytes: Some(b),
            ..Default::default()
        }
    }
}

pub fn hex(b: impl AsRef<[u8]>) -> String {
    b.as_ref().iter().map(|x| format!("{x:02x}")).collect()
}
