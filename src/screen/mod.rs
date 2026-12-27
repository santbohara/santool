//! Reads the screen on KDE Plasma, to pick a color or to copy the text in a box.
//!
//! A picture of each screen is taken and shown in its place, so what is chosen is
//! exactly what is seen, also in a window that would look different without the
//! keyboard. The pictures are only ever in memory, and are gone when this process
//! ends, which is right after the choice. Only `santool-screen` uses this.
mod area;
mod color;
pub mod reader;

use crate::color::Color;
use gtk::cairo;
use gtk::{gio, glib, prelude::*};
use std::collections::HashMap;
use std::io::Read;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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

pub type Problem = Box<dyn std::error::Error>;

/// Lets the user click on a color. None if they changed their mind, and an
/// error if this can't be done here.
pub fn pick(format: &str) -> Result<Option<Color>, Problem> {
    let bus = bus()?;
    match run(&bus, Box::new(color::Preview::new(format, &bus)))? {
        Done::Color(c) => Ok(Some(c)),
        _ => Ok(None),
    }
}

/// The same for a part of the screen, chosen by drawing a box around it. The
/// number is how many of its pixels make up one of the desktop's units.
pub fn select() -> Result<Option<(Shot, f64)>, Problem> {
    match run(&bus()?, Box::new(area::Selection::default()))? {
        Done::Area(s, scale) => Ok(Some((s, scale))),
        _ => Ok(None),
    }
}

fn bus() -> Result<gio::DBusConnection, glib::Error> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
}

enum Done {
    Cancelled,
    Color(Color),
    Area(Shot, f64),
}

/// What the user does with the mouse, or the keyboard in its place.
enum Input {
    At { screen: usize, x: f64, y: f64 },
    Gone { screen: usize },
    Down,
    Up,
    Wheel { up: bool },
    Enter,
}

/// What is shown on top of the pictures, and what comes of it.
trait View {
    /// A screen has its size now. This can come more than once.
    fn covered(&mut self, desk: &mut Desk, screen: usize, qh: &Queue) -> Result<(), Problem>;
    fn input(&mut self, desk: &mut Desk, input: Input);
    /// Called when something changed, but not more often than can be seen.
    fn draw(&mut self, desk: &mut Desk, qh: &Queue) -> Result<(), Problem>;
    /// Takes everything off the pictures.
    fn clear(&mut self, desk: &mut Desk);
    fn cursor(&self) -> Cursor;
}

struct Cursor {
    draw: fn(&cairo::Context) -> Result<(), cairo::Error>,
    /// The point of it that counts.
    tip: (i32, i32),
}

type Queue = QueueHandle<State>;

/// A picture in the byte order that Wayland and cairo use: blue, green, red.
pub struct Shot {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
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

    /// The part between these pixels: left, top, right and bottom.
    fn cut(&self, [l, t, r, b]: [usize; 4]) -> Shot {
        let (r, b) = (r.min(self.width), b.min(self.height));
        let (l, t) = (l.min(r), t.min(b));
        let row = |y: usize| &self.data[(y * self.width + l) * 4..(y * self.width + r) * 4];
        Shot {
            width: r - l,
            height: b - t,
            data: (t..b).flat_map(row).copied().collect(),
        }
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

impl From<image::DynamicImage> for Shot {
    fn from(p: image::DynamicImage) -> Self {
        let p = p.to_rgba8();
        Shot {
            width: p.width() as usize,
            height: p.height() as usize,
            data: p.pixels().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect(),
        }
    }
}

/// Memory that is shared with the compositor.
struct Shared {
    file: std::fs::File,
    buffer: WlBuffer,
    /// Whether the compositor may still be reading it.
    busy: Arc<AtomicBool>,
}

impl Shared {
    fn new(
        shm: &WlShm,
        (width, height): (i32, i32),
        format: wl_shm::Format,
        qh: &Queue,
    ) -> std::io::Result<Self> {
        // SAFETY: the name is a valid string, and the result is checked.
        let fd = unsafe { libc::memfd_create(c"santool-screen".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: the file was just opened, and nothing else owns it.
        let file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        let size = width * height * 4;
        file.set_len(size as u64)?;
        let busy = Arc::new(AtomicBool::new(false));
        let pool = shm.create_pool(file.as_fd(), size, qh, ());
        let buffer = pool.create_buffer(0, width, height, width * 4, format, qh, busy.clone());
        pool.destroy();
        Ok(Shared { file, buffer, busy })
    }
}

/// A piece on top of a screen. The pointer goes through it.
struct Piece {
    surface: WlSurface,
    position: WlSubsurface,
    viewport: WpViewport,
}

impl Piece {
    fn new(g: &Globals, on: &WlSurface, qh: &Queue) -> Self {
        let surface = g.compositor.create_surface(qh, ());
        let position = g.subcompositor.get_subsurface(&surface, on, qh, ());
        let nothing = g.compositor.create_region(qh, ());
        surface.set_input_region(Some(&nothing));
        nothing.destroy();
        Piece {
            viewport: g.viewporter.get_viewport(&surface, qh, ()),
            surface,
            position,
        }
    }

    /// Shows a buffer in this place, given as x, y, width and height.
    fn show(&self, b: &Shared, [x, y, w, h]: [i32; 4]) {
        if w <= 0 || h <= 0 {
            return self.hide();
        }
        self.position.set_position(x, y);
        self.viewport.set_destination(w, h);
        self.surface.attach(Some(&b.buffer), 0, 0);
        self.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        self.surface.commit();
    }

    fn hide(&self) {
        self.surface.attach(None, 0, 0);
        self.surface.commit();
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
    shown: bool,
}

impl Screen {
    /// Pixels of the picture for each of the desktop's units.
    fn scale(&self) -> f64 {
        let width = self.shot.as_ref().map_or(0, |s| s.width);
        width as f64 / self.size.0.max(1) as f64
    }
}

struct Desk {
    globals: Globals,
    screens: Vec<Screen>,
    /// Whether something changed since the last drawing.
    stale: bool,
    /// Whether the compositor hasn't shown the last one yet.
    waiting: bool,
    done: Option<Done>,
}

struct State {
    desk: Desk,
    view: Box<dyn View>,
    cursor: Option<(WlSurface, Shared)>,
    mouse: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    /// How far the wheel turned since the last step.
    scrolled: f64,
    problem: Option<Problem>,
}

struct Globals {
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    shm: WlShm,
    viewporter: WpViewporter,
    layers: ZwlrLayerShellV1,
}

fn run(bus: &gio::DBusConnection, view: Box<dyn View>) -> Result<Done, Problem> {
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
    let mut state = State {
        desk: Desk {
            globals,
            screens: screens(&list, &qh),
            stale: false,
            waiting: false,
            done: None,
        },
        view,
        cursor: None,
        mouse: None,
        keyboard: None,
        scrolled: 0.0,
        problem: None,
    };
    queue.roundtrip(&mut state)?;
    // All pictures come before anything is shown, so that none has the others in it.
    for s in &mut state.desk.screens {
        s.shot = Some(Shot::take(bus, &s.name)?);
    }
    if state.desk.screens.is_empty() {
        return Err("There is no screen".into());
    }
    let _seat: WlSeat = list.bind(&qh, 5..=5, ())?;
    for n in 0..state.desk.screens.len() {
        state.desk.cover(n, &qh);
    }
    while state.desk.done.is_none() && state.problem.is_none() {
        queue.blocking_dispatch(&mut state)?;
        if state.desk.stale
            && !state.desk.waiting
            && let Err(e) = state.view.draw(&mut state.desk, &qh)
        {
            state.problem = Some(e);
        }
    }
    // KWin fades the pictures out, and nothing should linger in them. Starting
    // again right away would even find it on the screen.
    state.view.clear(&mut state.desk);
    let _ = queue.roundtrip(&mut state);
    match state.problem {
        Some(e) => Err(e),
        None => Ok(state.desk.done.unwrap_or(Done::Cancelled)),
    }
}

fn screens(list: &GlobalList, qh: &Queue) -> Vec<Screen> {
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
            shown: false,
        })
        .collect()
}

impl Desk {
    /// Puts the picture of a screen over that screen, panels included.
    fn cover(&mut self, n: usize, qh: &Queue) {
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
    fn show(&mut self, n: usize, qh: &Queue) -> Result<(), Problem> {
        let g = &self.globals;
        let s = &mut self.screens[n];
        let (Some(surface), Some(viewport), Some(shot)) = (&s.surface, &s.viewport, &s.shot) else {
            return Ok(());
        };
        viewport.set_destination(s.size.0, s.size.1);
        if !s.shown {
            let size = (shot.width as i32, shot.height as i32);
            let shared = Shared::new(&g.shm, size, wl_shm::Format::Xrgb8888, qh)?;
            shared.file.write_all_at(&shot.data, 0)?;
            surface.attach(Some(&shared.buffer), 0, 0);
            surface.damage_buffer(0, 0, size.0, size.1);
            s.shown = true;
        }
        Ok(())
    }

    /// Makes what was changed on a screen count, and waits until it is seen.
    fn commit(&mut self, n: usize, qh: &Queue) {
        if let Some(surface) = &self.screens[n].surface {
            surface.frame(qh, ());
            surface.commit();
            self.waiting = true;
        }
    }
}

impl State {
    fn input(&mut self, input: Input) {
        self.view.input(&mut self.desk, input);
    }

    fn set_cursor(&mut self, p: &WlPointer, serial: u32, qh: &Queue) -> Result<(), Problem> {
        const SIDE: i32 = 32;
        let look = self.view.cursor();
        if self.cursor.is_none() {
            // Drawn at twice its size, to stay sharp on dense screens.
            let side = SIDE * 2;
            let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, side, side)?;
            {
                let cr = cairo::Context::new(&image)?;
                cr.scale(2.0, 2.0);
                cr.translate(look.tip.0 as f64, look.tip.1 as f64);
                (look.draw)(&cr)?;
            }
            image.flush();
            let g = &self.desk.globals;
            let shared = Shared::new(&g.shm, (side, side), wl_shm::Format::Argb8888, qh)?;
            shared.file.write_all_at(&image.data()?, 0)?;
            let surface = g.compositor.create_surface(qh, ());
            surface.set_buffer_scale(2);
            surface.attach(Some(&shared.buffer), 0, 0);
            surface.damage_buffer(0, 0, side, side);
            surface.commit();
            self.cursor = Some((surface, shared));
        }
        if let Some((surface, _)) = &self.cursor {
            p.set_cursor(serial, Some(surface), look.tip.0, look.tip.1);
        }
        Ok(())
    }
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

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &Queue,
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
        _: &Queue,
    ) {
        if let wl_output::Event::Name { name } = e {
            s.desk.screens[*n].name = name;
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
        qh: &Queue,
    ) {
        match e {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                layer.ack_configure(serial);
                s.desk.screens[*n].size = (width as i32, height as i32);
                let shown = s.desk.show(*n, qh);
                if let Err(e) = shown.and_then(|()| s.view.covered(&mut s.desk, *n, qh)) {
                    s.problem = Some(e);
                }
                if let Some(surface) = &s.desk.screens[*n].surface {
                    surface.commit();
                }
            }
            // The screen was unplugged, so what is seen has changed.
            zwlr_layer_surface_v1::Event::Closed => s.desk.done = Some(Done::Cancelled),
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(s: &mut Self, seat: &WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &Queue) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
        {
            // This comes again whenever a mouse or keyboard is plugged in or out.
            match (c.contains(wl_seat::Capability::Pointer), &s.mouse) {
                (true, None) => s.mouse = Some(seat.get_pointer(qh, On::default())),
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

/// The screen that the pointer is on. Movements only say where on it.
#[derive(Default)]
struct On(std::sync::Mutex<Option<usize>>);

impl Dispatch<WlPointer, On> for State {
    fn event(
        s: &mut Self,
        p: &WlPointer,
        e: wl_pointer::Event,
        on: &On,
        _: &Connection,
        qh: &Queue,
    ) {
        // Buttons act when let go, or the program below would see that part.
        const LEFT: u32 = 0x110;
        const RIGHT: u32 = 0x111;
        let up = WEnum::Value(wl_pointer::ButtonState::Released);
        let Ok(mut on) = on.0.lock() else { return };
        match e {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x: x,
                surface_y: y,
            } => {
                let is = |x: &Screen| x.surface.as_ref().is_some_and(|w| w.id() == surface.id());
                *on = s.desk.screens.iter().position(is);
                if let Some(screen) = *on {
                    s.input(Input::At { screen, x, y });
                }
                if let Err(e) = s.set_cursor(p, serial, qh) {
                    s.problem = Some(e);
                }
            }
            wl_pointer::Event::Leave { .. } => {
                if let Some(screen) = on.take() {
                    s.input(Input::Gone { screen });
                }
            }
            wl_pointer::Event::Motion {
                surface_x: x,
                surface_y: y,
                ..
            } => {
                if let Some(screen) = *on {
                    s.input(Input::At { screen, x, y });
                }
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => {
                s.scrolled += value;
                if s.scrolled.abs() >= 10.0 {
                    let up = s.scrolled < 0.0;
                    s.scrolled = 0.0;
                    s.input(Input::Wheel { up });
                }
            }
            wl_pointer::Event::Button { button, state, .. } => match (button, state == up) {
                (LEFT, false) => s.input(Input::Down),
                (LEFT, true) => s.input(Input::Up),
                (RIGHT, true) => s.desk.done = Some(Done::Cancelled),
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
        _: &Queue,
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
                ESC => s.desk.done = Some(Done::Cancelled),
                ENTER | SPACE | OTHER_ENTER => s.input(Input::Enter),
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
        _: &Queue,
    ) {
        s.desk.waiting = false;
    }
}

impl Dispatch<WlBuffer, Arc<AtomicBool>> for State {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        e: wl_buffer::Event,
        busy: &Arc<AtomicBool>,
        _: &Connection,
        _: &Queue,
    ) {
        if let wl_buffer::Event::Release = e {
            busy.store(false, Ordering::Relaxed);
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
