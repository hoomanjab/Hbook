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

use hbook_epub::EpubBook;
use hbook_store::{AndroidStore, Mark, MarkType, ReadingProgress, StoreBackend, StoreError};
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jlong, jobject, jstring};
use jni::JNIEnv;
use once_cell::sync::OnceCell;

mod epub;
mod formats;
mod store;
mod quote;
mod panic;
mod logger;

pub use epub::*;
pub use formats::open_book_in;
pub use store::*;
pub use quote::*;
pub use logger::init_android_logger;

// Global store instance for Android
static ANDROID_STORE: OnceCell<AndroidStore> = OnceCell::new();

/// Initialize the global Android store and Android logger
/// Called from Kotlin during Application/Activity startup
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv` for the current thread.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeInitStore(
    env: JNIEnv,
    _class: JClass,
) {
    // Initialize the store, wiring SharedPreferences callbacks through JNI.
    crate::jni_fn_void!(env, _class, |env| -> Result<(), String> {
        init_android_logger();

        let store = match env.get_java_vm() {
            Ok(vm) => AndroidStore::with_bridge(std::sync::Arc::new(store::KotlinStoreBridge::new(vm))),
            Err(e) => {
                log::warn!("JNI bridge unavailable, using in-memory store fallback: {}", e);
                AndroidStore::new()
            }
        };
        let _ = ANDROID_STORE.set(store);

        log::info!("Hbook JNI initialized");
        Ok(())
    });
}

/// Get the global Android store instance
fn get_store() -> Option<&'static AndroidStore> {
    ANDROID_STORE.get()
}

// ============================================================================
// EPUB Functions
// ============================================================================

/// Opaque handle type for EpubBook registry entries.
pub type EpubBookHandle = jlong;

/// Open an EPUB file and return a handle
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`; `path` must be a valid
/// `java.lang.String` reference.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeOpenEpub(
    env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jlong {
    crate::jni_fn_long!(env, _class, |env| -> Result<jlong, String> {
        crate::epub::open_epub(env, path).map_err(|e| e.to_string())
    })
}

/// Open an EPUB file, extracting into a caller-owned directory, and return a handle
///
/// Unlike `nativeOpenEpub`, the extraction directory is not a temporary
/// directory owned by the Rust book: it is created if needed and persists
/// after the handle is freed (Android app cache directory).
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`; `path` and `extract_dir`
/// must be valid `java.lang.String` references.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeOpenEpubIn(
    env: JNIEnv,
    _class: JClass,
    path: JString,
    extract_dir: JString,
) -> jlong {
    crate::jni_fn_long!(env, _class, |env| -> Result<jlong, String> {
        let path_str = env.get_string(&path)
            .map_err(|e| format!("Invalid path string: {}", e))?
            .to_string_lossy()
            .to_string();
        let dir_str = env.get_string(&extract_dir)
            .map_err(|e| format!("Invalid extract directory string: {}", e))?
            .to_string_lossy()
            .to_string();

        let book = EpubBook::open_in(&path_str, &dir_str).map_err(|e| e.to_string())?;
        Ok(crate::epub::register_book(book))
    })
}

/// Open any supported reflowable ebook file, extracting into a caller-owned
/// directory, and return an `EpubBook` handle.
///
/// Format detection and parsing are delegated to [`open_book_in`]: EPUB is
/// handled by `hbook-epub`, while MOBI/AZW/AZW3/PRC, FB2/FBZ, plain text/MD,
/// and CBZ are parsed by `hbook-formats` and converted to the same handle
/// type, so the existing `nativeGetEpub*` and `nativeFreeEpub` functions work
/// unchanged. PDF is rejected here because Android renders it with the
/// platform `PdfRenderer`.
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`; `path` and `extract_dir`
/// must be valid `java.lang.String` references.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeOpenBookIn(
    env: JNIEnv,
    _class: JClass,
    path: JString,
    extract_dir: JString,
) -> jlong {
    crate::jni_fn_long!(env, _class, |env| -> Result<jlong, String> {
        let path_str = env.get_string(&path)
            .map_err(|e| format!("Invalid path string: {}", e))?
            .to_string_lossy()
            .to_string();
        let dir_str = env.get_string(&extract_dir)
            .map_err(|e| format!("Invalid extract directory string: {}", e))?
            .to_string_lossy()
            .to_string();

        let book = open_book_in(
            std::path::Path::new(&path_str),
            std::path::Path::new(&dir_str),
        )?;
        Ok(crate::epub::register_book(book))
    })
}

/// Free an EPUB book handle
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `handle` must be 0 or a
/// live handle returned by [`Java_com_hooman_hbook_HbookJni_nativeOpenEpub`] that has
/// not already been freed.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeFreeEpub(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    crate::jni_fn_void!(env, _class, |_env| -> Result<(), String> {
        let _ = crate::epub::remove_book(handle);
        Ok(())
    })
}

/// Get book title
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `handle` must be 0 or a
/// live handle returned by [`Java_com_hooman_hbook_HbookJni_nativeOpenEpub`].
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeGetEpubTitle(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    crate::jni_fn_string!(env, _class, |env| -> Result<jstring, String> {
        crate::epub::get_title(env, handle).map_err(|e| e.to_string())
    })
}

/// Get book author
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `handle` must be 0 or a
/// live handle returned by [`Java_com_hooman_hbook_HbookJni_nativeOpenEpub`].
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeGetEpubAuthor(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    crate::jni_fn_string!(env, _class, |env| -> Result<jstring, String> {
        crate::epub::get_author(env, handle).map_err(|e| e.to_string())
    })
}

/// Get number of chapters
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `handle` must be 0 or a
/// live handle returned by [`Java_com_hooman_hbook_HbookJni_nativeOpenEpub`].
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeGetEpubChapterCount(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    crate::jni_fn_int!(env, _class, |env| -> Result<jint, String> {
        crate::epub::get_chapter_count(env, handle).map_err(|e| e.to_string())
    })
}

/// Get chapter by index
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `handle` must be 0 or a
/// live handle returned by [`Java_com_hooman_hbook_HbookJni_nativeOpenEpub`].
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeGetEpubChapter(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    index: jint,
) -> jobject {
    crate::jni_fn_object!(env, _class, |env| -> Result<jobject, String> {
        crate::epub::get_chapter(env, handle, index).map_err(|e| e.to_string())
    })
}

// ============================================================================
// Store Functions
// ============================================================================

/// Save reading progress
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `book_key` must be a
/// valid `java.lang.String` reference.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeSaveProgress(
    env: JNIEnv,
    _class: JClass,
    book_key: JString,
    chapter: jint,
    scroll_y: jint,
) -> jboolean {
    crate::jni_fn_bool!(env, _class, |env| -> Result<jboolean, String> {
        let book_key_str = env.get_string(&book_key)
            .map_err(|e| format!("Invalid book key: {}", e))?
            .to_string_lossy()
            .to_string();

        let progress = ReadingProgress { chapter, scroll_y };

        if let Some(store) = get_store() {
            store.save_progress(&book_key_str, &progress).map_err(|e| e.to_string())?;
            return Ok(1);
        }

        // Store not initialized - this is an error condition
        Err(StoreError::NotInitialized.to_string())
    })
}

/// Get reading progress - returns chapter in high 32 bits, scroll in low 32 bits
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `book_key` must be a
/// valid `java.lang.String` reference.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeGetProgress(
    env: JNIEnv,
    _class: JClass,
    book_key: JString,
) -> jlong {
    crate::jni_fn_long!(env, _class, |env| -> Result<jlong, String> {
        let book_key_str = env.get_string(&book_key)
            .map_err(|e| format!("Invalid book key: {}", e))?
            .to_string_lossy()
            .to_string();

        if let Some(store) = get_store() {
            let progress = store.get_progress(&book_key_str);
            return Ok(((progress.chapter as jlong) << 32) | (progress.scroll_y as jlong & 0xFFFFFFFF));
        }

        Err(StoreError::NotInitialized.to_string())
    })
}

/// Save a mark (note, highlight, quote)
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `book_key`, `mark_type`,
/// `text`, and `note` must be valid `java.lang.String` references.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeSaveMark(
    env: JNIEnv,
    _class: JClass,
    book_key: JString,
    mark_type: JString,
    text: JString,
    note: JString,
    timestamp: jlong,
) -> jboolean {
    crate::jni_fn_bool!(env, _class, |env| -> Result<jboolean, String> {
        let book_key_str = env.get_string(&book_key)
            .map_err(|e| format!("Invalid book key: {}", e))?
            .to_string_lossy()
            .to_string();

        let type_str = env.get_string(&mark_type)
            .map_err(|e| format!("Invalid mark type: {}", e))?
            .to_string_lossy()
            .to_string();

        let text_str = env.get_string(&text)
            .map_err(|e| format!("Invalid text: {}", e))?
            .to_string_lossy()
            .to_string();

        let note_str = env.get_string(&note)
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();

        let mark_type = match type_str.as_str() {
            "Highlight" => MarkType::Highlight,
            "Note" => MarkType::Note,
            "Quote" => MarkType::Quote,
            _ => return Err("Unknown mark type".to_string()),
        };

        let mut mark = Mark::new(mark_type, text_str, if note_str.is_empty() { None } else { Some(note_str) });
        mark.timestamp = timestamp;

        if let Some(store) = get_store() {
            store.save_mark(&book_key_str, &mark).map_err(|e| e.to_string())?;
            return Ok(1);
        }

        Err(StoreError::NotInitialized.to_string())
    })
}

/// Get marks as JSON string
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `book_key` must be a
/// valid `java.lang.String` reference.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeGetMarks(
    env: JNIEnv,
    _class: JClass,
    book_key: JString,
) -> jstring {
    crate::jni_fn_string!(env, _class, |env| -> Result<jstring, String> {
        let book_key_str = env.get_string(&book_key)
            .map_err(|e| format!("Invalid book key: {}", e))?
            .to_string_lossy()
            .to_string();

        let marks = if let Some(store) = get_store() {
            store.get_marks(&book_key_str)
        } else {
            Vec::new()
        };

        // Serialize to JSON
        let json = serde_json::to_string(&marks)
            .map_err(|e| StoreError::Serialization(e).to_string())?;

        let jstring = env.new_string(json)
            .map_err(|e| format!("Failed to create Java string: {}", e))?;

        Ok(jstring.into_raw())
    })
}

// ============================================================================
// Quote Functions
// ============================================================================

/// Create quote layout and return JSON with line positions
///
/// # Safety
/// Must be called from the JVM with a valid `JNIEnv`. `text` must be a valid
/// `java.lang.String` reference.
#[no_mangle]
pub unsafe extern "system" fn Java_com_hooman_hbook_HbookJni_nativeCreateQuoteLayout(
    env: JNIEnv,
    _class: JClass,
    text: JString,
    theme_ordinal: jint,
    width: jint,
    height: jint,
    font_size: jint,
    line_height: Jfloat,
) -> jstring {
    crate::jni_fn_string!(env, _class, |env| -> Result<jstring, String> {
        crate::quote::create_quote_layout(env, text, theme_ordinal, width, height, font_size, line_height)
            .map_err(|e| e.to_string())
    })
}

// ============================================================================
// Helper types for JNI
// ============================================================================

/// JNI float type
type Jfloat = f32;

#[cfg(test)]
mod tests {
    use std::panic::{self, AssertUnwindSafe};

    #[test]
    fn test_panic_catch() {
        let mut counter = 0;

        // This should not panic
        let result = panic::catch_unwind(AssertUnwindSafe(|| {
            counter += 1;
            Ok::<i32, String>(42)
        }));
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), Ok(42));
        assert_eq!(counter, 1);

        // This should catch panic
        let result = panic::catch_unwind(|| {
            panic!("boom");
        });
        assert!(result.is_err());
    }
}