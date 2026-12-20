//! File-based store backend for desktop/testing

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::{Mark, ReadingProgress, Result, StoreBackend, StoreError, StoreConfig};

#[cfg(not(target_os = "android"))]
fn default_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("hbook")
}

/// Android builds persist through the JNI store bridge, never the desktop file store.
#[cfg(target_os = "android")]
fn default_data_dir() -> PathBuf {
    PathBuf::from(".").join("hbook")
}

/// File-based store backend using JSON files
#[derive(Debug)]
pub struct FileStore {
    data_dir: PathBuf,
    namespace: String,
    // In-memory cache with periodic flush
    cache: Arc<RwLock<FileStoreCache>>,
}

#[derive(Debug, Default)]
struct FileStoreCache {
    progress: HashMap<String, ReadingProgress>,
    marks: HashMap<String, Vec<Mark>>,
    dirty: bool,
}

impl FileStore {
    /// Create a new file store with the given configuration
    pub fn new(config: StoreConfig) -> Result<Self> {
        let data_dir = config.data_dir.unwrap_or_else(default_data_dir);

        fs::create_dir_all(&data_dir)?;

        let store = Self {
            data_dir,
            namespace: config.namespace,
            cache: Arc::new(RwLock::new(FileStoreCache::default())),
        };

        // Load existing data
        store.load()?;

        Ok(store)
    }

    /// Create a file store in a specific directory (for testing)
    pub fn new_in_dir<P: AsRef<Path>>(dir: P) -> Result<Self> {
        Self::new(StoreConfig {
            data_dir: Some(dir.as_ref().to_path_buf()),
            namespace: "hbook".to_string(),
        })
    }

    fn progress_path(&self) -> PathBuf {
        self.data_dir.join(format!("{}_progress.json", self.namespace))
    }

    fn marks_path(&self) -> PathBuf {
        self.data_dir.join(format!("{}_marks.json", self.namespace))
    }

    fn load(&self) -> Result<()> {
        let mut cache = self.cache.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;

        // Load progress
        let progress_path = self.progress_path();
        if progress_path.exists() {
            let content = fs::read_to_string(&progress_path)?;
            cache.progress = serde_json::from_str(&content).unwrap_or_default();
        }

        // Load marks
        let marks_path = self.marks_path();
        if marks_path.exists() {
            let content = fs::read_to_string(&marks_path)?;
            cache.marks = serde_json::from_str(&content).unwrap_or_default();
        }

        Ok(())
    }

    fn flush(&self) -> Result<()> {
        let mut cache = self.cache.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;

        if !cache.dirty {
            return Ok(());
        }

        // Write progress
        let progress_json = serde_json::to_string_pretty(&cache.progress)?;
        fs::write(self.progress_path(), progress_json)?;

        // Write marks
        let marks_json = serde_json::to_string_pretty(&cache.marks)?;
        fs::write(self.marks_path(), marks_json)?;

        cache.dirty = false;
        Ok(())
    }
}

impl StoreBackend for FileStore {
    fn save_progress(&self, book_key: &str, progress: &ReadingProgress) -> Result<()> {
        let mut cache = self.cache.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        cache.progress.insert(book_key.to_string(), progress.clone());
        cache.dirty = true;
        // Flush immediately for durability
        drop(cache);
        self.flush()
    }

    fn get_progress(&self, book_key: &str) -> ReadingProgress {
        let cache = self.cache.read().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string())).ok();
        cache.and_then(|c| c.progress.get(book_key).cloned()).unwrap_or_default()
    }

    fn save_mark(&self, book_key: &str, mark: &Mark) -> Result<()> {
        let mut cache = self.cache.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        cache.marks.entry(book_key.to_string()).or_default().push(mark.clone());
        cache.dirty = true;
        drop(cache);
        self.flush()
    }

    fn get_marks(&self, book_key: &str) -> Vec<Mark> {
        let cache = self.cache.read().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string())).ok();
        cache.and_then(|c| c.marks.get(book_key).cloned()).unwrap_or_default()
    }

    fn clear_book(&self, book_key: &str) -> Result<()> {
        let mut cache = self.cache.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        cache.progress.remove(book_key);
        cache.marks.remove(book_key);
        cache.dirty = true;
        drop(cache);
        self.flush()
    }

    fn clear_all(&self) -> Result<()> {
        let mut cache = self.cache.write().map_err(|_| StoreError::InvalidKey("lock poisoned".to_string()))?;
        cache.progress.clear();
        cache.marks.clear();
        cache.dirty = true;
        drop(cache);
        self.flush()
    }
}

impl Drop for FileStore {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mark, MarkType, ReadingProgress, StoreBackend};
    use tempfile::tempdir;

    #[test]
    fn test_file_store_basic() {
        let dir = tempdir().unwrap();
        let store = FileStore::new_in_dir(dir.path()).unwrap();

        store.save_progress("book1", &ReadingProgress { chapter: 2, scroll_y: 100 }).unwrap();
        let progress = store.get_progress("book1");
        assert_eq!(progress.chapter, 2);
        assert_eq!(progress.scroll_y, 100);
    }

    #[test]
    fn test_file_store_persistence() {
        let dir = tempdir().unwrap();

        // Create store and save data
        {
            let store = FileStore::new_in_dir(dir.path()).unwrap();
            store.save_progress("book1", &ReadingProgress { chapter: 5, scroll_y: 250 }).unwrap();
            store.save_mark("book1", &Mark::new(MarkType::Highlight, "Persistent text".to_string(), None)).unwrap();
        }

        // Create new store instance and verify data persists
        {
            let store = FileStore::new_in_dir(dir.path()).unwrap();
            let progress = store.get_progress("book1");
            assert_eq!(progress.chapter, 5);
            assert_eq!(progress.scroll_y, 250);

            let marks = store.get_marks("book1");
            assert_eq!(marks.len(), 1);
            assert_eq!(marks[0].text, "Persistent text");
        }
    }

    #[test]
    fn test_file_store_marks() {
        let dir = tempdir().unwrap();
        let store = FileStore::new_in_dir(dir.path()).unwrap();

        store.save_mark("book1", &Mark::new(MarkType::Note, "Text".to_string(), Some("My note".to_string()))).unwrap();
        store.save_mark("book1", &Mark::new(MarkType::Quote, "Quote text".to_string(), None)).unwrap();

        let marks = store.get_marks("book1");
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].type_, MarkType::Note);
        assert_eq!(marks[0].note, Some("My note".to_string()));
        assert_eq!(marks[1].type_, MarkType::Quote);
    }

    #[test]
    fn test_file_store_clear() {
        let dir = tempdir().unwrap();
        let store = FileStore::new_in_dir(dir.path()).unwrap();

        store.save_progress("book1", &ReadingProgress { chapter: 3, scroll_y: 100 }).unwrap();
        store.save_mark("book1", &Mark::new(MarkType::Highlight, "Text".to_string(), None)).unwrap();

        store.clear_book("book1").unwrap();

        assert_eq!(store.get_progress("book1").chapter, 0);
        assert!(store.get_marks("book1").is_empty());
    }

    #[test]
    fn test_file_store_isolation() {
        let dir = tempdir().unwrap();
        let store = FileStore::new_in_dir(dir.path()).unwrap();

        store.save_progress("book1", &ReadingProgress { chapter: 1, scroll_y: 10 }).unwrap();
        store.save_progress("book2", &ReadingProgress { chapter: 2, scroll_y: 20 }).unwrap();

        assert_eq!(store.get_progress("book1").chapter, 1);
        assert_eq!(store.get_progress("book2").chapter, 2);
    }
}