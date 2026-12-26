//! Shows rendered Markdown with ordinary widgets. Nothing is loaded here.
use super::wrap::WrapLayout;
use crate::markdown;
use crate::tool::{Block, Image};
use gtk::{gdk, prelude::*};
use sourceview5::prelude::*;
use std::rc::Rc;

/// Code longer than this is shown without colours.
const COLOUR_LIMIT: usize = 20_000;

/// What a document being read can do, unlike a preview of entered text.
pub struct Live {
    pub follow: Rc<dyn Fn(&str)>,
    pub copy: Rc<dyn Fn(&str)>,
    pub dark: bool,
}

/// The parts of a shown document that are needed later.
#[derive(Default)]
pub struct Shown {
    pub labels: Vec<gtk::Label>,
    pub headings: Vec<(u8, gtk::Label)>,
    /// Pictures still to be loaded, and where they go.
    pub images: Vec<(Image, gtk::Box)>,
}

/// Fills a box with a document, block by block.
pub struct Render {
    live: Option<Live>,
    pub shown: Shown,
    centre: bool,
    to: gtk::Box,
}

pub fn render(b: &gtk::Box, blocks: &[Block]) {
    let mut r = Render::new(b, None);
    for x in blocks {
        r.add(x)
    }
}

/// Whether Pango accepts this. Links are GTK's addition, so they are left out.
fn valid(markup: &str) -> bool {
    let mut s = String::new();
    let mut rest = markup;
    while let Some(at) = rest.find("<a ") {
        s += &rest[..at];
        s += "<span>";
        rest = rest[at..].find('>').map_or("", |e| &rest[at + e + 1..]);
    }
    s += rest;
    gtk::pango::parse_markup(&s.replace("</a>", "</span>"), '\0').is_ok()
}

impl Render {
    pub fn new(to: &gtk::Box, live: Option<Live>) -> Self {
        while let Some(c) = to.first_child() {
            to.remove(&c);
        }
        Render {
            live,
            shown: Shown::default(),
            centre: false,
            to: to.clone(),
        }
    }

    pub fn add(&mut self, b: &Block) {
        let w = self.block(b);
        self.to.append(&w)
    }

    fn label(&mut self, markup: &str) -> gtk::Label {
        let l = gtk::Label::builder()
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(if self.centre { 0.5 } else { 0.0 })
            .justify(if self.centre {
                gtk::Justification::Center
            } else {
                gtk::Justification::Left
            })
            .selectable(true)
            .focusable(false)
            .build();
        if self.centre {
            l.add_css_class("center")
        }
        // Raw text is a safe fallback, should the markup ever be refused.
        if valid(markup) {
            l.set_markup(markup)
        } else {
            l.set_text(markup)
        }
        if let Some(live) = &self.live {
            let f = live.follow.clone();
            l.connect_activate_link(move |_, to| {
                f(to);
                gtk::glib::Propagation::Stop
            });
        }
        self.shown.labels.push(l.clone());
        l
    }

    fn block(&mut self, b: &Block) -> gtk::Widget {
        match b {
            Block::Heading(n, m) => {
                let l = self.label(m);
                l.add_css_class(["h1", "h2", "h3", "h4"][(*n as usize).clamp(1, 4) - 1]);
                l.set_margin_top(14);
                l.set_accessible_role(gtk::AccessibleRole::Heading);
                self.shown.headings.push((*n, l.clone()));
                l.upcast()
            }
            Block::Para {
                quote,
                depth,
                marker,
                markup,
            } => {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                // Further paragraphs of a list item line up with its first one.
                let after = if marker.is_empty() && *depth > 0 {
                    18
                } else {
                    0
                };
                row.set_margin_start(
                    (depth.saturating_sub(1) * 24 + quote.saturating_sub(1) * 16 + after) as i32,
                );
                row.set_margin_top(if *depth > 0 { 0 } else { 4 });
                if *quote > 0 {
                    row.add_css_class("quote");
                }
                if *depth > 0 {
                    row.add_css_class("item");
                }
                if !marker.is_empty() {
                    row.append(
                        &gtk::Label::builder()
                            .label(marker)
                            .valign(gtk::Align::Start)
                            .build(),
                    );
                }
                let l = self.label(markup);
                l.set_hexpand(true);
                row.append(&l);
                row.upcast()
            }
            Block::Code(c, lang) => self.code(c, lang),
            Block::Table(rows) => {
                let g = gtk::Grid::builder()
                    .halign(if self.centre {
                        gtk::Align::Center
                    } else {
                        gtk::Align::Start
                    })
                    .build();
                for (y, r) in rows.iter().enumerate() {
                    for (x, c) in r.iter().enumerate() {
                        let l = self.label(c);
                        if self.live.is_some() {
                            // Long cells wrap, but only once they are really long.
                            l.set_width_chars(markdown::plain(c).chars().count().min(24) as i32);
                            l.set_max_width_chars(60);
                        } else {
                            l.set_wrap(false);
                        }
                        l.add_css_class("cell");
                        if y == 0 {
                            l.add_css_class("head");
                        }
                        g.attach(&l, x as i32, y as i32, 1, 1);
                    }
                }
                gtk::ScrolledWindow::builder()
                    .child(&g)
                    .vscrollbar_policy(gtk::PolicyType::Never)
                    .build()
                    .upcast()
            }
            Block::Rule => gtk::Separator::builder()
                .orientation(gtk::Orientation::Horizontal)
                .margin_top(8)
                .margin_bottom(8)
                .build()
                .upcast(),
            Block::Images(all) => {
                let row = gtk::Box::builder()
                    .layout_manager(&WrapLayout::default())
                    .halign(if self.centre {
                        gtk::Align::Center
                    } else {
                        gtk::Align::Start
                    })
                    .margin_top(4)
                    .margin_bottom(4)
                    .build();
                for i in all {
                    let slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                    self.follow_on_click(&slot, &i.link);
                    row.append(&slot);
                    self.shown.images.push((i.clone(), slot));
                }
                row.upcast()
            }
            Block::Center(b) => {
                self.centre = true;
                let w = self.block(b);
                self.centre = false;
                w
            }
        }
    }

    fn follow_on_click(&self, w: &gtk::Box, to: &str) {
        let Some(live) = self.live.as_ref().filter(|_| !to.is_empty()) else {
            return;
        };
        w.set_cursor_from_name(Some("pointer"));
        w.set_tooltip_text(Some(to));
        let click = gtk::GestureClick::new();
        let (f, to) = (live.follow.clone(), to.to_string());
        click.connect_released(move |_, _, _, _| f(&to));
        w.add_controller(click);
    }

    fn code(&mut self, code: &str, lang: &str) -> gtk::Widget {
        let l = gtk::Label::builder()
            .label(code)
            .xalign(0.0)
            .selectable(true)
            .focusable(false)
            .build();
        let s = gtk::ScrolledWindow::builder()
            .child(&l)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let Some(live) = &self.live else {
            s.add_css_class("code");
            return s.upcast();
        };
        if let Some(m) = coloured(code, lang, live.dark) {
            l.set_markup(&m)
        }
        self.shown.labels.push(l);
        let b = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text("Copy this code")
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .build();
        let (f, c) = (live.copy.clone(), code.to_string());
        b.connect_clicked(move |_| f(&c));
        let o = gtk::Overlay::builder()
            .child(&s)
            .css_classes(["code"])
            .build();
        o.add_overlay(&b);
        o.upcast()
    }
}

/// Code as markup, in the colours of the editor elsewhere in the app.
fn coloured(code: &str, lang: &str, dark: bool) -> Option<String> {
    // "rust,ignore" and "js {1,3}" both start with the language.
    let lang = lang
        .split([',', ' ', '{'])
        .next()
        .unwrap_or("")
        .to_lowercase();
    if lang.is_empty() || code.len() > COLOUR_LIMIT {
        return None;
    }
    let known = match lang.as_str() {
        "bash" | "shell" | "zsh" | "console" | "shell-session" => "sh",
        "javascript" | "node" => "js",
        "python" | "py" => "python3",
        "c++" => "cpp",
        "c#" | "csharp" => "c-sharp",
        "dockerfile" => "docker",
        "golang" => "go",
        l => l,
    };
    let m = sourceview5::LanguageManager::default();
    // Many people write the file extension, such as "yml" or "kt".
    let language = m
        .language(known)
        .or_else(|| m.guess_language(Some(&format!("a.{known}")), None))?;
    let b = sourceview5::Buffer::with_language(&language);
    b.set_style_scheme(
        sourceview5::StyleSchemeManager::default()
            .scheme(if dark { "Adwaita-dark" } else { "Adwaita" })
            .as_ref(),
    );
    b.set_text(code);
    b.ensure_highlight(&b.start_iter(), &b.end_iter());
    let mut out = String::new();
    let mut at = b.start_iter();
    while !at.is_end() {
        let mut next = at;
        if !next.forward_to_tag_toggle(None::<&gtk::TextTag>) {
            next = b.end_iter()
        }
        let text = markdown::esc(&b.text(&at, &next, true));
        let mut style = String::new();
        for t in at.tags() {
            if t.is_foreground_set()
                && let Some(c) = t.foreground_rgba()
            {
                style = format!(" foreground=\"{}\"", hex(&c));
            }
        }
        if style.is_empty() {
            out += &text
        } else {
            out += &format!("<span{style}>{text}</span>")
        }
        at = next;
    }
    Some(out)
}

fn hex(c: &gdk::RGBA) -> String {
    let n = |v: f32| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", n(c.red()), n(c.green()), n(c.blue()))
}
