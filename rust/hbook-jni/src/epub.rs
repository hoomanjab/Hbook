//! JNI bindings for EPUB functionality

use hbook_epub::{EpubBook, EpubChapter, EpubError};
use jni::objects::{JClass, JObject, JString};
use jni::sys::{jboolean, jint, jlong, jobject, jstring};
use jni::JNIEnv;

/// Opaque handle for EpubBook
pub type EpubBookHandle = *mut EpubBook;

/// Open EPUB from file path
pub fn open_epub(env: &mut JNIEnv, path: JString) -> Result<jlong, EpubError> {
    let path_str = env.get_string(&path)
        .map_err(|e| EpubError::InvalidStructure(format!("Invalid path string: {}", e)))?
        .to_string_lossy()
        .to_string();

    let book = EpubBook::open(&path_str)?;
    let boxed = Box::new(book);
    Ok(Box::into_raw(boxed) as jlong)
}

/// Free EPUB book handle
pub fn free_epub(_env: &mut JNIEnv, handle: jlong) {
    if handle != 0 {
        unsafe {
            let _ = Box::from_raw(handle as EpubBookHandle);
        }
    }
}

/// Get book title
pub fn get_title(env: &mut JNIEnv, handle: jlong) -> Result<jstring, EpubError> {
    if handle == 0 {
        return Err(EpubError::InvalidStructure("Null handle".to_string()));
    }

    let book = unsafe { &*(handle as *const EpubBook) };
    let title = env.new_string(&book.title)
        .map_err(|e| EpubError::InvalidStructure(format!("Failed to create Java string: {}", e)))?;
    Ok(title.into_raw())
}

/// Get book author
pub fn get_author(env: &mut JNIEnv, handle: jlong) -> Result<jstring, EpubError> {
    if handle == 0 {
        return Err(EpubError::InvalidStructure("Null handle".to_string()));
    }

    let book = unsafe { &*(handle as *const EpubBook) };
    let author = env.new_string(&book.author)
        .map_err(|e| EpubError::InvalidStructure(format!("Failed to create Java string: {}", e)))?;
    Ok(author.into_raw())
}

/// Get chapter count
pub fn get_chapter_count(_env: &mut JNIEnv, handle: jlong) -> Result<jint, EpubError> {
    if handle == 0 {
        return Err(EpubError::InvalidStructure("Null handle".to_string()));
    }

    let book = unsafe { &*(handle as *const EpubBook) };
    Ok(book.chapters.len() as jint)
}

/// Get chapter by index
pub fn get_chapter(
    env: &mut JNIEnv,
    handle: jlong,
    index: jint,
) -> Result<jobject, EpubError> {
    if handle == 0 || index < 0 {
        return Err(EpubError::InvalidStructure("Invalid handle or index".to_string()));
    }

    let book = unsafe { &*(handle as *const EpubBook) };
    let idx = index as usize;

    if idx >= book.chapters.len() {
        return Err(EpubError::InvalidStructure("Chapter index out of bounds".to_string()));
    }

    let chapter = &book.chapters[idx];

    // Create Java EpubChapter object
    let chapter_class = env.find_class("com/hooman/hbook/EpubChapter")
        .map_err(|e| EpubError::InvalidStructure(format!("EpubChapter class not found: {}", e)))?;

    let constructor = env.get_method_id(
        chapter_class,
        "<init>",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
    )
    .map_err(|e| EpubError::InvalidStructure(format!("EpubChapter constructor not found: {}", e)))?;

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
        constructor,
        &[JObject::from(id), JObject::from(href), JObject::from(title), JObject::from(html), JObject::from(base_url)],
    )
    .map_err(|e| EpubError::InvalidStructure(format!("Failed to create EpubChapter object: {}", e)))?;

    Ok(obj.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
}