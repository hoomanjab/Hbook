//! In-memory store backend for testing

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::{Mark, ReadingProgress, Result, StoreBackend, StoreError};

/// Thread-safe in-memory store backend
#[derive(Debug, Clone, Default)]
pub struct MemoryStore {
    data: Arc<RwLock<MemoryData>>,
}

#[derive(Debug, Default)]
struct MemoryData {
    progress: HashMap<String, ReadingProgress>,
    marks: HashMap<String, Vec<Mark>>,
}

impl MemoryStore {
    /// Create a new empty memory store
    pub fn new() -> Self {
        Self::default()
    }
}

impl StoreBackend for MemoryStore {
    fn save_progress(&self, book_key: &str, progress: &ReadingProgress) -> Result<()> {
        let mut data = self.data.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        data.progress.insert(book_key.to_string(), progress.clone());
        Ok(())
    }

    fn get_progress(&self, book_key: &str) -> ReadingProgress {
        let data = self.data.read().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string())).ok();
        data.and_then(|d| d.progress.get(book_key).cloned()).unwrap_or_default()
    }

    fn save_mark(&self, book_key: &str, mark: &Mark) -> Result<()> {
        let mut data = self.data.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        data.marks.entry(book_key.to_string()).or_default().push(mark.clone());
        Ok(())
    }

    fn get_marks(&self, book_key: &str) -> Vec<Mark> {
        let data = self.data.read().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string())).ok();
        data.and_then(|d| d.marks.get(book_key).cloned()).unwrap_or_default()
    }

    fn clear_book(&self, book_key: &str) -> Result<()> {
        let mut data = self.data.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        data.progress.remove(book_key);
        data.marks.remove(book_key);
        Ok(())
    }

    fn clear_all(&self) -> Result<()> {
        let mut data = self.data.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        data.progress.clear();
        data.marks.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mark, MarkType, ReadingProgress, StoreBackend};

    #[test]
    fn test_memory_store_basic() {
        let store = MemoryStore::new();

        store.save_progress("book1", &ReadingProgress { chapter: 2, scroll_y: 100 }).unwrap();
        let progress = store.get_progress("book1");
        assert_eq!(progress.chapter, 2);
        assert_eq!(progress.scroll_y, 100);
    }

    #[test]
    fn test_memory_store_marks() {
        let store = MemoryStore::new();

        store.save_mark("book1", &Mark::new(MarkType::Highlight, "Text 1".to_string(), None)).unwrap();
        store.save_mark("book1", &Mark::new(MarkType::Note, "Text 2".to_string(), Some("Note".to_string()))).unwrap();

        let marks = store.get_marks("book1");
        assert_eq!(marks.len(), 2);
    }

    #[test]
    fn test_memory_store_isolation() {
        let store = MemoryStore::new();

        store.save_progress("book1", &ReadingProgress { chapter: 1, scroll_y: 50 }).unwrap();
        store.save_progress("book2", &ReadingProgress { chapter: 5, scroll_y: 200 }).unwrap();

        assert_eq!(store.get_progress("book1").chapter, 1);
        assert_eq!(store.get_progress("book2").chapter, 5);
    }

    #[test]
    fn test_memory_store_clear() {
        let store = MemoryStore::new();

        store.save_progress("book1", &ReadingProgress { chapter: 3, scroll_y: 100 }).unwrap();
        store.save_mark("book1", &Mark::new(MarkType::Highlight, "Text".to_string(), None)).unwrap();

        store.clear_book("book1").unwrap();

        assert_eq!(store.get_progress("book1").chapter, 0);
        assert!(store.get_marks("book1").is_empty());
    }

    #[test]
    fn test_memory_store_clear_all() {
        let store = MemoryStore::new();

        store.save_progress("book1", &ReadingProgress { chapter: 1, scroll_y: 10 }).unwrap();
        store.save_progress("book2", &ReadingProgress { chapter: 2, scroll_y: 20 }).unwrap();

        store.clear_all().unwrap();

        assert_eq!(store.get_progress("book1").chapter, 0);
        assert_eq!(store.get_progress("book2").chapter, 0);
    }

    #[test]
    fn test_memory_store_clone() {
        let store1 = MemoryStore::new();
        let store2 = store1.clone();

        store1.save_progress("book1", &ReadingProgress { chapter: 7, scroll_y: 300 }).unwrap();

        // Cloned store shares the same data
        assert_eq!(store2.get_progress("book1").chapter, 7);
    }
}