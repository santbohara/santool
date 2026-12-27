//! Puts something on the clipboard together with the marker of password managers,
//! which tells clipboard histories such as KDE's to leave it out.
//!
//! GTK can't do this: it offers the marker, but drops every request for its
//! content, because the name has no slash in it. A history then sees an empty
//! marker and keeps the password. So a marked copy gets a connection of its own to
//! the display server, and a thread that hands it out until something else is
//! copied or the program ends. Both only use local sockets.
pub mod wayland;
pub mod x11;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

pub const MARK: &str = "x-kde-passwordManagerHint";

/// A display server that takes longer than this to answer isn't waited for.
const PATIENCE: Duration = Duration::from_secs(2);

/// Something to copy, in every type it is offered as, and the marker.
#[derive(Clone)]
pub struct Marked(Vec<(&'static str, Arc<[u8]>)>);

impl Marked {
    pub fn text(t: &str) -> Self {
        let data: Arc<[u8]> = t.as_bytes().into();
        // The last few are the names of X11, which some programs still ask for.
        let mut kinds = vec![
            "text/plain;charset=utf-8",
            "text/plain",
            "UTF8_STRING",
            "TEXT",
        ];
        // This one stands for Latin-1, which is the same only for these.
        if t.is_ascii() {
            kinds.push("STRING")
        }
        Self::new(kinds.into_iter().map(|k| (k, data.clone())).collect())
    }

    pub fn png(data: &[u8]) -> Self {
        Self::new(vec![("image/png", data.into())])
    }

    fn new(mut all: Vec<(&'static str, Arc<[u8]>)>) -> Self {
        all.push((MARK, Arc::from(*b"secret")));
        Marked(all)
    }

    fn get(&self, kind: &str) -> Option<Arc<[u8]>> {
        let found = self.0.iter().find(|(k, _)| *k == kind);
        found.map(|(_, data)| data.clone())
    }
}

/// How many marked copies are on offer. More than one only for a moment, while
/// the next one takes over.
static HELD: AtomicUsize = AtomicUsize::new(0);

/// Whether a marked copy of this program is still on the clipboard. It is gone
/// once the program ends.
pub fn is_held() -> bool {
    HELD.load(Ordering::SeqCst) > 0
}

/// Kept for as long as a copy is on offer.
struct Held;

impl Held {
    fn new() -> Self {
        HELD.fetch_add(1, Ordering::SeqCst);
        Held
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        HELD.fetch_sub(1, Ordering::SeqCst);
    }
}

fn bad(why: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, why)
}

fn u32_at(b: &[u8], at: usize) -> std::io::Result<u32> {
    let four = b.get(at..).and_then(|b| b.first_chunk());
    four.map(|b| u32::from_ne_bytes(*b))
        .ok_or_else(|| bad("a message is too short"))
}
