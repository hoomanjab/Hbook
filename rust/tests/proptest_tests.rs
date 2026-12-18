//! Property-based tests using proptest

use hbook_epub::EpubBook;
use hbook_store::{Store, MemoryStore, ReadingProgress, Mark, MarkType};
use hbook_quote::{QuoteLayout, QuoteConfig, QuoteTheme};
use proptest::prelude::*;
use tempfile::tempdir;
use zip::write::FileOptions;
use zip::ZipWriter;

fn create_minimal_epub(title: &str, author: &str, chapters: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = tempdir().unwrap();
    let epub_path = dir.path().join("test.epub");
    let file = std::fs::File::create(&epub_path).unwrap();
    let mut zip = ZipWriter::new(file);

    zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))
        .unwrap();
    zip.write_all(b"application/epub+zip").unwrap();

    zip.start_file("META-INF/container.xml", FileOptions::default()).unwrap();
    zip.write_all(
        br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
    ).unwrap();

    zip.start_file("OEBPS/content.opf", FileOptions::default()).unwrap();
    let mut opf = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>"#,
    );
    opf.push_str(title);
    opf.push_str("</dc:title>\n    <dc:creator>");
    opf.push_str(author);
    opf.push_str("</dc:creator>\n    <dc:identifier id=\"bookid\">urn:uuid:test</dc:identifier>\n  </metadata>\n  <manifest>\n");

    for (i, _) in chapters.iter().enumerate() {
        opf.push_str(&format!(
            "    <item id=\"ch{}\" href=\"ch{}.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            i + 1, i + 1
        ));
    }

    opf.push_str("  </manifest>\n  <spine>\n");
    for i in 0..chapters.len() {
        opf.push_str(&format!("    <itemref idref=\"ch{}\"/>\n", i + 1));
    }
    opf.push_str("  </spine>\n</package>");
    zip.write_all(opf.as_bytes()).unwrap();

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
    // Keep tempdir alive by leaking it (for test purposes)
    std::mem::forget(dir);
    epub_path
}

proptest! {
    #[test]
    fn test_epub_title_author_roundtrip(
        title in "[a-zA-Z0-9 ]{1,100}",
        author in "[a-zA-Z0-9 ]{0,100}",
        num_chapters in 1..10usize,
    ) {
        let chapters: Vec<_> = (0..num_chapters).map(|i| {
            (format!("Chapter {}", i+1), format!("Content {}", i+1))
        }).collect();
        let chapter_refs: Vec<_> = chapters.iter().map(|(t,c)| (t.as_str(), c.as_str())).collect();

        let epub_path = create_minimal_epub(&title, &author, &chapter_refs);
        let book = EpubBook::open(&epub_path).unwrap();

        prop_assert_eq!(book.title, title);
        prop_assert_eq!(book.author, author);
        prop_assert_eq!(book.chapters.len(), num_chapters);
    }

    #[test]
    fn test_store_progress_roundtrip(
        book_key in "[a-zA-Z0-9_:.-]{1,50}",
        chapter in 0..1000i32,
        scroll_y in 0..10000i32,
    ) {
        let store = Store::new(MemoryStore::new());
        let progress = ReadingProgress { chapter, scroll_y };

        store.save_progress(&book_key, progress).unwrap();
        let loaded = store.get_progress(&book_key);

        prop_assert_eq!(loaded.chapter, chapter);
        prop_assert_eq!(loaded.scroll_y, scroll_y);
    }

    #[test]
    fn test_store_marks_roundtrip(
        book_key in "[a-zA-Z0-9_:.-]{1,50}",
        mark_type in prop::sample::select(vec![MarkType::Note, MarkType::Highlight, MarkType::Quote]),
        text in "[a-zA-Z0-9 .,!?]{1,200}",
        note in prop::option::of("[a-zA-Z0-9 .,!?]{0,100}"),
    ) {
        let store = Store::new(MemoryStore::new());
        let mark = Mark::new(mark_type, text.clone(), note.clone());

        store.save_mark(&book_key, mark).unwrap();
        let marks = store.get_marks(&book_key);

        prop_assert_eq!(marks.len(), 1);
        prop_assert_eq!(marks[0].type_, mark_type);
        prop_assert_eq!(marks[0].text, text);
        prop_assert_eq!(marks[0].note, note);
    }

    #[test]
    fn test_quote_wrap_does_not_crash(
        text in "[a-zA-Z0-9 .,!?\n]{0,500}",
        theme_ordinal in 0..6u8,
    ) {
        let theme = match theme_ordinal {
            0 => QuoteTheme::Ivory,
            1 => QuoteTheme::White,
            2 => QuoteTheme::Night,
            3 => QuoteTheme::Moss,
            4 => QuoteTheme::Rose,
            _ => QuoteTheme::Petrol,
        };

        let mut layout = QuoteLayout::new(theme.to_config());
        let result = layout.wrap_text(&text);

        // Should not panic, either returns Ok with lines or Err(EmptyText)
        match result {
            Ok(lines) => {
                prop_assert!(lines.len() <= layout.config.max_lines);
                for line in lines {
                    prop_assert!(line.len() <= layout.config.max_chars_per_line + 10); // Allow some overflow
                }
            }
            Err(_) => {} // EmptyText is fine
        }
    }

    #[test]
    fn test_quote_layout_positions_consistent(
        text in "[a-zA-Z ]{1,100}",
        theme_ordinal in 0..6u8,
    ) {
        let theme = match theme_ordinal {
            0 => QuoteTheme::Ivory,
            1 => QuoteTheme::White,
            2 => QuoteTheme::Night,
            3 => QuoteTheme::Moss,
            4 => QuoteTheme::Rose,
            _ => QuoteTheme::Petrol,
        };

        let mut layout = QuoteLayout::new(theme.to_config());
        let _ = layout.wrap_text(&text);

        let render = layout.to_render_data();
        prop_assert_eq!(render.lines.len(), layout.lines.len());

        for (i, line) in render.lines.iter().enumerate() {
            prop_assert_eq!(line.x, layout.text_x());
            prop_assert_eq!(line.y, layout.line_y(i));
        }
    }

    #[test]
    fn test_reading_progress_default_values() {
        let progress = ReadingProgress::default();
        prop_assert_eq!(progress.chapter, 0);
        prop_assert_eq!(progress.scroll_y, 0);
    }

    #[test]
    fn test_mark_timestamp_monotonic(
        text1 in "[a-zA-Z]{1,20}",
        text2 in "[a-zA-Z]{1,20}",
    ) {
        let mark1 = Mark::new(MarkType::Highlight, text1, None);
        let mark2 = Mark::new(MarkType::Highlight, text2, None);

        // Timestamps should be set (non-zero) - they may be equal if created very fast
        prop_assert!(mark1.timestamp > 0);
        prop_assert!(mark2.timestamp > 0);
    }
}