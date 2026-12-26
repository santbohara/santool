//! Lays children out in lines, moving to the next line when one is full.
use gtk::{glib, prelude::*, subclass::prelude::*};

const GAP_X: i32 = 18;
const GAP_Y: i32 = 8;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct WrapLayout;

    #[glib::object_subclass]
    impl ObjectSubclass for WrapLayout {
        const NAME: &'static str = "SantoolWrapLayout";
        type Type = super::WrapLayout;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for WrapLayout {}

    /// Places each visible child for the given width; returns the height used.
    fn flow(
        parent: &gtk::Widget,
        width: i32,
        mut place: impl FnMut(&gtk::Widget, i32, i32, i32, i32),
    ) -> i32 {
        let mut line: Vec<(gtk::Widget, i32, i32)> = Vec::new();
        let (mut x, mut y) = (0, 0);
        let mut finish = |line: &mut Vec<(gtk::Widget, i32, i32)>, y: &mut i32| {
            let height = line.iter().map(|c| c.2).max().unwrap_or(0);
            let mut x = 0;
            for (child, w, _) in line.drain(..) {
                place(&child, x, *y, w, height);
                x += w + GAP_X;
            }
            *y += height;
        };
        let mut next = parent.first_child();
        while let Some(child) = next {
            next = child.next_sibling();
            if !child.should_layout() {
                continue;
            }
            let (min, natural, _, _) = child.measure(gtk::Orientation::Horizontal, -1);
            let w = natural.min(width.max(min));
            let h = child.measure(gtk::Orientation::Vertical, w).1;
            if x > 0 && x + w > width {
                finish(&mut line, &mut y);
                y += GAP_Y;
                x = 0;
            }
            x += w + GAP_X;
            line.push((child, w, h));
        }
        finish(&mut line, &mut y);
        y
    }

    impl LayoutManagerImpl for WrapLayout {
        fn request_mode(&self, _: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(
            &self,
            widget: &gtk::Widget,
            orientation: gtk::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            let (mut min, mut natural, mut count, mut lowest) = (0, 0, 0, 0);
            let mut next = widget.first_child();
            while let Some(child) = next {
                next = child.next_sibling();
                if child.should_layout() {
                    let m = child.measure(gtk::Orientation::Horizontal, -1);
                    min = min.max(m.0);
                    natural += m.1;
                    lowest = lowest.max(child.measure(gtk::Orientation::Vertical, -1).0);
                    count += 1;
                }
            }
            natural += GAP_X * (count - 1).max(0);
            if orientation == gtk::Orientation::Horizontal {
                return (min, natural, -1, -1);
            }
            let height = flow(
                widget,
                if for_size < 0 { natural } else { for_size },
                |_, _, _, _, _| {},
            );
            // Without a width to go by, pictures could still become smaller.
            (if for_size < 0 { lowest } else { height }, height, -1, -1)
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, _: i32, _: i32) {
            flow(widget, width, |child, x, y, w, h| {
                child.size_allocate(&gtk::Allocation::new(x, y, w, h), -1);
            });
        }
    }
}

glib::wrapper! {
    pub struct WrapLayout(ObjectSubclass<imp::WrapLayout>) @extends gtk::LayoutManager;
}

impl Default for WrapLayout {
    fn default() -> Self {
        glib::Object::new()
    }
}
