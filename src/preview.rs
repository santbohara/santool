//! Picks a color with a live preview beside the pointer, on KDE Plasma.
//!
//! A picture of each screen is taken and shown in its place while picking, so
//! what is picked is exactly what is seen, also in a window that would look
//! different without the keyboard. The pictures are only ever in memory, and
//! are gone when this process ends, which is right after the click.
use crate::color::{self, Color};
use crate::settings::Settings;
use gtk::cairo;
use gtk::{gio, glib, prelude::*};
use std::collections::HashMap;
use std::io::Read;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer::{self, WlBuffer},
    wl_callback::{self, WlCallback},
    wl_compositor::WlCompositor,
    wl_keyboard::{self, WlKeyboard},
    wl_output::{self, WlOutput},
    wl_pointer::{self, WlPointer},
    wl_region::WlRegion,
    wl_registry::{self, WlRegistry},
    wl_seat::{self, WlSeat},
    wl_shm::{self, WlShm},
    wl_shm_pool::WlShmPool,
    wl_subcompositor::WlSubcompositor,
    wl_subsurface::WlSubsurface,
    wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

/// How far the preview reaches from the pointer, in each direction.
const REACH: (f64, f64) = (380.0, 150.0);
/// Half the frame around the pointer: plain, and with enlarged pixels in it.
const FRAME: (f64, f64) = (20.0, 66.0);
/// How many times its size a pixel is shown at each step of the wheel.
const ZOOM: [f64; 5] = [1.0, 6.0, 10.0, 16.0, 24.0];
const CURSOR: i32 = 32;

type Problem = Box<dyn std::error::Error>;

/// A picture in the byte order that Wayland and cairo use: blue, green, red.
struct Shot {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Shot {
    fn at(&self, x: i64, y: i64) -> Option<[u8; 3]> {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y * self.width + x) * 4;
        Some([self.data[i + 2], self.data[i + 1], self.data[i]])
    }

    /// Asks KWin for one screen. Before Plasma 6.6 it refuses programs without
    /// a desktop file that says they do this.
    fn take(bus: &gio::DBusConnection, screen: &str) -> Result<Self, Problem> {
        let (mut from, to) = std::io::pipe()?;
        let fds = gio::UnixFDList::new();
        fds.append(OwnedFd::from(to))?;
        let options = HashMap::from([("native-resolution", true.to_variant())]);
        let pipe = glib::variant::Handle(0);
        let (answer, _) = bus.call_with_unix_fd_list_sync(
            Some("org.kde.KWin"),
            "/org/kde/KWin/ScreenShot2",
            "org.kde.KWin.ScreenShot2",
            "CaptureScreen",
            Some(&(screen, options, pipe).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            4000,
            Some(&fds),
            gio::Cancellable::NONE,
        )?;
        // Or reading would wait forever for this end to be closed too.
        drop(fds);
        let (about,): (HashMap<String, glib::Variant>,) =
            answer.get().ok_or("KWin's answer makes no sense")?;
        let number = |k: &str| {
            let v = about.get(k).and_then(|v| v.get::<u32>());
            v.map(|v| v as usize)
                .ok_or(format!("KWin left out the {k}"))
        };
        let (width, height, stride) = (number("width")?, number("height")?, number("stride")?);
        if width == 0 || height == 0 || width > 32_768 || height > 32_768 || stride < width * 4 {
            return Err("KWin's picture has an impossible size".into());
        }
        let mut data = Vec::with_capacity(stride * height);
        from.by_ref()
            .take((stride * height) as u64)
            .read_to_end(&mut data)?;
        if data.len() != stride * height {
            return Err("KWin's picture is incomplete".into());
        }
        // The numbers are those of QImage::Format.
        let swap = match number("format")? {
            4..=6 => false,
            16..=18 => true,
            f => return Err(format!("KWin's picture has the unknown format {f}").into()),
        };
        let mut tight = Vec::with_capacity(width * height * 4);
        for row in data.chunks_exact(stride) {
            tight.extend_from_slice(&row[..width * 4]);
        }
        for p in tight.as_chunks_mut::<4>().0 {
            if swap {
                p.swap(0, 2);
            }
            p[3] = 255;
        }
        Ok(Shot {
            width,
            height,
            data: tight,
        })
    }
}

/// Memory that is shared with the compositor.
struct Shared {
    file: std::fs::File,
    buffer: WlBuffer,
    busy: bool,
}

impl Shared {
    fn new(
        shm: &WlShm,
        (width, height): (i32, i32),
        format: wl_shm::Format,
        qh: &QueueHandle<State>,
    ) -> std::io::Result<Self> {
        // SAFETY: the name is a valid string, and the result is checked.
        let fd = unsafe { libc::memfd_create(c"santool-color".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: the file was just opened, and nothing else owns it.
        let file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        let size = width * height * 4;
        file.set_len(size as u64)?;
        let pool = shm.create_pool(file.as_fd(), size, qh, ());
        let buffer = pool.create_buffer(0, width, height, width * 4, format, qh, ());
        pool.destroy();
        Ok(Shared {
            file,
            buffer,
            busy: false,
        })
    }
}

struct Screen {
    output: WlOutput,
    name: String,
    shot: Option<Shot>,
    /// The size in the desktop's units, known once the surface is.
    size: (i32, i32),
    surface: Option<WlSurface>,
    layer: Option<ZwlrLayerSurfaceV1>,
    viewport: Option<WpViewport>,
    preview: Option<Preview>,
}

struct Preview {
    surface: WlSurface,
    position: WlSubsurface,
    viewport: WpViewport,
    buffers: Vec<Shared>,
    pixels: (i32, i32),
}

impl Screen {
    /// Pixels of the picture for each of the desktop's units.
    fn scale(&self) -> f64 {
        let width = self.shot.as_ref().map_or(0, |s| s.width);
        width as f64 / self.size.0.max(1) as f64
    }
}

struct State {
    globals: Globals,
    screens: Vec<Screen>,
    /// The screen the pointer is on, and where.
    pointer: Option<(usize, f64, f64)>,
    cursor: Option<(WlSurface, Shared)>,
    mouse: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    zoom: usize,
    scrolled: f64,
    format: String,
    dark: bool,
    /// Whether something changed since the preview was drawn.
    stale: bool,
    /// Whether the compositor hasn't shown the last one yet.
    waiting: bool,
    done: Option<Option<Color>>,
    problem: Option<Problem>,
}

struct Globals {
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    shm: WlShm,
    viewporter: WpViewporter,
    layers: ZwlrLayerShellV1,
}

/// None if the user changed their mind. An error if this can't be done here.
pub fn pick(format: &str) -> Result<Option<Color>, Problem> {
    let connection = Connection::connect_to_env()?;
    let (list, mut queue) = registry_queue_init::<State>(&connection)?;
    let qh = queue.handle();
    let globals = Globals {
        compositor: list.bind(&qh, 4..=6, ())?,
        subcompositor: list.bind(&qh, 1..=1, ())?,
        shm: list.bind(&qh, 1..=1, ())?,
        viewporter: list.bind(&qh, 1..=1, ())?,
        layers: list.bind(&qh, 3..=4, ())?,
    };
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
    let mut state = State {
        globals,
        screens: screens(&list, &qh),
        pointer: None,
        cursor: None,
        mouse: None,
        keyboard: None,
        zoom: 0,
        scrolled: 0.0,
        format: format.into(),
        dark: dark(&bus),
        stale: false,
        waiting: false,
        done: None,
        problem: None,
    };
    queue.roundtrip(&mut state)?;
    // All pictures come before anything is shown, so that none has the others in it.
    for s in &mut state.screens {
        s.shot = Some(Shot::take(&bus, &s.name)?);
    }
    if state.screens.is_empty() {
        return Err("There is no screen".into());
    }
    let _seat: WlSeat = list.bind(&qh, 5..=5, ())?;
    for n in 0..state.screens.len() {
        state.cover(n, &qh);
    }
    while state.done.is_none() && state.problem.is_none() {
        queue.blocking_dispatch(&mut state)?;
        if let Err(e) = state.draw(&qh) {
            state.problem = Some(e);
        }
    }
    // KWin fades the pictures out, and the box shouldn't linger in them. Picking
    // again right away would even find it on the screen.
    for n in 0..state.screens.len() {
        state.hide(n);
    }
    let _ = queue.roundtrip(&mut state);
    match state.problem {
        Some(e) => Err(e),
        None => Ok(state.done.flatten()),
    }
}

fn screens(list: &GlobalList, qh: &QueueHandle<State>) -> Vec<Screen> {
    let all = list.contents().clone_list();
    let outputs = all
        .iter()
        .filter(|g| g.interface == "wl_output" && g.version >= 4);
    outputs
        .enumerate()
        .map(|(n, g)| Screen {
            output: list.registry().bind(g.name, 4, qh, n),
            name: String::new(),
            shot: None,
            size: (0, 0),
            surface: None,
            layer: None,
            viewport: None,
            preview: None,
        })
        .collect()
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

impl State {
    /// Puts the picture of a screen over that screen, panels included.
    fn cover(&mut self, n: usize, qh: &QueueHandle<State>) {
        let g = &self.globals;
        let s = &mut self.screens[n];
        let surface = g.compositor.create_surface(qh, ());
        // KWin moves ordinary windows into place. This kind just appears.
        let kind = "on-screen-display".to_string();
        let layer =
            g.layers
                .get_layer_surface(&surface, Some(&s.output), Layer::Overlay, kind, qh, n);
        layer.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        s.viewport = Some(g.viewporter.get_viewport(&surface, qh, ()));
        surface.commit();
        s.surface = Some(surface);
        s.layer = Some(layer);
    }

    /// Shows the picture, now that the surface has its size.
    fn show(&mut self, n: usize, qh: &QueueHandle<State>) -> Result<(), Problem> {
        let g = &self.globals;
        let s = &mut self.screens[n];
        let (Some(surface), Some(viewport), Some(shot)) = (&s.surface, &s.viewport, &s.shot) else {
            return Ok(());
        };
        viewport.set_destination(s.size.0, s.size.1);
        if s.preview.is_none() {
            let size = (shot.width as i32, shot.height as i32);
            let shared = Shared::new(&g.shm, size, wl_shm::Format::Xrgb8888, qh)?;
            shared.file.write_all_at(&shot.data, 0)?;
            surface.attach(Some(&shared.buffer), 0, 0);
            surface.damage_buffer(0, 0, size.0, size.1);

            let over = g.compositor.create_surface(qh, ());
            let position = g.subcompositor.get_subsurface(&over, surface, qh, ());
            position.set_desync();
            // The pointer goes through it, to the screen below.
            let nothing = g.compositor.create_region(qh, ());
            over.set_input_region(Some(&nothing));
            nothing.destroy();
            let scale = s.scale();
            let pixels = |v: f64| (v * 2.0 * scale).ceil() as i32;
            s.preview = Some(Preview {
                viewport: g.viewporter.get_viewport(&over, qh, ()),
                surface: over,
                position,
                buffers: Vec::new(),
                pixels: (pixels(REACH.0), pixels(REACH.1)),
            });
        }
        surface.commit();
        Ok(())
    }

    /// The pixel under the pointer.
    fn target(&self) -> Option<(usize, i64, i64, Color)> {
        let (n, x, y) = self.pointer?;
        let s = &self.screens[n];
        let shot = s.shot.as_ref()?;
        let k = s.scale();
        let x = ((x * k) as i64).clamp(0, shot.width as i64 - 1);
        let y = ((y * k) as i64).clamp(0, shot.height as i64 - 1);
        Some((n, x, y, Color::from_bytes(shot.at(x, y)?)))
    }

    fn draw(&mut self, qh: &QueueHandle<State>) -> Result<(), Problem> {
        if !self.stale || self.waiting {
            return Ok(());
        }
        let Some((n, px, py, color)) = self.target() else {
            return Ok(());
        };
        let Some((_, x, y)) = self.pointer else {
            return Ok(());
        };
        let s = &mut self.screens[n];
        let scale = s.scale();
        let (Some(surface), Some(shot), Some(p)) = (&s.surface, &s.shot, &mut s.preview) else {
            return Ok(());
        };
        let free = match p.buffers.iter().position(|b| !b.busy) {
            Some(i) => i,
            // Two are enough: one is on the screen, one is being drawn.
            None if p.buffers.len() < 3 => {
                let new = Shared::new(&self.globals.shm, p.pixels, wl_shm::Format::Argb8888, qh)?;
                p.buffers.push(new);
                p.buffers.len() - 1
            }
            // One comes back soon, and this is tried again then.
            None => return Ok(()),
        };
        let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, p.pixels.0, p.pixels.1)?;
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
        let free = &mut p.buffers[free];
        free.file.write_all_at(&image.data()?, 0)?;
        free.busy = true;
        p.position
            .set_position((x - REACH.0).round() as i32, (y - REACH.1).round() as i32);
        p.viewport
            .set_destination((REACH.0 * 2.0) as i32, (REACH.1 * 2.0) as i32);
        p.surface.attach(Some(&free.buffer), 0, 0);
        p.surface.damage_buffer(0, 0, p.pixels.0, p.pixels.1);
        p.surface.frame(qh, ());
        p.surface.commit();
        // The new position counts from here on.
        surface.commit();
        self.waiting = true;
        self.stale = false;
        Ok(())
    }

    /// Takes the preview off a screen that the pointer has left.
    fn hide(&mut self, n: usize) {
        if let Some(p) = &self.screens[n].preview {
            p.surface.attach(None, 0, 0);
            p.surface.commit();
        }
        // No answer comes for a surface that isn't shown.
        self.waiting = false;
    }

    fn set_cursor(
        &mut self,
        p: &WlPointer,
        serial: u32,
        qh: &QueueHandle<State>,
    ) -> Result<(), Problem> {
        if self.cursor.is_none() {
            // Drawn at twice its size, to stay sharp on dense screens.
            let side = CURSOR * 2;
            let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, side, side)?;
            {
                let cr = cairo::Context::new(&image)?;
                cr.scale(2.0, 2.0);
                pipette(&cr)?;
            }
            image.flush();
            let format = wl_shm::Format::Argb8888;
            let shared = Shared::new(&self.globals.shm, (side, side), format, qh)?;
            shared.file.write_all_at(&image.data()?, 0)?;
            let surface = self.globals.compositor.create_surface(qh, ());
            surface.set_buffer_scale(2);
            surface.attach(Some(&shared.buffer), 0, 0);
            surface.damage_buffer(0, 0, side, side);
            surface.commit();
            self.cursor = Some((surface, shared));
        }
        if let Some((surface, _)) = &self.cursor {
            p.set_cursor(serial, Some(surface), TIP.0, TIP.1);
        }
        Ok(())
    }

    fn choose(&mut self) {
        if let Some((.., c)) = self.target() {
            self.done = Some(Some(c));
        }
    }
}

/// Where the tip of the pipette is within the cursor.
const TIP: (i32, i32) = (3, 28);

fn pipette(cr: &cairo::Context) -> Result<(), cairo::Error> {
    cr.translate(TIP.0 as f64, TIP.1 as f64);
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

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, PI + FRAC_PI_2);
    cr.close_path();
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

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlOutput, usize> for State {
    fn event(
        s: &mut Self,
        _: &WlOutput,
        e: wl_output::Event,
        n: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = e {
            s.screens[*n].name = name;
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, usize> for State {
    fn event(
        s: &mut Self,
        layer: &ZwlrLayerSurfaceV1,
        e: zwlr_layer_surface_v1::Event,
        n: &usize,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match e {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                layer.ack_configure(serial);
                s.screens[*n].size = (width as i32, height as i32);
                if let Err(e) = s.show(*n, qh) {
                    s.problem = Some(e);
                }
            }
            // The screen was unplugged, so what is seen has changed.
            zwlr_layer_surface_v1::Event::Closed => s.done = Some(None),
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        s: &mut Self,
        seat: &WlSeat,
        e: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
        {
            // This comes again whenever a mouse or keyboard is plugged in or out.
            match (c.contains(wl_seat::Capability::Pointer), &s.mouse) {
                (true, None) => s.mouse = Some(seat.get_pointer(qh, ())),
                (false, Some(old)) => {
                    old.release();
                    s.mouse = None;
                }
                _ => {}
            }
            match (c.contains(wl_seat::Capability::Keyboard), &s.keyboard) {
                (true, None) => s.keyboard = Some(seat.get_keyboard(qh, ())),
                (false, Some(old)) => {
                    old.release();
                    s.keyboard = None;
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        s: &mut Self,
        p: &WlPointer,
        e: wl_pointer::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        // Buttons act when let go, or the program below would see that part.
        const LEFT: u32 = 0x110;
        const RIGHT: u32 = 0x111;
        let up = WEnum::Value(wl_pointer::ButtonState::Released);
        match e {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                let on = |x: &Screen| x.surface.as_ref().is_some_and(|w| w.id() == surface.id());
                if let Some(n) = s.screens.iter().position(on) {
                    s.pointer = Some((n, surface_x, surface_y));
                    s.stale = true;
                }
                if let Err(e) = s.set_cursor(p, serial, qh) {
                    s.problem = Some(e);
                }
            }
            wl_pointer::Event::Leave { .. } => {
                if let Some((n, ..)) = s.pointer.take() {
                    s.hide(n)
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                if let Some(at) = &mut s.pointer {
                    (at.1, at.2) = (surface_x, surface_y);
                    s.stale = true;
                }
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => {
                s.scrolled += value;
                if s.scrolled.abs() >= 10.0 {
                    s.zoom = match s.scrolled < 0.0 {
                        true => (s.zoom + 1).min(ZOOM.len() - 1),
                        false => s.zoom.saturating_sub(1),
                    };
                    s.scrolled = 0.0;
                    s.stale = true;
                }
            }
            wl_pointer::Event::Button { button, state, .. } if state == up => match button {
                LEFT => s.choose(),
                RIGHT => s.done = Some(None),
                _ => {}
            },
            _ => {}
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        s: &mut Self,
        _: &WlKeyboard,
        e: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // The keys' places, which are the same in every layout.
        const ESC: u32 = 1;
        const ENTER: u32 = 28;
        const SPACE: u32 = 57;
        const OTHER_ENTER: u32 = 96;
        if let wl_keyboard::Event::Key {
            key,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } = e
        {
            match key {
                ESC => s.done = Some(None),
                ENTER | SPACE | OTHER_ENTER => s.choose(),
                _ => {}
            }
        }
    }
}

impl Dispatch<WlCallback, ()> for State {
    fn event(
        s: &mut Self,
        _: &WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.waiting = false;
    }
}

impl Dispatch<WlBuffer, ()> for State {
    fn event(
        s: &mut Self,
        b: &WlBuffer,
        e: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = e {
            let previews = s.screens.iter_mut().filter_map(|x| x.preview.as_mut());
            for x in previews.flat_map(|p| &mut p.buffers) {
                if x.buffer.id() == b.id() {
                    x.busy = false;
                }
            }
        }
    }
}

delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlSubcompositor);
delegate_noop!(State: WlSubsurface);
delegate_noop!(State: WlRegion);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: WpViewporter);
delegate_noop!(State: WpViewport);
delegate_noop!(State: ZwlrLayerShellV1);
