//! Reads the text in a picture, with Tesseract if it is installed.
//!
//! The library is loaded only when it is needed, so that Santool doesn't depend
//! on it. It has no network here either, and reads its languages from files.
use super::Shot;
use std::ffi::{CStr, CString, c_char, c_int, c_uchar, c_void};
use std::ops::Range;
use std::path::PathBuf;

/// The languages to look for, unless the preferences say otherwise.
pub const USUAL: &str = "eng+nep";

pub const MISSING: &str = "Reading text needs Tesseract. Install the package tesseract-langpack-eng on Fedora, or tesseract-ocr on Ubuntu and Debian. For Nepali, add tesseract-langpack-nep or tesseract-ocr-nep";

/// Larger pictures only take longer, and aren't read any better.
const MAX_PIXELS: usize = 20_000_000;

fn folder() -> Option<PathBuf> {
    let has = |p: &PathBuf| {
        let files = std::fs::read_dir(p).into_iter().flatten().flatten();
        files.map(|f| f.path()).any(|f| language(&f).is_some())
    };
    let own = std::env::var_os("TESSDATA_PREFIX").map(PathBuf::from);
    let usual = [
        "/usr/share/tesseract/tessdata",
        "/usr/share/tesseract-ocr/5/tessdata",
        "/usr/share/tessdata",
        "/usr/local/share/tessdata",
    ];
    own.into_iter().chain(usual.map(PathBuf::from)).find(has)
}

fn language(p: &std::path::Path) -> Option<String> {
    let name = p.file_name()?.to_str()?.strip_suffix(".traineddata")?;
    // These find the layout of a page and are no languages.
    (!["osd", "equ"].contains(&name)).then(|| name.into())
}

/// The languages that are installed, by the names of their files.
pub fn languages() -> Vec<String> {
    let files = folder().and_then(|f| std::fs::read_dir(f).ok());
    let mut all: Vec<_> = files
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| language(&f.path()))
        .collect();
    all.sort();
    all
}

/// What to call a language. Only the common ones have a name here.
pub fn name(code: &str) -> &str {
    const NAMES: [(&str, &str); 25] = [
        ("ara", "Arabic"),
        ("ben", "Bengali"),
        ("chi_sim", "Chinese, simplified"),
        ("chi_tra", "Chinese, traditional"),
        ("deu", "German"),
        ("eng", "English"),
        ("fra", "French"),
        ("guj", "Gujarati"),
        ("hin", "Hindi"),
        ("ita", "Italian"),
        ("jpn", "Japanese"),
        ("kor", "Korean"),
        ("mar", "Marathi"),
        ("nep", "Nepali"),
        ("nld", "Dutch"),
        ("pan", "Punjabi"),
        ("pol", "Polish"),
        ("por", "Portuguese"),
        ("rus", "Russian"),
        ("san", "Sanskrit"),
        ("spa", "Spanish"),
        ("tam", "Tamil"),
        ("tur", "Turkish"),
        ("urd", "Urdu"),
        ("vie", "Vietnamese"),
    ];
    NAMES.iter().find(|n| n.0 == code).map_or(code, |n| n.1)
}

type Handle = *mut c_void;

/// The few functions of Tesseract's C interface that are needed. They have been
/// the same since version 4.
struct Library {
    create: unsafe extern "C" fn() -> Handle,
    start: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    set: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    layout: unsafe extern "C" fn(Handle, c_int),
    picture: unsafe extern "C" fn(Handle, *const c_uchar, c_int, c_int, c_int, c_int),
    density: unsafe extern "C" fn(Handle, c_int),
    table: unsafe extern "C" fn(Handle, c_int) -> *mut c_char,
    free: unsafe extern "C" fn(*const c_char),
}

/// # Safety
/// `F` must be a pointer to a function of the type that the library has by this name.
unsafe fn find<F>(library: *mut c_void, name: &CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<*mut c_void>()) };
    // SAFETY: the name is a valid string, and the sizes are the same.
    unsafe {
        let f = libc::dlsym(library, name.as_ptr());
        (!f.is_null()).then(|| std::mem::transmute_copy(&f))
    }
}

impl Library {
    /// The error is why it can't be used, or None if it isn't there at all.
    fn load() -> Result<Self, Option<String>> {
        // Fedora puts the second number of the version in the name too.
        let more = (0..20).rev().map(|n| format!("libtesseract.so.5.{n}"));
        let mut why = None;
        for name in std::iter::once("libtesseract.so.5".to_string()).chain(more) {
            let Ok(c_name) = CString::new(name.as_str()) else {
                continue;
            };
            // SAFETY: the name is a valid string. The library stays loaded.
            let h = unsafe { libc::dlopen(c_name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            if !h.is_null() {
                return Self::find(h).ok_or(Some("it is a different version".into()));
            }
            // SAFETY: the message is a string that stays until the next call.
            let said = unsafe { libc::dlerror() };
            if !said.is_null() {
                let said = unsafe { CStr::from_ptr(said) }.to_string_lossy();
                // Its own name in front means that this file doesn't exist.
                if !said.starts_with(&format!("{name}: cannot open")) {
                    why = Some(said.into_owned());
                }
            }
        }
        Err(why)
    }

    fn find(handle: *mut c_void) -> Option<Self> {
        // SAFETY: the types above are those of Tesseract's capi.h.
        unsafe {
            Some(Library {
                create: find(handle, c"TessBaseAPICreate")?,
                start: find(handle, c"TessBaseAPIInit3")?,
                set: find(handle, c"TessBaseAPISetVariable")?,
                layout: find(handle, c"TessBaseAPISetPageSegMode")?,
                picture: find(handle, c"TessBaseAPISetImage")?,
                density: find(handle, c"TessBaseAPISetSourceResolution")?,
                table: find(handle, c"TessBaseAPIGetTsvText")?,
                free: find(handle, c"TessDeleteText")?,
            })
        }
    }
}

pub struct Reader {
    library: Library,
    handle: Handle,
}

impl Reader {
    /// Languages are joined with a plus. Those that aren't installed are left out.
    pub fn new(wanted: &str) -> Result<Self, String> {
        let installed = languages();
        let mut use_these: Vec<&str> = wanted
            .split('+')
            .filter(|w| installed.iter().any(|i| i == w))
            .collect();
        if use_these.is_empty() {
            use_these.extend(installed.iter().map(String::as_str).filter(|l| *l == "eng"));
        }
        let Some(folder) = folder().filter(|_| !use_these.is_empty()) else {
            return Err(MISSING.into());
        };
        let library = Library::load().map_err(|why| match why {
            Some(why) => format!("Tesseract is installed, but doesn't work with Santool: {why}"),
            None => MISSING.into(),
        })?;
        let text = |s: &str| CString::new(s).map_err(|e| e.to_string());
        let (folder, names) = (
            text(&folder.to_string_lossy())?,
            text(&use_these.join("+"))?,
        );
        // SAFETY: the handle is checked before use, and the strings outlive the call.
        let handle = unsafe { (library.create)() };
        if handle.is_null()
            || unsafe { (library.start)(handle, folder.as_ptr(), names.as_ptr()) } != 0
        {
            return Err("Tesseract couldn't load its languages".into());
        }
        // SAFETY: as above.
        unsafe { (library.set)(handle, c"debug_file".as_ptr(), c"/dev/null".as_ptr()) };
        Ok(Reader { library, handle })
    }

    /// `scale` is how many pixels the desktop uses for each of its units.
    pub fn read(&self, shot: &Shot, scale: f64) -> String {
        const PAGE: c_int = 3;
        const ONE_PIECE: c_int = 6;
        let (gray, times) = prepare(shot, scale);
        let density = (96.0 * scale * times as f64) as c_int;
        let mut best = self.lines(&gray, density, PAGE);
        // Looking for the parts of a page can lose a bracket at the start of a
        // line. Without that, columns would be mixed up.
        if !has_columns(&best) {
            let other = self.lines(&gray, density, ONE_PIECE);
            if score(&other) > score(&best) {
                best = other;
            }
        }
        // A line that is cut has its edge right there, give or take a pixel.
        let edge = ((ROOM + 1) * times) as i64;
        text(best, edge..gray.height() as i64 - edge)
    }

    fn lines(&self, gray: &image::GrayImage, density: c_int, layout: c_int) -> Vec<Line> {
        let (w, h) = (gray.width() as c_int, gray.height() as c_int);
        // SAFETY: the picture has w times h bytes, one for each pixel, and
        // Tesseract copies it. The table is a string that is freed after use.
        let table = unsafe {
            (self.library.layout)(self.handle, layout);
            (self.library.picture)(self.handle, gray.as_ptr(), w, h, 1, w);
            (self.library.density)(self.handle, density);
            let t = (self.library.table)(self.handle, 0);
            if t.is_null() {
                return Vec::new();
            }
            let copy = CStr::from_ptr(t).to_string_lossy().into_owned();
            (self.library.free)(t);
            copy
        };
        lines(&table)
    }
}

/// Whether parts of the text stand side by side.
fn has_columns(all: &[Line]) -> bool {
    let beside = |a: &Line, b: &Line| {
        let same_height = a.top < b.bottom && b.top < a.bottom;
        same_height && (a.right <= b.left || b.right <= a.left)
    };
    let pairs = |a: &Line| all.iter().any(|b| a.at[0] != b.at[0] && beside(a, b));
    all.iter().any(pairs)
}

/// More for every letter that Tesseract is sure of, less for one it guessed.
fn score(all: &[Line]) -> f64 {
    const GUESSED: f64 = 40.0;
    all.iter().map(|l| l.sure - GUESSED * l.letters).sum()
}

/// Tesseract doesn't like text right at the edge.
const ROOM: usize = 10;

/// Black on white, with some room around it, and as large as printed text would
/// be when scanned: that is what Tesseract has learned from.
fn prepare(shot: &Shot, scale: f64) -> (image::GrayImage, usize) {
    let light = |p: &[u8; 4]| {
        let [b, g, r, _] = p.map(u32::from);
        ((r * 299 + g * 587 + b * 114) / 1000) as u8
    };
    let mut gray: Vec<u8> = shot.data.as_chunks::<4>().0.iter().map(light).collect();
    let mut sorted = gray.clone();
    let middle = sorted.len() / 2;
    let mut back = match sorted.is_empty() {
        true => 255,
        false => *sorted.select_nth_unstable(middle).1,
    };
    if back < 128 {
        gray.iter_mut().for_each(|v| *v = 255 - *v);
        back = 255 - back;
    }
    let (w, h) = (shot.width + ROOM * 2, shot.height + ROOM * 2);
    let mut roomy = vec![back; w * h];
    for (n, row) in gray.chunks_exact(shot.width.max(1)).enumerate() {
        let at = (n + ROOM) * w + ROOM;
        roomy[at..at + row.len()].copy_from_slice(row);
    }
    let mut times = (3.0 / scale.max(0.5)).round().clamp(1.0, 4.0) as usize;
    while times > 1 && w * h * times * times > MAX_PIXELS {
        times -= 1;
    }
    let picture = image::GrayImage::from_raw(w as u32, h as u32, roomy).unwrap_or_default();
    let (w, h) = ((w * times) as u32, (h * times) as u32);
    let filter = image::imageops::FilterType::Lanczos3;
    (image::imageops::resize(&picture, w, h, filter), times)
}

/// A line of text, as Tesseract found it.
struct Line {
    /// The numbers of its block, paragraph and line.
    at: [i64; 3],
    left: i64,
    right: i64,
    top: i64,
    bottom: i64,
    text: String,
    /// How sure Tesseract is of each word, from 0 to 100, times its length.
    sure: f64,
    letters: f64,
}

impl Line {
    /// Whether the box went through this line and left nothing to read in it.
    /// Such a line touches the edge, and Tesseract makes up words for it. Lines
    /// that were read well score above 80.
    fn is_cut(&self, box_: &Range<i64>) -> bool {
        const UNSURE: f64 = 70.0;
        let edge = self.top <= box_.start || self.bottom >= box_.end;
        edge && self.sure < UNSURE * self.letters
    }
}

fn lines(table: &str) -> Vec<Line> {
    let mut all: Vec<Line> = Vec::new();
    for row in table.lines() {
        let c: Vec<&str> = row.splitn(12, '\t').collect();
        let number = |i: usize| c.get(i).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        let word = c.get(11).map_or("", |w| w.trim());
        if number(0) != 5 || word.is_empty() {
            continue;
        }
        let at = [number(2), number(3), number(4)];
        let (left, right) = (number(6), number(6) + number(8));
        let (top, bottom) = (number(7), number(7) + number(9));
        let letters = word.chars().count() as f64;
        let sure = c[10].parse().unwrap_or(0.0) * letters;
        match all.last_mut().filter(|l| l.at == at) {
            Some(l) => {
                l.left = l.left.min(left);
                l.right = l.right.max(right);
                l.top = l.top.min(top);
                l.bottom = l.bottom.max(bottom);
                l.text.push(' ');
                l.text.push_str(word);
                l.sure += sure;
                l.letters += letters;
            }
            None => all.push(Line {
                at,
                left,
                right,
                top,
                bottom,
                text: word.into(),
                sure,
                letters,
            }),
        }
    }
    all
}

/// Puts the lines together. Tesseract's own text has empty lines
/// wherever it suspects a new paragraph; here they are where there is a gap.
/// `inside` is where the box begins and ends in the picture, from the top.
fn text(mut all: Vec<Line>, inside: Range<i64>) -> String {
    // If there is nothing else, it may still be better than nothing.
    if !all.iter().all(|l| l.is_cut(&inside)) {
        all.retain(|l| !l.is_cut(&inside));
    }
    let mut out = String::new();
    let mut above: Option<&Line> = None;
    for l in &all {
        if let Some(a) = above {
            let height = (a.bottom - a.top).max(l.bottom - l.top);
            let gap = l.top - a.bottom;
            // Upwards is the next column.
            let far = gap * 5 > height * 6 || gap < -height;
            out.push_str(if far { "\n\n" } else { "\n" });
        }
        out.push_str(&l.text);
        above = Some(l);
    }
    tidy(&out)
}

fn tidy(s: &str) -> String {
    let lines: Vec<_> = s.lines().map(|l| straight(&visible(l))).collect();
    lines.join("\n")
}

/// Tesseract writes an invisible character after a final halanta, which would
/// keep the word from being found. Between letters it changes how they are drawn
/// and has to stay.
fn visible(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s.chars().peekable();
    while let Some(c) = rest.next() {
        let inside = rest.peek().is_some_and(|n| n.is_alphabetic());
        if c == '\u{200c}' && !inside {
            continue;
        }
        out.push(c);
    }
    out
}

/// Straight quotes, as in code, are now and then taken for curly ones. Those
/// come in pairs, so one that opens and is never closed was straight.
fn straight(s: &str) -> String {
    let count = |c: char| s.chars().filter(|x| *x == c).count();
    let mut out = s.to_string();
    if count('“') != count('”') {
        out = out.replace(['“', '”'], "\"");
    }
    // The closing one is an apostrophe too.
    if count('‘') > count('’') {
        out = out.replace('‘', "'");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One word for each line: its number, top, height and certainty.
    fn table(words: &[(i64, i64, i64, f64, &str)]) -> String {
        let row = |(n, top, height, sure, word): &(i64, i64, i64, f64, &str)| {
            format!("5\t1\t{n}\t1\t1\t1\t51\t{top}\t90\t{height}\t{sure}\t{word}\n")
        };
        words.iter().map(row).collect()
    }

    #[test]
    fn lines_and_gaps() {
        let t = table(&[
            (1, 53, 50, 96.0, "Hello"),
            (1, 53, 53, 96.1, "you"),
            (2, 140, 50, 96.0, "there"),
            (3, 320, 50, 96.0, "end"),
            (4, 40, 50, 96.0, "column"),
        ]);
        assert_eq!(
            text(lines(&t), 33..900),
            "Hello you\nthere\n\nend\n\ncolumn"
        );
        assert_eq!(text(lines(""), 0..1), "");
        assert_eq!(text(lines("nonsense\n5\n5\t\t\t"), 0..1), "");
    }

    #[test]
    fn columns() {
        let row =
            |block, left, top| format!("5\t1\t{block}\t1\t1\t1\t{left}\t{top}\t90\t40\t96\tword\n");
        assert!(has_columns(&lines(&(row(1, 50, 50) + &row(2, 300, 60)))));
        assert!(!has_columns(&lines(&(row(1, 50, 50) + &row(2, 300, 200)))));
        assert!(!has_columns(&lines(&row(1, 50, 50))));
    }

    #[test]
    fn lines_that_the_box_cuts() {
        let cut = (1, 30, 20, 30.0, "RRR");
        let whole = (2, 90, 40, 95.0, "whole");
        let faint = (3, 160, 40, 30.0, "faint");
        let last = (4, 230, 40, 92.0, "last");
        let t = table(&[cut, whole, faint, last]);
        assert_eq!(text(lines(&t), 33..267), "whole\nfaint\nlast");
        assert_eq!(text(lines(&table(&[cut])), 33..267), "RRR");
    }

    #[test]
    fn invisible_characters() {
        assert_eq!(tidy("छन्\u{200c}।"), "छन्।");
        assert_eq!(tidy("छन्\u{200c}"), "छन्");
        assert_eq!(tidy("श्रीमान्\u{200c}को"), "श्रीमान्\u{200c}को");
    }

    #[test]
    fn quotes() {
        assert_eq!(tidy("“count\":25}\n“a”"), "\"count\":25}\n“a”");
        assert_eq!(tidy("jq ‘.data[0]'"), "jq '.data[0]'");
        assert_eq!(tidy("It’s ‘so’ “good”"), "It’s ‘so’ “good”");
    }

    #[test]
    fn dark_and_tiny_pictures() {
        let shot = |v: u8, side: usize| Shot {
            width: side,
            height: side,
            data: [v, v, v, 255].repeat(side * side),
        };
        let (p, times) = prepare(&shot(20, 30), 1.0);
        assert_eq!((p.width(), times), (150, 3));
        assert!(p.pixels().all(|p| p.0[0] > 200));
        assert_eq!(prepare(&shot(255, 30), 2.0).1, 2);
        prepare(&shot(255, 0), 1.0);
        assert_eq!(prepare(&shot(255, 3000), 1.0).1, 1);
    }
}
