//! JNI bindings for Store functionality

use hbook_store::android::{AndroidStoreBridge, StoredMark};
use hbook_store::{Mark, MarkType, ReadingProgress, StoreBackend, Result as StoreResult, StoreError};
use jni::objects::{JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong, jstring};
use jni::{JNIEnv, JavaVM};
use crate::get_store;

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
        .map_err(hbook_store::StoreError::Serialization)?;

    let jstring = env.new_string(json)
        .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Failed to create Java string: {}", e)))?;

    Ok(jstring.into_raw())
}

/// JNI-backed store bridge that forwards persistence to the Kotlin
/// `HbookJni` callbacks.
///
/// The Kotlin callbacks read and write the legacy `hbook_reader`
/// SharedPreferences file using the same keys and TSV mark format as the
/// Kotlin `ReaderStore`, so data remains compatible in both directions.
pub struct KotlinStoreBridge {
    vm: JavaVM,
}

impl KotlinStoreBridge {
    /// Wrap a `JavaVM` handle so store operations can call Kotlin statics.
    pub fn new(vm: JavaVM) -> Self {
        Self { vm }
    }

    fn with_env<R>(&self, f: impl FnOnce(&mut JNIEnv) -> Result<R, String>) -> StoreResult<R> {
        let mut env = self.vm.attach_current_thread().map_err(|e| {
            StoreError::InvalidKey(format!("JNI attach failed: {}", e))
        })?;
        let result = f(&mut env);
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
            return Err(StoreError::InvalidKey(
                "Kotlin store callback threw an exception".to_string(),
            ));
        }
        result.map_err(StoreError::InvalidKey)
    }
}

impl AndroidStoreBridge for KotlinStoreBridge {
    fn save_progress(&self, book_key: &str, chapter: i32, scroll_y: i32) -> StoreResult<()> {
        self.with_env(|env| {
            let key = env.new_string(book_key).map_err(|e| e.to_string())?;
            let result = env
                .call_static_method(
                    HBOOK_JNI_CLASS,
                    "saveProgress",
                    "(Ljava/lang/String;II)Z",
                    &[
                        JValue::from(&key),
                        JValue::Int(chapter),
                        JValue::Int(scroll_y),
                    ],
                )
                .map_err(|e| e.to_string())?;
            if result.z().map_err(|e| e.to_string())? {
                Ok(())
            } else {
                Err("HbookJni.saveProgress returned false".to_string())
            }
        })
    }

    fn get_progress(&self, book_key: &str) -> (i32, i32) {
        let packed = self.with_env(|env| {
            let key = env.new_string(book_key).map_err(|e| e.to_string())?;
            let result = env
                .call_static_method(
                    HBOOK_JNI_CLASS,
                    "getProgress",
                    "(Ljava/lang/String;)J",
                    &[JValue::from(&key)],
                )
                .map_err(|e| e.to_string())?;
            result.j().map_err(|e| e.to_string())
        });
        match packed {
            Ok(value) => ((value >> 32) as i32, (value & 0xFFFF_FFFF) as i32),
            Err(e) => {
                log::warn!("get_progress JNI callback failed: {}", e);
                (0, 0)
            }
        }
    }

    fn save_mark(
        &self,
        book_key: &str,
        mark_type: &str,
        text: &str,
        note: &str,
        timestamp: i64,
    ) -> StoreResult<()> {
        self.with_env(|env| {
            let key = env.new_string(book_key).map_err(|e| e.to_string())?;
            let type_arg = env.new_string(mark_type).map_err(|e| e.to_string())?;
            let text_arg = env.new_string(text).map_err(|e| e.to_string())?;
            let note_arg = env.new_string(note).map_err(|e| e.to_string())?;
            let result = env
                .call_static_method(
                    HBOOK_JNI_CLASS,
                    "saveMark",
                    "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J)Z",
                    &[
                        JValue::from(&key),
                        JValue::from(&type_arg),
                        JValue::from(&text_arg),
                        JValue::from(&note_arg),
                        JValue::Long(timestamp),
                    ],
                )
                .map_err(|e| e.to_string())?;
            if result.z().map_err(|e| e.to_string())? {
                Ok(())
            } else {
                Err("HbookJni.saveMark returned false".to_string())
            }
        })
    }

    fn get_marks(&self, book_key: &str) -> Vec<StoredMark> {
        let raw = self.with_env(|env| {
            let key = env.new_string(book_key).map_err(|e| e.to_string())?;
            let result = env
                .call_static_method(
                    HBOOK_JNI_CLASS,
                    "getMarks",
                    "(Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::from(&key)],
                )
                .map_err(|e| e.to_string())?;
            let obj: JObject = result.l().map_err(|e| e.to_string())?;
            if obj.as_raw().is_null() {
                return Ok(String::new());
            }
            let jstr = JString::from(obj);
            env.get_string(&jstr)
                .map(|s| s.to_string_lossy().into_owned())
                .map_err(|e| e.to_string())
        });
        match raw {
            Ok(text) => parse_marks_tsv(&text),
            Err(e) => {
                log::warn!("get_marks JNI callback failed: {}", e);
                Vec::new()
            }
        }
    }

    fn clear_book(&self, book_key: &str) -> StoreResult<()> {
        self.with_env(|env| {
            let key = env.new_string(book_key).map_err(|e| e.to_string())?;
            let result = env
                .call_static_method(
                    HBOOK_JNI_CLASS,
                    "clearBook",
                    "(Ljava/lang/String;)Z",
                    &[JValue::from(&key)],
                )
                .map_err(|e| e.to_string())?;
            if result.z().map_err(|e| e.to_string())? {
                Ok(())
            } else {
                Err("HbookJni.clearBook returned false".to_string())
            }
        })
    }

    fn clear_all(&self) -> StoreResult<()> {
        self.with_env(|env| {
            let result = env
                .call_static_method(HBOOK_JNI_CLASS, "clearAll", "()Z", &[])
                .map_err(|e| e.to_string())?;
            if result.z().map_err(|e| e.to_string())? {
                Ok(())
            } else {
                Err("HbookJni.clearAll returned false".to_string())
            }
        })
    }
}

/// Class holding the Kotlin SharedPreferences callbacks.
const HBOOK_JNI_CLASS: &str = "com/hooman/hbook/HbookJni";

/// Parse the legacy TSV mark format (`type\ttext\tnote` per line).
///
/// Matches `MainActivity.parseMarks`: blank lines and empty entries are
/// skipped, a missing/blank type defaults to `Note`, and markup after the
/// second tab (including extra tabs) belongs to the note field.
fn parse_marks_tsv(raw: &str) -> Vec<StoredMark> {
    raw.lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let raw_type = parts.next().unwrap_or("").trim();
            let type_ = if raw_type.is_empty() { "Note" } else { raw_type };
            let text = parts.next().unwrap_or("");
            let note = parts.next().unwrap_or("");
            if text.trim().is_empty() && note.trim().is_empty() {
                return None;
            }
            Some(StoredMark {
                type_: type_.to_string(),
                text: text.to_string(),
                note: note.to_string(),
                timestamp: 0,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_marks_tsv_roundtrip() {
        let raw = "Highlight\tfirst passage\t\nNote\tsecond passage\tmy note\nQuote\tthird\t";
        let marks = parse_marks_tsv(raw);
        assert_eq!(marks.len(), 3);
        assert_eq!(marks[0].type_, "Highlight");
        assert_eq!(marks[0].text, "first passage");
        assert_eq!(marks[0].note, "");
        assert_eq!(marks[1].type_, "Note");
        assert_eq!(marks[1].note, "my note");
        assert_eq!(marks[2].type_, "Quote");
    }

    #[test]
    fn test_parse_marks_tsv_edge_cases() {
        // Blank lines, missing type, blank rows, and tabs inside the note.
        let raw = "\n\tJust text\t\nNote\tpassage\tline one\tline two\n\t\t\n";
        let marks = parse_marks_tsv(raw);
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].type_, "Note");
        assert_eq!(marks[0].text, "Just text");
        assert_eq!(marks[1].text, "passage");
        assert_eq!(marks[1].note, "line one\tline two");
    }
}