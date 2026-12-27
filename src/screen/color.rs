//! Shows the color under the pointer, in a box beside it.
use super::{Cursor, Desk, Done, Input, Piece, Problem, Queue, Shared, View, rounded};
use crate::color::{self, Color};
use crate::settings::Settings;
use gtk::cairo;
use gtk::{gio, prelude::*};
use std::collections::HashMap;
use std::os::unix::fs::FileExt;
use std::sync::atomic::Ordering;
use wayland_client::protocol::wl_shm;

/// How far the preview reaches from the pointer, in each direction.
const REACH: (f64, f64) = (380.0, 150.0);
/// Half the frame around the pointer: plain, and with enlarged pixels in it.
const FRAME: (f64, f64) = (20.0, 66.0);
/// How many times its size a pixel is shown at each step of the wheel.
const ZOOM: [f64; 5] = [1.0, 6.0, 10.0, 16.0, 24.0];

pub struct Preview {
    /// The screen the pointer is on, and where.
    pointer: Option<(usize, f64, f64)>,
    zoom: usize,
    format: String,
    dark: bool,
    boxes: HashMap<usize, Box>,
}

/// What shows the preview on one screen.
struct Box {
    piece: Piece,
    buffers: Vec<Shared>,
    pixels: (i32, i32),
}

impl Preview {
    pub fn new(format: &str, bus: &gio::DBusConnection) -> Self {
        Preview {
            pointer: None,
            zoom: 0,
            format: format.into(),
            dark: dark(bus),
            boxes: HashMap::new(),
        }
    }

    /// The pixel under the pointer.
    fn target(&self, desk: &Desk) -> Option<(i64, i64, Color)> {
        let (n, x, y) = self.pointer?;
        let s = &desk.screens[n];
        let shot = s.shot.as_ref()?;
        let k = s.scale();
        let x = ((x * k) as i64).clamp(0, shot.width as i64 - 1);
        let y = ((y * k) as i64).clamp(0, shot.height as i64 - 1);
        Some((x, y, Color::from_bytes(shot.at(x, y)?)))
    }
}

impl View for Preview {
    fn covered(&mut self, desk: &mut Desk, n: usize, qh: &Queue) -> Result<(), Problem> {
        let s = &desk.screens[n];
        if let Some(surface) = &s.surface
            && !self.boxes.contains_key(&n)
        {
            let piece = Piece::new(&desk.globals, surface, qh);
            let pixels = |v: f64| (v * 2.0 * s.scale()).ceil() as i32;
            let new = Box {
                piece,
                buffers: Vec::new(),
                pixels: (pixels(REACH.0), pixels(REACH.1)),
            };
            self.boxes.insert(n, new);
        }
        Ok(())
    }

    fn input(&mut self, desk: &mut Desk, input: Input) {
        match input {
            Input::At { screen, x, y } => self.pointer = Some((screen, x, y)),
            Input::Gone { screen } => {
                self.pointer = None;
                if let Some(b) = self.boxes.get(&screen) {
                    b.piece.hide();
                }
                desk.waiting = false;
            }
            Input::Wheel { up: true } => self.zoom = (self.zoom + 1).min(ZOOM.len() - 1),
            Input::Wheel { up: false } => self.zoom = self.zoom.saturating_sub(1),
            Input::Up | Input::Enter => {
                desk.done = self.target(desk).map(|t| Done::Color(t.2));
            }
            Input::Down => {}
        }
        desk.stale = true;
    }

    fn draw(&mut self, desk: &mut Desk, qh: &Queue) -> Result<(), Problem> {
        let (Some((px, py, color)), Some((n, x, y))) = (self.target(desk), self.pointer) else {
            return Ok(());
        };
        let s = &desk.screens[n];
        let scale = s.scale();
        let (Some(shot), Some(b)) = (&s.shot, self.boxes.get_mut(&n)) else {
            return Ok(());
        };
        let free = b
            .buffers
            .iter()
            .position(|b| !b.busy.load(Ordering::Relaxed));
        let free = match free {
            Some(i) => i,
            // Two are enough: one is on the screen, one is being drawn.
            None if b.buffers.len() < 3 => {
                let format = wl_shm::Format::Argb8888;
                b.buffers
                    .push(Shared::new(&desk.globals.shm, b.pixels, format, qh)?);
                b.buffers.len() - 1
            }
            // One comes back soon, and this is tried again then.
            None => return Ok(()),
        };
        let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, b.pixels.0, b.pixels.1)?;
        {
            let cr = cairo::Context::new(&image)?;
            cr.scale(scale, scale);
            cr.translate(REACH.0, REACH.1);
            let look = Look {
                color,
                value: color::write(&color, &self.format),
                name: color.words(),
                dark: self.dark,
                zoom: ZOOM[self.zoom],
                room: (s.size.0 as f64 - x, s.size.1 as f64 - y),
            };
            look.draw(&cr, |dx, dy| shot.at(px + dx, py + dy))?;
        }
        image.flush();
        let free = &b.buffers[free];
        free.file.write_all_at(&image.data()?, 0)?;
        free.busy.store(true, Ordering::Relaxed);
        let left = (x - REACH.0).round() as i32;
        let top = (y - REACH.1).round() as i32;
        let (w, h) = ((REACH.0 * 2.0) as i32, (REACH.1 * 2.0) as i32);
        b.piece.show(free, [left, top, w, h]);
        desk.commit(n, qh);
        desk.stale = false;
        Ok(())
    }

    fn clear(&mut self, desk: &mut Desk) {
        for (n, b) in &self.boxes {
            b.piece.hide();
            if let Some(surface) = &desk.screens[*n].surface {
                surface.commit();
            }
        }
    }

    fn cursor(&self) -> Cursor {
        Cursor {
            draw: pipette,
            tip: (3, 28),
        }
    }
}

/// Whether to draw a dark box: as chosen in Preferences, or else like the desktop.
fn dark(bus: &gio::DBusConnection) -> bool {
    match Settings::load().theme.as_str() {
        "dark" => return true,
        "light" => return false,
        _ => {}
    }
    let answer = bus.call_sync(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
        "ReadOne",
        Some(&("org.freedesktop.appearance", "color-scheme").to_variant()),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        300,
        gio::Cancellable::NONE,
    );
    let scheme = answer
        .ok()
        .and_then(|v| v.child_value(0).as_variant())
        .and_then(|v| v.get::<u32>());
    scheme == Some(1)
}

fn pipette(cr: &cairo::Context) -> Result<(), cairo::Error> {
    cr.rotate(-std::f64::consts::FRAC_PI_4);
    cr.set_line_join(cairo::LineJoin::Round);
    // The glass, from the tip up.
    cr.move_to(0.0, 0.0);
    cr.line_to(4.0, -2.6);
    cr.line_to(19.0, -2.6);
    cr.line_to(19.0, 2.6);
    cr.line_to(4.0, 2.6);
    cr.close_path();
    // The collar and the bulb.
    rounded(cr, 17.5, -5.6, 4.6, 11.2, 1.8);
    rounded(cr, 22.0, -3.6, 11.0, 7.2, 3.4);
    let shape = cr.copy_path()?;
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.set_line_width(3.6);
    cr.stroke_preserve()?;
    cr.set_source_rgb(0.1, 0.1, 0.12);
    cr.fill()?;
    // Light inside the glass.
    cr.new_path();
    cr.move_to(3.2, 0.0);
    cr.line_to(5.0, -1.2);
    cr.line_to(16.6, -1.2);
    cr.line_to(16.6, 1.2);
    cr.line_to(5.0, 1.2);
    cr.close_path();
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.fill()?;
    drop(shape);
    Ok(())
}

/// What the preview shows. The pointer is at 0, 0.
struct Look {
    color: Color,
    value: String,
    name: String,
    dark: bool,
    zoom: f64,
    /// How much of the screen there is to the right of the pointer, and below it.
    room: (f64, f64),
}

impl Look {
    fn draw(
        &self,
        cr: &cairo::Context,
        pixel: impl Fn(i64, i64) -> Option<[u8; 3]>,
    ) -> Result<(), cairo::Error> {
        let zoomed = self.zoom > 1.0;
        let half = if zoomed { FRAME.1 } else { FRAME.0 };

        // The frame, with the pixels around the pointer in it once zoomed in.
        if zoomed {
            cr.save()?;
            rounded(cr, -half, -half, half * 2.0, half * 2.0, 6.0);
            cr.clip();
            cr.set_source_rgb(0.5, 0.5, 0.5);
            cr.paint()?;
            cr.set_antialias(cairo::Antialias::None);
            let z = self.zoom;
            let around = (half / z).ceil() as i64;
            for dy in -around..=around {
                for dx in -around..=around {
                    if let Some([r, g, b]) = pixel(dx, dy) {
                        let part = |v: u8| v as f64 / 255.0;
                        cr.set_source_rgb(part(r), part(g), part(b));
                        cr.rectangle((dx as f64 - 0.5) * z, (dy as f64 - 0.5) * z, z, z);
                        cr.fill()?;
                    }
                }
            }
            // The one that a click takes.
            cr.set_antialias(cairo::Antialias::Default);
            for (grow, light) in [(1.5, 0.0), (0.5, 1.0)] {
                let side = z + grow * 2.0;
                cr.rectangle(-side / 2.0, -side / 2.0, side, side);
                cr.set_source_rgb(light, light, light);
                cr.set_line_width(1.0);
                cr.stroke()?;
            }
            cr.restore()?;
        }
        rounded(
            cr,
            -half - 1.5,
            -half - 1.5,
            half * 2.0 + 3.0,
            half * 2.0 + 3.0,
            6.5,
        );
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
        cr.set_line_width(4.0);
        cr.stroke_preserve()?;
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.92);
        cr.set_line_width(2.0);
        cr.stroke()?;

        // The box: on the right and below, unless the screen ends there.
        let font = |weight, size: f64| {
            cr.select_font_face("sans-serif", cairo::FontSlant::Normal, weight);
            cr.set_font_size(size);
        };
        font(cairo::FontWeight::Bold, 15.0);
        let long = cr.text_extents(&self.value)?.x_advance();
        font(cairo::FontWeight::Normal, 12.0);
        let words = long.max(cr.text_extents(&self.name)?.x_advance());
        let (h, side, gap) = (52.0, 40.0, 6.0);
        let w = gap + side + 12.0 + words.ceil().max(64.0) + 16.0;
        let margin = half + 10.0;
        let right = self.room.0 > margin + w + 8.0;
        let down = self.room.1 > margin + h + 8.0;
        let x = if right { margin } else { -margin - w };
        let y = match (down, zoomed) {
            (true, false) => margin - 14.0,
            (false, false) => 14.0 - margin - h,
            // Beside the enlarged pixels, not beyond them.
            (true, true) => half - h,
            (false, true) => -half,
        };
        for (grow, strength) in [(6.0, 0.03), (4.0, 0.05), (2.0, 0.08), (1.0, 0.16)] {
            rounded(
                cr,
                x - grow,
                y - grow + 2.0,
                w + grow * 2.0,
                h + grow * 2.0,
                9.0 + grow,
            );
            cr.set_source_rgba(0.0, 0.0, 0.0, strength);
            cr.fill()?;
        }
        let (back, ink, quiet) = if self.dark {
            (0.16, 0.96, 0.70)
        } else {
            (0.99, 0.12, 0.40)
        };
        rounded(cr, x, y, w, h, 9.0);
        cr.set_source_rgb(back, back, back);
        cr.fill_preserve()?;
        cr.set_source_rgba(ink, ink, ink, 0.22);
        cr.set_line_width(1.0);
        cr.stroke()?;
        rounded(cr, x + gap, y + gap, side, side, 5.0);
        cr.set_source_rgb(self.color.r, self.color.g, self.color.b);
        cr.fill_preserve()?;
        cr.set_source_rgba(ink, ink, ink, 0.28);
        cr.stroke()?;
        let left = x + gap + side + 12.0;
        font(cairo::FontWeight::Bold, 15.0);
        cr.set_source_rgb(ink, ink, ink);
        cr.move_to(left, y + 23.0);
        cr.show_text(&self.value)?;
        font(cairo::FontWeight::Normal, 12.0);
        cr.set_source_rgb(quiet, quiet, quiet);
        cr.move_to(left, y + 40.0);
        cr.show_text(&self.name)?;
        Ok(())
    }
}
