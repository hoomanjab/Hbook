//! # hbook-formats
//!
//! Safe Rust parsers for non-EPUB ebook formats used by the Hbook reader.
//!
//! Supported formats:
//! - MOBI / AZW / AZW3 / PRC / PalmDOC (PalmDB based)
//! - FB2 (FictionBook XML) and FBZ (ZIP-wrapped FB2)
//! - Plain text (`.txt`, `.text`, `.md`)
//! - Comic book ZIP archives (`.cbz`)
//!
//! All parsers return a generic [`ParsedBook`] containing metadata and a list
//! of [`ParsedChapter`] values with HTML content and an absolute `base_dir`
//! where referenced resources (images, stylesheets, ...) were extracted.
//!
//! # Safety
//!
//! This crate is `#![forbid(unsafe_code)]` - all operations use safe Rust.
//!
//! # Example
//!
//! ```rust,no_run
//! use hbook_formats::{detect_format, open_text, Format};
//! use std::path::Path;
//!
//! let format = detect_format(Path::new("book.txt"));
//! if format == Format::PlainText {
//!     let book = open_text(Path::new("book.txt"), Path::new("/tmp/book-cache"))?;
//!     println!("{} ({} chapters)", book.title, book.chapters.len());
//! }
//! # Ok::<(), hbook_formats::FormatError>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

mod comic;
mod detect;
mod fb2;
mod html;
mod mobi;
mod text;
mod ziputil;

pub use comic::open_comic_zip;
pub use fb2::{open_fb2, open_fbz};
pub use mobi::open_mobi;
pub use text::open_text;

/// Detected ebook container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// EPUB archive (handled by `hbook-epub`).
    Epub,
    /// MOBI / AZW / AZW3 / PRC / PalmDOC PalmDB file.
    Mobi,
    /// FictionBook XML document.
    Fb2,
    /// ZIP archive containing a FictionBook XML document.
    Fbz,
    /// ZIP archive containing comic page images.
    ComicZip,
    /// Plain text or Markdown file.
    PlainText,
    /// PDF document (detected but not parsed by this crate).
    Pdf,
    /// Unrecognized format.
    Unknown,
}

/// A single parsed chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedChapter {
    /// Stable identifier for the chapter within its book.
    pub id: String,
    /// Relative file name or link target for the chapter.
    pub href: String,
    /// Human readable chapter title.
    pub title: String,
    /// HTML/XHTML content of the chapter.
    pub html: String,
    /// Absolute directory containing resources referenced by `html`.
    pub base_dir: PathBuf,
}

/// A parsed ebook with metadata and ordered chapters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBook {
    /// Book title.
    pub title: String,
    /// Book author (empty when unknown).
    pub author: String,
    /// Ordered list of chapters.
    pub chapters: Vec<ParsedChapter>,
}

/// Errors returned while detecting or parsing an ebook file.
#[derive(Debug, Error)]
pub enum FormatError {
    /// An underlying I/O operation failed.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// The ebook is encrypted and cannot be read.
    #[error("This ebook is DRM-protected and cannot be opened: {0}")]
    Drm(String),

    /// The ebook uses a compression method that is not supported.
    #[error("Unsupported compression: {0}")]
    UnsupportedCompression(String),

    /// The archive is corrupt, unsupported, or contains unsafe paths.
    #[error("Invalid archive: {0}")]
    InvalidArchive(String),

    /// The ebook contains no readable content.
    #[error("No readable content found: {0}")]
    NoContent(String),

    /// The ebook file is malformed or contains invalid data.
    #[error("Invalid or malformed ebook: {0}")]
    InvalidFormat(String),

    /// The ebook format is not supported by this parser.
    #[error("Unsupported ebook format: {0}")]
    UnsupportedFormat(String),
}

/// Detect the ebook format of `path` using magic bytes first and the file
/// extension as a fallback.
///
/// This never fails: an unreadable or unrecognized file yields [`Format::Unknown`].
pub fn detect_format(path: &Path) -> Format {
    detect::detect_format(path)
}

/// Create `extract_dir` if needed and return its canonical absolute path.
pub(crate) fn prepare_extract_dir(dir: &Path) -> Result<PathBuf, FormatError> {
    fs::create_dir_all(dir)?;
    Ok(fs::canonicalize(dir)?)
}

/// Return a sensible book title from a file path's stem.
pub(crate) fn file_stem_title(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().trim().to_string())
        .unwrap_or_default();
    if stem.is_empty() {
        "Untitled".to_string()
    } else {
        stem
    }
}

/// Detect a common image container extension from magic bytes.
pub(crate) fn detect_image_extension(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("gif")
    } else if data.starts_with(b"BM") {
        Some("bmp")
    } else if data.len() >= 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}
