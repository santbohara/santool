//! Shows rendered Markdown with ordinary widgets: nothing is ever loaded.
use crate::tool::Block;
use gtk::prelude::*;

fn label(markup: &str) -> gtk::Label {
    let l = gtk::Label::builder()
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .selectable(true)
        .focusable(false)
        .build();
    // Raw text is a safe fallback, should the markup ever be refused.
    match gtk::pango::parse_markup(markup, '\0') {
        Ok(_) => l.set_markup(markup),
        Err(_) => l.set_text(markup),
    }
    l
}

pub fn render(b: &gtk::Box, blocks: &[Block]) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
    for x in blocks {
        match x {
            Block::Heading(n, m) => {
                let l = label(m);
                l.add_css_class(["h1", "h2", "h3", "h4"][(*n as usize).clamp(1, 4) - 1]);
                l.set_margin_top(14);
                l.set_accessible_role(gtk::AccessibleRole::Heading);
                b.append(&l);
            }
            Block::Para {
                quote,
                depth,
                marker,
                markup,
            } => {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                row.set_margin_start(
                    (depth.saturating_sub(1) * 24 + quote.saturating_sub(1) * 16) as i32,
                );
                row.set_margin_top(if *depth > 0 { 0 } else { 4 });
                if *quote > 0 {
                    row.add_css_class("quote");
                }
                if !marker.is_empty() {
                    row.append(
                        &gtk::Label::builder()
                            .label(marker)
                            .valign(gtk::Align::Start)
                            .build(),
                    );
                }
                let l = label(markup);
                l.set_hexpand(true);
                row.append(&l);
                b.append(&row);
            }
            Block::Code(c, _) => {
                let l = gtk::Label::builder()
                    .label(c)
                    .xalign(0.0)
                    .selectable(true)
                    .focusable(false)
                    .build();
                let s = gtk::ScrolledWindow::builder()
                    .child(&l)
                    .vscrollbar_policy(gtk::PolicyType::Never)
                    .css_classes(["code"])
                    .build();
                b.append(&s);
            }
            Block::Table(rows) => {
                let g = gtk::Grid::builder().halign(gtk::Align::Start).build();
                for (y, r) in rows.iter().enumerate() {
                    for (x, c) in r.iter().enumerate() {
                        let l = label(c);
                        l.set_wrap(false);
                        l.add_css_class("cell");
                        if y == 0 {
                            l.add_css_class("head");
                        }
                        g.attach(&l, x as i32, y as i32, 1, 1);
                    }
                }
                b.append(
                    &gtk::ScrolledWindow::builder()
                        .child(&g)
                        .vscrollbar_policy(gtk::PolicyType::Never)
                        .build(),
                );
            }
            Block::Rule => b.append(&gtk::Separator::new(gtk::Orientation::Horizontal)),
        }
    }
}
