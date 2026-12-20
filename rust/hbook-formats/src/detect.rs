//! Ebook format detection: magic bytes first, file extension as fallback.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use encoding_rs::{UTF_16BE, UTF_16LE};
use zip::ZipArchive;

use crate::Format;

const MAGIC_PROBE_BYTES: usize = 8192;
const EPUB_MIMETYPE: &[u8] = b"application/epub+zip";

/// Detect an ebook format from file contents, falling back to the extension.
pub(crate) fn detect_format(path: &Path) -> Format {
    if let Some(format) = detect_magic(path) {
        return format;
    }
    detect_extension(path)
}

/// Inspect magic bytes at the start of the file.
fn detect_magic(path: &Path) -> Option<Format> {
    let mut probe = [0u8; MAGIC_PROBE_BYTES];
    let read_len = {
        let mut file = File::open(path).ok()?;
        let mut total = 0usize;
        loop {
            match file.read(&mut probe[total..]) {
                Ok(0) => break,
                Ok(n) => {
                    total += n;
                    if total >= probe.len() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        total
    };
    let probe = &probe[..read_len];
    if probe.is_empty() {
        return None;
    }

    // PalmDB containers (MOBI / AZW / PRC / PalmDOC).
    if probe.len() >= 68
        && (&probe[60..68] == b"BOOKMOBI" || &probe[60..68] == b"TEXtREAd")
    {
        return Some(Format::Mobi);
    }

    if probe.starts_with(b"%PDF-") {
        return Some(Format::Pdf);
    }

    if looks_like_fb2(probe) {
        return Some(Format::Fb2);
    }

    if looks_like_zip(probe) {
        if let Some(format) = detect_zip_container(path) {
            return Some(format);
        }
    }

    None
}

/// Check for the ZIP local file, empty archive, or spanned markers.
fn looks_like_zip(probe: &[u8]) -> bool {
    probe.starts_with(b"PK\x03\x04")
        || probe.starts_with(b"PK\x05\x06")
        || probe.starts_with(b"PK\x07\x08")
}

/// Open a ZIP file and classify its contents as EPUB, FBZ or comic archive.
fn detect_zip_container(path: &Path) -> Option<Format> {
    let file = File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;

    let mut has_epub_container = false;
    let mut has_epub_mimetype = false;
    let mut has_fb2 = false;
    let mut has_image = false;

    for index in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        let name = entry.name().replace('\\', "/").to_ascii_lowercase();
        if name.ends_with('/') {
            continue;
        }
        if name == "meta-inf/container.xml" {
            has_epub_container = true;
            continue;
        }
        if name == "mimetype" {
            let mut buf = [0u8; 64];
            let mut total = 0usize;
            while total < buf.len() {
                match entry.read(&mut buf[total..]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => total += n,
                }
            }
            if buf[..total].trim_ascii_start().starts_with(EPUB_MIMETYPE) {
                has_epub_mimetype = true;
            }
            continue;
        }
        if name.ends_with(".fb2") {
            has_fb2 = true;
        } else if is_comic_image_name(&name) {
            has_image = true;
        }
    }

    if has_epub_container || has_epub_mimetype {
        Some(Format::Epub)
    } else if has_fb2 {
        Some(Format::Fbz)
    } else if has_image {
        Some(Format::ComicZip)
    } else {
        None
    }
}

/// Lowercase extension check for comic page images.
pub(crate) fn is_comic_image_name(name: &str) -> bool {
    matches!(
        Path::new(name).extension().and_then(|ext| ext.to_str()),
        Some(ext)
            if ext.eq_ignore_ascii_case("jpg")
                || ext.eq_ignore_ascii_case("jpeg")
                || ext.eq_ignore_ascii_case("png")
                || ext.eq_ignore_ascii_case("gif")
                || ext.eq_ignore_ascii_case("webp")
                || ext.eq_ignore_ascii_case("bmp")
                || ext.eq_ignore_ascii_case("tif")
                || ext.eq_ignore_ascii_case("tiff")
                || ext.eq_ignore_ascii_case("avif")
    )
}

/// Heuristic XML sniff for FictionBook documents.
fn looks_like_fb2(probe: &[u8]) -> bool {
    let decoded = if probe.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&probe[3..]).into_owned()
    } else if probe.starts_with(&[0xFF, 0xFE]) {
        let (text, _, _) = UTF_16LE.decode(&probe[2..]);
        text.into_owned()
    } else if probe.starts_with(&[0xFE, 0xFF]) {
        let (text, _, _) = UTF_16BE.decode(&probe[2..]);
        text.into_owned()
    } else {
        String::from_utf8_lossy(probe).into_owned()
    };
    let trimmed = decoded.trim_start_matches('\u{feff}').trim_start();
    if !trimmed.starts_with('<') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("<fictionbook") || lower.contains(":fictionbook")
}

/// Extension-based fallback.
fn detect_extension(path: &Path) -> Format {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "epub" => Format::Epub,
        "fb2" => Format::Fb2,
        "fbz" => Format::Fbz,
        "cbz" => Format::ComicZip,
        "txt" | "text" | "md" | "markdown" => Format::PlainText,
        "mobi" | "azw" | "azw3" | "prc" | "palmbook" => Format::Mobi,
        "pdf" => Format::Pdf,
        _ => Format::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;
    use tempfile::TempDir;
    use zip::write::FileOptions;
    use zip::ZipWriter;

    fn write_file(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn write_zip(dir: &TempDir, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = dir.path().join(name);
        let file = File::create(&path).unwrap();
        let mut zip = ZipWriter::new(file);
        for (entry_name, bytes) in entries {
            zip.start_file(*entry_name, FileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn detects_plain_text_by_extension() {
        let dir = TempDir::new().unwrap();
        let path = write_file(&dir, "book.txt", b"hello");
        assert_eq!(detect_format(&path), Format::PlainText);
        let path = write_file(&dir, "book.md", b"# heading");
        assert_eq!(detect_format(&path), Format::PlainText);
    }

    #[test]
    fn detects_magic_before_extension() {
        let dir = TempDir::new().unwrap();
        let pdf = write_file(&dir, "actually.txt", b"%PDF-1.7\n");
        assert_eq!(detect_format(&pdf), Format::Pdf);

        let fb2 = write_file(
            &dir,
            "book.bin",
            br#"<?xml version="1.0"?><FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"></FictionBook>"#,
        );
        assert_eq!(detect_format(&fb2), Format::Fb2);

        let mut palm = vec![0u8; 128];
        palm[60..68].copy_from_slice(b"BOOKMOBI");
        let mobi = write_file(&dir, "book.dat", &palm);
        assert_eq!(detect_format(&mobi), Format::Mobi);

        let mut textread = vec![0u8; 128];
        textread[60..68].copy_from_slice(b"TEXtREAd");
        let palm = write_file(&dir, "notes.dat", &textread);
        assert_eq!(detect_format(&palm), Format::Mobi);
    }

    #[test]
    fn detects_mobi_extension_fallback() {
        let dir = TempDir::new().unwrap();
        for name in ["a.mobi", "b.azw", "c.azw3", "d.prc", "e.palmbook"] {
            let path = write_file(&dir, name, b"not really a mobi");
            assert_eq!(detect_format(&path), Format::Mobi, "{name}");
        }
        let unknown = write_file(&dir, "file.xyz", b"data");
        assert_eq!(detect_format(&unknown), Format::Unknown);
    }

    #[test]
    fn detects_zip_containers_by_entries() {
        let dir = TempDir::new().unwrap();

        let epub = write_zip(
            &dir,
            "book.bin",
            &[
                ("mimetype", b"application/epub+zip"),
                ("META-INF/container.xml", b"<container/>"),
            ],
        );
        assert_eq!(detect_format(&epub), Format::Epub);

        let fbz = write_zip(&dir, "book.zip", &[("content/book.fb2", b"<FictionBook/>")]);
        assert_eq!(detect_format(&fbz), Format::Fbz);

        let cbz = write_zip(
            &dir,
            "comic.zip",
            &[("001.jpg", b"jpeg"), ("002.PNG", b"png")],
        );
        assert_eq!(detect_format(&cbz), Format::ComicZip);
    }

    #[test]
    fn detects_utf16_fb2() {
        let dir = TempDir::new().unwrap();
        let xml = "<?xml version=\"1.0\"?><FictionBook></FictionBook>";
        let mut bytes = vec![0xFF, 0xFE];
        for unit in xml.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let path = write_file(&dir, "book.dat", &bytes);
        assert_eq!(detect_format(&path), Format::Fb2);
    }
}
