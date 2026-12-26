//! Turns Markdown into the blocks a window shows. Nothing is loaded here.
use crate::tool::{Block, Image};
use pulldown_cmark::*;

/// Escapes text for Pango markup.
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn attr(s: &str) -> String {
    esc(s).replace('"', "&quot;")
}

/// The text of Pango markup, without the markup.
pub fn plain(markup: &str) -> String {
    let (mut out, mut tag) = (String::new(), false);
    for c in markup.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    html_escape::decode_html_entities(&out).into_owned()
}

/// The name a link such as `#getting-started` uses for a heading.
pub fn anchor(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// Code within a sentence, on a tint that suits light and dark.
const CODE: &str = "<span face=\"monospace\" background=\"#808080\" bgalpha=\"20%\">";

/// An inline tag that hasn't been closed yet.
struct Open {
    name: &'static str,
    close: &'static str,
    /// Where the opening tag starts and ends in the text so far.
    start: usize,
    body: usize,
    href: String,
}

#[derive(Default)]
struct Builder {
    /// Whether links and pictures come alive, or are only described.
    full: bool,
    blocks: Vec<Block>,
    cur: String,
    open: Vec<Open>,
    quote: usize,
    marker: String,
    lists: Vec<Option<u64>>,
    code: Option<(String, String)>,
    table: Vec<Vec<String>>,
    heading: Option<u8>,
    images: Vec<Image>,
    /// Whether the waiting pictures came before the text around them.
    images_first: bool,
    image: Option<Image>,
    html: Option<String>,
    /// HTML elements that can be centred, with whether they are.
    boxes: Vec<(String, bool)>,
    /// An HTML element whose contents are left out, such as a script.
    skip: Option<String>,
}

impl Builder {
    fn start(&mut self, name: &'static str, tag: &str, close: &'static str) {
        let start = self.cur.len();
        self.cur += tag;
        self.open.push(Open {
            name,
            close,
            start,
            body: self.cur.len(),
            href: String::new(),
        });
    }

    fn link(&mut self, href: &str) {
        // The title is what hovering shows, so the real address is always visible.
        let tag = format!("<a href=\"{}\" title=\"{}\">", attr(href), attr(&esc(href)));
        self.start("a", &tag, "</a>");
        if let Some(o) = self.open.last_mut() {
            o.href = href.into()
        }
    }

    /// Closes a tag, and any left open inside it, so markup is always balanced.
    fn end(&mut self, name: &str) {
        if !self.open.iter().any(|o| o.name == name) {
            return;
        }
        while let Some(o) = self.open.pop() {
            self.close(&o);
            if o.name == name {
                break;
            }
        }
    }

    fn close(&mut self, o: &Open) {
        if self.cur.len() == o.body {
            self.cur.truncate(o.start)
        } else {
            self.cur += o.close
        }
    }

    fn end_all(&mut self) {
        while let Some(o) = self.open.pop() {
            self.close(&o)
        }
    }

    /// Whether only tags that are still open have been written.
    fn blank(&self) -> bool {
        let mut end = self.cur.len();
        for o in self.open.iter().rev() {
            if end != o.body {
                break;
            }
            end = o.start;
        }
        self.cur[..end].trim().is_empty()
    }

    fn push(&mut self, b: Block) {
        self.blocks.push(if self.boxes.iter().any(|b| b.1) {
            Block::Center(Box::new(b))
        } else {
            b
        })
    }

    fn push_images(&mut self) {
        if !self.images.is_empty() {
            let i = std::mem::take(&mut self.images);
            self.push(Block::Images(i))
        }
    }

    /// Ends the paragraph or heading being written.
    fn flush(&mut self) {
        self.end_all();
        if self.images_first {
            self.push_images()
        }
        let text = std::mem::take(&mut self.cur).trim().to_string();
        let marker = std::mem::take(&mut self.marker);
        match self.heading.take() {
            Some(n) if !text.is_empty() => self.push(Block::Heading(n, text)),
            None if !text.is_empty() || !marker.is_empty() => {
                let b = Block::Para {
                    quote: self.quote,
                    depth: self.lists.len(),
                    marker,
                    markup: text,
                };
                self.push(b)
            }
            _ => {}
        }
        self.push_images();
    }

    fn item(&mut self) {
        self.marker = match self.lists.last_mut() {
            Some(Some(n)) => {
                *n += 1;
                format!("{}.", *n - 1)
            }
            _ => "•".into(),
        }
    }

    fn picture(&mut self, mut i: Image) {
        if let Some(o) = self.open.iter().rev().find(|o| o.name == "a") {
            i.link = o.href.clone()
        }
        if self.images.is_empty() {
            self.images_first = self.blank()
        }
        self.images.push(i)
    }

    fn text(&mut self, s: &str) {
        if self.full && !self.open.iter().any(|o| o.name == "a") {
            self.bare_links(s)
        } else {
            self.cur += &esc(s)
        }
    }

    /// Writes text, turning web addresses in it into links.
    fn bare_links(&mut self, mut s: &str) {
        while let Some(at) = ["https://", "http://"]
            .iter()
            .filter_map(|p| s.find(p))
            .min()
        {
            let rest = &s[at..];
            let mut url = &rest[..rest
                .find(|c: char| c.is_whitespace() || "<>\"'`".contains(c))
                .unwrap_or(rest.len())];
            while url.ends_with(['.', ',', ':', ';', '!', '?', '*'])
                || url.ends_with(')') && url.matches(')').count() > url.matches('(').count()
            {
                url = &url[..url.len() - 1];
            }
            self.cur += &esc(&s[..at]);
            if url.ends_with("//") || s[..at].ends_with(char::is_alphanumeric) {
                self.cur += &esc(url);
            } else {
                self.link(url);
                self.cur += &esc(url);
                self.end("a");
            }
            s = &rest[url.len()..];
        }
        self.cur += &esc(s);
    }

    /// Reads the HTML that Markdown files often contain. Unknown tags are left
    /// out and their text is kept; scripts and styles are left out completely.
    fn read_html(&mut self, mut s: &str) {
        while let Some(at) = s.find('<') {
            self.html_text(&s[..at]);
            s = &s[at..];
            if s.starts_with("<!--") {
                s = s.find("-->").map_or("", |e| &s[e + 3..]);
                continue;
            }
            let mut quoted = None;
            let end = s.char_indices().find(|&(_, c)| {
                match quoted {
                    Some(q) if c == q => quoted = None,
                    None if c == '"' || c == '\'' => quoted = Some(c),
                    _ => {}
                }
                quoted.is_none() && c == '>'
            });
            let Some((end, _)) = end else {
                break;
            };
            self.tag(&s[1..end]);
            s = &s[end + 1..];
        }
        self.html_text(s);
    }

    fn html_text(&mut self, s: &str) {
        if self.skip.is_some() || s.is_empty() {
            return;
        }
        let s = html_escape::decode_html_entities(s);
        if let Some(c) = &mut self.code {
            c.0 += &s;
            return;
        }
        if s.starts_with(char::is_whitespace) && !self.cur.ends_with([' ', '\n']) {
            self.cur.push(' ')
        }
        let words = s.split_whitespace().collect::<Vec<_>>().join(" ");
        self.text(&words);
        if !words.is_empty() && s.ends_with(char::is_whitespace) {
            self.cur.push(' ')
        }
    }

    fn tag(&mut self, t: &str) {
        let ending = t.starts_with('/');
        let t = t.trim_start_matches('/');
        let len = t
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(t.len());
        let (name, rest) = (t[..len].to_lowercase(), &t[len..]);
        if let Some(s) = &self.skip {
            if ending && *s == name {
                self.skip = None
            }
            return;
        }
        if self.code.is_some() && name != "pre" {
            return;
        }
        let inline = match name.as_str() {
            "b" | "strong" => ("b", "<b>", "</b>"),
            "i" | "em" => ("i", "<i>", "</i>"),
            "u" | "ins" => ("u", "<u>", "</u>"),
            "s" | "del" | "strike" => ("s", "<s>", "</s>"),
            "code" | "kbd" | "samp" | "tt" => ("tt", CODE, "</span>"),
            "sub" => ("sub", "<sub>", "</sub>"),
            "sup" => ("sup", "<sup>", "</sup>"),
            "small" => ("small", "<small>", "</small>"),
            _ => ("", "", ""),
        };
        if !inline.0.is_empty() {
            return if ending {
                self.end(inline.0)
            } else {
                self.start(inline.0, inline.1, inline.2)
            };
        }
        match name.as_str() {
            "script" | "style" | "title" | "svg" if !ending => self.skip = Some(name),
            "a" if ending => self.end("a"),
            "a" => {
                if let Some(h) = attribute(rest, "href") {
                    self.end("a");
                    self.link(&h)
                }
            }
            "br" => self.cur.push('\n'),
            "img" => {
                if let Some(src) = attribute(rest, "src") {
                    let i = Image {
                        src,
                        alt: attribute(rest, "alt").unwrap_or_default(),
                        width: attribute(rest, "width")
                            .and_then(|w| w.trim_end_matches("px").parse().ok()),
                        ..Default::default()
                    };
                    self.picture(i)
                }
            }
            "hr" => {
                self.flush();
                self.push(Block::Rule)
            }
            "pre" if ending => {
                if let Some((c, l)) = self.code.take() {
                    self.push(Block::Code(c.trim_matches('\n').into(), l))
                }
            }
            "pre" => {
                self.flush();
                self.code = Some(Default::default())
            }
            "ul" | "ol" => {
                self.flush();
                if ending {
                    self.lists.pop();
                } else {
                    self.lists.push((name == "ol").then_some(1))
                }
            }
            "li" => {
                self.flush();
                if !ending {
                    self.item()
                }
            }
            "p" | "div" | "center" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                if ending {
                    if let Some(n) = self.boxes.iter().rposition(|b| b.0 == name) {
                        self.boxes.truncate(n)
                    }
                    return;
                }
                // A new paragraph ends the one before it.
                if self.boxes.last().is_some_and(|b| b.0 == "p") {
                    self.boxes.pop();
                }
                if let Some(n) = name.strip_prefix('h') {
                    self.heading = n.parse().ok()
                }
                let centred = name == "center"
                    || attribute(rest, "align").is_some_and(|a| a.eq_ignore_ascii_case("center"));
                self.boxes.push((name, centred))
            }
            "table" | "tr" | "details" | "summary" | "section" | "blockquote" | "dl" | "dt"
            | "dd" | "figure" | "figcaption" => self.flush(),
            "td" | "th" => self.cur.push(' '),
            _ => {}
        }
    }

    fn event(&mut self, e: Event) {
        // Inside a picture, everything is its description.
        if let Some(i) = &mut self.image {
            match e {
                Event::End(TagEnd::Image) => {
                    if let Some(i) = self.image.take() {
                        self.picture(i)
                    }
                }
                Event::Text(s) | Event::Code(s) => i.alt += &s,
                Event::SoftBreak | Event::HardBreak => i.alt.push(' '),
                _ => {}
            }
            return;
        }
        match e {
            Event::Start(Tag::CodeBlock(k)) => {
                self.flush();
                let lang = match k {
                    CodeBlockKind::Fenced(l) => l.to_string(),
                    _ => String::new(),
                };
                self.code = Some((String::new(), lang));
            }
            Event::Start(Tag::MetadataBlock(_)) => self.code = Some((String::new(), "yaml".into())),
            Event::End(TagEnd::CodeBlock | TagEnd::MetadataBlock(_)) => {
                if let Some((c, l)) = self.code.take() {
                    self.push(Block::Code(c.trim_end_matches('\n').into(), l));
                }
            }
            Event::Text(s) => match &mut self.code {
                Some(c) => c.0.push_str(&s),
                None if self.skip.is_some() => {}
                None => self.text(&s),
            },
            Event::Code(s) if self.full => {
                self.cur += &format!("{CODE}{}</span>", esc(&s));
            }
            Event::Code(s) => self.cur += &format!("<tt>{}</tt>", esc(&s)),
            Event::Html(s) | Event::InlineHtml(s) => match &mut self.html {
                Some(h) => h.push_str(&s),
                None if self.full => self.read_html(&s),
                None => self.cur += &esc(&s),
            },
            Event::Start(Tag::HtmlBlock) if self.full => self.html = Some(String::new()),
            Event::End(TagEnd::HtmlBlock) => {
                if let Some(h) = self.html.take() {
                    self.read_html(&h)
                }
            }
            Event::SoftBreak => self.cur.push(' '),
            Event::HardBreak => self.cur.push('\n'),
            Event::Rule => {
                self.flush();
                self.push(Block::Rule);
            }
            Event::TaskListMarker(d) => self.marker = if d { "☑" } else { "☐" }.into(),
            Event::FootnoteReference(n) => self.cur += &format!("<sup>[{}]</sup>", esc(&n)),
            Event::Start(Tag::FootnoteDefinition(n)) => {
                self.flush();
                self.marker = format!("[{n}]");
            }
            Event::End(TagEnd::FootnoteDefinition) => self.flush(),
            Event::Start(Tag::Heading { level, .. }) => {
                self.flush();
                self.heading = Some(level as u8);
            }
            Event::End(TagEnd::Heading(_)) => self.flush(),
            Event::Start(Tag::Paragraph) if self.lists.is_empty() && self.marker.is_empty() => {
                self.flush()
            }
            Event::End(TagEnd::Paragraph) => self.flush(),
            Event::Start(Tag::BlockQuote(k)) => {
                self.flush();
                self.quote += 1;
                if let Some(k) = k {
                    self.cur = format!("<b>{k:?}</b>");
                    self.flush();
                }
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                self.flush();
                self.quote -= 1;
            }
            Event::Start(Tag::List(n)) => {
                self.flush();
                self.lists.push(n);
            }
            Event::End(TagEnd::List(_)) => {
                self.flush();
                self.lists.pop();
            }
            Event::Start(Tag::Item) => self.item(),
            Event::End(TagEnd::Item) => self.flush(),
            Event::Start(Tag::Emphasis) => self.start("i", "<i>", "</i>"),
            Event::End(TagEnd::Emphasis) => self.end("i"),
            Event::Start(Tag::Strong) => self.start("b", "<b>", "</b>"),
            Event::End(TagEnd::Strong) => self.end("b"),
            Event::Start(Tag::Strikethrough) => self.start("s", "<s>", "</s>"),
            Event::End(TagEnd::Strikethrough) => self.end("s"),
            Event::Start(Tag::Link { dest_url, .. }) if self.full => self.link(&dest_url),
            Event::Start(Tag::Link { dest_url, .. }) => {
                self.start("a", "<u>", "</u>");
                if let Some(o) = self.open.last_mut() {
                    o.href = dest_url.to_string()
                }
            }
            Event::End(TagEnd::Link) => {
                let u = self
                    .open
                    .iter()
                    .rev()
                    .find(|o| o.name == "a")
                    .map(|o| esc(&o.href));
                self.end("a");
                if let Some(u) = u.filter(|_| !self.full)
                    && !self.cur.ends_with(&format!("<u>{u}</u>"))
                {
                    self.cur += &format!(" <small>({u})</small>");
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) if self.full => {
                self.image = Some(Image {
                    src: dest_url.to_string(),
                    ..Default::default()
                })
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                self.start("image", "<i>[Image: ", "]</i>");
                if let Some(o) = self.open.last_mut() {
                    // Shown even without a description.
                    (o.href, o.body) = (dest_url.to_string(), usize::MAX);
                }
            }
            Event::End(TagEnd::Image) => {
                let u = self.open.iter().rev().find(|o| o.name == "image");
                let u = u.map(|o| esc(&o.href)).unwrap_or_default();
                self.end("image");
                self.cur += &format!(" <small>({u})</small>");
            }
            Event::Start(Tag::Table(_)) => {
                self.flush();
                self.table.clear();
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => self.table.push(vec![]),
            Event::End(TagEnd::TableCell) => {
                self.end_all();
                if let Some(r) = self.table.last_mut() {
                    r.push(std::mem::take(&mut self.cur));
                }
            }
            Event::End(TagEnd::Table) => {
                let t = std::mem::take(&mut self.table);
                self.push(Block::Table(t));
                self.push_images();
            }
            _ => {}
        }
    }
}

/// The value of an HTML attribute.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut s = tag;
    loop {
        s = s.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        let end = s
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(s.len());
        if end == 0 {
            return None;
        }
        let key = &s[..end];
        s = s[end..].trim_start();
        let mut value = "";
        if let Some(v) = s.strip_prefix('=') {
            let v = v.trim_start();
            let quote = v.chars().next().filter(|c| *c == '"' || *c == '\'');
            (value, s) = match quote {
                Some(q) => v[1..].split_once(q).unwrap_or((&v[1..], "")),
                None => v.split_at(v.find(char::is_whitespace).unwrap_or(v.len())),
            };
        }
        if key.eq_ignore_ascii_case(name) {
            return Some(html_escape::decode_html_entities(value).trim().to_string());
        }
    }
}

const BASIC: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS);

pub fn html(text: &str) -> String {
    let mut h = String::new();
    pulldown_cmark::html::push_html(&mut h, Parser::new_ext(text, BASIC));
    h
}

/// For text entered into the tool: links and pictures are only described.
pub fn preview(text: &str) -> Vec<Block> {
    build(text, BASIC, false)
}

/// For a file being read: with links, pictures and simple HTML.
pub fn document(text: &str) -> Vec<Block> {
    let more = Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    build(text, BASIC | more, true)
}

fn build(text: &str, o: Options, full: bool) -> Vec<Block> {
    let mut b = Builder {
        full,
        ..Default::default()
    };
    for e in TextMergeStream::new(Parser::new_ext(text, o)) {
        b.event(e)
    }
    b.flush();
    b.blocks
}
