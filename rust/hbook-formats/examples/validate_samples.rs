use std::fs;
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: validate_samples <book> <outdir>");
        std::process::exit(2);
    }
    let book_path = Path::new(&args[1]);
    let out = Path::new(&args[2]);
    let book = hbook_formats::open_mobi(book_path, out).expect("open_mobi failed");
    println!("title: {:?}", book.title);
    println!("author: {:?}", book.author);
    println!("chapters: {}", book.chapters.len());
    let mut images = 0usize;
    let mut flows_css = 0usize;
    let mut flows_svg = 0usize;
    let mut recindex_left = 0usize;
    let mut kindle_left = 0usize;
    for ch in &book.chapters {
        if ch.html.contains("recindex") {
            recindex_left += 1;
        }
        if ch.html.contains("kindle:") {
            kindle_left += 1;
        }
    }
    for entry in fs::read_dir(out).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("mobi-image-") {
            images += 1;
        } else if name.starts_with("flow-") && name.ends_with(".css") {
            flows_css += 1;
        } else if name.starts_with("flow-") && name.ends_with(".svg") {
            flows_svg += 1;
        }
    }
    println!("images: {images}");
    println!("css flows: {flows_css}, svg flows: {flows_svg}");
    println!("chapters containing recindex: {recindex_left}");
    println!("chapters containing kindle: {kindle_left}");
    if let Some(first) = book.chapters.first() {
        println!("first href: {} len: {}", first.href, first.html.len());
    }
    if let Some(last) = book.chapters.last() {
        println!("last href: {}", last.href);
    }
}
