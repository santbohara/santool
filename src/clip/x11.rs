//! The X11 side: owns the clipboard with a connection and an unseen window of its
//! own. GTK has the same limit here as on Wayland, and also hides the marker of
//! what other programs copied, so that is looked up here too.
use super::{Held, MARK, Marked, PATIENCE, bad, u32_at};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::path::PathBuf;
use std::thread;

const ATOM: u32 = 4;
const COOKIE: &str = "MIT-MAGIC-COOKIE-1";

/// Copies this. When it returns, the clipboard is ours.
pub fn copy(display: &str, what: Marked) -> io::Result<()> {
    let mut c = Client::connect(display)?;
    let (clipboard, targets) = (c.atom("CLIPBOARD")?, c.atom("TARGETS")?);
    let mut kinds = vec![];
    for (kind, _) in &what.0 {
        kinds.push(c.atom(kind)?)
    }
    let utf8 = c.atom("UTF8_STRING")?;
    let window = c.window()?;
    c.send(22, 0, &[window, clipboard, 0])?;
    c.send(23, 0, &[clipboard])?;
    if u32_at(&c.reply()?, 8)? != window {
        return Err(bad("something else has the clipboard"));
    }
    c.socket.set_read_timeout(None)?;
    c.socket.set_write_timeout(None)?;
    let held = Held::new();
    let serve = move || -> io::Result<()> {
        let _held = held;
        loop {
            let e = c.event()?;
            match e[0] & 0x7f {
                // Something else was copied.
                29 => return Ok(()),
                // Someone pastes.
                30 => {
                    let at = |n| u32_at(&e, n);
                    let (time, asker, target) = (at(4)?, at(12)?, at(20)?);
                    // Very old programs leave this out.
                    let property = match at(24)? {
                        0 => target,
                        p => p,
                    };
                    let given = if target == targets {
                        let all: Vec<u8> = [targets]
                            .iter()
                            .chain(&kinds)
                            .flat_map(|k| k.to_ne_bytes())
                            .collect();
                        c.put(asker, property, ATOM, 32, &all)?;
                        true
                    } else if let Some(n) = kinds.iter().position(|k| *k == target) {
                        // "TEXT" leaves the encoding to us, so the answer names it.
                        let kind = if what.0[n].0 == "TEXT" { utf8 } else { target };
                        c.put(asker, property, kind, 8, &what.0[n].1)?;
                        true
                    } else {
                        false
                    };
                    let property = if given { property } else { 0 };
                    let kind = u32::from_ne_bytes([31, 0, 0, 0]);
                    let told = [kind, time, asker, clipboard, target, property, 0, 0];
                    c.send(25, 0, &[&[asker, 0], &told[..]].concat())?;
                }
                _ => {}
            }
        }
    };
    thread::Builder::new()
        .name("clipboard".into())
        .spawn(serve)?;
    Ok(())
}

/// Whether what is on the clipboard now carries the marker.
pub fn is_marked(display: &str) -> io::Result<bool> {
    let mut c = Client::connect(display)?;
    let (clipboard, targets, mark) = (c.atom("CLIPBOARD")?, c.atom("TARGETS")?, c.atom(MARK)?);
    let window = c.window()?;
    c.send(24, 0, &[window, clipboard, targets, targets, 0])?;
    let answer = loop {
        let e = c.event()?;
        if e[0] & 0x7f == 31 {
            break u32_at(&e, 20)?;
        }
    };
    if answer == 0 {
        return Ok(false);
    }
    c.send(20, 0, &[window, answer, ATOM, 0, 4096])?;
    let r = c.reply()?;
    let count = u32_at(&r, 16)? as usize;
    let mut all = r[32..].as_chunks().0.iter().take(count);
    Ok(all.any(|a| u32::from_ne_bytes(*a) == mark))
}

struct Client {
    socket: UnixStream,
    /// Number of the window, and of the one that holds all others.
    id: u32,
    root: u32,
    /// The most bytes in one request.
    most: usize,
    /// Events that came while waiting for a reply.
    events: VecDeque<Vec<u8>>,
}

impl Client {
    fn connect(display: &str) -> io::Result<Self> {
        let number = display
            .strip_prefix("unix")
            .unwrap_or(display)
            .strip_prefix(':')
            .and_then(|d| d.split('.').next())
            .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
            .ok_or(io::ErrorKind::Unsupported)?;
        let path = format!("/tmp/.X11-unix/X{number}");
        let mut socket = UnixStream::connect(&path).or_else(|_| {
            UnixStream::connect_addr(&SocketAddr::from_abstract_name(path.as_bytes())?)
        })?;
        socket.set_read_timeout(Some(PATIENCE))?;
        socket.set_write_timeout(Some(PATIENCE))?;
        let cookie = cookie(number);
        let name = if cookie.is_empty() { "" } else { COOKIE };
        let order = if cfg!(target_endian = "big") {
            b'B'
        } else {
            b'l'
        };
        let mut hello = vec![order, 0];
        for n in [11, 0, name.len() as u16, cookie.len() as u16, 0] {
            hello.extend(n.to_ne_bytes())
        }
        for part in [name.as_bytes(), &cookie] {
            hello.extend(part);
            hello.resize(hello.len().next_multiple_of(4), 0);
        }
        socket.write_all(&hello)?;
        let mut head = [0; 8];
        socket.read_exact(&mut head)?;
        let mut rest = vec![0; u16::from_ne_bytes([head[6], head[7]]) as usize * 4];
        socket.read_exact(&mut rest)?;
        if head[0] != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let short = |at| Ok::<_, io::Error>(u32_at(&rest, at)?.to_ne_bytes());
        let [v0, v1, m0, m1] = short(16)?;
        let vendor = (u16::from_ne_bytes([v0, v1]) as usize).next_multiple_of(4);
        let formats = short(20)?[1] as usize * 8;
        Ok(Client {
            id: u32_at(&rest, 4)?,
            root: u32_at(&rest, 32 + vendor + formats)?,
            most: u16::from_ne_bytes([m0, m1]) as usize * 4,
            events: VecDeque::new(),
            socket,
        })
    }

    fn send(&mut self, code: u8, detail: u8, body: &[u32]) -> io::Result<()> {
        let body: Vec<u8> = body.iter().flat_map(|n| n.to_ne_bytes()).collect();
        self.send_bytes(code, detail, &body)
    }

    fn send_bytes(&mut self, code: u8, detail: u8, body: &[u8]) -> io::Result<()> {
        let words = body.len().div_ceil(4) as u16 + 1;
        let mut r = vec![code, detail];
        r.extend(words.to_ne_bytes());
        r.extend(body);
        r.resize(words as usize * 4, 0);
        self.socket.write_all(&r)
    }

    fn next(&mut self) -> io::Result<Vec<u8>> {
        let mut m = vec![0; 32];
        self.socket.read_exact(&mut m)?;
        // Only replies and one kind of event can be longer.
        if matches!(m[0] & 0x7f, 1 | 35) {
            let more = u32_at(&m, 4)? as usize * 4;
            m.resize(32 + more, 0);
            self.socket.read_exact(&mut m[32..])?;
        }
        Ok(m)
    }

    fn reply(&mut self) -> io::Result<Vec<u8>> {
        loop {
            let m = self.next()?;
            match m[0] {
                0 => return Err(bad("the display server refused this")),
                1 => return Ok(m),
                _ => self.events.push_back(m),
            }
        }
    }

    /// The next event. Errors are among them: whoever asked may be gone by now.
    fn event(&mut self) -> io::Result<Vec<u8>> {
        match self.events.pop_front() {
            Some(e) => Ok(e),
            None => self.next(),
        }
    }

    fn atom(&mut self, name: &str) -> io::Result<u32> {
        let mut body = (name.len() as u16).to_ne_bytes().to_vec();
        body.extend([0, 0]);
        body.extend(name.as_bytes());
        self.send_bytes(16, 0, &body)?;
        u32_at(&self.reply()?, 8)
    }

    /// A window that is never shown and takes no input.
    fn window(&mut self) -> io::Result<u32> {
        // Halves of a word: one by one in size; no border, and for input only.
        let pair = |a: u16, b: u16| {
            let ([a, b], [c, d]) = (a.to_ne_bytes(), b.to_ne_bytes());
            u32::from_ne_bytes([a, b, c, d])
        };
        let (size, kind) = (pair(1, 1), pair(0, 2));
        self.send(1, 0, &[self.id, self.root, 0, size, kind, 0, 0])?;
        Ok(self.id)
    }

    /// Writes data to a window of another program, in pieces if it is long.
    fn put(&mut self, to: u32, property: u32, kind: u32, bits: u8, data: &[u8]) -> io::Result<()> {
        const APPEND: u8 = 2;
        let piece = self.most.min(1 << 18) / 4 * 4 - 24;
        let mut first = true;
        for part in data.chunks(piece).chain(data.is_empty().then_some(&[][..])) {
            let mut body = vec![];
            for n in [to, property, kind] {
                body.extend(n.to_ne_bytes())
            }
            body.extend([bits, 0, 0, 0]);
            body.extend((part.len() as u32 * 8 / bits as u32).to_ne_bytes());
            body.extend(part);
            self.send_bytes(18, if first { 0 } else { APPEND }, &body)?;
            first = false;
        }
        Ok(())
    }
}

/// The password of this display, if it has one.
fn cookie(display: &str) -> Vec<u8> {
    let file = std::env::var_os("XAUTHORITY").map(PathBuf::from);
    let file = file.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".Xauthority")));
    let all = file.and_then(|f| std::fs::read(f).ok()).unwrap_or_default();
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    find_cookie(&all, host.trim(), display).unwrap_or_default()
}

/// Each entry is a kind of address, then four texts with their lengths:
/// the address, the display, the name of the method and the password.
fn find_cookie(mut all: &[u8], host: &str, display: &str) -> Option<Vec<u8>> {
    const LOCAL: u16 = 256;
    const ANY: u16 = 65535;
    let mut fallback = None;
    loop {
        let Some((kind, rest)) = all.split_first_chunk() else {
            return fallback;
        };
        all = rest;
        let mut part = || -> Option<&[u8]> {
            let (len, rest) = all.split_first_chunk()?;
            let (text, rest) = rest.split_at_checked(u16::from_be_bytes(*len) as usize)?;
            all = rest;
            Some(text)
        };
        let (Some(address), Some(number), Some(name), Some(data)) =
            (part(), part(), part(), part())
        else {
            return fallback;
        };
        let kind = u16::from_be_bytes(*kind);
        if name != COOKIE.as_bytes() || !(number.is_empty() || number == display.as_bytes()) {
            continue;
        }
        if kind == ANY || (kind == LOCAL && address == host.as_bytes()) {
            return Some(data.to_vec());
        }
        // The computer may have been renamed since.
        if kind == LOCAL {
            fallback.get_or_insert(data.to_vec());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_password_of_a_display() {
        let entry = |kind: u16, parts: [&str; 4]| {
            let mut e = kind.to_be_bytes().to_vec();
            for p in parts {
                e.extend((p.len() as u16).to_be_bytes());
                e.extend(p.as_bytes());
            }
            e
        };
        let all = [
            entry(256, ["here", "0", "OTHER", "no"]),
            entry(256, ["old", "0", COOKIE, "renamed"]),
            entry(256, ["here", "1", COOKIE, "one"]),
            entry(256, ["here", "0", COOKIE, "zero"]),
            entry(65535, ["", "", COOKIE, "any"]),
        ]
        .concat();
        let find = |host: &str, display: &str| {
            find_cookie(&all, host, display).map(|c| String::from_utf8(c).unwrap())
        };
        assert_eq!(find("here", "0").as_deref(), Some("zero"));
        assert_eq!(find("here", "1").as_deref(), Some("one"));
        assert_eq!(find("here", "7").as_deref(), Some("any"));
        assert_eq!(find_cookie(&all[..70], "new", "0"), Some(b"renamed".into()));
        assert_eq!(find_cookie(&all[..9], "here", "0"), None);
        assert_eq!(find_cookie(&[], "here", "0"), None);
    }
}
