//! One tool on screen, built from its description.
use super::parts::{self, icon_button};
use super::{App, clipboard, doc, picker};
use crate::tool::*;
use gtk::{gdk, gio, glib, prelude::*};
use sourceview5::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// The most text put on screen; copying and saving always use all of it.
const SHOWN: usize = 400_000;
const COLOUR_LIMIT: usize = 200_000;

struct Pane {
    buf: sourceview5::Buffer,
    file: RefCell<Option<PathBuf>>,
    stack: gtk::Stack,
    name: gtk::Label,
    scroll: Option<gtk::ScrolledWindow>,
}

pub struct Page {
    pub tool: &'static Tool,
    pub root: gtk::Box,
    pub paned: Option<gtk::Paned>,
    app: Weak<App>,
    panes: Vec<Pane>,
    opts: RefCell<std::collections::BTreeMap<&'static str, String>>,
    out: sourceview5::Buffer,
    out_view: gtk::ScrolledWindow,
    rows: gtk::ListBox,
    rows_scroll: gtk::ScrolledWindow,
    tiles: gtk::FlowBox,
    tiles_scroll: gtk::ScrolledWindow,
    picture: gtk::Picture,
    doc: gtk::Box,
    doc_scroll: gtk::ScrolledWindow,
    status: gtk::Label,
    /// Shown in place of a result while there is none.
    hint: gtk::Label,
    copy: gtk::Button,
    save: gtk::Button,
    last: RefCell<Output>,
    timer: RefCell<Option<glib::SourceId>>,
    busy: Cell<bool>,
    again: Cell<bool>,
}

fn buffer(lang: &str) -> sourceview5::Buffer {
    let b = sourceview5::Buffer::new(None);
    b.set_highlight_matching_brackets(false);
    // Wrapped tokens and hashes must not gain hyphens that aren't there.
    if let Some(t) = b.create_tag(None, &[("insert-hyphens", &false)]) {
        b.connect_changed(move |b| b.apply_tag(&t, &b.start_iter(), &b.end_iter()));
    }
    if !lang.is_empty() {
        b.set_language(
            sourceview5::LanguageManager::default()
                .language(lang)
                .as_ref(),
        );
    }
    b
}

fn editor(b: &sourceview5::Buffer, editable: bool, wrap: bool) -> gtk::ScrolledWindow {
    let v = sourceview5::View::builder()
        .buffer(b)
        .editable(editable)
        .monospace(true)
        .top_margin(10)
        .bottom_margin(10)
        .left_margin(12)
        .right_margin(12)
        .wrap_mode(if wrap {
            gtk::WrapMode::WordChar
        } else {
            gtk::WrapMode::None
        })
        .css_classes(["editor"])
        .accepts_tab(false)
        .build();
    gtk::ScrolledWindow::builder()
        .child(&v)
        .hexpand(true)
        .vexpand(true)
        .min_content_height(90)
        .build()
}

fn hint(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .valign(gtk::Align::Start)
        .can_target(false)
        .css_classes(["hint"])
        .build()
}

fn all_text(b: &sourceview5::Buffer) -> String {
    b.text(&b.start_iter(), &b.end_iter(), true).into()
}

impl Page {
    pub fn new(app: &Rc<App>, tool: &'static Tool) -> Rc<Self> {
        let wrap = app.settings.borrow().wrap;
        let short = !tool.inputs.is_empty() && tool.inputs.iter().all(|i| !i.file);
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_start(18)
            .margin_end(18)
            .margin_top(6)
            .margin_bottom(18)
            .build();
        root.append(
            &gtk::Label::builder()
                .label(tool.about)
                .xalign(0.0)
                .wrap(true)
                .css_classes(["dim-label"])
                .build(),
        );

        let opts = gtk::Box::builder()
            .layout_manager(&super::wrap::WrapLayout::default())
            .build();
        let panes_box = gtk::Box::builder()
            .spacing(12)
            .homogeneous(true)
            .hexpand(true)
            .vexpand(!short)
            .build();
        let mut panes = Vec::new();
        let mut heads = Vec::new();
        for f in tool.inputs {
            let buf = buffer(f.lang);
            let stack = gtk::Stack::builder().vexpand(!short).build();
            let mut scroll = None;
            if short {
                let e = gtk::Entry::builder().css_classes(["value"]).build();
                e.update_property(&[gtk::accessible::Property::Label(f.label)]);
                buf.bind_property("text", &e, "text")
                    .bidirectional()
                    .sync_create()
                    .build();
                stack.add_named(&e, Some("text"));
            } else {
                let s = editor(&buf, true, wrap);
                if let Some(v) = s.child() {
                    v.update_property(&[gtk::accessible::Property::Label(f.label)]);
                }
                let over = gtk::Overlay::builder().child(&s).build();
                let h = hint(if f.file {
                    "Type or paste here, or drop a file"
                } else {
                    "Type or paste here"
                });
                buf.connect_changed({
                    let h = h.clone();
                    move |b| h.set_visible(b.char_count() == 0)
                });
                over.add_overlay(&h);
                stack.add_named(&over, Some("text"));
                scroll = Some(s);
            }
            let name = gtk::Label::builder()
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .justify(gtk::Justification::Center)
                .css_classes(["title-4"])
                .build();
            stack.add_named(
                &gtk::Box::builder()
                    .valign(gtk::Align::Center)
                    .halign(gtk::Align::Center)
                    .margin_start(18)
                    .margin_end(18)
                    .build(),
                Some("file"),
            );
            if let Some(b) = stack.child_by_name("file").and_downcast::<gtk::Box>() {
                b.append(&name);
            }
            let head = gtk::Box::builder().spacing(2).build();
            head.append(
                &gtk::Label::builder()
                    .label(f.label)
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .css_classes(["pane-title"])
                    .build(),
            );
            let col = gtk::Box::new(gtk::Orientation::Vertical, 6);
            col.append(&head);
            if !short {
                stack.add_css_class("pane");
                stack.set_overflow(gtk::Overflow::Hidden);
            }
            col.append(&stack);
            panes_box.append(&col);
            heads.push(head);
            panes.push(Pane {
                buf,
                file: RefCell::new(None),
                stack,
                name,
                scroll,
            });
        }

        // Result side
        let out = buffer("");
        let out_view = editor(&out, false, wrap);
        if let Some(v) = out_view.child() {
            v.update_property(&[gtk::accessible::Property::Label("Result")]);
        }
        let rows = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["rows"])
            .build();
        let rows_scroll = gtk::ScrolledWindow::builder()
            .child(&rows)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .vexpand(true)
            .build();
        let tiles = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .homogeneous(true)
            .column_spacing(6)
            .row_spacing(6)
            .margin_start(12)
            .margin_end(12)
            .margin_top(12)
            .margin_bottom(6)
            .build();
        let tiles_scroll = gtk::ScrolledWindow::builder()
            .child(&tiles)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(320)
            .build();
        let picture = gtk::Picture::builder()
            .can_shrink(true)
            .content_fit(gtk::ContentFit::ScaleDown)
            .vexpand(true)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        let docb = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .css_classes(["doc"])
            .build();
        let doc_scroll = gtk::ScrolledWindow::builder()
            .child(&docb)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let status = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .css_classes(["status"])
            .selectable(true)
            .focusable(false)
            .build();
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["pane"])
            .overflow(gtk::Overflow::Hidden)
            .vexpand(true)
            .hexpand(true)
            .build();
        let hint = hint("The result appears here");
        hint.set_vexpand(true);
        for w in [
            status.upcast_ref::<gtk::Widget>(),
            hint.upcast_ref(),
            tiles_scroll.upcast_ref(),
            rows_scroll.upcast_ref(),
            picture.upcast_ref(),
            doc_scroll.upcast_ref(),
            out_view.upcast_ref(),
        ] {
            w.set_visible(false);
            body.append(w);
        }
        let copy = icon_button("edit-copy-symbolic", "Copy result");
        let save = icon_button("document-save-symbolic", "Save result");
        let ohead = gtk::Box::builder().spacing(2).build();
        ohead.append(
            &gtk::Label::builder()
                .label("Result")
                .xalign(0.0)
                .hexpand(true)
                .css_classes(["pane-title"])
                .build(),
        );
        let again = icon_button(
            "view-refresh-symbolic",
            if tool.inputs.is_empty() {
                "Generate again"
            } else {
                "Refresh"
            },
        );
        if tool.runs_empty {
            ohead.append(&again);
        }
        ohead.append(&copy);
        ohead.append(&save);
        let ocol = gtk::Box::new(gtk::Orientation::Vertical, 6);
        ocol.append(&ohead);
        ocol.append(&body);

        root.append(&opts);
        opts.set_visible(!tool.opts.is_empty());
        let paned = if tool.inputs.is_empty() || short {
            if short {
                root.append(&panes_box);
            }
            root.append(&ocol);
            None
        } else {
            let o = if tool.inputs.len() > 1 {
                gtk::Orientation::Vertical
            } else {
                gtk::Orientation::Horizontal
            };
            let p = gtk::Paned::builder()
                .orientation(o)
                .css_classes(["halves"])
                .start_child(&panes_box)
                .end_child(&ocol)
                .shrink_start_child(false)
                .shrink_end_child(false)
                .resize_start_child(true)
                .resize_end_child(true)
                .vexpand(true)
                .build();
            root.append(&p);
            Some(p)
        };

        let page = Rc::new(Page {
            tool,
            root,
            paned,
            app: Rc::downgrade(app),
            panes,
            out,
            out_view,
            rows,
            rows_scroll,
            tiles,
            tiles_scroll,
            picture,
            doc: docb,
            doc_scroll,
            status,
            hint,
            copy,
            save,
            opts: RefCell::new(
                tool.opts
                    .iter()
                    .map(|o| (o.id, o.default_value()))
                    .collect(),
            ),
            last: Default::default(),
            timer: Default::default(),
            busy: Cell::new(false),
            again: Cell::new(false),
        });
        for o in tool.opts {
            opts.append(&page.option(o));
        }
        for (n, h) in heads.iter().enumerate() {
            page.wire_input(n, h);
        }
        let w = Rc::downgrade(&page);
        again.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.schedule(0)
            }
        });
        let w = Rc::downgrade(&page);
        page.copy.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.copy_result()
            }
        });
        let w = Rc::downgrade(&page);
        page.save.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.save_result()
            }
        });
        if tool.id == "markdown" {
            page.sync_scrolling();
        }
        page.colours(app.dark());
        page.guard(&page.root);
        page.show(Ok(Output::default()));
        if tool.runs_empty {
            page.schedule(0);
        }
        page
    }

    pub fn colours(&self, dark: bool) {
        let s = sourceview5::StyleSchemeManager::default().scheme(if dark {
            "Adwaita-dark"
        } else {
            "Adwaita"
        });
        for b in self.panes.iter().map(|p| &p.buf).chain([&self.out]) {
            b.set_style_scheme(s.as_ref());
        }
    }

    pub fn wrap(&self, on: bool) {
        let m = if on {
            gtk::WrapMode::WordChar
        } else {
            gtk::WrapMode::None
        };
        for s in self
            .panes
            .iter()
            .filter_map(|p| p.scroll.as_ref())
            .chain([&self.out_view])
        {
            if let Some(v) = s.child().and_downcast::<gtk::TextView>() {
                v.set_wrap_mode(m);
            }
        }
    }

    fn set_opt(self: &Rc<Self>, id: &'static str, v: String) {
        self.opts.borrow_mut().insert(id, v);
        self.schedule(120);
    }

    fn option(self: &Rc<Self>, o: &'static Opt) -> gtk::Widget {
        let w = Rc::downgrade(self);
        let set = move |v: String| {
            if let Some(p) = w.upgrade() {
                p.set_opt(o.id, v)
            }
        };
        let labelled = |c: &gtk::Widget| {
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let l = gtk::Label::new(Some(o.label));
            l.set_mnemonic_widget(Some(c));
            c.update_relation(&[gtk::accessible::Relation::LabelledBy(&[l.upcast_ref()])]);
            b.append(&l);
            b.append(c);
            b.upcast::<gtk::Widget>()
        };
        match &o.kind {
            Kind::Choice(c) => {
                let d = gtk::DropDown::from_strings(c);
                d.connect_selected_notify(move |d| {
                    set(c[(d.selected() as usize).min(c.len() - 1)].to_string())
                });
                labelled(d.upcast_ref())
            }
            Kind::Toggle(on) => {
                let b = gtk::CheckButton::builder()
                    .label(o.label)
                    .active(*on)
                    .build();
                b.connect_toggled(move |b| set(b.is_active().to_string()));
                b.upcast()
            }
            Kind::Number { default, min, max } => {
                let s = gtk::SpinButton::with_range(*min as f64, *max as f64, 1.0);
                s.set_value(*default as f64);
                s.connect_value_changed(move |s| set(s.value_as_int().to_string()));
                labelled(s.upcast_ref())
            }
            Kind::Text { default, hint } => {
                let e = gtk::Entry::builder()
                    .text(*default)
                    .placeholder_text(*hint)
                    .width_chars(24)
                    .css_classes(["value"])
                    .build();
                e.connect_changed(move |e| set(e.text().into()));
                labelled(e.upcast_ref())
            }
            Kind::Secret => {
                let e = gtk::PasswordEntry::builder()
                    .show_peek_icon(true)
                    .width_chars(24)
                    .build();
                e.connect_changed(move |e| set(e.text().into()));
                labelled(e.upcast_ref())
            }
        }
    }

    fn wire_input(self: &Rc<Self>, n: usize, head: &gtk::Box) {
        let pane = &self.panes[n];
        let w = Rc::downgrade(self);
        pane.buf.connect_changed(move |b| {
            b.set_highlight_syntax(b.char_count() < COLOUR_LIMIT as i32);
            if let Some(p) = w.upgrade() {
                p.schedule(150)
            }
        });
        let add = |icon: &str, tip: &str, f: fn(&Rc<Self>, usize)| {
            let b = icon_button(icon, tip);
            let w = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(p) = w.upgrade() {
                    f(&p, n)
                }
            });
            head.append(&b);
        };
        add("edit-paste-symbolic", "Paste", |p, n| {
            let p = p.clone();
            glib::spawn_future_local(async move {
                match p.root.clipboard().read_text_future().await {
                    Ok(Some(t)) => p.set_text(n, &t),
                    _ => p.toast("There is no text on the clipboard"),
                }
            });
        });
        if self.tool.inputs[n].color {
            add("st-pick-symbolic", "Pick from the screen", |p, n| {
                let p = p.clone();
                glib::spawn_future_local(async move {
                    match picker::pick_for_tool().await {
                        Ok(Some(c)) => p.set_text(n, &c),
                        Ok(None) => {}
                        Err(e) => p.toast(&e),
                    }
                });
            });
        }
        if self.tool.inputs[n].file {
            add("document-open-symbolic", "Open a file", |p, n| {
                let p = p.clone();
                glib::spawn_future_local(async move {
                    let win = p.root.root().and_downcast::<gtk::Window>();
                    if let Ok(f) = gtk::FileDialog::builder()
                        .title("Open a file")
                        .build()
                        .open_future(win.as_ref())
                        .await
                    {
                        p.set_file(n, f);
                    }
                });
            });
            let d = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
            d.set_propagation_phase(gtk::PropagationPhase::Capture);
            let w = Rc::downgrade(self);
            d.connect_drop(move |_, v, _, _| {
                let f = v
                    .get::<gdk::FileList>()
                    .ok()
                    .and_then(|l| l.files().into_iter().next());
                match (w.upgrade(), f) {
                    (Some(p), Some(f)) => {
                        p.set_file(n, f);
                        true
                    }
                    _ => false,
                }
            });
            let s = pane.stack.clone();
            d.connect_enter(move |_, _, _| {
                s.add_css_class("dropping");
                gdk::DragAction::COPY
            });
            let s = pane.stack.clone();
            d.connect_leave(move |_| s.remove_css_class("dropping"));
            pane.stack.add_controller(d);
        }
        add("edit-clear-symbolic", "Clear", |p, n| {
            p.set_text(n, "");
            p.focus();
        });
    }

    /// Whether nothing has been entered or produced.
    pub fn is_blank(&self) -> bool {
        self.input().is_empty() && self.last.borrow().text.is_empty()
    }

    pub fn focus(&self) {
        if let Some(p) = self.panes.first() {
            p.stack.child_focus(gtk::DirectionType::TabForward);
        }
    }

    pub fn set_text(self: &Rc<Self>, n: usize, t: &str) {
        let Some(p) = self.panes.get(n) else { return };
        p.file.replace(None);
        p.stack.set_visible_child_name("text");
        // GTK text can't hold NUL characters.
        p.buf.set_text(&t.replace('\0', "\u{fffd}"));
        self.schedule(0);
    }

    pub fn set_file(self: &Rc<Self>, n: usize, f: gio::File) {
        let Some(path) = f.path().filter(|p| p.is_file()) else {
            return self.toast("Only files on this computer can be opened");
        };
        let p = &self.panes[n];
        p.name
            .set_text(&path.file_name().unwrap_or_default().to_string_lossy());
        p.stack.set_visible_child_name("file");
        p.file.replace(Some(path));
        self.schedule(0);
    }

    fn toast(&self, t: &str) {
        if let Some(a) = self.app.upgrade() {
            a.toast(t)
        }
    }

    fn schedule(self: &Rc<Self>, ms: u64) {
        if let Some(a) = self.app.upgrade() {
            a.touch()
        }
        if let Some(t) = self.timer.take() {
            t.remove();
        }
        let w = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(ms), move || {
            if let Some(p) = w.upgrade() {
                p.timer.take();
                p.run()
            }
        });
        self.timer.replace(Some(id));
    }

    fn input(&self) -> Input {
        let d = |n: usize| {
            self.panes.get(n).map_or(Data::default(), |p| {
                p.file
                    .borrow()
                    .clone()
                    .map_or_else(|| Data::Text(all_text(&p.buf)), Data::File)
            })
        };
        Input {
            a: d(0),
            b: d(1),
            opts: self.opts.borrow().clone(),
        }
    }

    fn run(self: &Rc<Self>) {
        if self.busy.get() {
            self.again.set(true);
            return;
        }
        let i = self.input();
        if i.is_empty() && !self.tool.runs_empty {
            return self.show(Ok(Output::default()));
        }
        self.busy.set(true);
        let (p, f) = (self.clone(), self.tool.run);
        glib::spawn_future_local(async move {
            // Off the main thread, so the window never freezes.
            let r = gio::spawn_blocking(move || f(&i))
                .await
                .unwrap_or_else(|_| {
                    Err("This input made the tool fail. Please try a smaller piece of it.".into())
                });
            p.busy.set(false);
            if p.again.replace(false) {
                p.run()
            } else {
                p.show(r)
            }
        });
    }

    fn show(self: &Rc<Self>, r: Res) {
        let bad = r.is_err();
        let o = r.unwrap_or_else(|e| Output::default().note(e));
        if bad {
            self.status.add_css_class("error")
        } else {
            self.status.remove_css_class("error")
        }
        self.status.set_visible(!o.note.is_empty());

        while let Some(c) = self.rows.first_child() {
            self.rows.remove(&c);
        }
        for (k, v) in &o.rows {
            self.rows.append(&parts::value_row(k, v, self.copier()));
        }
        while let Some(c) = self.tiles.first_child() {
            self.tiles.remove(&c);
        }
        self.tiles
            .set_max_children_per_line(o.swatches.len().clamp(1, 11) as u32);
        for s in &o.swatches {
            // A long notation doesn't fit, and HEX says the same.
            let [r, g, b, _] = s.color;
            let short = match s.value.len() {
                0..=9 => s.value.clone(),
                _ => format!("#{r:02x}{g:02x}{b:02x}"),
            };
            let t = parts::tile(s, &short, self.copier());
            t.set_size_request(84, 64);
            self.tiles.append(&t);
        }
        self.tiles_scroll.set_visible(!o.swatches.is_empty());
        self.guard(&self.rows);
        self.rows_scroll.set_visible(!o.rows.is_empty());
        self.rows_scroll.set_vexpand(o.text.is_empty());

        let mut note = o.note.clone();
        let tex = o.image.as_deref().and_then(texture);
        if o.image.is_some() && tex.is_none() {
            note += ". The preview can't be shown";
        }
        self.picture.set_visible(tex.is_some());
        self.picture.set_paintable(tex.as_ref());

        self.doc_scroll.set_visible(!o.blocks.is_empty());
        doc::render(&self.doc, &o.blocks);
        self.guard(&self.doc);

        let mut t = o.text.as_str();
        if t.len() > SHOWN {
            t = &t[..t.floor_char_boundary(SHOWN)];
            if !note.is_empty() {
                note += ". ";
            }
            note += "Only the first part is shown; copy or save to get everything";
            self.status.set_visible(true);
        }
        self.status.set_text(&note);
        self.out.set_highlight_syntax(t.len() < COLOUR_LIMIT);
        self.out.set_language(
            if o.lang.is_empty() {
                None
            } else {
                sourceview5::LanguageManager::default().language(o.lang)
            }
            .as_ref(),
        );
        self.out.set_text(&t.replace('\0', "\u{fffd}"));
        let nothing = o.rows.is_empty() && tex.is_none() && o.blocks.is_empty() && note.is_empty();
        self.hint.set_visible(t.is_empty() && nothing);
        self.out_view.set_visible(!t.is_empty());

        if self.tool.id == "regex" {
            self.mark(&o.marks);
        }
        let has = !o.text.is_empty() || !o.rows.is_empty() || o.bytes.is_some();
        self.copy.set_sensitive(has);
        self.save.set_sensitive(has);
        self.last.replace(o);
    }

    fn mark(&self, marks: &[(usize, usize)]) {
        let Some(p) = self.panes.first().filter(|p| p.file.borrow().is_none()) else {
            return;
        };
        let b = &p.buf;
        let tag = b.tag_table().lookup("match").or_else(|| {
            b.create_tag(
                Some("match"),
                &[("background-rgba", &gdk::RGBA::new(0.08, 0.62, 0.89, 0.35))],
            )
        });
        let Some(tag) = tag else { return };
        b.remove_tag(&tag, &b.start_iter(), &b.end_iter());
        let t = all_text(b);
        let (mut byte, mut ch) = (0, 0i32);
        for &(s, e) in marks {
            // The text may have changed while the pattern ran.
            let (Some(x), Some(y)) = (t.get(byte..s), t.get(s..e)) else {
                return;
            };
            let from = ch + x.chars().count() as i32;
            ch = from + y.chars().count() as i32;
            byte = e;
            b.apply_tag(&tag, &b.iter_at_offset(from), &b.iter_at_offset(ch));
        }
    }

    fn copier(self: &Rc<Self>) -> impl Fn(&str) + 'static {
        let w = Rc::downgrade(self);
        move |t| {
            if let Some(p) = w.upgrade() {
                p.copy_text(t)
            }
        }
    }

    /// Has text that is selected and copied in `w` treated like that of the copy button.
    fn guard(&self, w: &impl IsA<gtk::Widget>) {
        let (app, secret) = (self.app.clone(), self.tool.secret);
        let keep = move |t: &str| app.upgrade().is_some_and(|a| a.copy_selected(t, secret));
        clipboard::guard(w, &(Rc::new(keep) as _));
    }

    fn copy_text(&self, t: &str) {
        if let Some(a) = self.app.upgrade() {
            a.copy(t, self.tool.secret)
        }
    }

    pub fn copy_result(&self) {
        let o = self.last.borrow();
        if !o.text.is_empty() {
            self.copy_text(&o.text)
        } else if !o.rows.is_empty() {
            self.copy_text(crate::cli::plain(&o).trim_end())
        } else if let Some(t) = o.image.as_deref().and_then(texture)
            && let Some(a) = self.app.upgrade()
        {
            a.copy_image(&t, self.tool.secret)
        }
    }

    fn save_result(self: &Rc<Self>) {
        let (data, ext) = {
            let o = self.last.borrow();
            match &o.bytes {
                Some(b) => (
                    b.clone(),
                    if self.tool.id == "gzip" && b.starts_with(&[0x1f, 0x8b]) {
                        "gz"
                    } else {
                        image::guess_format(b)
                            .ok()
                            .and_then(|f| f.extensions_str().first().copied())
                            .unwrap_or("bin")
                    },
                ),
                None if o.text.is_empty() => (crate::cli::plain(&o).into_bytes(), "txt"),
                None => (
                    o.text.clone().into_bytes(),
                    match o.lang {
                        "" if o.text.starts_with("GIMP Palette") => "gpl",
                        "" => "txt",
                        "markdown" => "md",
                        l => l,
                    },
                ),
            }
        };
        let p = self.clone();
        glib::spawn_future_local(async move {
            let win = p.root.root().and_downcast::<gtk::Window>();
            let d = gtk::FileDialog::builder()
                .title("Save result")
                .initial_name(format!("{}.{ext}", p.tool.id))
                .build();
            let Ok(f) = d.save_future(win.as_ref()).await else {
                return;
            };
            let Some(path) = f.path() else {
                return p.toast("Results can only be saved on this computer");
            };
            match gio::spawn_blocking(move || std::fs::write(path, data)).await {
                Ok(Ok(())) => p.toast("Saved"),
                Ok(Err(e)) => p.toast(&format!("Couldn't save: {e}")),
                Err(_) => p.toast("Couldn't save"),
            }
        });
    }

    /// Keeps the preview at the same relative position as the Markdown source.
    fn sync_scrolling(&self) {
        let Some(s) = self.panes[0].scroll.as_ref() else {
            return;
        };
        let to = self.doc_scroll.vadjustment();
        s.vadjustment().connect_value_changed(move |a| {
            let range = a.upper() - a.page_size();
            if range > 1.0 {
                to.set_value(a.value() / range * (to.upper() - to.page_size()));
            }
        });
    }
}

fn texture(b: &[u8]) -> Option<gdk::Texture> {
    crate::picture::decode(b).map(super::texture)
}
