//! # hbook-epub
//!
//! Safe Rust EPUB parsing library for the Hbook reader.
//!
//! This crate provides functionality to:
//! - Extract EPUB archives with path traversal protection
//! - Parse OPF package documents for metadata and spine
//! - Extract chapter HTML content with base URLs for resource resolution
//!
//! # Safety
//!
//! This crate is `#![forbid(unsafe_code)]` - all operations use safe Rust abstractions.
//!
//! # Example
//!
//! ```rust,no_run
//! use hbook_epub::{EpubBook, EpubError};
//! use std::path::Path;
//!
//! fn main() -> Result<(), EpubError> {
//!     let book = EpubBook::open(Path::new("book.epub"))?;
//!     println!("Title: {}", book.title);
//!     println!("Author: {}", book.author);
//!     println!("Chapters: {}", book.chapters.len());
//!     Ok(())
//! }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;
use thiserror::Error;
use zip::ZipArchive;

pub mod chapter;
pub mod container;
pub mod manifest;
pub mod opf;
pub mod spine;

pub use chapter::EpubChapter;
pub use container::Container;
pub use manifest::{Manifest, ManifestItem};
pub use opf::OpfPackage;
pub use spine::Spine;

/// Errors that can occur during EPUB processing
#[derive(Debug, Error)]
pub enum EpubError {
    /// An underlying I/O operation failed.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Reading or extracting the ZIP archive failed.
    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),

    /// XML parsing of the container or OPF document failed.
    #[error("XML parsing error: {0}")]
    Xml(#[from] xmltree::ParseError),

    /// A path escaped the extraction directory (zip-slip protection).
    #[error("Path traversal attempt detected: {0}")]
    PathTraversal(String),

    /// The EPUB structure is missing required elements or is malformed.
    #[error("Invalid EPUB structure: {0}")]
    InvalidStructure(String),

    /// A required file was missing from the archive.
    #[error("Missing required file: {0}")]
    MissingFile(String),

    /// Chapter content was not valid UTF-8.
    #[error("UTF-8 decoding error: {0}")]
    Utf8(#[from] std::str::Utf8Error),
}

/// Result type for EPUB operations
pub type Result<T> = std::result::Result<T, EpubError>;

/// Represents a parsed EPUB book with metadata and chapters
#[derive(Debug, Clone)]
pub struct EpubBook {
    /// Book title from OPF metadata
    pub title: String,
    /// Book author/creator from OPF metadata
    pub author: String,
    /// Ordered list of chapters from the spine
    pub chapters: Vec<EpubChapter>,
    /// Extracted archive directory, retained for the book's lifetime so
    /// chapter `base_url` resources (images, stylesheets) stay readable.
    /// `None` when the caller manages the extraction directory via
    /// [`EpubBook::open_in`].
    _extract_dir: Option<Arc<TempDir>>,
}

impl PartialEq for EpubBook {
    fn eq(&self, other: &Self) -> bool {
        self.title == other.title
            && self.author == other.author
            && self.chapters == other.chapters
    }
}

impl EpubBook {
    /// Open and parse an EPUB file from the given path.
    ///
    /// This function:
    /// 1. Extracts the EPUB to a temporary directory with path traversal checks
    ///    (kept alive until the returned `EpubBook` is dropped)
    /// 2. Parses META-INF/container.xml to find the OPF file
    /// 3. Parses the OPF for metadata, manifest, and spine
    /// 4. Extracts chapter HTML content in spine order with `file:///` base URLs
    ///
    /// # Errors
    ///
    /// Returns `EpubError` if the EPUB is invalid, corrupted, or contains
    /// malicious path traversal attempts.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use hbook_epub::EpubBook;
    /// use std::path::Path;
    ///
    /// let book = EpubBook::open(Path::new("book.epub"))?;
    /// # Ok::<(), hbook_epub::EpubError>(())
    /// ```
    pub fn open<P: AsRef<Path>>(epub_path: P) -> Result<Self> {
        // Create a temporary extraction directory; the returned book keeps it
        // alive until it is dropped so relative resource URLs keep working.
        let extract_dir = Arc::new(tempfile::tempdir()?);
        let mut book = Self::open_in(epub_path, extract_dir.path())?;
        book._extract_dir = Some(extract_dir);
        Ok(book)
    }

    /// Open and parse an EPUB file, extracting into a caller-owned directory.
    ///
    /// Unlike [`EpubBook::open`], this never creates a temporary directory and
    /// never deletes `extract_dir`; the directory is created if missing and
    /// its lifetime is managed by the caller. This is required on Android,
    /// where the app cache directory is the only reliable writable location
    /// for chapter resources referenced through `file:///` base URLs.
    ///
    /// # Errors
    ///
    /// Returns `EpubError` if the EPUB is invalid, corrupted, contains
    /// malicious path traversal attempts, or if `extract_dir` cannot be
    /// created or written.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use hbook_epub::EpubBook;
    /// use std::path::Path;
    ///
    /// let book = EpubBook::open_in(Path::new("book.epub"), Path::new("/tmp/books/1"))?;
    /// # Ok::<(), hbook_epub::EpubError>(())
    /// ```
    pub fn open_in<P: AsRef<Path>, Q: AsRef<Path>>(epub_path: P, extract_dir: Q) -> Result<Self> {
        let epub_path = epub_path.as_ref();
        let extract_root = extract_dir.as_ref();
        fs::create_dir_all(extract_root)?;

        // Extract EPUB with path traversal protection
        Self::extract_epub(epub_path, extract_root)?;

        // Parse container.xml to find OPF
        let container_path = extract_root.join("META-INF/container.xml");
        let container = Container::parse(&container_path)?;

        // Find the rootfile (OPF) path
        let rootfile = container
            .rootfiles
            .first()
            .ok_or_else(|| EpubError::InvalidStructure("No rootfile in container.xml".to_string()))?;

        let opf_path = extract_root.join(&rootfile.full_path);
        let opf_path = fs::canonicalize(&opf_path).map_err(EpubError::Io)?;

        // Verify OPF is within extraction root (path traversal check)
        let extract_root_canonical = fs::canonicalize(extract_root)?;
        if !opf_path.starts_with(&extract_root_canonical) {
            return Err(EpubError::PathTraversal(
                "OPF path escapes extraction directory".to_string(),
            ));
        }

        // Parse OPF package
        let opf = OpfPackage::parse(&opf_path)?;

        // Extract metadata
        let title = opf
            .metadata
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Untitled".to_string());

        let author = opf.metadata.creator.clone().unwrap_or_default();

        // Build manifest lookup
        let manifest = Manifest::from_opf(&opf);

        // Parse spine and extract chapters
        let spine = Spine::from_opf(&opf);
        let mut chapters = Vec::with_capacity(spine.itemrefs.len());

        for (index, itemref) in spine.itemrefs.iter().enumerate() {
            let Some((href, media_type)) = manifest.get(&itemref.idref) else {
                continue; // Skip missing manifest entries
            };

            // Only process XHTML/HTML content
            if !Self::is_html_content(media_type) {
                continue;
            }

            let chapter_path = Self::resolve_href(&opf_path, href)?;
            let chapter_path_canonical = fs::canonicalize(&chapter_path)?;

            // Path traversal check
            if !chapter_path_canonical.starts_with(&extract_root_canonical) {
                return Err(EpubError::PathTraversal(format!(
                    "Chapter path escapes extraction directory: {}",
                    href
                )));
            }

            if !chapter_path_canonical.is_file() {
                continue;
            }

            // Read and decode HTML content
            let html_bytes = fs::read(&chapter_path_canonical)?;
            let html = Self::decode_html(&html_bytes)?;

            // Extract heading for chapter title
            let heading = Self::extract_heading(&html);
            let chapter_title = heading
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("Chapter {}", index + 1));

            // Base URL for resource resolution (directory containing the chapter file)
            let base_url = chapter_path_canonical
                .parent()
                .map(path_to_file_url)
                .unwrap_or_default();

            chapters.push(EpubChapter {
                id: itemref.idref.clone(),
                href: href.to_string(),
                title: chapter_title,
                html,
                base_url,
            });
        }

        if chapters.is_empty() {
            return Err(EpubError::InvalidStructure(
                "This EPUB has no readable spine items".to_string(),
            ));
        }

        Ok(Self {
            title,
            author,
            chapters,
            _extract_dir: None,
        })
    }

    /// Extract EPUB archive with path traversal protection
    fn extract_epub<P: AsRef<Path>>(epub_path: P, extract_root: &Path) -> Result<()> {
        let file = fs::File::open(epub_path)?;
        let mut archive = ZipArchive::new(file)?;

        let extract_root_canonical = fs::canonicalize(extract_root)?;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let raw_name = entry.name().to_string();

            // Reject percent-encoded traversal/absolute paths before extraction.
            let decoded_name = percent_encoding::percent_decode_str(&raw_name)
                .decode_utf8()
                .map_err(|_| {
                    EpubError::PathTraversal(format!(
                        "ZIP entry {} has invalid encoded name",
                        raw_name
                    ))
                })?;
            let decoded_path = Path::new(decoded_name.as_ref());
            if decoded_path.is_absolute()
                || decoded_name.starts_with('/')
                || decoded_name.starts_with('\\')
                || decoded_name.split(['/', '\\']).any(|part| part == "..")
            {
                return Err(EpubError::PathTraversal(format!(
                    "Unsafe EPUB path: {}",
                    raw_name
                )));
            }

            let entry_path = entry.enclosed_name().ok_or_else(|| {
                EpubError::PathTraversal(format!(
                    "ZIP entry {} has invalid path",
                    raw_name
                ))
            })?;

            let target_path = extract_root.join(entry_path);
            let target_canonical = fs::canonicalize(target_path.parent().unwrap_or(extract_root))
                .unwrap_or_else(|_| extract_root_canonical.clone());

            // Path traversal check: ensure target is within extract_root
            if !target_canonical.starts_with(&extract_root_canonical)
                && target_canonical != extract_root_canonical
            {
                return Err(EpubError::PathTraversal(format!(
                    "Unsafe EPUB path: {}",
                    entry.name()
                )));
            }

            if entry.is_dir() {
                fs::create_dir_all(&target_path)?;
            } else {
                if let Some(parent) = target_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut outfile = fs::File::create(&target_path)?;
                std::io::copy(&mut entry, &mut outfile)?;
            }
        }

        Ok(())
    }

    /// Check if media type is HTML/XHTML content
    fn is_html_content(media_type: &str) -> bool {
        matches!(
            media_type,
            "application/xhtml+xml" | "text/html" | "application/xml" | "text/xml"
        )
    }

    /// Resolve href relative to OPF file location
    fn resolve_href(opf_path: &Path, href: &str) -> Result<PathBuf> {
        // Handle fragment identifiers
        let href = href.split('#').next().unwrap_or(href);
        // URL decode
        let decoded = percent_encoding::percent_decode_str(href).decode_utf8()?;
        let opf_dir = opf_path.parent().unwrap_or(Path::new(""));
        Ok(opf_dir.join(decoded.as_ref()))
    }

    /// Decode HTML bytes with UTF-8 fallback
    fn decode_html(bytes: &[u8]) -> Result<String> {
        // Try UTF-8 first
        if let Ok(s) = std::str::from_utf8(bytes) {
            return Ok(s.to_string());
        }

        // Fallback: use encoding_rs to detect and decode
        let (cow, _encoding_used, _had_errors) = encoding_rs::Encoding::for_label(b"utf-8")
            .unwrap_or(encoding_rs::WINDOWS_1252)
            .decode(bytes);
        Ok(cow.into_owned())
    }

    /// Extract first h1-h3 heading from HTML
    fn extract_heading(html: &str) -> Option<String> {
        // Simple regex-like extraction for h1-h3 tags
        let html_lower = html.to_lowercase();
        for tag in ["<h1", "<h2", "<h3"] {
            if let Some(start) = html_lower.find(tag) {
                if let Some(end_tag_start) = html_lower[start..].find('>') {
                    let content_start = start + end_tag_start + 1;
                    let closing_tag = format!("</{}>", &tag[1..3]);
                    if let Some(content_end) = html_lower[content_start..].find(&closing_tag) {
                        let heading_text = &html[content_start..content_start + content_end];
                        // Strip any nested tags, then decode XML/HTML entities.
                        let clean = Self::decode_entities(&Self::strip_tags(heading_text));
                        return Some(clean.trim().to_string());
                    }
                }
            }
        }
        None
    }

    /// Decode common XML/HTML named and numeric character entities
    fn decode_entities(text: &str) -> String {
        let mut result = String::with_capacity(text.len());
        let mut rest = text;

        while let Some(amp) = rest.find('&') {
            result.push_str(&rest[..amp]);
            let after = &rest[amp + 1..];

            if let Some(semi) = after.find(';') {
                let entity = &after[..semi];
                let decoded = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                        u32::from_str_radix(&entity[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                    }
                    _ if entity.starts_with('#') => entity[1..]
                        .parse::<u32>()
                        .ok()
                        .and_then(char::from_u32),
                    _ => None,
                };

                if let Some(ch) = decoded {
                    result.push(ch);
                    rest = &after[semi + 1..];
                    continue;
                }
            }

            result.push('&');
            rest = after;
        }

        result.push_str(rest);
        result
    }

    /// Strip HTML tags from text
    fn strip_tags(text: &str) -> String {
        let mut result = String::with_capacity(text.len());
        let mut in_tag = false;
        for ch in text.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => result.push(ch),
                _ => {}
            }
        }
        result
    }
}

/// Characters that must be percent-encoded inside a `file://` URL path.
const URL_PATH_ENCODE_SET: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'%');

/// Convert a directory path into a `file:///.../` URL ending in a slash, so
/// WebView-style base URLs resolve relative resources inside the directory.
fn path_to_file_url(dir: &Path) -> String {
    let raw_path = dir.to_string_lossy();
    // Windows `fs::canonicalize` returns verbatim paths like `\\?\C:\...`;
    // strip that prefix so the URL stays `file:///C:/.../`.
    let cleaned = raw_path
        .strip_prefix(r"\\?\")
        .unwrap_or(raw_path.as_ref());
    let raw = cleaned.replace('\\', "/");
    let normalized = if raw.starts_with('/') {
        raw
    } else {
        format!("/{}", raw)
    };
    let trimmed = normalized.trim_end_matches('/');
    let encoded = percent_encoding::utf8_percent_encode(trimmed, URL_PATH_ENCODE_SET);
    format!("file://{}/", encoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::FileOptions;
    use zip::ZipWriter;

    fn base_url_to_path(base_url: &str) -> PathBuf {
        let raw = base_url.trim_start_matches("file://");
        let decoded = percent_encoding::percent_decode_str(raw)
            .decode_utf8()
            .unwrap()
            .into_owned();
        // Windows drive URLs look like `file:///C:/...`; drop the URL slash.
        if decoded.as_bytes().get(2) == Some(&b':') {
            PathBuf::from(&decoded[1..])
        } else {
            PathBuf::from(decoded)
        }
    }

    fn create_test_epub() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("test.epub");

        // Create a minimal valid EPUB structure

        let file = fs::File::create(&epub_path).unwrap();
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
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test Book</dc:title>
    <dc:creator>Test Author</dc:creator>
    <dc:identifier id="bookid">urn:uuid:test123</dc:identifier>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="chapter1" href="chapter1.xhtml" media-type="application/xhtml+xml"/>
    <item id="chapter2" href="chapter2.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="chapter1"/>
    <itemref idref="chapter2"/>
  </spine>
</package>"#,
        )
        .unwrap();

        // OEBPS/chapter1.xhtml
        zip.start_file("OEBPS/chapter1.xhtml", FileOptions::default()).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter 1</title></head>
<body><h1>First Chapter</h1><p>Content of chapter 1.</p></body>
</html>"#,
        )
        .unwrap();

        // OEBPS/chapter2.xhtml
        zip.start_file("OEBPS/chapter2.xhtml", FileOptions::default()).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter 2</title></head>
<body><h2>Second Chapter</h2><p>Content of chapter 2.</p></body>
</html>"#,
        )
        .unwrap();

        zip.finish().unwrap();
        dir
    }

    #[test]
    fn test_open_valid_epub() {
        let dir = create_test_epub();
        let epub_path = dir.path().join("test.epub");

        let book = EpubBook::open(&epub_path).unwrap();

        assert_eq!(book.title, "Test Book");
        assert_eq!(book.author, "Test Author");
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[0].title, "First Chapter");
        assert_eq!(book.chapters[1].title, "Second Chapter");
        assert!(book.chapters[0].html.contains("Content of chapter 1"));
        assert!(book.chapters[1].html.contains("Content of chapter 2"));
    }

    #[test]
    fn test_path_to_file_url_forms() {
        assert_eq!(
            path_to_file_url(Path::new("/data/books/a b/")),
            "file:///data/books/a%20b/"
        );
        assert_eq!(
            path_to_file_url(Path::new(r"C:\Users\a b\books")),
            "file:///C:/Users/a%20b/books/"
        );
        assert_eq!(
            path_to_file_url(Path::new(r"\\?\C:\Users\books")),
            "file:///C:/Users/books/"
        );
    }

    #[test]
    fn test_chapter_base_url_is_live_file_url() {
        let dir = create_test_epub();
        let epub_path = dir.path().join("test.epub");

        let book = EpubBook::open(&epub_path).unwrap();
        let base_url = &book.chapters[0].base_url;

        assert!(base_url.starts_with("file:///"), "unexpected base url: {}", base_url);
        assert!(base_url.ends_with('/'), "base url must end with a slash: {}", base_url);
        assert_eq!(book.chapters[0].base_url, book.chapters[1].base_url);

        let extract_path = base_url_to_path(base_url);
        assert!(extract_path.is_dir(), "extraction dir was removed: {}", extract_path.display());
        assert!(extract_path.join("chapter1.xhtml").is_file());
    }

    #[test]
    fn test_open_in_uses_caller_directory() {
        let dir = create_test_epub();
        let epub_path = dir.path().join("test.epub");
        let extract_parent = tempfile::tempdir().unwrap();
        let extract_dir = extract_parent.path().join("book-content");

        let book = EpubBook::open_in(&epub_path, &extract_dir).unwrap();
        assert_eq!(book.title, "Test Book");
        assert_eq!(book.chapters.len(), 2);
        let base_url = &book.chapters[0].base_url;
        assert!(base_url.starts_with("file:///"), "unexpected base url: {}", base_url);
        assert!(
            base_url.contains("book-content/OEBPS/"),
            "base url must point into the caller's directory: {}",
            base_url
        );
        let extract_path = base_url_to_path(base_url);
        assert!(extract_path.join("chapter1.xhtml").is_file());

        drop(book);
        assert!(extract_dir.is_dir(), "caller-owned extraction dir must survive drop");
        assert!(extract_path.join("chapter1.xhtml").is_file());
    }

    #[test]
    fn test_extraction_dir_removed_when_book_dropped() {
        let dir = create_test_epub();
        let epub_path = dir.path().join("test.epub");

        let extract_path = {
            let book = EpubBook::open(&epub_path).unwrap();
            base_url_to_path(&book.chapters[0].base_url)
        };

        assert!(!extract_path.exists());
    }

    #[test]
    fn test_path_traversal_protection() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("malicious.epub");

        // Create EPUB with path traversal attempt
        let file = fs::File::create(&epub_path).unwrap();
        let mut zip = ZipWriter::new(file);

        zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))
            .unwrap();
        zip.write_all(b"application/epub+zip").unwrap();

        // Try to escape with ../
        zip.start_file("../escape.txt", FileOptions::default()).unwrap();
        zip.write_all(b"malicious").unwrap();

        zip.finish().unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(result, Err(EpubError::PathTraversal(_))));
    }

    #[test]
    fn test_extract_heading() {
        let html = r#"<html><body><h1>Test Heading</h1><p>Content</p></body></html>"#;
        let heading = EpubBook::extract_heading(html);
        assert_eq!(heading, Some("Test Heading".to_string()));

        let html_no_heading = r#"<html><body><p>No heading here</p></body></html>"#;
        assert_eq!(EpubBook::extract_heading(html_no_heading), None);

        let html_nested = r#"<html><body><h2><em>Nested</em> Heading</h2></body></html>"#;
        let heading = EpubBook::extract_heading(html_nested);
        assert_eq!(heading, Some("Nested Heading".to_string()));
    }

    #[test]
    fn test_strip_tags() {
        assert_eq!(EpubBook::strip_tags("<b>bold</b> and <i>italic</i>"), "bold and italic");
        assert_eq!(EpubBook::strip_tags("no tags"), "no tags");
        assert_eq!(EpubBook::strip_tags("<div><span>nested</span></div>"), "nested");
    }

    #[test]
    fn test_malformed_zip_not_a_zip() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("notazip.epub");
        std::fs::write(&epub_path, b"not a zip file").unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(result, Err(EpubError::Zip(_))));
    }

    #[test]
    fn test_missing_container_xml() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("no_container.epub");

        let file = std::fs::File::create(&epub_path).unwrap();
        let mut zip = ZipWriter::new(file);

        zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))
            .unwrap();
        zip.write_all(b"application/epub+zip").unwrap();

        // No META-INF/container.xml

        zip.start_file("OEBPS/content.opf", FileOptions::default()).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test</dc:title>
    <dc:identifier id="bookid">test</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"#,
        ).unwrap();

        zip.start_file("OEBPS/ch1.xhtml", FileOptions::default()).unwrap();
        zip.write_all(b"<html><body><h1>Chapter</h1></body></html>").unwrap();

        zip.finish().unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(result, Err(EpubError::Io(_)) | Err(EpubError::InvalidStructure(_))));
    }

    #[test]
    fn test_missing_opf_file() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("no_opf.epub");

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
    <rootfile full-path="OEBPS/missing.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
        ).unwrap();

        // No OEBPS/missing.opf file

        zip.finish().unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(result, Err(EpubError::Io(_)) | Err(EpubError::MissingFile(_)) | Err(EpubError::InvalidStructure(_))));
    }

    #[test]
    fn test_empty_spine() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("empty_spine.epub");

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
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test</dc:title>
    <dc:identifier id="bookid">test</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <!-- Empty spine -->
  </spine>
</package>"#,
        ).unwrap();

        zip.start_file("OEBPS/ch1.xhtml", FileOptions::default()).unwrap();
        zip.write_all(b"<html><body><h1>Chapter</h1></body></html>").unwrap();

        zip.finish().unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(result, Err(EpubError::InvalidStructure(_))));
    }

    #[test]
    fn test_zip_slip_absolute_path() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("absolute_path.epub");

        let file = std::fs::File::create(&epub_path).unwrap();
        let mut zip = ZipWriter::new(file);

        zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))
            .unwrap();
        zip.write_all(b"application/epub+zip").unwrap();

        // Absolute path (should be caught by canonicalization)
        #[cfg(unix)]
        {
            zip.start_file("/etc/passwd", FileOptions::default()).unwrap();
        }
        #[cfg(windows)]
        {
            zip.start_file("C:\\Windows\\System32\\drivers\\etc\\hosts", FileOptions::default()).unwrap();
        }
        zip.write_all(b"malicious").unwrap();

        zip.finish().unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(result, Err(EpubError::PathTraversal(_)) | Err(EpubError::Zip(_))));
    }

    #[test]
    fn test_zip_slip_multiple_parent_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("multi_parent.epub");

        let file = std::fs::File::create(&epub_path).unwrap();
        let mut zip = ZipWriter::new(file);

        zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))
            .unwrap();
        zip.write_all(b"application/epub+zip").unwrap();

        // Multiple ../ traversal
        zip.start_file("../../../../etc/passwd", FileOptions::default()).unwrap();
        zip.write_all(b"malicious").unwrap();

        zip.finish().unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(result, Err(EpubError::PathTraversal(_)) | Err(EpubError::Zip(_))));
    }

    #[test]
    fn test_zip_slip_encoded_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("encoded_traversal.epub");

        let file = std::fs::File::create(&epub_path).unwrap();
        let mut zip = ZipWriter::new(file);

        zip.start_file("mimetype", FileOptions::default().compression_method(zip::CompressionMethod::Stored))
            .unwrap();
        zip.write_all(b"application/epub+zip").unwrap();

        // URL-encoded ../
        zip.start_file("..%2F..%2Fetc%2Fpasswd", FileOptions::default()).unwrap();
        zip.write_all(b"malicious").unwrap();

        zip.finish().unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(result, Err(EpubError::PathTraversal(_)) | Err(EpubError::Zip(_))));
    }

    #[test]
    fn test_oversized_entry() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("oversized.epub");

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
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test</dc:title>
    <dc:identifier id="bookid">test</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"#,
        ).unwrap();

        // Create a very large chapter file (10MB)
        let large_content = "x".repeat(10_000_000);
        let chapter_html = format!("<html><body><h1>Large</h1><p>{}</p></body></html>", large_content);
        zip.start_file("OEBPS/ch1.xhtml", FileOptions::default()).unwrap();
        zip.write_all(chapter_html.as_bytes()).unwrap();

        zip.finish().unwrap();

        // Should either succeed or fail gracefully (not crash)
        let result = EpubBook::open(&epub_path);
        // Accept either success or a reasonable error
        assert!(result.is_ok() || matches!(result, Err(EpubError::Io(_)) | Err(EpubError::Utf8(_)) | Err(EpubError::InvalidStructure(_))));
    }

    #[test]
    fn test_invalid_xml_in_opf() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("invalid_opf.epub");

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

        // Invalid XML in OPF
        zip.start_file("OEBPS/content.opf", FileOptions::default()).unwrap();
        zip.write_all(b"<package><metadata><dc:title>Test</dc:title></metadata>").unwrap(); // Unclosed tag

        zip.finish().unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(result, Err(EpubError::Xml(_)) | Err(EpubError::InvalidStructure(_))));
    }

    #[test]
    fn test_missing_required_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("no_metadata.epub");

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
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <!-- Missing title and identifier -->
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"#,
        ).unwrap();

        zip.start_file("OEBPS/ch1.xhtml", FileOptions::default()).unwrap();
        zip.write_all(b"<html><body><h1>Chapter</h1></body></html>").unwrap();

        zip.finish().unwrap();

        // Should succeed but with default title
        let result = EpubBook::open(&epub_path);
        assert!(result.is_ok());
        let book = result.unwrap();
        assert_eq!(book.title, "Untitled");
    }

    #[test]
    fn test_chapter_with_special_xml_chars() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("special_chars.epub");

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
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test &amp; Special &lt;Chars&gt;</dc:title>
    <dc:creator>Author &quot;Quoted&quot;</dc:creator>
    <dc:identifier id="bookid">test</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"#,
        ).unwrap();

        zip.start_file("OEBPS/ch1.xhtml", FileOptions::default()).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter &amp; Special</title></head>
<body><h1>Chapter &lt;Test&gt;</h1><p>Text with &amp; entities</p></body>
</html>"#,
        ).unwrap();

        zip.finish().unwrap();

        let book = EpubBook::open(&epub_path).unwrap();
        assert!(book.title.contains("&"));
        assert!(book.author.contains("\""));
        assert!(book.chapters[0].title.contains("<Test>"));
        assert!(book.chapters[0].html.contains("&amp;"));
    }

    #[test]
    fn test_epub2_format() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("epub2.epub");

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
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="2.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>EPUB 2 Book</dc:title>
    <dc:creator>EPUB 2 Author</dc:creator>
    <dc:identifier id="bookid">test2</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"#,
        ).unwrap();

        zip.start_file("OEBPS/ch1.xhtml", FileOptions::default()).unwrap();
        zip.write_all(b"<html><body><h1>Chapter</h1></body></html>").unwrap();

        zip.finish().unwrap();

        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.title, "EPUB 2 Book");
        assert_eq!(book.author, "EPUB 2 Author");
        assert_eq!(book.chapters.len(), 1);
    }

    #[test]
    fn test_non_html_manifest_items_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("non_html.epub");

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
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test</dc:title>
    <dc:identifier id="bookid">test</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="css" href="style.css" media-type="text/css"/>
    <item id="cover" href="cover.jpg" media-type="image/jpeg"/>
    <item id="font" href="font.ttf" media-type="application/x-font-ttf"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="css"/>
    <itemref idref="cover"/>
  </spine>
</package>"#,
        ).unwrap();

        zip.start_file("OEBPS/ch1.xhtml", FileOptions::default()).unwrap();
        zip.write_all(b"<html><body><h1>Chapter</h1></body></html>").unwrap();

        // Non-HTML files (should be skipped)
        zip.start_file("OEBPS/style.css", FileOptions::default()).unwrap();
        zip.write_all(b"body { color: red; }").unwrap();

        zip.start_file("OEBPS/cover.jpg", FileOptions::default()).unwrap();
        zip.write_all(b"fake jpg").unwrap();

        zip.finish().unwrap();

        let book = EpubBook::open(&epub_path).unwrap();
        // Only HTML chapters should be included
        assert_eq!(book.chapters.len(), 1);
        assert_eq!(book.chapters[0].id, "ch1");
    }
}