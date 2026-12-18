//! # hbook-store
//!
//! Persistent storage for reading positions, notes, highlights, and quotes.
//!
//! This crate provides a platform-agnostic storage abstraction. On Android,
//! it uses SharedPreferences via JNI. On desktop/test, it uses a file-based
//! JSON store.
//!
//! # Safety
//!
//! This crate is `#![forbid(unsafe_code)]`.
//!
//! # Example
//!
//! ```rust,no_run
//! use hbook_store::{Store, StoreConfig, ReadingProgress, Mark, MarkType};
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let store = Store::new(StoreConfig::default())?;
//!
//!     // Save reading progress
//!     store.save_progress("book1", ReadingProgress { chapter: 3, scroll_y: 150 })?;
//!
//!     // Save a highlight
//!     store.save_mark("book1", Mark {
//!         type_: MarkType::Highlight,
//!         text: "It was the best of times...".to_string(),
//!         note: None,
//!         timestamp: chrono::Utc::now(),
//!     })?;
//!
//!     // Load progress
//!     let progress = store.get_progress("book1");
//!     println!("Chapter: {}, Scroll: {}", progress.chapter, progress.scroll_y);
//!
//!     Ok(())
//! }
//! ```

#![forbid(unsafe_code)]
#![warn(
    missing_docs,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::cargo
)]
#![allow(
    clippy::module_name_repetitions,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc
)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub mod android;
pub mod file;
pub mod memory;

pub use android::AndroidStore;
pub use file::FileStore;
pub use memory::MemoryStore;

/// Errors that can occur during store operations
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Store not initialized")]
    NotInitialized,

    #[error("Invalid key: {0}")]
    InvalidKey(String),
}

/// Result type for store operations
pub type Result<T> = std::result::Result<T, StoreError>;

/// Reading progress for a book
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReadingProgress {
    /// Chapter index (0-based)
    pub chapter: i32,
    /// Vertical scroll position in pixels
    pub scroll_y: i32,
}

impl Default for ReadingProgress {
    fn default() -> Self {
        Self { chapter: 0, scroll_y: 0 }
    }
}

/// Type of mark (note, highlight, quote)
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkType {
    Note,
    Highlight,
    Quote,
}

impl std::fmt::Display for MarkType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MarkType::Note => write!(f, "Note"),
            MarkType::Highlight => write!(f, "Highlight"),
            MarkType::Quote => write!(f, "Quote"),
        }
    }
}

/// A saved mark (note, highlight, or quote)
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Mark {
    /// Type of mark
    #[serde(rename = "type")]
    pub type_: MarkType,
    /// Selected text
    pub text: String,
    /// Optional note text (for notes)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When the mark was created (Unix timestamp milliseconds)
    pub timestamp: i64,
}

impl Mark {
    /// Create a new mark
    pub fn new(type_: MarkType, text: String, note: Option<String>) -> Self {
        Self {
            type_,
            text,
            note,
            timestamp: chrono::Utc::now().timestamp_millis(),
        }
    }
}

/// Configuration for store initialization
#[derive(Debug, Clone)]
pub struct StoreConfig {
    /// Storage directory (for file-based stores)
    pub data_dir: Option<PathBuf>,
    /// Store identifier/namespace
    pub namespace: String,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            data_dir: None,
            namespace: "hbook".to_string(),
        }
    }
}

/// Trait for storage backends
pub trait StoreBackend: Send + Sync {
    /// Save reading progress for a book
    fn save_progress(&self, book_key: &str, progress: &ReadingProgress) -> Result<()>;

    /// Get reading progress for a book
    fn get_progress(&self, book_key: &str) -> ReadingProgress;

    /// Save a mark (note, highlight, quote)
    fn save_mark(&self, book_key: &str, mark: &Mark) -> Result<()>;

    /// Get all marks for a book
    fn get_marks(&self, book_key: &str) -> Vec<Mark>;

    /// Clear all data for a book
    fn clear_book(&self, book_key: &str) -> Result<()>;

    /// Clear all data
    fn clear_all(&self) -> Result<()>;
}

/// High-level store interface
pub struct Store<B: StoreBackend> {
    backend: B,
}

impl<B: StoreBackend> Store<B> {
    /// Create a new store with the given backend
    pub fn new(backend: B) -> Self {
        Self { backend }
    }

    /// Save reading progress for a book
    pub fn save_progress(&self, book_key: &str, progress: ReadingProgress) -> Result<()> {
        self.backend.save_progress(book_key, &progress)
    }

    /// Get reading progress for a book
    pub fn get_progress(&self, book_key: &str) -> ReadingProgress {
        self.backend.get_progress(book_key)
    }

    /// Save a mark (note, highlight, quote)
    pub fn save_mark(&self, book_key: &str, mark: Mark) -> Result<()> {
        self.backend.save_mark(book_key, &mark)
    }

    /// Get all marks for a book
    pub fn get_marks(&self, book_key: &str) -> Vec<Mark> {
        self.backend.get_marks(book_key)
    }

    /// Clear all data for a book
    pub fn clear_book(&self, book_key: &str) -> Result<()> {
        self.backend.clear_book(book_key)
    }

    /// Clear all data
    pub fn clear_all(&self) -> Result<()> {
        self.backend.clear_all()
    }
}

// Re-export chrono for Mark::new
pub use chrono;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryStore;

    #[test]
    fn test_reading_progress_default() {
        let progress = ReadingProgress::default();
        assert_eq!(progress.chapter, 0);
        assert_eq!(progress.scroll_y, 0);
    }

    #[test]
    fn test_mark_creation() {
        let mark = Mark::new(MarkType::Highlight, "Selected text".to_string(), None);
        assert_eq!(mark.type_, MarkType::Highlight);
        assert_eq!(mark.text, "Selected text");
        assert_eq!(mark.note, None);
        assert!(mark.timestamp > 0);
    }

    #[test]
    fn test_mark_with_note() {
        let mark = Mark::new(
            MarkType::Note,
            "Selected text".to_string(),
            Some("My note".to_string()),
        );
        assert_eq!(mark.type_, MarkType::Note);
        assert_eq!(mark.note, Some("My note".to_string()));
    }

    #[test]
    fn test_memory_store() {
        let backend = MemoryStore::new();
        let store = Store::new(backend);

        // Test progress
        store.save_progress("book1", ReadingProgress { chapter: 3, scroll_y: 150 }).unwrap();
        let progress = store.get_progress("book1");
        assert_eq!(progress.chapter, 3);
        assert_eq!(progress.scroll_y, 150);

        // Test marks
        store.save_mark("book1", Mark::new(MarkType::Highlight, "Text".to_string(), None)).unwrap();
        store.save_mark("book1", Mark::new(MarkType::Note, "Text".to_string(), Some("Note".to_string()))).unwrap();
        let marks = store.get_marks("book1");
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].type_, MarkType::Highlight);
        assert_eq!(marks[1].type_, MarkType::Note);
        assert_eq!(marks[1].note, Some("Note".to_string()));

        // Test clear
        store.clear_book("book1").unwrap();
        assert_eq!(store.get_progress("book1").chapter, 0);
        assert!(store.get_marks("book1").is_empty());
    }

    #[test]
    fn test_mark_type_display() {
        assert_eq!(MarkType::Note.to_string(), "Note");
        assert_eq!(MarkType::Highlight.to_string(), "Highlight");
        assert_eq!(MarkType::Quote.to_string(), "Quote");
    }

    #[test]
    fn test_mark_serialization() {
        let mark = Mark::new(MarkType::Highlight, "Test".to_string(), Some("Note".to_string()));
        let json = serde_json::to_string(&mark).unwrap();
        let deserialized: Mark = serde_json::from_str(&json).unwrap();
        assert_eq!(mark, deserialized);
    }
}