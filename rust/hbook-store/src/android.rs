//! Android SharedPreferences store backend (JNI stub)
//!
//! This module provides the interface for Android's SharedPreferences.
//! The actual JNI implementation lives in the hbook-jni crate.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::{Mark, ReadingProgress, Result, StoreBackend, StoreError};

/// Android store backend - uses in-memory fallback when not on Android
/// The real implementation is called via JNI from Kotlin
#[derive(Debug, Clone, Default)]
pub struct AndroidStore {
    // Fallback for non-Android targets (testing)
    fallback: Arc<RwLock<AndroidFallback>>,
}

#[derive(Debug, Default)]
struct AndroidFallback {
    progress: HashMap<String, ReadingProgress>,
    marks: HashMap<String, Vec<Mark>>,
}

impl AndroidStore {
    /// Create a new Android store (uses fallback on non-Android)
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the JNI bridge (called from Kotlin during initialization)
    /// This is a no-op in the Rust library; the bridge is set up in hbook-jni
    pub fn set_jni_bridge(&self, _bridge: impl AndroidStoreBridge) {
        // The actual JNI calls are made from Kotlin side
        // This exists for API compatibility
    }
}

/// Bridge trait for JNI callbacks from Kotlin
/// Implement this in the hbook-jni crate
pub trait AndroidStoreBridge: Send + Sync {
    /// Persist reading progress for a book
    fn save_progress(&self, book_key: &str, chapter: i32, scroll_y: i32) -> Result<()>;
    /// Read reading progress for a book
    fn get_progress(&self, book_key: &str) -> (i32, i32);
    /// Persist a mark for a book
    fn save_mark(&self, book_key: &str, mark_type: &str, text: &str, note: &str, timestamp: i64) -> Result<()>;
    /// Read all marks for a book
    fn get_marks(&self, book_key: &str) -> Vec<StoredMark>;
    /// Remove all data for a single book
    fn clear_book(&self, book_key: &str) -> Result<()>;
    /// Remove all data for all books
    fn clear_all(&self) -> Result<()>;
}

/// Mark data returned from Android
#[derive(Debug, Clone)]
pub struct StoredMark {
    /// Mark type name (`Note`, `Highlight`, or `Quote`)
    pub type_: String,
    /// Selected text
    pub text: String,
    /// Optional note text
    pub note: String,
    /// Creation timestamp in Unix milliseconds
    pub timestamp: i64,
}

impl StoreBackend for AndroidStore {
    fn save_progress(&self, book_key: &str, progress: &ReadingProgress) -> Result<()> {
        // Try fallback first (for testing)
        let mut fallback = self.fallback.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        fallback.progress.insert(book_key.to_string(), progress.clone());
        Ok(())
    }

    fn get_progress(&self, book_key: &str) -> ReadingProgress {
        let fallback = self.fallback.read().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string())).ok();
        fallback.and_then(|f| f.progress.get(book_key).cloned()).unwrap_or_default()
    }

    fn save_mark(&self, book_key: &str, mark: &Mark) -> Result<()> {
        let mut fallback = self.fallback.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        fallback.marks.entry(book_key.to_string()).or_default().push(mark.clone());
        Ok(())
    }

    fn get_marks(&self, book_key: &str) -> Vec<Mark> {
        let fallback = self.fallback.read().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string())).ok();
        fallback.and_then(|f| f.marks.get(book_key).cloned()).unwrap_or_default()
    }

    fn clear_book(&self, book_key: &str) -> Result<()> {
        let mut fallback = self.fallback.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        fallback.progress.remove(book_key);
        fallback.marks.remove(book_key);
        Ok(())
    }

    fn clear_all(&self) -> Result<()> {
        let mut fallback = self.fallback.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        fallback.progress.clear();
        fallback.marks.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mark, MarkType, ReadingProgress, StoreBackend};

    #[test]
    fn test_android_store_fallback() {
        let store = AndroidStore::new();

        store.save_progress("book1", &ReadingProgress { chapter: 2, scroll_y: 100 }).unwrap();
        let progress = store.get_progress("book1");
        assert_eq!(progress.chapter, 2);
        assert_eq!(progress.scroll_y, 100);
    }

    #[test]
    fn test_android_store_marks() {
        let store = AndroidStore::new();

        store.save_mark("book1", &Mark::new(MarkType::Highlight, "Text".to_string(), None)).unwrap();
        let marks = store.get_marks("book1");
        assert_eq!(marks.len(), 1);
    }
}