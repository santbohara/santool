//! Reads a picture of text. Needs Tesseract with English and Nepali, and does
//! nothing without them.
use santool::screen::{Shot, reader};

fn read(part: [u32; 4]) -> Option<String> {
    let installed = reader::languages();
    if !["eng", "nep"]
        .iter()
        .all(|l| installed.iter().any(|i| i == l))
    {
        assert!(std::env::var_os("SANTOOL_NEEDS_TESSERACT").is_none());
        eprintln!("Tesseract isn't installed with both languages, so this wasn't tested");
        return None;
    }
    let picture = image::load_from_memory(include_bytes!("data/screen.png")).unwrap();
    let [x, y, w, h] = part;
    let reader = reader::Reader::new("eng+nep").unwrap();
    Some(reader.read(&Shot::from(picture.crop_imm(x, y, w, h)), 1.0))
}

const LINES: [&str; 5] = [
    "कृपया आफ्नो password परिवर्तन गर्नुहोस्।",
    "The word नमस्ते means hello in English.",
    "रकम Rs. 5,000 बैंक खातामा जम्मा भयो।",
    "Send the PDF to हाम्रो कार्यालय before Friday.",
    "{\"name\":\"Santool\", \"offline\" :true, \"count\":25}",
];

/// Spaces around signs differ between versions of Tesseract.
fn plain(s: &str) -> String {
    let lines = s.lines().filter(|l| !l.is_empty());
    let lines: Vec<_> = lines.map(|l| l.replace(' ', "")).collect();
    lines.join("\n")
}

#[test]
fn english_nepali_and_code() {
    if let Some(got) = read([0, 0, 500, 190]) {
        assert_eq!(plain(&got), plain(&LINES.join("\n")));
    }
}

/// The box goes through the first line.
#[test]
fn leaves_out_what_is_cut() {
    if let Some(got) = read([0, 16, 500, 104]) {
        assert_eq!(plain(&got), plain(&LINES[1..4].join("\n")));
    }
}
