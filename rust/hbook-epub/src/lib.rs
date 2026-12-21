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
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;
use thiserror::Error;
use zip::ZipArchive;

/// Maximum compressed EPUB archive size accepted from disk.
const MAX_EPUB_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
/// Maximum number of ZIP entries accepted in an EPUB archive.
const MAX_EPUB_ENTRIES: usize = 10_000;
/// Maximum uncompressed size of a single extracted ZIP entry.
const MAX_EPUB_ENTRY_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum total uncompressed size of all extracted EPUB entries.
const MAX_EPUB_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
/// Maximum size of a single decoded chapter document.
const MAX_CHAPTER_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum total decoded chapter HTML retained in memory for one book.
const MAX_TOTAL_CHAPTER_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum number of spine chapters processed for one book.
const MAX_CHAPTERS: usize = 10_000;
/// Maximum directory depth visited by the OPF fallback scan.
const MAX_OPF_SCAN_DEPTH: usize = 8;
/// Maximum entries inspected by the OPF fallback scan.
const MAX_OPF_SCAN_ENTRIES: usize = 50_000;

/// Resource limits applied while unpacking an EPUB archive.
#[derive(Clone, Copy)]
struct ExtractLimits {
    max_archive_bytes: u64,
    max_entries: usize,
    max_entry_bytes: u64,
    max_total_bytes: u64,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_archive_bytes: MAX_EPUB_ARCHIVE_BYTES,
            max_entries: MAX_EPUB_ENTRIES,
            max_entry_bytes: MAX_EPUB_ENTRY_BYTES,
            max_total_bytes: MAX_EPUB_TOTAL_BYTES,
        }
    }
}

/// Read at most `limit` bytes from a file, returning `Ok(None)` when the file
/// is larger than the limit.
fn read_file_limited(path: &Path, limit: u64) -> std::io::Result<Option<Vec<u8>>> {
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        Ok(None)
    } else {
        Ok(Some(bytes))
    }
}

pub mod chapter;
pub mod container;
pub mod manifest;
pub mod opf;
pub mod spine;
mod xml;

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

    /// Build a book from already-parsed metadata and chapters.
    ///
    /// This is used by multi-format loaders that produce the same chapter
    /// model from non-EPUB files; no extraction directory is attached.
    pub fn from_chapters<T: Into<String>, A: Into<String>>(
        title: T,
        author: A,
        chapters: Vec<EpubChapter>,
    ) -> Self {
        Self {
            title: title.into(),
            author: author.into(),
            chapters,
            _extract_dir: None,
        }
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
        let extract_root_canonical = fs::canonicalize(extract_root)?;

        // Parse container.xml to find OPF, falling back to scanning the
        // extracted tree if the container is missing or malformed (some
        // real-world EPUBs have a broken META-INF/container.xml).
        let container_path = extract_root.join("META-INF/container.xml");
        let mut rootfile_paths: Vec<String> = Vec::new();
        match Container::parse(&container_path) {
            Ok(container) => {
                rootfile_paths = container
                    .rootfiles
                    .into_iter()
                    .map(|rootfile| rootfile.full_path)
                    .collect();
            }
            Err(error) => {
                log::warn!("Could not parse META-INF/container.xml: {}", error);
            }
        }

        // Resolve the first existing rootfile. Container paths sometimes use
        // URL-encoded characters, backslashes, or different letter casing than
        // the extracted files, so resolve them leniently.
        let mut selected_opf: Option<PathBuf> = None;
        for rootfile_path in &rootfile_paths {
            let components = match normalize_href_components(&[], rootfile_path) {
                Ok(components) if !components.is_empty() => components,
                Ok(_) => continue,
                Err(error) => {
                    log::warn!("Skipping unsafe rootfile path {}: {}", rootfile_path, error);
                    continue;
                }
            };
            let Some(candidate) = find_case_insensitive(&extract_root_canonical, &components)
            else {
                continue;
            };
            if !candidate.is_file() {
                continue;
            }
            let canonical = fs::canonicalize(&candidate)?;
            if !canonical.starts_with(&extract_root_canonical) {
                return Err(EpubError::PathTraversal(
                    "OPF path escapes extraction directory".to_string(),
                ));
            }
            selected_opf = Some(canonical);
            break;
        }
        if selected_opf.is_none() {
            if let Some(fallback) = find_first_opf(&extract_root_canonical) {
                let canonical = fs::canonicalize(&fallback)?;
                if !canonical.starts_with(&extract_root_canonical) {
                    return Err(EpubError::PathTraversal(
                        "OPF fallback path escapes extraction directory".to_string(),
                    ));
                }
                log::warn!(
                    "Using OPF fallback scan result: {}",
                    canonical.display()
                );
                selected_opf = Some(canonical);
            }
        }
        let opf_path = selected_opf.ok_or_else(|| {
            let paths = rootfile_paths.join(", ");
            EpubError::MissingFile(format!("OPF package document not found ({})", paths))
        })?;
        let opf_components = relative_components(&extract_root_canonical, &opf_path);

        // Parse OPF package
        let opf = OpfPackage::parse(&opf_path)?;

        // Extract metadata
        let title = opf
            .metadata
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Untitled".to_string());

        let author = opf.metadata.creator.clone().map(|s| s.trim().to_string()).unwrap_or_default();

        // Build manifest lookup
        let manifest = Manifest::from_opf(&opf);

        // Parse spine and extract chapters
        let spine = Spine::from_opf(&opf);
        if spine.itemrefs.len() > MAX_CHAPTERS {
            return Err(EpubError::InvalidStructure(format!(
                "EPUB spine has too many items ({} > {})",
                spine.itemrefs.len(),
                MAX_CHAPTERS
            )));
        }
        let opf_dir_components: Vec<String> = opf_components
            [..opf_components.len().saturating_sub(1)]
            .to_vec();
        let mut chapters = Vec::with_capacity(spine.itemrefs.len());
        let mut total_chapter_bytes: u64 = 0;

        for itemref in &spine.itemrefs {
            let Some((href, media_type)) = manifest.get(&itemref.idref) else {
                continue; // Skip missing manifest entries
            };

            if !Self::is_html_content(media_type, href) {
                continue;
            }

            let components = normalize_href_components(&opf_dir_components, href)?;
            if components.is_empty() {
                continue;
            }
            let Some(chapter_path) = find_case_insensitive(&extract_root_canonical, &components)
            else {
                log::warn!(
                    "Skipping spine item {} ({}): file is missing",
                    itemref.idref,
                    href
                );
                continue;
            };
            if !chapter_path.is_file() {
                continue;
            }
            let chapter_path_canonical = fs::canonicalize(&chapter_path)?;

            // Path traversal check
            if !chapter_path_canonical.starts_with(&extract_root_canonical) {
                return Err(EpubError::PathTraversal(format!(
                    "Chapter path escapes extraction directory: {}",
                    href
                )));
            }

            // Read and decode HTML content; skip unreadable items if others work.
            // Reading is capped so a hostile chapter cannot exhaust memory.
            let remaining_total = MAX_TOTAL_CHAPTER_BYTES.saturating_sub(total_chapter_bytes);
            let chapter_limit = MAX_CHAPTER_BYTES.min(remaining_total);
            let html_bytes = match read_file_limited(&chapter_path_canonical, chapter_limit) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => {
                    return Err(EpubError::InvalidStructure(format!(
                        "EPUB chapter {} exceeds size limit",
                        href
                    )));
                }
                Err(error) => {
                    log::warn!(
                        "Skipping unreadable spine item {} ({}): {}",
                        itemref.idref,
                        href,
                        error
                    );
                    continue;
                }
            };
            total_chapter_bytes += html_bytes.len() as u64;
            let html = Self::decode_html(&html_bytes);

            // Extract heading for chapter title
            let heading = Self::extract_heading(&html);
            let chapter_title = heading
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("Chapter {}", chapters.len() + 1));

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

    /// Extract EPUB archive with path traversal protection.
    ///
    /// Entry count, per-entry size, and total extracted size are bounded; the
    /// directory tree is created component-by-component without following
    /// symlinks, and partially written entries are removed on failure.
    fn extract_epub<P: AsRef<Path>>(epub_path: P, extract_root: &Path) -> Result<()> {
        Self::extract_epub_with_limits(epub_path, extract_root, ExtractLimits::default())
    }

    fn extract_epub_with_limits<P: AsRef<Path>>(
        epub_path: P,
        extract_root: &Path,
        limits: ExtractLimits,
    ) -> Result<()> {
        let file = fs::File::open(epub_path)?;
        let archive_size = file.metadata()?.len();
        if archive_size > limits.max_archive_bytes {
            return Err(EpubError::InvalidStructure(format!(
                "EPUB archive exceeds {} bytes",
                limits.max_archive_bytes
            )));
        }
        let mut archive = ZipArchive::new(file)?;
        if archive.len() > limits.max_entries {
            return Err(EpubError::InvalidStructure(format!(
                "EPUB archive has too many entries ({} > {})",
                archive.len(),
                limits.max_entries
            )));
        }
        fs::create_dir_all(extract_root)?;
        let extract_root_canonical = fs::canonicalize(extract_root)?;
        let mut total_bytes: u64 = 0;

        for i in 0..archive.len() {
            let mut entry = match archive.by_index(i) {
                Ok(entry) => entry,
                Err(error) => {
                    // A single unsupported/encrypted entry should not prevent
                    // reading the rest of the book.
                    log::warn!("Skipping unreadable ZIP entry {}: {}", i, error);
                    continue;
                }
            };
            let raw_name = entry.name().to_string();

            // Percent-decode names before validation so encoded traversal is caught.
            let decoded_name = percent_encoding::percent_decode_str(&raw_name)
                .decode_utf8_lossy()
                .into_owned();
            let normalized = decoded_name.replace('\\', "/");

            if normalized.starts_with('/')
                || has_drive_prefix(&normalized)
                || normalized.split('/').any(is_unsafe_component)
            {
                return Err(EpubError::PathTraversal(format!(
                    "Unsafe EPUB path: {}",
                    raw_name
                )));
            }

            let mut relative_parts: Vec<&str> = Vec::new();
            for part in normalized.split('/') {
                if part.is_empty() || part == "." {
                    continue;
                }
                if is_unsafe_component(part) {
                    return Err(EpubError::PathTraversal(format!(
                        "Unsafe EPUB path: {}",
                        raw_name
                    )));
                }
                relative_parts.push(part);
            }
            if relative_parts.is_empty() {
                continue;
            }

            let is_dir = entry.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\');
            if is_dir {
                ensure_safe_dir(&extract_root_canonical, &relative_parts, &raw_name)?;
                continue;
            }

            let parent_parts = &relative_parts[..relative_parts.len().saturating_sub(1)];
            let parent_dir = ensure_safe_dir(&extract_root_canonical, parent_parts, &raw_name)?;
            let target_path = parent_dir.join(relative_parts[relative_parts.len() - 1]);
            if let Ok(metadata) = fs::symlink_metadata(&target_path) {
                if metadata.file_type().is_symlink() || metadata.is_dir() {
                    return Err(EpubError::PathTraversal(format!(
                        "Unsafe EPUB path: {}",
                        raw_name
                    )));
                }
            }

            let remaining_total = limits.max_total_bytes.saturating_sub(total_bytes);
            let limit = limits.max_entry_bytes.min(remaining_total);
            let mut outfile = fs::File::create(&target_path)?;
            let mut limited = (&mut entry).take(limit.saturating_add(1));
            match std::io::copy(&mut limited, &mut outfile) {
                Ok(written) => {
                    if written > limit {
                        drop(outfile);
                        let _ = fs::remove_file(&target_path);
                        return Err(EpubError::InvalidStructure(format!(
                            "EPUB entry exceeds extraction size limit: {}",
                            raw_name
                        )));
                    }
                    total_bytes += written;
                }
                Err(error) => {
                    log::warn!("Skipping ZIP entry {} after read error: {}", raw_name, error);
                    drop(outfile);
                    let _ = fs::remove_file(&target_path);
                    continue;
                }
            }
        }

        Ok(())
    }

    /// Check if media type (or, when missing, href extension) is HTML/XHTML/SVG content
    fn is_html_content(media_type: &str, href: &str) -> bool {
        let normalized_type = media_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let lower_href = href
            .split(['#', '?'])
            .next()
            .unwrap_or(href)
            .trim()
            .to_ascii_lowercase();
        let extension_is_html = lower_href.ends_with(".xhtml")
            || lower_href.ends_with(".html")
            || lower_href.ends_with(".htm")
            || lower_href.ends_with(".xht")
            || lower_href.ends_with(".svg");

        match normalized_type.as_str() {
            "application/xhtml+xml"
            | "text/html"
            | "application/xml"
            | "text/xml"
            | "text/x-oeb1-document"
            | "image/svg+xml" => true,
            "" | "application/octet-stream" | "application/xhtml" => extension_is_html,
            _ => false,
        }
    }

    /// Decode HTML bytes, honoring BOM and declared encodings, never failing on
    /// malformed input.
    fn decode_html(bytes: &[u8]) -> String {
        xml::decode_markup(bytes)
    }

    /// Extract first h1-h3 heading from HTML.
    ///
    /// Uses ASCII-only case folding so byte offsets stay valid even when the
    /// document contains non-ASCII characters.
    fn extract_heading(html: &str) -> Option<String> {
        let html_lower = html.to_ascii_lowercase();
        for tag in ["h1", "h2", "h3"] {
            let open = format!("<{}", tag);
            let mut search_from = 0usize;
            while let Some(relative) = html_lower[search_from..].find(&open) {
                let start = search_from + relative;
                let after_name = start + open.len();
                let boundary_ok = html_lower[after_name..]
                    .chars()
                    .next()
                    .map(|ch| ch.is_ascii_whitespace() || ch == '>' || ch == '/')
                    .unwrap_or(false);
                if !boundary_ok {
                    search_from = after_name;
                    continue;
                }
                if let Some(gt_relative) = html_lower[start..].find('>') {
                    let content_start = start + gt_relative + 1;
                    let closing = format!("</{}", tag);
                    if let Some(close_relative) = html_lower[content_start..].find(&closing) {
                        let close_start = content_start + close_relative;
                        let after_close_name = close_start + closing.len();
                        let close_ok = html_lower[after_close_name..]
                            .chars()
                            .next()
                            .map(|ch| ch.is_ascii_whitespace() || ch == '>')
                            .unwrap_or(false);
                        if close_ok {
                            let heading_text = &html[content_start..close_start];
                            let clean =
                                Self::decode_entities(&Self::strip_tags(heading_text));
                            return Some(clean.trim().to_string());
                        }
                    }
                }
                search_from = after_name;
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

            if let Some(semi) = xml::find_entity_end(after) {
                let entity = &after[..semi];
                let decoded = xml::decode_entity(entity, false);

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

/// Normalize a relative EPUB href (`base` + `href`) into safe path components.
///
/// Handles URL encoding, query/fragment suffixes, backslashes, `.`/`..`
/// segments, and rejects paths that escape the extraction root.
fn normalize_href_components(base: &[String], href: &str) -> Result<Vec<String>> {
    let without_fragment = href.split('#').next().unwrap_or(href);
    let without_query = without_fragment.split('?').next().unwrap_or(without_fragment);
    let decoded = percent_encoding::percent_decode_str(without_query).decode_utf8_lossy();
    let normalized = decoded.replace('\\', "/");

    let mut components: Vec<String> = base.to_vec();
    for part in normalized.split('/') {
        match part {
            "" | "." => continue,
            ".." => {
                if components.pop().is_none() {
                    return Err(EpubError::PathTraversal(format!(
                        "Unsafe EPUB href: {}",
                        href
                    )));
                }
            }
            other => {
                if is_unsafe_component(other) {
                    return Err(EpubError::PathTraversal(format!(
                        "Unsafe EPUB href: {}",
                        href
                    )));
                }
                components.push(other.to_string());
            }
        }
    }
    Ok(components)
}

/// Locate a path under `root` matching `components`, falling back to a
/// Unicode/case-folded directory walk when the exact path does not exist.
fn find_case_insensitive(root: &Path, components: &[String]) -> Option<PathBuf> {
    let mut current = root.to_path_buf();
    for component in components {
        let direct = current.join(component);
        if direct.exists() {
            current = direct;
            continue;
        }
        let target_key = normalize_lookup_key(component);
        let entries = fs::read_dir(&current).ok()?;
        let mut best: Option<(std::ffi::OsString, PathBuf)> = None;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if normalize_lookup_key(&name.to_string_lossy()) != target_key {
                continue;
            }
            let replace = match &best {
                Some((best_name, _)) => &name < best_name,
                None => true,
            };
            if replace {
                best = Some((name, entry.path()));
            }
        }
        current = best?.1;
    }
    Some(current)
}

/// Fold case, Arabic/Persian letter variants, tatweel, diacritics, and
/// combining/format characters into a stable lookup key without external
/// Unicode normalization tables.
fn normalize_lookup_key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if is_ignored_lookup_char(ch) {
            continue;
        }
        let folded = match ch {
            '\u{064A}' | '\u{06CC}' | '\u{0649}' | '\u{0626}' => '\u{06CC}',
            '\u{0643}' | '\u{06A9}' | '\u{06AA}' => '\u{06A9}',
            '\u{0629}' | '\u{06C0}' | '\u{06C2}' | '\u{0647}' => '\u{0647}',
            '\u{0622}' | '\u{0623}' | '\u{0625}' | '\u{0671}' => '\u{0627}',
            '\u{0624}' => '\u{0648}',
            other => other,
        };
        for lower in folded.to_lowercase() {
            out.push(lower);
        }
    }
    out
}

/// Characters ignored during filename lookup: tatweel, Arabic diacritics,
/// general combining marks, zero-width/bidi format characters, and BOM.
fn is_ignored_lookup_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x05BF
            | 0x05C1..=0x05C2
            | 0x05C4..=0x05C5
            | 0x05C7
            | 0x0610..=0x061A
            | 0x061C
            | 0x0640
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8
            | 0x06EA..=0x06ED
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2069
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
            | 0xFEFF
    )
}

fn has_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Reject path components that are unsafe on Windows or in general:
/// `..`, drive prefixes, alternate data streams, control/NUL bytes, trailing
/// dots/spaces, and reserved DOS device names.
fn is_unsafe_component(component: &str) -> bool {
    if component.is_empty() || component == "." {
        return false;
    }
    if component == ".." {
        return true;
    }
    if component
        .chars()
        .any(|ch| ch == '\0' || ch == ':' || (ch as u32) < 0x20 || (ch as u32) == 0x7F)
    {
        return true;
    }
    if component.ends_with('.') || component.ends_with(' ') {
        return true;
    }
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return true;
    }
    if let Some(rest) = upper.strip_prefix("COM").or_else(|| upper.strip_prefix("LPT")) {
        if matches!(rest.as_bytes(), [b'1'..=b'9']) {
            return true;
        }
    }
    matches!(
        upper.as_str(),
        "COM\u{00B9}"
            | "COM\u{00B2}"
            | "COM\u{00B3}"
            | "LPT\u{00B9}"
            | "LPT\u{00B2}"
            | "LPT\u{00B3}"
    )
}

/// Create/verify a safe directory chain below a canonical extraction root,
/// rejecting symlinks and non-directory components at every step.
fn ensure_safe_dir(root_canonical: &Path, parts: &[&str], raw_name: &str) -> Result<PathBuf> {
    let mut current = root_canonical.to_path_buf();
    for part in parts {
        let next = current.join(part);
        match fs::symlink_metadata(&next) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(EpubError::PathTraversal(format!(
                        "Unsafe EPUB path: {}",
                        raw_name
                    )));
                }
                current = next;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&next)?;
                current = next;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(current)
}

/// Find the first `.opf` file under `root` (breadth-first, deterministic order)
/// for EPUBs whose `META-INF/container.xml` is missing or points nowhere.
fn find_first_opf(root: &Path) -> Option<PathBuf> {
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> =
        std::collections::VecDeque::new();
    queue.push_back((root.to_path_buf(), 0));
    let mut visited = 0usize;
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_OPF_SCAN_ENTRIES {
                log::warn!(
                    "OPF fallback scan stopped after {} entries",
                    MAX_OPF_SCAN_ENTRIES
                );
                return None;
            }
            children.push(entry.path());
        }
        children.sort();
        for path in children {
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                if depth < MAX_OPF_SCAN_DEPTH {
                    queue.push_back((path, depth + 1));
                }
            } else if metadata.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("opf"))
                    .unwrap_or(false)
            {
                return Some(path);
            }
        }
    }
    None
}

/// Convert an absolute path under `root` into relative path components.
fn relative_components(root: &Path, path: &Path) -> Vec<String> {
    path.strip_prefix(root)
        .map(|relative| {
            relative
                .components()
                .filter_map(|component| component.as_os_str().to_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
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
pub fn path_to_file_url(dir: &Path) -> String {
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

        // No META-INF/container.xml and no OPF package document anywhere.
        zip.finish().unwrap();

        let result = EpubBook::open(&epub_path);
        assert!(matches!(
            result,
            Err(EpubError::Io(_)) | Err(EpubError::InvalidStructure(_)) | Err(EpubError::MissingFile(_))
        ));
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

    fn write_epub(path: &Path, entries: &[(&str, &[u8])]) {
        let file = fs::File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        for (name, data) in entries {
            zip.start_file(*name, FileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    fn minimal_opf(manifest: &str, spine: &str) -> Vec<u8> {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Format Test</dc:title>
    <dc:creator>Test Author</dc:creator>
    <dc:identifier id="bookid">test</dc:identifier>
  </metadata>
  <manifest>{}</manifest>
  <spine>{}</spine>
</package>"#,
            manifest, spine
        )
        .into_bytes()
    }

    fn container_xml(rootfile: &str) -> Vec<u8> {
        format!(
            r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="{}" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
            rootfile
        )
        .into_bytes()
    }

    #[test]
    fn test_missing_spine_item_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("missing_spine.epub");
        let opf = minimal_opf(
            r#"<item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
               <item id="missing" href="missing.xhtml" media-type="application/xhtml+xml"/>
               <item id="ch2" href="ch2.xhtml" media-type="application/xhtml+xml"/>"#,
            r#"<itemref idref="ch1"/><itemref idref="missing"/><itemref idref="ch2"/>"#,
        );
        let container = container_xml("OEBPS/content.opf");
        write_epub(
            &epub_path,
            &[
                ("META-INF/container.xml", &container),
                ("OEBPS/content.opf", &opf),
                ("OEBPS/ch1.xhtml", b"<html><body><h1>First</h1></body></html>"),
                ("OEBPS/ch2.xhtml", b"<html><body><h1>Second</h1></body></html>"),
            ],
        );

        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[0].title, "First");
        assert_eq!(book.chapters[1].title, "Second");
    }

    #[test]
    fn test_itemref_missing_idref_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("bad_itemref.epub");
        let opf = minimal_opf(
            r#"<item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>"#,
            r#"<itemref/><itemref idref="ch1"/>"#,
        );
        let container = container_xml("OEBPS/content.opf");
        write_epub(
            &epub_path,
            &[
                ("META-INF/container.xml", &container),
                ("OEBPS/content.opf", &opf),
                ("OEBPS/ch1.xhtml", b"<html><body><h1>Only</h1></body></html>"),
            ],
        );

        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.chapters.len(), 1);
        assert_eq!(book.chapters[0].title, "Only");
    }

    #[test]
    fn test_media_type_with_parameters_is_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("media_type_param.epub");
        let opf = minimal_opf(
            r#"<item id="ch1" href="ch1.xhtml" media-type="APPLICATION/XHTML+XML; charset=utf-8"/>"#,
            r#"<itemref idref="ch1"/>"#,
        );
        let container = container_xml("OEBPS/content.opf");
        write_epub(
            &epub_path,
            &[
                ("META-INF/container.xml", &container),
                ("OEBPS/content.opf", &opf),
                ("OEBPS/ch1.xhtml", b"<html><body><h1>Param</h1></body></html>"),
            ],
        );

        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.chapters.len(), 1);
        assert_eq!(book.chapters[0].title, "Param");
    }

    #[test]
    fn test_opf_doctype_and_html_entities_are_sanitized() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("entities.epub");
        let opf = br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE package>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test&nbsp;Book &copy; 2026</dc:title>
    <dc:creator>Jane &amp; Co</dc:creator>
    <dc:identifier id="bookid">test</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#;
        let container = container_xml("OEBPS/content.opf");
        write_epub(
            &epub_path,
            &[
                ("META-INF/container.xml", &container),
                ("OEBPS/content.opf", opf),
                ("OEBPS/ch1.xhtml", b"<html><body><h1>Entities</h1></body></html>"),
            ],
        );

        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.title, "Test\u{00A0}Book \u{00A9} 2026");
        assert_eq!(book.author, "Jane & Co");
    }

    #[test]
    fn test_chapter_declared_encoding_is_decoded() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("encoding.epub");
        let opf = minimal_opf(
            r#"<item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>"#,
            r#"<itemref idref="ch1"/>"#,
        );
        let container = container_xml("OEBPS/content.opf");
        let chapter: &[u8] =
            b"<?xml version=\"1.0\" encoding=\"windows-1252\"?><html><body><h1>Caf\xe9</h1><p>na\xefve</p></body></html>";
        write_epub(
            &epub_path,
            &[
                ("META-INF/container.xml", &container),
                ("OEBPS/content.opf", &opf),
                ("OEBPS/ch1.xhtml", chapter),
            ],
        );

        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.chapters[0].title, "Caf\u{00E9}");
        assert!(book.chapters[0].html.contains("na\u{00EF}ve"));
    }

    #[test]
    fn test_extract_heading_handles_unicode_before_heading() {
        let html = "<html><body><p>İstanbul 🚀</p><h1>Über Titel</h1></body></html>";
        assert_eq!(EpubBook::extract_heading(html), Some("Über Titel".to_string()));

        let heading_text = "<h2 class=\"x\">A &amp; B</h2>";
        assert_eq!(
            EpubBook::extract_heading(heading_text),
            Some("A & B".to_string())
        );
    }

    #[test]
    fn test_case_mismatch_and_percent_encoded_href_resolves() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("case.epub");
        let opf = minimal_opf(
            r#"<item id="ch1" href="text/chapter%201.xhtml" media-type="application/xhtml+xml"/>"#,
            r#"<itemref idref="ch1"/>"#,
        );
        let container = container_xml("oebps/CONTENT.opf");
        write_epub(
            &epub_path,
            &[
                ("META-INF/container.xml", &container),
                ("OEBPS/content.opf", &opf),
                ("OEBPS/Text/Chapter 1.xhtml", b"<html><body><h1>Case</h1></body></html>"),
            ],
        );

        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.chapters.len(), 1);
        assert_eq!(book.chapters[0].title, "Case");
    }

    #[test]
    fn test_prefixed_opf_with_bom_parses() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("prefixed.epub");
        let mut opf = vec![0xEF, 0xBB, 0xBF];
        opf.extend_from_slice(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<opf:package version="3.0" xmlns:opf="http://www.idpf.org/2007/opf"
             xmlns:dc="http://purl.org/dc/elements/1.1/" unique-identifier="bookid">
  <opf:metadata>
    <dc:title>Prefixed Book</dc:title>
    <dc:creator>Prefixed Author</dc:creator>
    <dc:identifier id="bookid">test</dc:identifier>
  </opf:metadata>
  <opf:manifest>
    <opf:item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </opf:manifest>
  <opf:spine><opf:itemref idref="ch1"/></opf:spine>
</opf:package>"#,
        );
        let container = container_xml("OEBPS/content.opf");
        write_epub(
            &epub_path,
            &[
                ("META-INF/container.xml", &container),
                ("OEBPS/content.opf", &opf),
                ("OEBPS/ch1.xhtml", b"<html><body><h1>Prefixed</h1></body></html>"),
            ],
        );

        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.title, "Prefixed Book");
        assert_eq!(book.author, "Prefixed Author");
        assert_eq!(book.chapters[0].title, "Prefixed");
    }

    #[test]
    fn test_missing_container_falls_back_to_opf_scan() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("no_container.epub");
        let opf = minimal_opf(
            r#"<item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>"#,
            r#"<itemref idref="ch1"/>"#,
        );
        write_epub(
            &epub_path,
            &[
                ("OEBPS/content.opf", &opf),
                ("OEBPS/ch1.xhtml", b"<html><body><h1>Fallback</h1></body></html>"),
            ],
        );

        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.title, "Format Test");
        assert_eq!(book.chapters.len(), 1);
        assert_eq!(book.chapters[0].title, "Fallback");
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

    #[test]
    fn test_rejects_unsafe_windows_components() {
        let bad = [
            "..",
            "C:",
            "C:evil",
            "file.txt:stream",
            "CON",
            "con.txt",
            "PRN",
            "AUX.log",
            "NUL",
            "COM1",
            "com9.xhtml",
            "LPT1",
            "trailing.",
            "trailing ",
            "bad\0name",
            "control\u{1}",
        ];
        for component in bad {
            assert!(
                is_unsafe_component(component),
                "expected rejection for {component:?}"
            );
        }
        let good = [
            "",
            ".",
            "OEBPS",
            "chapter1.xhtml",
            "file name.xhtml",
            "a.b.c",
            "COM10",
            "console.txt",
            "CONIN",
            "images",
        ];
        for component in good {
            assert!(
                !is_unsafe_component(component),
                "expected acceptance for {component:?}"
            );
        }
    }

    #[test]
    fn test_extract_rejects_windows_unsafe_paths() {
        for bad in [
            "OEBPS/file.txt:stream",
            "OEBPS/CON.txt",
            "OEBPS/trailing.",
            "C:/evil.xhtml",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let epub_path = dir.path().join("unsafe.epub");
            write_epub(&epub_path, &[(bad, b"x")]);
            let result = EpubBook::open(&epub_path);
            assert!(
                matches!(result, Err(EpubError::PathTraversal(_))),
                "expected traversal error for {bad:?}, got {result:?}"
            );
        }
    }

    #[test]
    fn test_persian_arabic_lookup_normalization() {
        assert_eq!(
            normalize_lookup_key("\u{0643}\u{062A}\u{0627}\u{0628}\u{064A}"),
            normalize_lookup_key("\u{06A9}\u{0650}\u{062A}\u{0627}\u{0628}\u{06CC}")
        );
        assert_eq!(
            normalize_lookup_key("\u{0645}\u{062F}\u{0631}\u{0633}\u{0629}"),
            normalize_lookup_key("\u{0645}\u{062F}\u{0631}\u{0633}\u{0647}")
        );
        assert_eq!(
            normalize_lookup_key("\u{0640}\u{0645}\u{200C}\u{0644}"),
            normalize_lookup_key("\u{0645}\u{0644}")
        );

        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("persian.epub");
        let opf = minimal_opf(
            "<item id=\"ch1\" href=\"\u{06A9}\u{0650}\u{062A}\u{0627}\u{0628}\u{06CC}.xhtml\" media-type=\"application/xhtml+xml\"/>",
            "<itemref idref=\"ch1\"/>",
        );
        let container = container_xml("OEBPS/content.opf");
        write_epub(
            &epub_path,
            &[
                ("META-INF/container.xml", &container),
                ("OEBPS/content.opf", &opf),
                (
                    "OEBPS/\u{0643}\u{062A}\u{0627}\u{0628}\u{064A}.xhtml",
                    b"<html><body><h1>Persian</h1></body></html>",
                ),
            ],
        );
        let book = EpubBook::open(&epub_path).unwrap();
        assert_eq!(book.chapters.len(), 1);
        assert_eq!(book.chapters[0].title, "Persian");
    }

    #[test]
    fn test_extract_enforces_entry_and_size_limits() {
        let dir = tempfile::tempdir().unwrap();
        let epub_path = dir.path().join("limits.epub");
        write_epub(&epub_path, &[("a.txt", b"12345"), ("b.txt", b"67890")]);

        let base = ExtractLimits {
            max_archive_bytes: 4096,
            max_entries: 10,
            max_entry_bytes: 1024,
            max_total_bytes: 1024,
        };

        let entry_limit = dir.path().join("out-entries");
        let result = EpubBook::extract_epub_with_limits(
            &epub_path,
            &entry_limit,
            ExtractLimits {
                max_entries: 1,
                ..base
            },
        );
        assert!(matches!(result, Err(EpubError::InvalidStructure(_))));

        let size_limit = dir.path().join("out-entry-size");
        let result = EpubBook::extract_epub_with_limits(
            &epub_path,
            &size_limit,
            ExtractLimits {
                max_entry_bytes: 4,
                ..base
            },
        );
        assert!(matches!(result, Err(EpubError::InvalidStructure(_))));
        assert!(!size_limit.join("a.txt").exists());

        let total_limit = dir.path().join("out-total-size");
        let result = EpubBook::extract_epub_with_limits(
            &epub_path,
            &total_limit,
            ExtractLimits {
                max_total_bytes: 7,
                ..base
            },
        );
        assert!(matches!(result, Err(EpubError::InvalidStructure(_))));
        assert!(total_limit.join("a.txt").exists());
        assert!(!total_limit.join("b.txt").exists());

        let archive_limit = dir.path().join("out-archive-size");
        let result = EpubBook::extract_epub_with_limits(
            &epub_path,
            &archive_limit,
            ExtractLimits {
                max_archive_bytes: 10,
                ..base
            },
        );
        assert!(matches!(result, Err(EpubError::InvalidStructure(_))));
    }

    #[test]
    fn test_read_file_limited_enforces_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chapter.xhtml");
        fs::write(&path, b"1234567890").unwrap();
        assert_eq!(
            read_file_limited(&path, 10).unwrap(),
            Some(b"1234567890".to_vec())
        );
        assert_eq!(read_file_limited(&path, 9).unwrap(), None);
    }
}