//! # hbook-jni
//!
//! JNI bindings for Hbook Rust modules.
//!
//! This crate provides the FFI layer that allows Kotlin/Android code to call
//! into the Rust EPUB parser, store, and quote layout modules.
//!
//! # Safety
//!
//! This crate uses `unsafe` only for JNI FFI boundaries, which is required
//! for interop with the JVM. All internal logic remains safe Rust.
//! All exported functions are wrapped with panic catching to prevent
//! unwinding across the FFI boundary.

#![warn(
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::cargo
)]
#![allow(
    clippy::module_name_repetitions,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::not_unsafe_ptr_arg_deref
)]

use std::os::raw::{c_char, c_int, c_long, c_void};
use std::ptr;
use std::sync::OnceLock;

use hbook_epub::{EpubBook, EpubChapter, EpubError};
use hbook_quote::{QuoteConfig, QuoteLayout, QuoteTheme, RenderedQuote};
use hbook_store::{AndroidStore, Mark, MarkType, ReadingProgress, StoreBackend, StoreConfig};
use jni::objects::{JClass, JObject, JString, JByteArray, ReleaseMode};
use jni::sys::{jboolean, jint, jlong, jobject, jstring};
use jni::JNIEnv;
use once_cell::sync::OnceCell;
use serde_json;

mod epub;
mod store;
mod quote;
mod panic;
mod logger;

pub use epub::*;
pub use store::*;
pub use quote::*;
pub use logger::init_android_logger;

// Global store instance for Android
static ANDROID_STORE: OnceCell<AndroidStore> = OnceCell::new();

/// Initialize the global Android store and Android logger
/// Called from Kotlin during Application/Activity startup
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_initStore(
    env: JNIEnv,
    _class: JClass,
) {
    // Initialize Android logger first
    init_android_logger();

    // Initialize the store
    let store = AndroidStore::new();
    let _ = ANDROID_STORE.set(store);

    log::info!("Hbook JNI initialized");
}

/// Get the global Android store instance
fn get_store() -> Option<&'static AndroidStore> {
    ANDROID_STORE.get()
}

// ============================================================================
// EPUB Functions
// ============================================================================

/// Opaque pointer type for EpubBook
pub type EpubBookHandle = *mut EpubBook;

/// Open an EPUB file and return a handle
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_openEpub(
    env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jlong {
    crate::jni_fn_long!(env, _class, {
        let path_str = env.get_string(&path)
            .map_err(|e| EpubError::InvalidStructure(format!("Invalid path string: {}", e)))?
            .to_string_lossy()
            .to_string();

        let book = EpubBook::open(&path_str)?;
        let boxed = Box::new(book);
        Ok(Box::into_raw(boxed) as jlong)
    })
}

/// Free an EPUB book handle
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_freeEpub(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    crate::jni_fn_void!(_env, _class, {
        if handle != 0 {
            let _ = Box::from_raw(handle as EpubBookHandle);
        }
        Ok(())
    })
}

/// Get book title
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_getEpubTitle(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    crate::jni_fn_string!(env, _class, {
        if handle == 0 {
            return Err(EpubError::InvalidStructure("Null handle".to_string()));
        }

        let book = &*(handle as *const EpubBook);
        let title = env.new_string(&book.title)
            .map_err(|e| EpubError::InvalidStructure(format!("Failed to create Java string: {}", e)))?;
        Ok(title.into_raw())
    })
}

/// Get book author
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_getEpubAuthor(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    crate::jni_fn_string!(env, _class, {
        if handle == 0 {
            return Err(EpubError::InvalidStructure("Null handle".to_string()));
        }

        let book = &*(handle as *const EpubBook);
        let author = env.new_string(&book.author)
            .map_err(|e| EpubError::InvalidStructure(format!("Failed to create Java string: {}", e)))?;
        Ok(author.into_raw())
    })
}

/// Get number of chapters
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_getEpubChapterCount(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    crate::jni_fn_int!(_env, _class, {
        if handle == 0 {
            return Err(EpubError::InvalidStructure("Null handle".to_string()));
        }

        let book = &*(handle as *const EpubBook);
        Ok(book.chapters.len() as jint)
    })
}

/// Get chapter by index
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_getEpubChapter(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    index: jint,
) -> jobject {
    crate::jni_fn_object!(env, _class, {
        if handle == 0 || index < 0 {
            return Err(EpubError::InvalidStructure("Invalid handle or index".to_string()));
        }

        let book = &*(handle as *const EpubBook);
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
            &[id.into(), href.into(), title.into(), html.into(), base_url.into()],
        )
        .map_err(|e| EpubError::InvalidStructure(format!("Failed to create EpubChapter object: {}", e)))?;

        Ok(obj.into_raw())
    })
}

// ============================================================================
// Store Functions
// ============================================================================

/// Save reading progress
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_saveProgress(
    env: JNIEnv,
    _class: JClass,
    book_key: JString,
    chapter: jint,
    scroll_y: jint,
) -> jboolean {
    crate::jni_fn_bool!(env, _class, {
        let book_key_str = env.get_string(&book_key)
            .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Invalid book key: {}", e)))?
            .to_string_lossy()
            .to_string();

        let progress = ReadingProgress { chapter, scroll_y };

        if let Some(store) = get_store() {
            store.save_progress(&book_key_str, &progress)?;
            return Ok(1);
        }

        // Store not initialized - this is an error condition
        Err(hbook_store::StoreError::NotInitialized)
    })
}

/// Get reading progress - returns chapter in high 32 bits, scroll in low 32 bits
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_getProgress(
    env: JNIEnv,
    _class: JClass,
    book_key: JString,
) -> jlong {
    crate::jni_fn_long!(env, _class, {
        let book_key_str = env.get_string(&book_key)
            .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Invalid book key: {}", e)))?
            .to_string_lossy()
            .to_string();

        if let Some(store) = get_store() {
            let progress = store.get_progress(&book_key_str);
            return Ok(((progress.chapter as jlong) << 32) | (progress.scroll_y as jlong & 0xFFFFFFFF));
        }

        Err(hbook_store::StoreError::NotInitialized)
    })
}

/// Save a mark (note, highlight, quote)
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_saveMark(
    env: JNIEnv,
    _class: JClass,
    book_key: JString,
    mark_type: JString,
    text: JString,
    note: JString,
    timestamp: jlong,
) -> jboolean {
    crate::jni_fn_bool!(env, _class, {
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
    })
}

/// Get marks as JSON string
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_getMarks(
    env: JNIEnv,
    _class: JClass,
    book_key: JString,
) -> jstring {
    crate::jni_fn_string!(env, _class, {
        let book_key_str = env.get_string(&book_key)
            .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Invalid book key: {}", e)))?
            .to_string_lossy()
            .to_string();

        let marks = if let Some(store) = get_store() {
            store.get_marks(&book_key_str)
        } else {
            Vec::new()
        };

        // Serialize to JSON
        let json = serde_json::to_string(&marks)
            .map_err(|e| hbook_store::StoreError::Serialization(e))?;

        let jstring = env.new_string(json)
            .map_err(|e| hbook_store::StoreError::InvalidKey(format!("Failed to create Java string: {}", e)))?;

        Ok(jstring.into_raw())
    })
}

// ============================================================================
// Quote Functions
// ============================================================================

/// Create quote layout and return JSON with line positions
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_createQuoteLayout(
    env: JNIEnv,
    _class: JClass,
    text: JString,
    theme_ordinal: jint,
    width: jint,
    height: jint,
    font_size: jint,
    line_height: jfloat,
) -> jstring {
    crate::jni_fn_string!(env, _class, {
        let text_str = env.get_string(&text)
            .map_err(|e| hbook_quote::QuoteError::InvalidConfig(format!("Invalid text string: {}", e)))?
            .to_string_lossy()
            .to_string();

        let theme = match theme_ordinal {
            0 => QuoteTheme::Ivory,
            1 => QuoteTheme::White,
            2 => QuoteTheme::Night,
            3 => QuoteTheme::Moss,
            4 => QuoteTheme::Rose,
            5 => QuoteTheme::Petrol,
            _ => QuoteTheme::Ivory,
        };

        let mut config = theme.to_config();
        config.width = width as u32;
        config.height = height as u32;
        config.text_style.font_size = font_size as f32;
        config.line_height = line_height;

        let mut layout = QuoteLayout::new(config);
        layout.wrap_text(&text_str)?;

        let render = layout.to_render_data();
        let json = serde_json::to_string(&render)
            .map_err(|_| hbook_quote::QuoteError::InvalidConfig("JSON serialization failed".to_string()))?;

        let jstring = env.new_string(json)
            .map_err(|e| hbook_quote::QuoteError::InvalidConfig(format!("Failed to create Java string: {}", e)))?;

        Ok(jstring.into_raw())
    })
}

// ============================================================================
// Helper types for JNI
// ============================================================================

/// JNI float type
type jfloat = f32;

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn test_epub_handle_roundtrip() {
        // This test would require JNI environment - skipped in pure Rust tests
    }
}