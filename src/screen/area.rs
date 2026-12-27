//! Lets the user draw a box around a part of the screen.
use super::{Cursor, Desk, Done, Input, Piece, Problem, Queue, Shared, View};
use gtk::cairo;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::os::unix::fs::FileExt;
use wayland_client::protocol::wl_shm;

/// Anything smaller was a click, not a box.
const SMALLEST: i32 = 4;

/// Left, top, right and bottom, in the desktop's units.
type Corners = [i32; 4];

#[derive(Default)]
pub struct Selection {
    pointer: Option<(usize, i32, i32)>,
    /// Where the button went down.
    start: Option<(usize, i32, i32)>,
    shades: HashMap<usize, Shades>,
}

/// Darkens a screen but for the box, and draws a line around that.
struct Shades {
    dark: [Piece; 4],
    line: [Piece; 4],
    shade: Shared,
    light: Shared,
}

impl Shades {
    /// Eight stretched pixels: nothing has to be drawn while the box changes.
    fn place(&self, (width, height): (i32, i32), b: Option<Corners>) {
        let Some([l, t, r, b]) = b else {
            self.dark[0].show(&self.shade, [0, 0, width, height]);
            let rest = self.dark[1..].iter().chain(&self.line);
            return rest.for_each(Piece::hide);
        };
        let dark = [
            [0, 0, width, t],
            [0, t, l, b - t],
            [r, t, width - r, b - t],
            [0, b, width, height - b],
        ];
        let line = [
            [l - 1, t - 1, r - l + 2, 1],
            [l - 1, b, r - l + 2, 1],
            [l - 1, t, 1, b - t],
            [r, t, 1, b - t],
        ];
        for (p, place) in self.dark.iter().zip(dark) {
            p.show(&self.shade, place);
        }
        for (p, place) in self.line.iter().zip(line) {
            p.show(&self.light, place);
        }
    }
}

impl Selection {
    /// The box so far. It ends at the edges of the screen it began on.
    fn corners(&self, desk: &Desk) -> Option<(usize, Corners)> {
        let ((n, x1, y1), (at, x2, y2)) = (self.start?, self.pointer?);
        if n != at {
            return None;
        }
        let (width, height) = desk.screens[n].size;
        let (x, y) = (|v: i32| v.clamp(0, width), |v: i32| v.clamp(0, height));
        let (x1, x2, y1, y2) = (x(x1), x(x2), y(y1), y(y2));
        Some((n, [x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)]))
    }
}

impl View for Selection {
    fn covered(&mut self, desk: &mut Desk, n: usize, qh: &Queue) -> Result<(), Problem> {
        let s = &desk.screens[n];
        let Some(surface) = &s.surface else {
            return Ok(());
        };
        if let Entry::Vacant(place) = self.shades.entry(n) {
            let pixel = |argb: u32| -> Result<Shared, Problem> {
                let format = wl_shm::Format::Argb8888;
                let one = Shared::new(&desk.globals.shm, (1, 1), format, qh)?;
                one.file.write_all_at(&argb.to_ne_bytes(), 0)?;
                Ok(one)
            };
            let piece = |_| Piece::new(&desk.globals, surface, qh);
            let new = Shades {
                dark: std::array::from_fn(piece),
                line: std::array::from_fn(piece),
                shade: pixel(0x7000_0000)?,
                light: pixel(0xffff_ffff)?,
            };
            place.insert(new);
        }
        self.shades[&n].place(s.size, None);
        Ok(())
    }

    fn input(&mut self, desk: &mut Desk, input: Input) {
        match input {
            Input::At { screen, x, y } => {
                self.pointer = Some((screen, x.round() as i32, y.round() as i32));
            }
            Input::Down => self.start = self.pointer,
            Input::Up => {
                if let Some((n, [l, t, r, b])) = self.corners(desk)
                    && r - l >= SMALLEST
                    && b - t >= SMALLEST
                {
                    let s = &desk.screens[n];
                    let scale = s.scale();
                    let pixels = [l, t, r, b].map(|v| (v as f64 * scale).round() as usize);
                    desk.done = s.shot.as_ref().map(|s| Done::Area(s.cut(pixels), scale));
                }
                self.start = None;
            }
            _ => return,
        }
        desk.stale = true;
    }

    fn draw(&mut self, desk: &mut Desk, qh: &Queue) -> Result<(), Problem> {
        if let Some((n, ..)) = self.pointer
            && let Some(shades) = self.shades.get(&n)
        {
            shades.place(desk.screens[n].size, self.corners(desk).map(|c| c.1));
            desk.commit(n, qh);
        }
        desk.stale = false;
        Ok(())
    }

    fn clear(&mut self, desk: &mut Desk) {
        for (n, s) in &self.shades {
            s.dark.iter().chain(&s.line).for_each(Piece::hide);
            if let Some(surface) = &desk.screens[*n].surface {
                surface.commit();
            }
        }
    }

    fn cursor(&self) -> Cursor {
        Cursor {
            draw: cross,
            tip: (16, 16),
        }
    }
}

fn cross(cr: &cairo::Context) -> Result<(), cairo::Error> {
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        cr.move_to(dx * 3.0, dy * 3.0);
        cr.line_to(dx * 12.0, dy * 12.0);
    }
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_source_rgb(0.1, 0.1, 0.12);
    cr.set_line_width(4.0);
    cr.stroke_preserve()?;
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.set_line_width(1.8);
    cr.stroke()
}
