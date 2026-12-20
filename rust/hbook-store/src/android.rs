//! Android store backend (JNI-bridged)
//!
//! This module provides the interface for Android's SharedPreferences.
//! The actual JNI implementation lives in the hbook-jni crate; without a
//! bridge attached it keeps an in-memory fallback for tests.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, RwLock};

use crate::{Mark, MarkType, ReadingProgress, Result, StoreBackend, StoreError};

/// Android store backend.
///
/// When constructed with a JNI bridge, every operation is forwarded to the
/// Kotlin SharedPreferences callbacks. Without a bridge (host tests, fallback)
/// it keeps an in-memory copy instead.
#[derive(Clone, Default)]
pub struct AndroidStore {
    bridge: Option<Arc<dyn AndroidStoreBridge>>,
    // Fallback for non-Android targets (testing)
    fallback: Arc<RwLock<AndroidFallback>>,
}

impl fmt::Debug for AndroidStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AndroidStore")
            .field("bridge", &self.bridge.is_some())
            .finish()
    }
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

    /// Create an Android store that forwards operations to a JNI bridge.
    pub fn with_bridge(bridge: Arc<dyn AndroidStoreBridge>) -> Self {
        Self {
            bridge: Some(bridge),
            fallback: Arc::new(RwLock::new(AndroidFallback::default())),
        }
    }

    /// Set the JNI bridge (called from Kotlin during initialization)
    /// This is a no-op in the Rust library; the bridge is set up in hbook-jni
    pub fn set_jni_bridge(&self, _bridge: impl AndroidStoreBridge) {
        // The actual JNI calls are made from Kotlin side
        // This exists for API compatibility
    }
}

/// Convert a mark read from SharedPreferences into a domain [`Mark`].
fn stored_to_mark(stored: StoredMark) -> Mark {
    let type_ = match stored.type_.as_str() {
        "Highlight" => MarkType::Highlight,
        "Quote" => MarkType::Quote,
        _ => MarkType::Note,
    };
    Mark {
        type_,
        text: stored.text,
        note: if stored.note.is_empty() {
            None
        } else {
            Some(stored.note)
        },
        timestamp: stored.timestamp,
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
        if let Some(bridge) = &self.bridge {
            return bridge.save_progress(book_key, progress.chapter, progress.scroll_y);
        }
        // Fallback for non-Android targets (testing)
        let mut fallback = self.fallback.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        fallback.progress.insert(book_key.to_string(), progress.clone());
        Ok(())
    }

    fn get_progress(&self, book_key: &str) -> ReadingProgress {
        if let Some(bridge) = &self.bridge {
            let (chapter, scroll_y) = bridge.get_progress(book_key);
            return ReadingProgress { chapter, scroll_y };
        }
        let fallback = self.fallback.read().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string())).ok();
        fallback.and_then(|f| f.progress.get(book_key).cloned()).unwrap_or_default()
    }

    fn save_mark(&self, book_key: &str, mark: &Mark) -> Result<()> {
        if let Some(bridge) = &self.bridge {
            return bridge.save_mark(
                book_key,
                &mark.type_.to_string(),
                &mark.text,
                mark.note.as_deref().unwrap_or(""),
                mark.timestamp,
            );
        }
        let mut fallback = self.fallback.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        fallback.marks.entry(book_key.to_string()).or_default().push(mark.clone());
        Ok(())
    }

    fn get_marks(&self, book_key: &str) -> Vec<Mark> {
        if let Some(bridge) = &self.bridge {
            return bridge
                .get_marks(book_key)
                .into_iter()
                .map(stored_to_mark)
                .collect();
        }
        let fallback = self.fallback.read().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string())).ok();
        fallback.and_then(|f| f.marks.get(book_key).cloned()).unwrap_or_default()
    }

    fn clear_book(&self, book_key: &str) -> Result<()> {
        if let Some(bridge) = &self.bridge {
            return bridge.clear_book(book_key);
        }
        let mut fallback = self.fallback.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        fallback.progress.remove(book_key);
        fallback.marks.remove(book_key);
        Ok(())
    }

    fn clear_all(&self) -> Result<()> {
        if let Some(bridge) = &self.bridge {
            return bridge.clear_all();
        }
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

    struct MockBridge {
        progress: std::sync::Mutex<Option<(i32, i32)>>,
        marks: std::sync::Mutex<Vec<StoredMark>>,
        cleared: std::sync::atomic::AtomicBool,
    }

    impl AndroidStoreBridge for MockBridge {
        fn save_progress(&self, _book_key: &str, chapter: i32, scroll_y: i32) -> Result<()> {
            *self.progress.lock().unwrap() = Some((chapter, scroll_y));
            Ok(())
        }

        fn get_progress(&self, _book_key: &str) -> (i32, i32) {
            self.progress.lock().unwrap().unwrap_or((0, 0))
        }

        fn save_mark(
            &self,
            _book_key: &str,
            mark_type: &str,
            text: &str,
            note: &str,
            timestamp: i64,
        ) -> Result<()> {
            self.marks.lock().unwrap().push(StoredMark {
                type_: mark_type.to_string(),
                text: text.to_string(),
                note: note.to_string(),
                timestamp,
            });
            Ok(())
        }

        fn get_marks(&self, _book_key: &str) -> Vec<StoredMark> {
            self.marks.lock().unwrap().clone()
        }

        fn clear_book(&self, _book_key: &str) -> Result<()> {
            *self.progress.lock().unwrap() = None;
            self.marks.lock().unwrap().clear();
            Ok(())
        }

        fn clear_all(&self) -> Result<()> {
            self.cleared.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn test_android_store_with_bridge_delegates_calls() {
        let bridge = Arc::new(MockBridge {
            progress: std::sync::Mutex::new(None),
            marks: std::sync::Mutex::new(Vec::new()),
            cleared: std::sync::atomic::AtomicBool::new(false),
        });
        let store = AndroidStore::with_bridge(bridge.clone());

        store
            .save_progress("book1", &ReadingProgress { chapter: 3, scroll_y: 42 })
            .unwrap();
        assert_eq!(store.get_progress("book1"), ReadingProgress { chapter: 3, scroll_y: 42 });

        let mark = Mark::new(MarkType::Highlight, "Quote".to_string(), Some("Note".to_string()));
        store.save_mark("book1", &mark).unwrap();
        let marks = store.get_marks("book1");
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].type_, MarkType::Highlight);
        assert_eq!(marks[0].text, "Quote");
        assert_eq!(marks[0].note, Some("Note".to_string()));
        assert_eq!(marks[0].timestamp, mark.timestamp);

        store.clear_book("book1").unwrap();
        assert_eq!(store.get_progress("book1"), ReadingProgress::default());
        assert!(store.get_marks("book1").is_empty());

        store.clear_all().unwrap();
        assert!(bridge.cleared.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn test_stored_to_mark_type_mapping() {
        let stored = |type_: &str, note: &str| StoredMark {
            type_: type_.to_string(),
            text: "t".to_string(),
            note: note.to_string(),
            timestamp: 7,
        };
        assert_eq!(stored_to_mark(stored("Highlight", "")).type_, MarkType::Highlight);
        assert_eq!(stored_to_mark(stored("Quote", "")).type_, MarkType::Quote);
        assert_eq!(stored_to_mark(stored("Note", "n")).type_, MarkType::Note);
        assert_eq!(stored_to_mark(stored("Unknown", "")).type_, MarkType::Note);
        assert_eq!(stored_to_mark(stored("Highlight", "")).note, None);
        assert_eq!(stored_to_mark(stored("Note", "n")).note, Some("n".to_string()));
    }
}