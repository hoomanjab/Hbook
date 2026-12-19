//! Test EPUB generator for manual testing and CI
//!
//! Run with: `cargo run --test test_epub_generator`
//! Generates test EPUB files in /tmp/hbook-test-epubs/

use std::fs;
use std::io::Write;
use std::path::Path;
use zip::write::FileOptions;
use zip::ZipWriter;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output_dir = Path::new("/tmp/hbook-test-epubs");
    fs::create_dir_all(output_dir)?;

    // Test 1: Simple book
    create_epub(
        output_dir.join("simple.epub"),
        "Simple Book",
        "Test Author",
        &[
            ("Chapter 1", "This is the first chapter. It contains some sample text for testing."),
            ("Chapter 2", "The second chapter continues the story with more content."),
        ],
    )?;

    // Test 2: Book with special characters
    create_epub(
        output_dir.join("unicode.epub"),
        "Unicode Test: 中文 日本語 한국어",
        "François Müller",
        &[
            ("Café Chapter", "Text with accents: naïve, résumé, piñata, café"),
            ("Emoji Chapter 📚", "Mixed scripts: English + 中文 + emoji 🎉🎊"),
        ],
    )?;

    // Test 3: Long chapters (tests wrapping)
    let long_text = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(50);
    create_epub(
        output_dir.join("long.epub"),
        "Long Chapters Book",
        "Verbose Author",
        &[
            ("Long Chapter 1", &long_text),
            ("Long Chapter 2", &long_text),
        ],
    )?;

    // Test 4: Many chapters
    let mut chapters = Vec::new();
    for i in 1..=20 {
        chapters.push((
            format!("Chapter {}", i),
            format!("Content for chapter number {}. This chapter has some text content.", i),
        ));
    }
    let chapter_refs: Vec<(&str, &str)> = chapters.iter().map(|(t, c)| (t.as_str(), c.as_str())).collect();
    create_epub(
        output_dir.join("many_chapters.epub"),
        "Many Chapters Book",
        "Prolific Writer",
        &chapter_refs,
    )?;

    // Test 5: Empty-ish chapters
    create_epub(
        output_dir.join("minimal.epub"),
        "Minimal Book",
        "Minimalist",
        &[
            ("Ch1", "Short"),
            ("Ch2", ""),
        ],
    )?;

    println!("Generated test EPUBs in: {}", output_dir.display());
    for entry in fs::read_dir(output_dir)? {
        let entry = entry?;
        println!("  {} ({} bytes)", entry.file_name().to_string_lossy(), entry.metadata()?.len());
    }

    Ok(())
}

fn create_epub(
    path: impl AsRef<Path>,
    title: &str,
    author: &str,
    chapters: &[(&str, &str)],
) -> Result<(), Box<dyn std::error::Error>> {
    let file = fs::File::create(&path)?;
    let mut zip = ZipWriter::new(file);

    // mimetype (must be first, uncompressed)
    zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))?;
    zip.write_all(b"application/epub+zip")?;

    // META-INF/container.xml
    zip.start_file("META-INF/container.xml", FileOptions::default())?;
    zip.write_all(
        br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
    )?;

    // OEBPS/content.opf
    zip.start_file("OEBPS/content.opf", FileOptions::default())?;
    let mut opf = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>"#,
    );
    opf.push_str(&escape_xml(title));
    opf.push_str("</dc:title>\n    <dc:creator>");
    opf.push_str(&escape_xml(author));
    opf.push_str("</dc:creator>\n    <dc:identifier id=\"bookid\">urn:uuid:test-");
    opf.push_str(&title.chars().filter(|c| c.is_alphanumeric()).collect::<String>());
    opf.push_str("</dc:identifier>\n    <dc:language>en</dc:language>\n  </metadata>\n  <manifest>\n");

    for (i, _) in chapters.iter().enumerate() {
        opf.push_str(&format!(
            "    <item id=\"ch{}\" href=\"ch{}.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            i + 1,
            i + 1
        ));
    }

    opf.push_str("  </manifest>\n  <spine>\n");
    for i in 0..chapters.len() {
        opf.push_str(&format!("    <itemref idref=\"ch{}\"/>\n", i + 1));
    }
    opf.push_str("  </spine>\n</package>");

    zip.write_all(opf.as_bytes())?;

    // Chapter files
    for (i, (ch_title, content)) in chapters.iter().enumerate() {
        zip.start_file(&format!("OEBPS/ch{}.xhtml", i + 1), FileOptions::default())?;
        let chapter_html = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>{}</title></head>
<body><h1>{}</h1><p>{}</p></body>
</html>"#,
            escape_xml(ch_title),
            escape_xml(ch_title),
            escape_xml(content)
        );
        zip.write_all(chapter_html.as_bytes())?;
    }

    zip.finish()?;
    Ok(())
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}