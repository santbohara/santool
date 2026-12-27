//! Pieces that both the tools and the color picker show.
use crate::tool::Swatch;
use gtk::{pango, prelude::*};

pub fn icon_button(icon: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tip)
        .css_classes(["flat"])
        .build();
    b.update_property(&[gtk::accessible::Property::Label(tip)]);
    b
}

/// A value under its name, with a button to copy it.
pub fn value_row(name: &str, value: &str, copy: impl Fn(&str) + 'static) -> gtk::ListBoxRow {
    let row = gtk::Box::builder()
        .spacing(6)
        .margin_start(12)
        .margin_end(6)
        .margin_top(4)
        .margin_bottom(4)
        .build();
    let col = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    col.append(
        &gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            .css_classes(["caption", "dim-label"])
            .build(),
    );
    let plain = pango::AttrList::new();
    plain.insert(pango::AttrInt::new_insert_hyphens(false));
    col.append(
        &gtk::Label::builder()
            .label(value)
            .attributes(&plain)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::Char)
            .selectable(true)
            .focusable(false)
            .css_classes(["value"])
            .build(),
    );
    row.append(&col);
    let b = icon_button("edit-copy-symbolic", &format!("Copy {name}"));
    b.set_valign(gtk::Align::Center);
    let value = value.to_string();
    b.connect_clicked(move |_| copy(&value));
    row.append(&b);
    gtk::ListBoxRow::builder()
        .child(&row)
        .activatable(false)
        .focusable(false)
        .build()
}

/// A piece of color with its name on it, and its value in a form that fits.
/// Clicking it copies the value itself.
pub fn tile(s: &Swatch, shown: &str, copy: impl Fn(&str) + 'static) -> gtk::Button {
    let paint = gtk::DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .build();
    let [r, g, b, a] = s.color.map(|v| v as f64 / 255.0);
    paint.set_draw_func(move |_, cr, w, h| {
        if a < 1.0 {
            // Squares behind it, as in any picture editor.
            cr.set_source_rgb(1.0, 1.0, 1.0);
            let _ = cr.paint();
            cr.set_source_rgb(0.8, 0.8, 0.8);
            for y in 0..=h / 8 {
                for x in (y % 2..=w / 8).step_by(2) {
                    cr.rectangle(x as f64 * 8.0, y as f64 * 8.0, 8.0, 8.0);
                }
            }
            let _ = cr.fill();
        }
        cr.set_source_rgba(r, g, b, a);
        let _ = cr.paint();
    });
    let words = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .valign(gtk::Align::Center)
        .margin_start(6)
        .margin_end(6)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    let [r, g, b, _] = s.ink.map(|v| v as u16 * 257);
    let word = |text: &str, class: &str| {
        let ink = pango::AttrList::new();
        ink.insert(pango::AttrColor::new_foreground(r, g, b));
        words.append(
            &gtk::Label::builder()
                .label(text)
                .attributes(&ink)
                .ellipsize(pango::EllipsizeMode::End)
                .css_classes([class])
                .build(),
        );
    };
    if !s.title.is_empty() {
        word(&s.title, "heading");
    }
    word(shown, "value");
    let over = gtk::Overlay::builder().child(&paint).build();
    over.add_overlay(&words);
    over.set_measure_overlay(&words, true);
    let tip = format!("Copy {}", s.value);
    let b = gtk::Button::builder()
        .child(&over)
        .tooltip_text(&tip)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["tile"])
        .build();
    b.set_cursor_from_name(Some("pointer"));
    let label = format!("{tip} {}", s.title);
    b.update_property(&[gtk::accessible::Property::Label(label.trim())]);
    let value = s.value.clone();
    b.connect_clicked(move |_| copy(&value));
    b
}
