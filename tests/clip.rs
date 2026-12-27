//! Copies something as secret, and asks for it the way a clipboard history does.
//! The display servers here are played by the test. For the real thing, see
//! packaging/cliptest.sh.
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
use santool::clip::{MARK, Marked, wayland, x11};
use std::io::{ErrorKind, IoSlice, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsFd;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::PathBuf;
use std::thread::{self, JoinHandle};

const SECRET: &str = "correct horse, battery staple";

fn num(b: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(b[at..at + 4].try_into().unwrap())
}

fn words(n: &[u32]) -> Vec<u8> {
    n.iter().flat_map(|n| n.to_ne_bytes()).collect()
}

fn read(s: &mut UnixStream, len: usize) -> Vec<u8> {
    let mut b = vec![0; len];
    s.read_exact(&mut b).unwrap();
    b
}

/// Whether the other side has hung up, once there is nothing left to read.
fn gone(s: &mut UnixStream) -> bool {
    let mut rest = vec![];
    s.read_to_end(&mut rest).is_ok()
}

/// A message of Wayland, with a text at its end if there is one.
fn message(object: u32, code: u32, numbers: &[u32], text: Option<&str>) -> Vec<u8> {
    let mut b = words(numbers);
    if let Some(t) = text {
        b.extend(words(&[t.len() as u32 + 1]));
        b.extend(t.as_bytes());
        b.resize((b.len() + 1).next_multiple_of(4), 0);
    }
    [words(&[object, (b.len() as u32 + 8) << 16 | code]), b].concat()
}

fn text_of(b: &[u8]) -> String {
    let len = num(b, 0) as usize;
    String::from_utf8(b[4..3 + len].into()).unwrap()
}

/// Asks for one type, and returns what arrives.
fn paste(s: &UnixStream, source: u32, kind: &str) -> String {
    let (mut from, to) = std::io::pipe().unwrap();
    let m = message(source, 0, &[], Some(kind));
    {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut extra = SendAncillaryBuffer::new(&mut space);
        let files = [to.as_fd()];
        assert!(extra.push(SendAncillaryMessage::ScmRights(&files)));
        // In two parts, as a socket is free to do.
        let sent = sendmsg(s, &[IoSlice::new(&m[..6])], &mut extra, SendFlags::empty());
        assert_eq!(sent.unwrap(), 6);
    }
    (&*s).write_all(&m[6..]).unwrap();
    drop(to);
    let mut got = String::new();
    from.read_to_string(&mut got).unwrap();
    got
}

/// What a desktop saw of a copy: the types, and what it got when it asked for them.
type Seen = Vec<(String, String)>;

fn wayland_desktop(name: &str, globals: &'static [&'static str]) -> (PathBuf, JoinHandle<Seen>) {
    let path = std::env::temp_dir().join(format!("santool-{}-{name}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let l = UnixListener::bind(&path).unwrap();
    let file = path.clone();
    let desktop = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        std::fs::remove_file(file).unwrap();
        let (mut manager, mut seat, mut source, mut device) = (0, 0, 0, 0);
        let mut offered = vec![];
        let mut set = false;
        loop {
            let mut head = [0; 8];
            if s.read_exact(&mut head).is_err() {
                return vec![];
            }
            let (object, word) = (num(&head, 0), num(&head, 4));
            let b = read(&mut s, (word >> 16) as usize - 8);
            match (object, word & 0xffff) {
                (1, 1) => {
                    for (n, g) in globals.iter().enumerate() {
                        // A version follows the name.
                        let mut m = message(num(&b, 0), 0, &[n as u32 + 10], Some(g));
                        m.extend(words(&[1]));
                        let size = (m.len() as u32) << 16;
                        m[4..8].copy_from_slice(&size.to_ne_bytes());
                        s.write_all(&m).unwrap();
                    }
                }
                (1, 0) => {
                    s.write_all(&message(num(&b, 0), 0, &[1], None)).unwrap();
                    if set {
                        break;
                    }
                }
                (2, 0) => {
                    let (name, id) = (text_of(&b[4..]), num(&b, b.len() - 4));
                    assert_eq!(globals[num(&b, 0) as usize - 10], name);
                    if name == "wl_seat" {
                        seat = id
                    } else {
                        manager = id
                    }
                }
                (o, 0) if o == manager => source = num(&b, 0),
                (o, 1) if o == manager => {
                    device = num(&b, 0);
                    assert_eq!(num(&b, 4), seat);
                }
                (o, 0) if o == source => offered.push(text_of(&b)),
                (o, 0) if o == device => {
                    assert_eq!(num(&b, 0), source);
                    set = true
                }
                other => panic!("unexpected request {other:?}"),
            }
        }
        let seen = offered.into_iter().map(|t| {
            let got = paste(&s, source, &t);
            (t, got)
        });
        let seen = seen.collect();
        assert_eq!(paste(&s, source, "image/png"), "", "it has no such type");
        // Something else is copied: the secret isn't kept any longer.
        s.write_all(&message(source, 1, &[], None)).unwrap();
        assert!(gone(&mut s));
        seen
    });
    (path, desktop)
}

fn check(seen: Seen) {
    let get = |k: &str| seen.iter().find(|s| s.0 == k).map(|s| s.1.as_str());
    assert_eq!(get(MARK), Some("secret"), "the marker's content");
    for k in ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"] {
        assert_eq!(get(k), Some(SECRET), "{k}")
    }
}

#[test]
fn the_marker_arrives_on_wayland() {
    for (name, globals) in [
        (
            "now",
            &["wl_compositor", "wl_seat", "ext_data_control_manager_v1"],
        ),
        (
            "older",
            &["zwlr_data_control_manager_v1", "wl_seat", "wl_seat"],
        ),
    ] {
        let (path, desktop) = wayland_desktop(name, globals);
        wayland::copy(&path, Marked::text(SECRET)).unwrap();
        check(desktop.join().unwrap());
    }
}

#[test]
fn a_desktop_without_the_protocol_is_no_success() {
    let (path, _) = wayland_desktop("without", &["wl_compositor", "wl_seat"]);
    let e = wayland::copy(&path, Marked::text(SECRET)).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Unsupported);
    let (path, _) = wayland_desktop("asked", &["wl_compositor", "wl_seat"]);
    assert!(!wayland::works(&path));
    let (path, _) = wayland_desktop("with", &["wl_seat", "ext_data_control_manager_v1"]);
    assert!(wayland::works(&path));
    assert!(wayland::copy(&path, Marked::text(SECRET)).is_err(), "gone");
}

#[test]
fn a_desktop_that_refuses_or_hangs_is_no_success() {
    let path = std::env::temp_dir().join(format!("santool-{}-refuses", std::process::id()));
    let l = UnixListener::bind(&path).unwrap();
    let (p, copying) = (path.clone(), Marked::text(SECRET));
    let refused = thread::spawn(move || wayland::copy(&p, copying));
    let (mut s, _) = l.accept().unwrap();
    s.write_all(&message(1, 0, &[1, 0], Some("no"))).unwrap();
    assert_eq!(refused.join().unwrap().unwrap_err().to_string(), "no");
    // Nobody accepts this one, so nobody answers.
    let e = wayland::copy(&path, Marked::text(SECRET)).unwrap_err();
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(
        e.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut
    ));
}

/// The parts of an X server that a copy needs.
struct Display {
    s: UnixStream,
    atoms: Vec<String>,
}

const ROOT: u32 = 77;
const WINDOW: u32 = 0x40_0000;
const ASKER: u32 = 99;

impl Display {
    fn accept(l: &UnixListener) -> Self {
        let (mut s, _) = l.accept().unwrap();
        let hello = read(&mut s, 12);
        let short = |at: usize| u16::from_ne_bytes([hello[at], hello[at + 1]]) as usize;
        read(
            &mut s,
            short(6).next_multiple_of(4) + short(8).next_multiple_of(4),
        );
        // A maker's name of five letters, one picture format, the longest
        // request, and the root window.
        let mut b = vec![0; 32 + 8 + 8 + 40];
        b[4..8].copy_from_slice(&WINDOW.to_ne_bytes());
        b[16..18].copy_from_slice(&5u16.to_ne_bytes());
        b[18..20].copy_from_slice(&4096u16.to_ne_bytes());
        b[20..22].copy_from_slice(&[1, 1]);
        b[48..52].copy_from_slice(&ROOT.to_ne_bytes());
        let mut head = vec![1, 0, 11, 0, 0, 0];
        head.extend((b.len() as u16 / 4).to_ne_bytes());
        s.write_all(&[head, b].concat()).unwrap();
        // The numbers below 69 have fixed meanings.
        let atoms = vec![String::new(); 69];
        Display { s, atoms }
    }

    /// The next request that isn't about an atom: its code, detail and content.
    fn request(&mut self) -> (u8, u8, Vec<u8>) {
        loop {
            let head = read(&mut self.s, 4);
            let len = u16::from_ne_bytes([head[2], head[3]]) as usize * 4;
            let b = read(&mut self.s, len - 4);
            if head[0] != 16 {
                return (head[0], head[1], b);
            }
            let len = u16::from_ne_bytes([b[0], b[1]]) as usize;
            let name = String::from_utf8(b[4..4 + len].into()).unwrap();
            let at = self.atoms.iter().position(|a| *a == name);
            let at = at.unwrap_or_else(|| {
                self.atoms.push(name);
                self.atoms.len() - 1
            });
            self.reply(&[at as u32], &[]);
        }
    }

    fn reply(&mut self, numbers: &[u32], more: &[u8]) {
        let mut b = words(&[1, more.len() as u32 / 4]);
        b.extend(words(numbers));
        b.resize(32, 0);
        b.extend(more);
        self.s.write_all(&b).unwrap();
    }

    fn event(&mut self, code: u32, numbers: &[u32]) {
        let mut b = words(&[code.to_le()]);
        b.extend(words(numbers));
        b.resize(32, 0);
        self.s.write_all(&b).unwrap();
    }

    fn atom(&self, name: &str) -> u32 {
        self.atoms.iter().position(|a| a == name).unwrap() as u32
    }

    /// Asks for one type. None if that is refused.
    fn paste(&mut self, kind: &str) -> Option<(u32, Vec<u8>)> {
        const PROPERTY: u32 = 1000;
        let (clipboard, target) = (self.atom("CLIPBOARD"), self.atom(kind));
        self.event(30, &[5, WINDOW, ASKER, clipboard, target, PROPERTY]);
        let mut got = None;
        loop {
            let (code, detail, b) = self.request();
            if code == 25 {
                // The answer goes to whoever asked, and names what was asked for.
                assert_eq!((num(&b, 0), b[8]), (ASKER, 31));
                assert_eq!(
                    [12, 16, 20, 24].map(|n| num(&b, n)),
                    [5, ASKER, clipboard, target]
                );
                let given = num(&b, 28);
                assert_eq!(given, if got.is_some() { PROPERTY } else { 0 });
                return got;
            }
            assert_eq!((code, num(&b, 0), num(&b, 4)), (18, ASKER, PROPERTY));
            let len = num(&b, 16) as usize * b[12] as usize / 8;
            let all = got.get_or_insert((num(&b, 8), vec![]));
            // Only what comes after the first piece is added to it.
            assert_eq!(detail, if all.1.is_empty() { 0 } else { 2 });
            all.1.extend(&b[20..20 + len]);
        }
    }
}

fn x11_display(offset: u32) -> (String, UnixListener) {
    let n = 100_000 + std::process::id() * 4 + offset;
    let name = format!("/tmp/.X11-unix/X{n}");
    let address = SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    (
        format!(":{n}.0"),
        UnixListener::bind_addr(&address).unwrap(),
    )
}

#[test]
fn the_marker_arrives_on_x11() {
    let long = "0123456789".repeat(5000);
    for (n, text) in [SECRET, "naïve", &long].into_iter().enumerate() {
        let (display, l) = x11_display(n as u32);
        let copying = thread::spawn({
            let text = text.to_string();
            move || x11::copy(&display, Marked::text(&text))
        });
        let mut d = Display::accept(&l);
        let (code, _, b) = d.request();
        assert_eq!((code, num(&b, 0), num(&b, 4)), (1, WINDOW, ROOT));
        let (code, _, b) = d.request();
        assert_eq!(
            (code, num(&b, 0), num(&b, 4)),
            (22, WINDOW, d.atom("CLIPBOARD"))
        );
        assert_eq!(d.request().0, 23);
        d.reply(&[WINDOW], &[]);
        copying.join().unwrap().unwrap();

        let (kind, all) = d.paste("TARGETS").unwrap();
        assert_eq!(kind, 4);
        let all: Vec<_> = all
            .chunks(4)
            .map(|c| d.atoms[num(c, 0) as usize].clone())
            .collect();
        assert!(all.iter().any(|t| t == MARK), "{all:?}");
        assert_eq!(all.iter().any(|t| t == "STRING"), text.is_ascii());
        assert_eq!(d.paste(MARK).unwrap().1, b"secret");
        for k in ["UTF8_STRING", "TEXT", "text/plain;charset=utf-8"] {
            let (kind, got) = d.paste(k).unwrap();
            assert_eq!(got, text.as_bytes(), "{k}");
            let named = if k == "TEXT" { "UTF8_STRING" } else { k };
            assert_eq!(d.atoms[kind as usize], named);
        }
        assert_eq!(d.paste("CLIPBOARD"), None, "it has no such type");
        // Something else is copied: the secret isn't kept any longer.
        d.event(29, &[6, WINDOW, d.atom("CLIPBOARD")]);
        assert!(gone(&mut d.s));
    }
}

#[test]
fn losing_the_clipboard_on_x11_is_no_success() {
    let (display, l) = x11_display(3);
    let copying = thread::spawn(move || x11::copy(&display, Marked::text(SECRET)));
    let mut d = Display::accept(&l);
    while d.request().0 != 23 {}
    d.reply(&[ASKER], &[]);
    assert!(copying.join().unwrap().is_err());
    assert!(x11::copy("elsewhere:0", Marked::text(SECRET)).is_err());
}
