//! The Wayland side: a client for "data control", the protocol that clipboard
//! managers use. KDE Plasma and most smaller desktops have it, GNOME doesn't.
//! Unlike a window, its clients may copy without a key press or click to show for it.
use super::{Held, Marked, PATIENCE, bad, u32_at};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, IoSliceMut, Write};
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::thread;

/// The protocol by its present and its former name. They work the same.
const MANAGERS: [&str; 2] = [
    "ext_data_control_manager_v1",
    "zwlr_data_control_manager_v1",
];

// Object numbers. The server wants new ones to be used in this order.
const DISPLAY: u32 = 1;
const REGISTRY: u32 = 2;
const LISTED: u32 = 3;
const MANAGER: u32 = 4;
const SEAT: u32 = 5;
const SOURCE: u32 = 6;
const DEVICE: u32 = 7;
const COPIED: u32 = 8;

/// Copies this. When it returns, the desktop has accepted it.
pub fn copy(socket: &Path, what: Marked) -> io::Result<()> {
    let mut c = Client::connect(socket, what)?;
    let (Some(manager), Some(seat)) = (c.manager.take(), c.seat.take()) else {
        return Err(io::ErrorKind::Unsupported.into());
    };
    c.send(bind(&manager, MANAGER))?;
    c.send(bind(&seat, SEAT))?;
    c.send(Request::new(MANAGER, 0).number(SOURCE))?;
    for (kind, _) in &c.what.0 {
        c.socket
            .write_all(&Request::new(SOURCE, 0).text(kind).done())?;
    }
    c.send(Request::new(MANAGER, 1).number(DEVICE).number(SEAT))?;
    c.send(Request::new(DEVICE, 0).number(SOURCE))?;
    c.sync(COPIED)?;
    c.socket.set_read_timeout(None)?;
    c.socket.set_write_timeout(None)?;
    let held = Held::new();
    thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            let _held = held;
            while !c.replaced && c.next().and_then(|e| c.handle(e)).is_ok() {}
        })?;
    Ok(())
}

/// Whether this desktop lets programs copy this way.
pub fn works(socket: &Path) -> bool {
    Client::connect(socket, Marked(vec![])).is_ok_and(|c| c.manager.is_some() && c.seat.is_some())
}

/// Something the server has: its number and what it is.
type Global = (u32, String);

struct Client {
    socket: UnixStream,
    /// What was received but not looked at yet.
    bytes: Vec<u8>,
    files: VecDeque<OwnedFd>,
    what: Marked,
    manager: Option<Global>,
    seat: Option<Global>,
    /// Set once something else was copied.
    replaced: bool,
}

struct Event {
    object: u32,
    code: u16,
    body: Vec<u8>,
}

impl Client {
    /// Connects and finds out what the server has.
    fn connect(socket: &Path, what: Marked) -> io::Result<Self> {
        let socket = UnixStream::connect(socket)?;
        socket.set_read_timeout(Some(PATIENCE))?;
        socket.set_write_timeout(Some(PATIENCE))?;
        let mut c = Client {
            socket,
            bytes: vec![],
            files: VecDeque::new(),
            what,
            manager: None,
            seat: None,
            replaced: false,
        };
        c.send(Request::new(DISPLAY, 1).number(REGISTRY))?;
        c.sync(LISTED)?;
        Ok(c)
    }

    fn send(&mut self, r: Request) -> io::Result<()> {
        self.socket.write_all(&r.done())
    }

    /// Waits until the server has dealt with everything sent so far.
    fn sync(&mut self, id: u32) -> io::Result<()> {
        self.send(Request::new(DISPLAY, 0).number(id))?;
        loop {
            let e = self.next()?;
            if e.object == id {
                return Ok(());
            }
            self.handle(e)?;
        }
    }

    fn next(&mut self) -> io::Result<Event> {
        loop {
            if self.bytes.len() >= 8 {
                let (object, word) = (u32_at(&self.bytes, 0)?, u32_at(&self.bytes, 4)?);
                let size = (word >> 16) as usize;
                if size < 8 {
                    return Err(bad("a message without a size"));
                }
                if self.bytes.len() >= size {
                    let body = self.bytes[8..size].to_vec();
                    self.bytes.drain(..size);
                    let code = word as u16;
                    return Ok(Event { object, code, body });
                }
            }
            self.receive()?
        }
    }

    fn receive(&mut self) -> io::Result<()> {
        let mut bytes = [0; 4096];
        // The most files that come with one message.
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(28))];
        let mut extra = RecvAncillaryBuffer::new(&mut space);
        let got = loop {
            let mut to = [IoSliceMut::new(&mut bytes)];
            match recvmsg(&self.socket, &mut to, &mut extra, RecvFlags::CMSG_CLOEXEC) {
                Err(rustix::io::Errno::INTR) => {}
                got => break got?.bytes,
            }
        };
        for m in extra.drain() {
            if let RecvAncillaryMessage::ScmRights(files) = m {
                self.files.extend(files)
            }
        }
        if got == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.bytes.extend(&bytes[..got]);
        Ok(())
    }

    fn handle(&mut self, e: Event) -> io::Result<()> {
        match (e.object, e.code) {
            (DISPLAY, 0) => return Err(bad(&text_at(&e.body, 8)?)),
            (REGISTRY, 0) => {
                let global = (u32_at(&e.body, 0)?, text_at(&e.body, 4)?);
                if global.1 == "wl_seat" {
                    self.seat.get_or_insert(global);
                } else if global.1 == MANAGERS[0]
                    || (global.1 == MANAGERS[1] && self.manager.is_none())
                {
                    self.manager = Some(global)
                }
            }
            // Someone pastes: what they want, and where to write it.
            (SOURCE, 0) => {
                let kind = text_at(&e.body, 0)?;
                let file = self.files.pop_front();
                if let (Some(data), Some(file)) = (self.what.get(&kind), file) {
                    // Whoever reads this may be slow, so nobody waits for it.
                    let _ = thread::Builder::new().spawn(move || {
                        let _ = rustix::io::ioctl_fionbio(&file, false);
                        let _ = File::from(file).write_all(&data);
                    });
                }
            }
            (SOURCE, 1) | (DEVICE, 2) => self.replaced = true,
            // What is copied or selected elsewhere, which is of no interest here.
            (DEVICE, 1 | 3) => match u32_at(&e.body, 0)? {
                0 => {}
                offer => self.send(Request::new(offer, 1))?,
            },
            _ => {}
        }
        Ok(())
    }
}

fn bind((name, kind): &Global, id: u32) -> Request {
    Request::new(REGISTRY, 0)
        .number(*name)
        .text(kind)
        .number(1)
        .number(id)
}

/// A string: its length with a zero at the end, then its bytes.
fn text_at(b: &[u8], at: usize) -> io::Result<String> {
    let len = u32_at(b, at)? as usize;
    let text = b[at + 4..].get(..len.saturating_sub(1));
    let text = text.ok_or_else(|| bad("a text is too short"))?;
    Ok(String::from_utf8_lossy(text).into())
}

struct Request(Vec<u8>, u16);

impl Request {
    fn new(object: u32, code: u16) -> Self {
        Request(object.to_ne_bytes().into(), code).number(0)
    }
    fn number(mut self, n: u32) -> Self {
        self.0.extend(n.to_ne_bytes());
        self
    }
    fn text(self, t: &str) -> Self {
        let mut r = self.number(t.len() as u32 + 1);
        r.0.extend(t.as_bytes());
        r.0.push(0);
        r.0.resize(r.0.len().next_multiple_of(4), 0);
        r
    }
    fn done(mut self) -> Vec<u8> {
        let head = (self.0.len() as u32) << 16 | self.1 as u32;
        self.0[4..8].copy_from_slice(&head.to_ne_bytes());
        self.0
    }
}
