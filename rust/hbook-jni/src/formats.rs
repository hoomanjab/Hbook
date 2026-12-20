//! Format dispatch for reflowable ebook files.
//!
//! `hbook-formats` parses non-EPUB containers into a generic [`ParsedBook`],
//! which is converted into the [`EpubBook`] model consumed by the Android UI.
//! All functions here are safe Rust and callable from the JNI wrappers in
//! `lib.rs` or from host tests.

use std::fs;
use std::path::Path;

use hbook_epub::{path_to_file_url, EpubBook, EpubChapter};
use hbook_formats::{
    detect_format, open_comic_zip, open_fb2, open_fbz, open_mobi, open_text, Format, ParsedBook,
};

/// Open any supported reflowable ebook file, extracting resources into
/// `extract_dir` when the format needs unpacked assets.
///
/// PDF is detected but rejected here because Android renders it through the
/// platform `PdfRenderer` instead of the WebView reader.
pub fn open_book_in(path: &Path, extract_dir: &Path) -> Result<EpubBook, String> {
    fs::create_dir_all(extract_dir).map_err(|error| {
        format!(
            "Could not create extraction directory {}: {}",
            extract_dir.display(),
            error
        )
    })?;

    let format = detect_format(path);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    log::info!("Opening {} as {:?}", name, format);

    match format {
        Format::Epub => EpubBook::open_in(path, extract_dir).map_err(|error| error.to_string()),
        Format::Mobi => open_mobi(path, extract_dir)
            .map_err(|error| error.to_string())
            .and_then(from_parsed),
        Format::Fb2 => open_fb2(path, extract_dir)
            .map_err(|error| error.to_string())
            .and_then(from_parsed),
        Format::Fbz => open_fbz(path, extract_dir)
            .map_err(|error| error.to_string())
            .and_then(from_parsed),
        Format::PlainText => open_text(path, extract_dir)
            .map_err(|error| error.to_string())
            .and_then(from_parsed),
        Format::ComicZip => open_comic_zip(path, extract_dir)
            .map_err(|error| error.to_string())
            .and_then(from_parsed),
        Format::Pdf => Err("PDF files are rendered by the platform PDF viewer".to_string()),
        Format::Unknown => Err(format!(
            "Unsupported ebook format for {}. Supported: EPUB, MOBI, AZW, AZW3, PRC, FB2, FBZ, TXT, MD, CBZ, PDF.",
            name
        )),
    }
}

/// Convert a generic [`ParsedBook`] into the [`EpubBook`] model exposed over JNI.
fn from_parsed(parsed: ParsedBook) -> Result<EpubBook, String> {
    if parsed.chapters.is_empty() {
        return Err("This book has no readable chapters".to_string());
    }
    let chapters = parsed
        .chapters
        .into_iter()
        .map(|chapter| EpubChapter {
            id: chapter.id,
            href: chapter.href,
            title: chapter.title,
            html: chapter.html,
            base_url: path_to_file_url(&chapter.base_dir),
        })
        .collect();
    Ok(EpubBook::from_chapters(
        parsed.title,
        parsed.author,
        chapters,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;
    use zip::write::FileOptions;
    use zip::ZipWriter;

    #[test]
    fn opens_epub_through_dispatch() {
        let dir = TempDir::new().unwrap();
        let book_path = dir.path().join("sample.epub");
        {
            let file = fs::File::create(&book_path).unwrap();
            let mut zip = ZipWriter::new(file);
            let stored = FileOptions::default().compression_method(zip::CompressionMethod::Stored);
            zip.start_file("mimetype", stored).unwrap();
            zip.write_all(b"application/epub+zip").unwrap();
            zip.start_file("META-INF/container.xml", FileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
            )
            .unwrap();
            zip.start_file("OEBPS/content.opf", FileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Dispatch Test</dc:title>
    <dc:creator>Grace Hopper</dc:creator>
    <dc:identifier id="bookid">urn:uuid:dispatch-test</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"#,
            )
            .unwrap();
            zip.start_file("OEBPS/ch1.xhtml", FileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter</title></head>
<body><h1>Opening</h1><p>EPUB dispatch works.</p></body>
</html>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let extract = dir.path().join("extract");
        let book = open_book_in(&book_path, &extract).unwrap();
        assert_eq!(book.title, "Dispatch Test");
        assert_eq!(book.author, "Grace Hopper");
        assert_eq!(book.chapters.len(), 1);
        assert!(book.chapters[0].html.contains("EPUB dispatch works"));
        assert!(book.chapters[0].base_url.starts_with("file:///"));
    }

    #[test]
    fn opens_plain_text_book() {
        let dir = TempDir::new().unwrap();
        let book_path = dir.path().join("notes.txt");
        fs::write(&book_path, "Hello Hbook\n\nSecond paragraph.").unwrap();
        let extract = dir.path().join("extract");
        let book = open_book_in(&book_path, &extract).unwrap();
        assert_eq!(book.chapters.len(), 1);
        assert!(book.chapters[0].html.contains("Second paragraph"));
        assert!(book.chapters[0].base_url.starts_with("file:///"));
    }

    #[test]
    fn opens_fb2_book() {
        let dir = TempDir::new().unwrap();
        let book_path = dir.path().join("story.fb2");
        let fb2 = r#"<?xml version="1.0" encoding="utf-8"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0">
  <description>
    <title-info>
      <book-title>FB2 Test</book-title>
      <author><first-name>Ada</first-name><last-name>Lovelace</last-name></author>
    </title-info>
  </description>
  <body>
    <section><title><p>Chapter One</p></title><p>Once upon a time.</p></section>
  </body>
</FictionBook>"#;
        fs::write(&book_path, fb2).unwrap();
        let extract = dir.path().join("extract");
        let book = open_book_in(&book_path, &extract).unwrap();
        assert_eq!(book.title, "FB2 Test");
        assert!(book.author.contains("Ada"));
        assert!(!book.chapters.is_empty());
        assert!(book.chapters[0].html.contains("Once upon a time"));
    }

    #[test]
    fn opens_comic_zip() {
        let dir = TempDir::new().unwrap();
        let book_path = dir.path().join("comic.cbz");
        {
            let file = fs::File::create(&book_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::FileOptions::default();
            zip.start_file("001.png", options).unwrap();
            // Minimal valid PNG header bytes (content is not decoded in test).
            zip.write_all(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0])
                .unwrap();
            zip.start_file("002.png", options).unwrap();
            zip.write_all(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0])
                .unwrap();
            zip.finish().unwrap();
        }
        let extract = dir.path().join("extract");
        let book = open_book_in(&book_path, &extract).unwrap();
        assert_eq!(book.chapters.len(), 1);
        assert!(book.chapters[0].html.contains("comic-page-0001.png"));
        assert!(book.chapters[0].html.contains("comic-page-0002.png"));
    }

    #[test]
    fn rejects_pdf_and_unknown() {
        let dir = TempDir::new().unwrap();
        let pdf = dir.path().join("doc.pdf");
        fs::write(&pdf, b"%PDF-1.7\n").unwrap();
        let error = open_book_in(&pdf, &dir.path().join("extract-pdf")).unwrap_err();
        assert!(error.contains("PDF"));

        let unknown = dir.path().join("blob.xyz");
        fs::write(&unknown, b"\x00\x01\x02\x03").unwrap();
        let error = open_book_in(&unknown, &dir.path().join("extract-unknown")).unwrap_err();
        assert!(error.contains("Unsupported"));
    }
}
