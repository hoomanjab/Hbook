//! JNI bindings for Store functionality

use hbook_store::{AndroidStore, Mark, MarkType, ReadingProgress, StoreBackend};
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jlong, jstring};
use jni::JNIEnv;
use crate::get_store;
use serde_json;

/// Save reading progress
pub fn save_progress(
    env: &mut JNIEnv,
    book_key: JString,
    chapter: jint,
    scroll_y: jint,
) -> Result<jboolean, hbook_store::StoreError> {
    let book_key_str = env.get_string(&book_key)
        .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Invalid book key: {}", e)))?
        .to_string_lossy()
        .to_string();

    let progress = ReadingProgress { chapter, scroll_y };

    if let Some(store) = get_store() {
        store.save_progress(&book_key_str, &progress)?;
        return Ok(1);
    }

    Err(hbook_store::StoreError::NotInitialized)
}

/// Get reading progress (packed as chapter<<32 | scroll_y)
pub fn get_progress(
    env: &mut JNIEnv,
    book_key: JString,
) -> Result<jlong, hbook_store::StoreError> {
    let book_key_str = env.get_string(&book_key)
        .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Invalid book key: {}", e)))?
        .to_string_lossy()
        .to_string();

    if let Some(store) = get_store() {
        let progress = store.get_progress(&book_key_str);
        return Ok(((progress.chapter as jlong) << 32) | (progress.scroll_y as jlong & 0xFFFFFFFF));
    }

    Err(hbook_store::StoreError::NotInitialized)
}

/// Save a mark
pub fn save_mark(
    env: &mut JNIEnv,
    book_key: JString,
    mark_type: JString,
    text: JString,
    note: JString,
    timestamp: jlong,
) -> Result<jboolean, hbook_store::StoreError> {
    let book_key_str = env.get_string(&book_key)
        .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Invalid book key: {}", e)))?
        .to_string_lossy()
        .to_string();

    let type_str = env.get_string(&mark_type)
        .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Invalid mark type: {}", e)))?
        .to_string_lossy()
        .to_string();

    let text_str = env.get_string(&text)
        .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Invalid text: {}", e)))?
        .to_string_lossy()
        .to_string();

    let note_str = env.get_string(&note)
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    let mark_type = match type_str.as_str() {
        "Highlight" => MarkType::Highlight,
        "Note" => MarkType::Note,
        "Quote" => MarkType::Quote,
        _ => return Err(hbook_store::StoreError::InvalidKey("Unknown mark type".to_string())),
    };

    let mut mark = Mark::new(mark_type, text_str, if note_str.is_empty() { None } else { Some(note_str) });
    mark.timestamp = timestamp;

    if let Some(store) = get_store() {
        store.save_mark(&book_key_str, &mark)?;
        return Ok(1);
    }

    Err(hbook_store::StoreError::NotInitialized)
}

/// Get marks as JSON
pub fn get_marks(
    env: &mut JNIEnv,
    book_key: JString,
) -> Result<jstring, hbook_store::StoreError> {
    let book_key_str = env.get_string(&book_key)
        .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Invalid book key: {}", e)))?
        .to_string_lossy()
        .to_string();

    let marks = if let Some(store) = get_store() {
        store.get_marks(&book_key_str)
    } else {
        Vec::new()
    };

    let json = serde_json::to_string(&marks)
        .map_err(|e| hbook_store::StoreError::Serialization(e))?;

    let jstring = env.new_string(json)
        .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Failed to create Java string: {}", e)))?;

    Ok(jstring.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
}