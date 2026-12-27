//! Reads the text in a picture file the way `santool extract` does with the
//! screen: `cargo run --example read -- PICTURE [LANGUAGES] [X,Y,WIDTH,HEIGHT]`
use santool::screen::{Shot, reader};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let picture = image::open(&args[0]).expect("a picture");
    let part = args.get(2).map(|p| {
        let n: Vec<u32> = p.split(',').map(|n| n.parse().expect("a number")).collect();
        picture.crop_imm(n[0], n[1], n[2], n[3])
    });
    let languages = args.get(1).map_or(reader::USUAL, String::as_str);
    let reader = reader::Reader::new(languages).expect("Tesseract");
    println!("{}", reader.read(&Shot::from(part.unwrap_or(picture)), 1.0));
}
