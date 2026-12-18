//! Panic-safe JNI boundary utilities
//!
//! This module provides a wrapper that catches panics in JNI exported functions
//! and converts them to Java exceptions, preventing undefined behavior from
//! unwinding across the FFI boundary.

use jni::JNIEnv;
use jni::objects::{JClass, JThrowable};
use jni::sys::{jboolean, jint, jlong, jobject, jstring};
use std::panic::{self, AssertUnwindSafe};

/// Result of a panic-safe JNI call
#[derive(Debug)]
enum PanicResult<T> {
    Ok(T),
    Err(String),
    Panic(String),
}

/// Execute a closure in a panic-safe manner, converting any panic to an error result
fn catch_panic<F, R>(f: F) -> PanicResult<R>
where
    F: FnOnce() -> R + panic::UnwindSafe,
{
    match panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(result) => PanicResult::Ok(result),
        Err(payload) => {
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                format!("Rust panic: {}", s)
            } else if let Some(s) = payload.downcast_ref::<String>() {
                format!("Rust panic: {}", s)
            } else {
                "Rust panic: unknown payload".to_string()
            };
            PanicResult::Panic(msg)
        }
    }
}

/// Throw a Java exception with the given message
fn throw_java_exception<'a>(env: &mut JNIEnv<'a>, class: &str, msg: &str) {
    let _ = env.throw_new(class, msg);
}

/// Macro to wrap a JNI exported function body with panic catching and error conversion
///
/// Usage:
/// ```rust
/// #[no_mangle]
/// pub unsafe extern "system" fn Java_com_example_MyClass_myFunction(
///     env: JNIEnv,
///     class: JClass,
///     arg: jint,
/// ) -> jint {
///     jni_fn!(env, class, {
///         // Your fallible code here
///         let result = do_something(arg)?;
///         Ok(result)
///     }, 0)
/// }
/// ```
///
/// The macro:
/// - Catches panics and throws `java/lang/RuntimeException`
/// - Converts `Err(e)` to `java/lang/IllegalArgumentException` (or custom class)
/// - Returns the provided default value on error
#[macro_export]
macro_rules! jni_fn {
    ($env:expr, $class:expr, $body:expr, $default:expr) => {{
        use $crate::panic::{catch_panic, throw_java_exception, PanicResult};

        let result = catch_panic(|| $body);

        match result {
            PanicResult::Ok(Ok(val)) => val,
            PanicResult::Ok(Err(e)) => {
                throw_java_exception($env, "java/lang/IllegalArgumentException", &e.to_string());
                $default
            }
            PanicResult::Panic(msg) => {
                throw_java_exception($env, "java/lang/RuntimeException", &msg);
                $default
            }
            PanicResult::Err(e) => {
                throw_java_exception($env, "java/lang/RuntimeException", &e);
                $default
            }
        }
    }};
}

/// Macro for JNI functions returning `jboolean` (0/1)
#[macro_export]
macro_rules! jni_fn_bool {
    ($env:expr, $class:expr, $body:expr) => {
        $crate::jni_fn!($env, $class, $body, 0)
    };
}

/// Macro for JNI functions returning `jlong`
#[macro_export]
macro_rules! jni_fn_long {
    ($env:expr, $class:expr, $body:expr) => {
        $crate::jni_fn!($env, $class, $body, 0)
    };
}

/// Macro for JNI functions returning `jint`
#[macro_export]
macro_rules! jni_fn_int {
    ($env:expr, $class:expr, $body:expr) => {
        $crate::jni_fn!($env, $class, $body, 0)
    };
}

/// Macro for JNI functions returning `jstring` (null on error)
#[macro_export]
macro_rules! jni_fn_string {
    ($env:expr, $class:expr, $body:expr) => {
        $crate::jni_fn!($env, $class, $body, std::ptr::null_mut())
    };
}

/// Macro for JNI functions returning `jobject` (null on error)
#[macro_export]
macro_rules! jni_fn_object {
    ($env:expr, $class:expr, $body:expr) => {
        $crate::jni_fn!($env, $class, $body, std::ptr::null_mut())
    };
}

/// Macro for JNI functions returning `()` (void)
#[macro_export]
macro_rules! jni_fn_void {
    ($env:expr, $class:expr, $body:expr) => {{
        use $crate::panic::{catch_panic, throw_java_exception, PanicResult};

        let result = catch_panic(|| $body);

        match result {
            PanicResult::Ok(Ok(())) => {}
            PanicResult::Ok(Err(e)) => {
                throw_java_exception($env, "java/lang/IllegalArgumentException", &e.to_string());
            }
            PanicResult::Panic(msg) => {
                throw_java_exception($env, "java/lang/RuntimeException", &msg);
            }
            PanicResult::Err(e) => {
                throw_java_exception($env, "java/lang/RuntimeException", &e);
            }
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_catch_panic_ok() {
        let result = catch_panic(|| 42);
        assert!(matches!(result, PanicResult::Ok(42)));
    }

    #[test]
    fn test_catch_panic_err() {
        let result = catch_panic(|| -> Result<i32, &str> { Err("error") });
        assert!(matches!(result, PanicResult::Ok(Err("error"))));
    }

    #[test]
    fn test_catch_panic_panic() {
        let result = catch_panic(|| {
            panic!("test panic");
        });
        assert!(matches!(result, PanicResult::Panic(_)));
    }
}