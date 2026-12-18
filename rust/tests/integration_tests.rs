//! Integration tests for the Hbook Rust workspace
//!
//! These tests verify the full pipeline: EPUB parsing -> Store -> Quote layout

use hbook_epub::EpubBook;
use hbook_store::{Store, StoreConfig, ReadingProgress, Mark, MarkType, MemoryStore};
use hbook_quote::{QuoteLayout, QuoteConfig, QuoteTheme, RenderedQuote};
use std::io::Write;
use tempfile::tempdir;
use zip::write::FileOptions;
use zip::ZipWriter;

/// Create a test EPUB file with the given chapters
fn create_test_epub(
    dir: &std::path::Path,
    title: &str,
    author: &str,
    chapters: &[(&str, &str)], // (title, content)
) -> std::path::PathBuf {
    let epub_path = dir.join("test.epub");
    let file = std::fs::File::create(&epub_path).unwrap();
    let mut zip = ZipWriter::new(file);

    // mimetype (must be first, uncompressed)
    zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))
        .unwrap();
    zip.write_all(b"application/epub+zip").unwrap();

    // META-INF/container.xml
    zip.start_file("META-INF/container.xml", FileOptions::default()).unwrap();
    zip.write_all(
        br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
    )
    .unwrap();

    // OEBPS/content.opf
    zip.start_file("OEBPS/content.opf", FileOptions::default()).unwrap();
    let mut opf_content = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>"#,
    );
    opf_content.push_str(title);
    opf_content.push_str("</dc:title>\n    <dc:creator>");
    opf_content.push_str(author);
    opf_content.push_str("</dc:creator>\n    <dc:identifier id=\"bookid\">urn:uuid:test123</dc:identifier>\n    <dc:language>en</dc:language>\n  </metadata>\n  <manifest>\n");

    for (i, _) in chapters.iter().enumerate() {
        opf_content.push_str(&format!(
            "    <item id=\"ch{}\" href=\"ch{}.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            i + 1,
            i + 1
        ));
    }

    opf_content.push_str("  </manifest>\n  <spine>\n");
    for i in 0..chapters.len() {
        opf_content.push_str(&format!("    <itemref idref=\"ch{}\"/>\n", i + 1));
    }
    opf_content.push_str("  </spine>\n</package>");

    zip.write_all(opf_content.as_bytes()).unwrap();

    // Chapter files
    for (i, (ch_title, content)) in chapters.iter().enumerate() {
        zip.start_file(&format!("OEBPS/ch{}.xhtml", i + 1), FileOptions::default()).unwrap();
        let chapter_html = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>{}</title></head>
<body><h1>{}</h1><p>{}</p></body>
</html>"#,
            ch_title, ch_title, content
        );
        zip.write_all(chapter_html.as_bytes()).unwrap();
    }

    zip.finish().unwrap();
    epub_path
}

#[test]
fn test_full_epub_pipeline() {
    let dir = tempdir().unwrap();
    let epub_path = create_test_epub(
        dir.path(),
        "Test Book",
        "Test Author",
        &[
            ("Chapter One", "This is the content of the first chapter. It has some text."),
            ("Chapter Two", "Second chapter content goes here. More text for testing."),
            ("Chapter Three", "Third and final chapter. The end."),
        ],
    );

    // Parse EPUB
    let book = EpubBook::open(&epub_path).unwrap();
    assert_eq!(book.title, "Test Book");
    assert_eq!(book.author, "Test Author");
    assert_eq!(book.chapters.len(), 3);
    assert_eq!(book.chapters[0].title, "Chapter One");
    assert_eq!(book.chapters[1].title, "Chapter Two");
    assert_eq!(book.chapters[2].title, "Chapter Three");

    // Verify HTML content
    assert!(book.chapters[0].html.contains("This is the content"));
    assert!(book.chapters[1].html.contains("Second chapter"));
    assert!(book.chapters[2].html.contains("Third and final"));
}

#[test]
fn test_store_pipeline() {
    let store = Store::new(MemoryStore::new());

    // Save progress
    let book_key = "test_book:Test Author";
    store.save_progress(book_key, ReadingProgress { chapter: 2, scroll_y: 150 }).unwrap();

    // Load progress
    let progress = store.get_progress(book_key);
    assert_eq!(progress.chapter, 2);
    assert_eq!(progress.scroll_y, 150);

    // Save marks
    store.save_mark(book_key, Mark::new(MarkType::Highlight, "Important text".to_string(), None)).unwrap();
    store.save_mark(book_key, Mark::new(MarkType::Note, "Noted text".to_string(), Some("My note".to_string()))).unwrap();
    store.save_mark(book_key, Mark::new(MarkType::Quote, "Quote text".to_string(), None)).unwrap();

    // Load marks
    let marks = store.get_marks(book_key);
    assert_eq!(marks.len(), 3);
    assert_eq!(marks[0].type_, MarkType::Highlight);
    assert_eq!(marks[1].type_, MarkType::Note);
    assert_eq!(marks[1].note, Some("My note".to_string()));
    assert_eq!(marks[2].type_, MarkType::Quote);

    // Clear and verify
    store.clear_book(book_key).unwrap();
    assert_eq!(store.get_progress(book_key).chapter, 0);
    assert!(store.get_marks(book_key).is_empty());
}

#[test]
fn test_quote_layout_pipeline() {
    // Test with each theme
    for theme in [
        QuoteTheme::Ivory,
        QuoteTheme::White,
        QuoteTheme::Night,
        QuoteTheme::Moss,
        QuoteTheme::Rose,
        QuoteTheme::Petrol,
    ] {
        let mut layout = QuoteLayout::new(theme.to_config());
        let lines = layout.wrap_text("This is a test quote that should wrap across multiple lines on the quote card.").unwrap();

        assert!(!lines.is_empty());
        assert!(lines.len() <= layout.config.max_lines);

        let render = layout.to_render_data();
        assert_eq!(render.width, 1080);
        assert_eq!(render.height, 1080);
        assert_eq!(render.lines.len(), lines.len());

        // Verify line positions
        for (i, line) in render.lines.iter().enumerate() {
            assert_eq!(line.x, layout.text_x());
            assert_eq!(line.y, layout.line_y(i));
            assert_eq!(line.color, layout.config.text_style.color);
        }
    }
}

#[test]
fn test_epub_with_special_characters() {
    let dir = tempdir().unwrap();
    let epub_path = create_test_epub(
        dir.path(),
        "Book with Unicode: 中文 日本語 한국어",
        "Author: François Müller",
        &[
            ("Chapter 1: café", "Text with accents: naïve, résumé, piñata"),
            ("Chapter 2: emoji 📚", "Mixed: English + 中文 + emoji 🎉"),
        ],
    );

    let book = EpubBook::open(&epub_path).unwrap();
    assert_eq!(book.title, "Book with Unicode: 中文 日本語 한국어");
    assert_eq!(book.author, "Author: François Müller");
    assert!(book.chapters[0].html.contains("café"));
    assert!(book.chapters[1].html.contains("📚"));
}

#[test]
fn test_epub_path_traversal_protection() {
    let dir = tempdir().unwrap();
    let epub_path = dir.path().join("malicious.epub");

    // Create EPUB with path traversal attempt
    let file = std::fs::File::create(&epub_path).unwrap();
    let mut zip = ZipWriter::new(file);

    zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))
        .unwrap();
    zip.write_all(b"application/epub+zip").unwrap();

    // Try to escape with ../
    zip.start_file("../escape.txt", FileOptions::default()).unwrap();
    zip.write_all(b"malicious").unwrap();

    zip.finish().unwrap();

    let result = EpubBook::open(&epub_path);
    assert!(matches!(result, Err(hbook_epub::EpubError::PathTraversal(_))));
}

#[test]
fn test_empty_epub_error() {
    let dir = tempdir().unwrap();
    let epub_path = dir.path().join("empty.epub");

    let file = std::fs::File::create(&epub_path).unwrap();
    let mut zip = ZipWriter::new(file);

    zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))
        .unwrap();
    zip.write_all(b"application/epub+zip").unwrap();

    zip.finish().unwrap();

    let result = EpubBook::open(&epub_path);
    assert!(matches!(result, Err(hbook_epub::EpubError::InvalidStructure(_))));
}

#[test]
fn test_quote_truncation() {
    let mut layout = QuoteLayout::new(QuoteConfig {
        max_chars_per_line: 20,
        max_lines: 2,
        ..Default::default()
    });

    let long_text = "This is a very long quote that will definitely be truncated because it has too many words to fit in just two lines with twenty characters each";
    let lines = layout.wrap_text(long_text).unwrap();

    assert_eq!(lines.len(), 2);
    assert!(layout.truncated);
}

#[test]
fn test_quote_theme_colors() {
    let themes_and_colors = [
        (QuoteTheme::Ivory, 0xFFF6F1E5, 0xFF302D28),
        (QuoteTheme::White, 0xFFFFFFFF, 0xFF252525),
        (QuoteTheme::Night, 0xFF191B1D, 0xFFE4E0D8),
        (QuoteTheme::Moss, 0xFFE8EBDD, 0xFF30382D),
        (QuoteTheme::Rose, 0xFFF2E5E4, 0xFF392F31),
        (QuoteTheme::Petrol, 0xFFE2ECEB, 0xFF263A3A),
    ];

    for (theme, expected_bg, expected_fg) in themes_and_colors {
        let config = theme.to_config();
        assert_eq!(config.background_color, expected_bg);
        assert_eq!(config.text_style.color, expected_fg);
    }
}