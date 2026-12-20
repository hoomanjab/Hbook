//! Plain text decoding and chapter generation.

use std::fs;
use std::path::Path;

use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};

use crate::html::escape_html;
use crate::{file_stem_title, prepare_extract_dir, FormatError, ParsedBook, ParsedChapter};

/// Maximum number of characters placed in one generated text chapter.
const MAX_TEXT_CHAPTER_CHARS: usize = 150_000;

/// Maximum file size accepted for `open_text`, in bytes.
const MAX_TEXT_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// Generated chapter content before wrapping into a full XHTML document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextChapter {
    /// Chapter title.
    pub title: String,
    /// Inner HTML (paragraphs and optional heading).
    pub body_html: String,
}

/// Wrap inner HTML in a minimal, self-contained XHTML document.
pub(crate) fn wrap_xhtml(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"/><title>{}</title></head><body>\n{}\n</body></html>\n",
        escape_html(title),
        body
    )
}

/// Write generated chapter HTML into the extraction directory.
pub(crate) fn write_chapter_file(
    extract_dir: &Path,
    href: &str,
    html: &str,
) -> Result<(), FormatError> {
    fs::write(extract_dir.join(href), html)?;
    Ok(())
}

/// Find an encoding by WHATWG label, falling back to windows-1252.
pub(crate) fn encoding_for_label(label: &str) -> &'static Encoding {
    Encoding::for_label(label.trim().as_bytes()).unwrap_or(WINDOWS_1252)
}

/// Resolve a MOBI codepage number to an encoding.
pub(crate) fn encoding_for_codepage(codepage: u32) -> &'static Encoding {
    match codepage {
        65001 => UTF_8,
        1250..=1258 => {
            let label = format!("windows-{codepage}");
            encoding_for_label(&label)
        }
        936 => encoding_for_label("gbk"),
        932 => encoding_for_label("shift_jis"),
        949 => encoding_for_label("euc-kr"),
        950 => encoding_for_label("big5"),
        _ => WINDOWS_1252,
    }
}

/// Decode bytes with an explicit encoding (lossy).
pub(crate) fn decode_with_encoding(bytes: &[u8], encoding: &'static Encoding) -> String {
    let (text, _, _) = encoding.decode(bytes);
    text.into_owned()
}

/// Decode user-provided text bytes, honoring BOMs and using a lightweight
/// windows-1256 / windows-1252 heuristic for legacy encodings.
pub(crate) fn decode_text_bytes(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_with_encoding(rest, UTF_16LE);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_with_encoding(rest, UTF_16BE);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }

    let arabic_encoding = encoding_for_label("windows-1256");
    let (candidate, _, _) = arabic_encoding.decode(bytes);
    let arabic_count = candidate
        .chars()
        .filter(|ch| ('\u{0600}'..='\u{06FF}').contains(ch))
        .count();
    let letter_count = candidate
        .chars()
        .filter(|ch| ch.is_alphabetic())
        .count()
        .max(1);
    if arabic_count >= 4 && arabic_count * 10 >= letter_count * 3 {
        return candidate.into_owned();
    }

    let (text, _, _) = WINDOWS_1252.decode(bytes);
    text.into_owned()
}

/// Normalize CRLF and lone CR line endings to LF.
pub(crate) fn normalize_newlines(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Detect whether a line looks like a chapter heading.
fn is_heading_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 120 {
        return false;
    }
    if trimmed.starts_with('#') {
        let hashes = trimmed.chars().take_while(|&ch| ch == '#').count();
        if (1..=6).contains(&hashes) {
            let rest = &trimmed[hashes..];
            if (rest.starts_with(' ') || rest.starts_with('\t')) && !rest.trim().is_empty() {
                return true;
            }
            return false;
        }
    }

    let lower = trimmed.to_ascii_lowercase();
    for keyword in ["chapter", "part"] {
        if lower == keyword {
            return true;
        }
        if let Some(rest) = lower.strip_prefix(keyword) {
            if rest.starts_with(char::is_whitespace)
                || rest.starts_with('.')
                || rest.starts_with(':')
            {
                return true;
            }
        }
    }
    for keyword in ["فصل", "باب"] {
        if let Some(rest) = trimmed.strip_prefix(keyword) {
            if rest.is_empty()
                || rest
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_whitespace() || ch == ':' || ch == '.')
            {
                return true;
            }
        }
    }
    false
}

/// Clean a heading line into a chapter title.
fn heading_text(line: &str) -> String {
    let trimmed = line.trim();
    if trimmed.starts_with('#') {
        let hashes = trimmed.chars().take_while(|&ch| ch == '#').count();
        if (1..=6).contains(&hashes) {
            let rest = &trimmed[hashes..];
            if rest.starts_with(' ') || rest.starts_with('\t') {
                return rest.trim().to_string();
            }
        }
    }
    trimmed.to_string()
}

/// Escape lines into one or more `<p>` paragraphs, using `<br/>` for hard
/// line breaks inside a paragraph.
fn paragraphs_to_html(lines: &[&str]) -> String {
    let mut out = String::new();
    let mut current: Vec<&str> = Vec::new();
    let flush = |current: &mut Vec<&str>, out: &mut String| {
        if current.is_empty() {
            return;
        }
        let escaped: Vec<String> = current
            .iter()
            .map(|line| escape_html(line.trim()))
            .collect();
        out.push_str("<p>");
        out.push_str(&escaped.join("<br/>"));
        out.push_str("</p>\n");
        current.clear();
    };

    for line in lines {
        if line.trim().is_empty() {
            flush(&mut current, &mut out);
        } else {
            current.push(line);
        }
    }
    flush(&mut current, &mut out);
    out
}

/// Split text into blocks separated by blank lines.
fn split_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(current.join("\n"));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        blocks.push(current.join("\n"));
    }
    blocks
}

/// Break a single block that exceeds `max_chars` into smaller line groups.
fn split_oversized_block(block: &str, max_chars: usize) -> Vec<String> {
    if block.chars().count() <= max_chars {
        return vec![block.to_string()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    for line in block.lines() {
        let line_len = line.chars().count();
        if line_len > max_chars {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
                current_len = 0;
            }
            // Split a huge single line on character boundaries.
            let mut piece = String::new();
            let mut piece_len = 0usize;
            for ch in line.chars() {
                if piece_len >= max_chars {
                    out.push(std::mem::take(&mut piece));
                    piece_len = 0;
                }
                piece.push(ch);
                piece_len += 1;
            }
            if !piece.is_empty() {
                out.push(piece);
            }
            continue;
        }
        if current_len > 0 && current_len + line_len + 1 > max_chars {
            out.push(std::mem::take(&mut current));
            current_len = 0;
        }
        if current_len > 0 {
            current.push('\n');
            current_len += 1;
        }
        current.push_str(line);
        current_len += line_len;
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Split plain text into heading-delimited chapters.
fn split_by_headings(lines: &[&str], headings: &[usize], first_number: usize) -> Vec<TextChapter> {
    let mut chapters = Vec::new();
    if let Some(&first) = headings.first() {
        if first > 0 {
            let preamble = &lines[..first];
            if preamble.iter().any(|line| !line.trim().is_empty()) {
                let body = paragraphs_to_html(preamble);
                chapters.push(TextChapter {
                    title: "Introduction".to_string(),
                    body_html: body,
                });
            }
        }
    }

    for (position, &start) in headings.iter().enumerate() {
        let end = headings.get(position + 1).copied().unwrap_or(lines.len());
        let heading = heading_text(lines[start]);
        let title = if heading.is_empty() {
            format!("Chapter {}", first_number + position)
        } else {
            heading
        };
        let body_lines = &lines[start + 1..end];
        let mut body_html = format!("<h2>{}</h2>\n", escape_html(&title));
        body_html.push_str(&paragraphs_to_html(body_lines));
        chapters.push(TextChapter { title, body_html });
    }
    chapters
}

/// Split plain text without headings into fixed-size chunks.
fn split_plain_chunks(text: &str, first_number: usize) -> Vec<TextChapter> {
    let blocks = split_blocks(text);
    let mut pieces: Vec<String> = Vec::new();
    for block in blocks {
        pieces.extend(split_oversized_block(&block, MAX_TEXT_CHAPTER_CHARS));
    }

    let mut chapter_blocks: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut current_len = 0usize;
    for piece in pieces {
        let piece_len = piece.chars().count();
        if !current.is_empty() && current_len + piece_len > MAX_TEXT_CHAPTER_CHARS {
            chapter_blocks.push(std::mem::take(&mut current));
            current_len = 0;
        }
        current_len += piece_len;
        current.push(piece);
    }
    if !current.is_empty() {
        chapter_blocks.push(current);
    }

    chapter_blocks
        .into_iter()
        .enumerate()
        .map(|(index, blocks)| {
            let number = first_number + index;
            let mut body_html = String::new();
            for block in &blocks {
                let block_lines: Vec<&str> = block.lines().collect();
                body_html.push_str(&paragraphs_to_html(&block_lines));
            }
            TextChapter {
                title: format!("Chapter {number}"),
                body_html,
            }
        })
        .collect()
}

/// Convert plain text into chapters, starting fallback numbering at
/// `first_number`.
pub(crate) fn plain_text_chapters_numbered(text: &str, first_number: usize) -> Vec<TextChapter> {
    let lines: Vec<&str> = text.lines().collect();
    let headings: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| is_heading_line(line).then_some(index))
        .collect();
    if headings.is_empty() {
        if text.trim().is_empty() {
            return Vec::new();
        }
        split_plain_chunks(text, first_number)
    } else {
        split_by_headings(&lines, &headings, first_number)
    }
}

/// Convert plain text into chapters starting at "Chapter 1".
pub(crate) fn plain_text_chapters(text: &str) -> Vec<TextChapter> {
    plain_text_chapters_numbered(text, 1)
}

/// Assemble parsed text chapters into a [`ParsedBook`] and write each chapter
/// to the extraction directory.
pub(crate) fn build_text_book(
    chapters: Vec<TextChapter>,
    title: String,
    author: String,
    base_dir: &Path,
) -> Result<ParsedBook, FormatError> {
    if chapters.is_empty() {
        return Err(FormatError::NoContent(
            "the document contains no readable text".to_string(),
        ));
    }
    let mut parsed_chapters = Vec::with_capacity(chapters.len());
    for (index, chapter) in chapters.into_iter().enumerate() {
        let number = index + 1;
        let chapter_title = if chapter.title.trim().is_empty() {
            format!("Chapter {number}")
        } else {
            chapter.title
        };
        let html = wrap_xhtml(&chapter_title, &chapter.body_html);
        let href = format!("chapter-{number:04}.xhtml");
        write_chapter_file(base_dir, &href, &html)?;
        parsed_chapters.push(ParsedChapter {
            id: format!("chapter-{number}"),
            href,
            title: chapter_title,
            html,
            base_dir: base_dir.to_path_buf(),
        });
    }
    Ok(ParsedBook {
        title,
        author,
        chapters: parsed_chapters,
    })
}

/// Open a plain text or Markdown file.
pub fn open_text(path: &Path, extract_dir: &Path) -> Result<ParsedBook, FormatError> {
    let base_dir = prepare_extract_dir(extract_dir)?;
    let file_size = fs::metadata(path)?.len();
    if file_size > MAX_TEXT_FILE_BYTES {
        return Err(FormatError::InvalidFormat(format!(
            "text file is too large ({} bytes, limit {})",
            file_size, MAX_TEXT_FILE_BYTES
        )));
    }
    let bytes = fs::read(path)?;
    if bytes.is_empty() {
        return Err(FormatError::NoContent("text file is empty".to_string()));
    }
    let decoded = decode_text_bytes(&bytes);
    let normalized = normalize_newlines(&decoded);
    if normalized.trim().is_empty() {
        return Err(FormatError::NoContent(
            "text file contains only whitespace".to_string(),
        ));
    }
    let chapters = plain_text_chapters(&normalized);
    let title = file_stem_title(path);
    build_text_book(chapters, title, String::new(), &base_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn decodes_utf8_bom_and_windows_1252() {
        assert_eq!(decode_text_bytes(b"\xEF\xBB\xBFhello"), "hello");
        let decoded = decode_text_bytes(&[0x93, b'h', b'i', 0x94]);
        assert!(decoded.contains('\u{201C}'));
        assert!(decoded.contains('\u{201D}'));
    }

    #[test]
    fn decodes_utf16le() {
        let mut bytes = vec![0xFF, 0xFE];
        for unit in "Hello".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_text_bytes(&bytes), "Hello");
    }

    #[test]
    fn decodes_windows_1256_persian() {
        let encoding = encoding_for_label("windows-1256");
        let original = "فصل اول\n\nسلام دنيا";
        let (encoded, _, _) = encoding.encode(original);
        assert_eq!(decode_text_bytes(&encoded), original);
    }

    #[test]
    fn splits_chapters_by_headings_and_escapes() {
        let text = "Intro text\n\nChapter 1\n\nHello & <world>\n\nCHAPTER 2\n\nMore";
        let chapters = plain_text_chapters(text);
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0].title, "Introduction");
        assert!(chapters[0].body_html.contains("<p>Intro text</p>"));
        assert_eq!(chapters[1].title, "Chapter 1");
        assert!(chapters[1].body_html.contains("Hello &amp; &lt;world&gt;"));
        assert_eq!(chapters[2].title, "CHAPTER 2");
    }

    #[test]
    fn detects_persian_and_markdown_headings() {
        let text = "# First\n\nText\n\nفصل دوم\n\nمتن";
        let chapters = plain_text_chapters(text);
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title, "First");
        assert_eq!(chapters[1].title, "فصل دوم");
    }

    #[test]
    fn chunks_long_text_at_paragraph_boundaries() {
        let mut text = String::new();
        for i in 0..8 {
            let filler = "a".repeat(40_000);
            text.push_str(&format!("Paragraph {i} {filler}\n\n"));
        }
        let chapters = plain_text_chapters(&text);
        assert!(chapters.len() >= 3);
        for chapter in &chapters {
            assert!(chapter.body_html.len() <= MAX_TEXT_CHAPTER_CHARS * 2);
        }
        assert_eq!(chapters[0].title, "Chapter 1");
        assert_eq!(chapters[1].title, "Chapter 2");
    }

    #[test]
    fn open_text_writes_chapter_files() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("My Book.txt");
        fs::write(&path, "Chapter 1\n\nHello\n\nChapter 2\n\nWorld\n").unwrap();
        let out_dir = dir.path().join("out");
        let book = open_text(&path, &out_dir).unwrap();
        assert_eq!(book.title, "My Book");
        assert_eq!(book.author, "");
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[0].title, "Chapter 1");
        assert!(book.chapters[0].html.contains("<p>Hello</p>"));
        assert!(book.chapters[0].base_dir.is_absolute());
        assert!(out_dir.join(&book.chapters[0].href).is_file());
    }

    #[test]
    fn open_text_rejects_empty_files() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("empty.txt");
        fs::write(&path, b"").unwrap();
        let result = open_text(&path, &dir.path().join("out"));
        assert!(matches!(result, Err(FormatError::NoContent(_))));
    }
}
