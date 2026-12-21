//! JNI bindings for EPUB functionality

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use hbook_epub::{EpubBook, EpubError};
use jni::objects::{JString, JValue};
use jni::sys::{jint, jlong, jobject, jstring};
use jni::JNIEnv;

struct BookRegistry {
    next_id: jlong,
    books: HashMap<jlong, Box<EpubBook>>,
}

fn registry() -> &'static Mutex<BookRegistry> {
    static REGISTRY: OnceLock<Mutex<BookRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        Mutex::new(BookRegistry {
            next_id: 1,
            books: HashMap::new(),
        })
    })
}

/// Store an [`EpubBook`] and return a unique non-zero handle.
pub(crate) fn register_book(book: EpubBook) -> jlong {
    let mut reg = registry().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if reg.next_id <= 0 {
        reg.next_id = 1;
    }
    let id = reg.next_id;
    reg.next_id = reg.next_id.wrapping_add(1).max(1);
    reg.books.insert(id, Box::new(book));
    id
}

/// Remove a handle from the registry; returns false for unknown/zero handles.
pub(crate) fn remove_book(handle: jlong) -> bool {
    if handle == 0 {
        return false;
    }
    let mut reg = registry().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    reg.books.remove(&handle).is_some()
}

/// Borrow a live book for the duration of `f`, rejecting null, freed, or
/// forged handles without ever dereferencing a raw pointer.
pub(crate) fn with_book<R>(
    handle: jlong,
    f: impl FnOnce(&EpubBook) -> Result<R, EpubError>,
) -> Result<R, EpubError> {
    if handle == 0 {
        return Err(EpubError::InvalidStructure("Null handle".to_string()));
    }
    let reg = registry()
        .lock()
        .map_err(|_| EpubError::InvalidStructure("Book registry lock poisoned".to_string()))?;
    let book = reg
        .books
        .get(&handle)
        .ok_or_else(|| EpubError::InvalidStructure("Invalid or freed book handle".to_string()))?;
    f(book)
}

/// Open EPUB from file path
pub fn open_epub(env: &mut JNIEnv, path: JString) -> Result<jlong, EpubError> {
    let path_str = env.get_string(&path)
        .map_err(|e| EpubError::InvalidStructure(format!("Invalid path string: {}", e)))?
        .to_string_lossy()
        .to_string();

    let book = EpubBook::open(&path_str)?;
    Ok(register_book(book))
}

/// Free EPUB book handle
pub fn free_epub(_env: &mut JNIEnv, handle: jlong) {
    let _ = remove_book(handle);
}

/// Get book title
pub fn get_title(env: &mut JNIEnv, handle: jlong) -> Result<jstring, EpubError> {
    with_book(handle, |book| {
        let title = env.new_string(&book.title)
            .map_err(|e| EpubError::InvalidStructure(format!("Failed to create Java string: {}", e)))?;
        Ok(title.into_raw())
    })
}

/// Get book author
pub fn get_author(env: &mut JNIEnv, handle: jlong) -> Result<jstring, EpubError> {
    with_book(handle, |book| {
        let author = env.new_string(&book.author)
            .map_err(|e| EpubError::InvalidStructure(format!("Failed to create Java string: {}", e)))?;
        Ok(author.into_raw())
    })
}

/// Get chapter count
pub fn get_chapter_count(_env: &mut JNIEnv, handle: jlong) -> Result<jint, EpubError> {
    with_book(handle, |book| Ok(book.chapters.len() as jint))
}

/// Get chapter by index
pub fn get_chapter(
    env: &mut JNIEnv,
    handle: jlong,
    index: jint,
) -> Result<jobject, EpubError> {
    if index < 0 {
        return Err(EpubError::InvalidStructure("Invalid handle or index".to_string()));
    }
    with_book(handle, |book| {
        let idx = index as usize;

        if idx >= book.chapters.len() {
            return Err(EpubError::InvalidStructure("Chapter index out of bounds".to_string()));
        }

        let chapter = &book.chapters[idx];

        // Create Java EpubChapter object
        let chapter_class = env.find_class("com/hooman/hbook/EpubChapter")
            .map_err(|e| EpubError::InvalidStructure(format!("EpubChapter class not found: {}", e)))?;

        let id = env.new_string(&chapter.id)
            .map_err(|e| EpubError::InvalidStructure(format!("Failed to create id string: {}", e)))?;
        let href = env.new_string(&chapter.href)
            .map_err(|e| EpubError::InvalidStructure(format!("Failed to create href string: {}", e)))?;
        let title = env.new_string(&chapter.title)
            .map_err(|e| EpubError::InvalidStructure(format!("Failed to create title string: {}", e)))?;
        let html = env.new_string(&chapter.html)
            .map_err(|e| EpubError::InvalidStructure(format!("Failed to create html string: {}", e)))?;
        let base_url = env.new_string(&chapter.base_url)
            .map_err(|e| EpubError::InvalidStructure(format!("Failed to create base_url string: {}", e)))?;

        let obj = env.new_object(
            chapter_class,
            "<init>",
            &[
                JValue::from(&id),
                JValue::from(&href),
                JValue::from(&title),
                JValue::from(&html),
                JValue::from(&base_url),
            ],
        )
        .map_err(|e| EpubError::InvalidStructure(format!("Failed to create EpubChapter object: {}", e)))?;

        Ok(obj.into_raw())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use zip::write::FileOptions;
    use zip::ZipWriter;

    fn sample_book(dir: &std::path::Path) -> EpubBook {
        let epub_path = dir.join("sample.epub");
        let file = File::create(&epub_path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file(
            "mimetype",
            FileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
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
        )
        .unwrap();
        zip.start_file("OEBPS/content.opf", FileOptions::default()).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Registry Book</dc:title>
    <dc:creator>Registry Author</dc:creator>
    <dc:identifier id="bookid">urn:uuid:registry</dc:identifier>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="chapter1" href="chapter1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="chapter1"/>
  </spine>
</package>"#,
        )
        .unwrap();
        zip.start_file("OEBPS/chapter1.xhtml", FileOptions::default()).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter 1</title></head>
<body><h1>Chapter One</h1><p>Registry text.</p></body>
</html>"#,
        )
        .unwrap();
        zip.finish().unwrap();
        EpubBook::open(&epub_path).unwrap()
    }

    #[test]
    fn test_registry_roundtrip_and_invalid_handles() {
        let dir = tempfile::tempdir().unwrap();
        let book = sample_book(dir.path());
        let handle = register_book(book);
        assert_ne!(handle, 0);

        let title = with_book(handle, |b| Ok(b.title.clone())).unwrap();
        assert_eq!(title, "Registry Book");
        assert_eq!(with_book(handle, |b| Ok(b.chapters.len())).unwrap(), 1);

        // Zero, unknown, and already-freed handles are rejected safely.
        assert!(with_book(0, |b| Ok(b.title.clone())).is_err());
        assert!(with_book(handle.wrapping_add(9_999), |b| Ok(b.title.clone())).is_err());
        assert!(remove_book(handle));
        assert!(!remove_book(handle));
        assert!(!remove_book(0));
        assert!(with_book(handle, |b| Ok(b.title.clone())).is_err());
    }
}
