//! Panic-safe JNI boundary utilities
//!
//! This module provides a wrapper that catches panics in JNI exported functions
//! and converts them to Java exceptions, preventing undefined behavior from
//! unwinding across the FFI boundary.

use jni::JNIEnv;
use std::panic::{self, AssertUnwindSafe};

/// Execute a closure in a panic-safe manner, converting any panic to an Err result.
///
/// The closure receives `&mut JNIEnv` and returns `Result<R, String>`.
/// If the closure panics, the panic is caught and converted to `Err("panic: ...")`.
/// The borrow of `env` ends when this function returns, allowing the caller
/// to use `env` again (e.g., for `throw_java_exception`).
pub(crate) fn run_guarded<R>(
    env: &mut JNIEnv,
    f: impl FnOnce(&mut JNIEnv) -> Result<R, String>,
) -> Result<R, String> {
    match panic::catch_unwind(AssertUnwindSafe(|| f(env))) {
        Ok(result) => result,
        Err(payload) => {
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                format!("panic: {}", s)
            } else if let Some(s) = payload.downcast_ref::<String>() {
                format!("panic: {}", s)
            } else {
                "panic: unknown payload".to_string()
            };
            Err(msg)
        }
    }
}

/// Throw a Java exception with the given message.
///
/// If an exception is already pending (env.exception_check()), does not throw
/// another and just logs the message. This prevents masking the original exception.
pub(crate) fn throw_java_exception(env: &mut JNIEnv, class: &str, msg: &str) {
    if env.exception_check().unwrap_or(false) {
        log::warn!("Java exception already pending, not throwing {}: {}", class, msg);
        return;
    }
    if let Err(e) = env.throw_new(class, msg) {
        log::error!("Failed to throw Java exception {}: {}: {}", class, msg, e);
    } else {
        log::debug!("Threw Java exception {}: {}", class, msg);
    }
}

/// Macro for JNI functions returning `jboolean` (0/1)
/// Usage: `jni_fn_bool!(env, _class, |env| -> Result<u8, String> { ... })`
#[macro_export]
macro_rules! jni_fn_bool {
    ($env:expr, $class:expr, $f:expr) => {{
        use $crate::panic::{run_guarded, throw_java_exception};

        let mut env = $env;
        let result = run_guarded(&mut env, $f);

        match result {
            Ok(val) => val,
            Err(e) => {
                throw_java_exception(&mut env, "java/lang/IllegalArgumentException", &e);
                0
            }
        }
    }};
}

/// Macro for JNI functions returning `jlong`
/// Usage: `jni_fn_long!(env, _class, |env| -> Result<i64, String> { ... })`
#[macro_export]
macro_rules! jni_fn_long {
    ($env:expr, $class:expr, $f:expr) => {{
        use $crate::panic::{run_guarded, throw_java_exception};

        let mut env = $env;
        let result = run_guarded(&mut env, $f);

        match result {
            Ok(val) => val,
            Err(e) => {
                throw_java_exception(&mut env, "java/lang/IllegalArgumentException", &e);
                0
            }
        }
    }};
}

/// Macro for JNI functions returning `jint`
/// Usage: `jni_fn_int!(env, _class, |env| -> Result<i32, String> { ... })`
#[macro_export]
macro_rules! jni_fn_int {
    ($env:expr, $class:expr, $f:expr) => {{
        use $crate::panic::{run_guarded, throw_java_exception};

        let mut env = $env;
        let result = run_guarded(&mut env, $f);

        match result {
            Ok(val) => val,
            Err(e) => {
                throw_java_exception(&mut env, "java/lang/IllegalArgumentException", &e);
                0
            }
        }
    }};
}

/// Macro for JNI functions returning `jstring` (null on error)
/// Usage: `jni_fn_string!(env, _class, |env| -> Result<jstring, String> { ... })`
#[macro_export]
macro_rules! jni_fn_string {
    ($env:expr, $class:expr, $f:expr) => {{
        use $crate::panic::{run_guarded, throw_java_exception};

        let mut env = $env;
        let result = run_guarded(&mut env, $f);

        match result {
            Ok(val) => val,
            Err(e) => {
                throw_java_exception(&mut env, "java/lang/IllegalArgumentException", &e);
                std::ptr::null_mut()
            }
        }
    }};
}

/// Macro for JNI functions returning `jobject` (null on error)
/// Usage: `jni_fn_object!(env, _class, |env| -> Result<jobject, String> { ... })`
#[macro_export]
macro_rules! jni_fn_object {
    ($env:expr, $class:expr, $f:expr) => {{
        use $crate::panic::{run_guarded, throw_java_exception};

        let mut env = $env;
        let result = run_guarded(&mut env, $f);

        match result {
            Ok(val) => val,
            Err(e) => {
                throw_java_exception(&mut env, "java/lang/IllegalArgumentException", &e);
                std::ptr::null_mut()
            }
        }
    }};
}

/// Macro for JNI functions returning `()` (void)
/// Usage: `jni_fn_void!(env, _class, |env| -> Result<(), String> { ... })`
#[macro_export]
macro_rules! jni_fn_void {
    ($env:expr, $class:expr, $f:expr) => {{
        use $crate::panic::{run_guarded, throw_java_exception};

        let mut env = $env;
        let result = run_guarded(&mut env, $f);

        if let Err(e) = result {
            throw_java_exception(&mut env, "java/lang/IllegalArgumentException", &e);
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic;

    /// Construct a `JNIEnv` without a JVM for host-side tests.
    ///
    /// `JNIEnv::from_raw` only null-checks and wraps the pointer. `run_guarded`
    /// and the test closures never call any JNI function, so a valid outer
    /// pointer to a placeholder interface pointer is sufficient here.
    fn host_test_env() -> JNIEnv<'static> {
        let interface: jni::sys::JNIEnv = std::ptr::NonNull::dangling().as_ptr();
        let raw = Box::leak(Box::new(interface));
        // SAFETY: `raw` is non-null; no JNI method is invoked on the result.
        unsafe { JNIEnv::from_raw(raw).expect("non-null JNIEnv pointer") }
    }

    #[test]
    fn test_run_guarded_panicking_closure_returns_err() {
        let mut env = host_test_env();
        let result = run_guarded(&mut env, |_env| -> Result<i32, String> {
            panic!("boom inside guarded closure");
        });
        assert_eq!(result, Err("panic: boom inside guarded closure".to_string()));
    }

    #[test]
    fn test_run_guarded_success_passes_through() {
        let mut env = host_test_env();
        let result = run_guarded(&mut env, |_env| Ok::<i32, String>(42));
        assert_eq!(result, Ok(42));
    }

    #[test]
    fn test_panic_catch_str() {
        // Test that panic::catch_unwind catches &str panic
        let result = panic::catch_unwind(|| {
            panic!("boom");
        });
        assert!(result.is_err());
        let err = result.unwrap_err();
        let msg = err.downcast_ref::<&str>().unwrap();
        assert_eq!(*msg, "boom");
    }

    #[test]
    fn test_panic_catch_string() {
        // Test that panic::catch_unwind catches String panic
        let result = panic::catch_unwind(|| {
            panic!("{}", "custom message");
        });
        assert!(result.is_err());
        let err = result.unwrap_err();
        let msg = err.downcast_ref::<String>().unwrap();
        assert_eq!(msg, "custom message");
    }

    #[test]
    fn test_panic_catch_other() {
        // Test that panic::catch_unwind catches other panic types
        let result = panic::catch_unwind(|| {
            panic!("{}", 42);
        });
        assert!(result.is_err());
        let err = result.unwrap_err();
        let msg = err.downcast_ref::<String>().unwrap();
        assert_eq!(msg, "42");
    }

    #[test]
    fn test_panic_no_unwind() {
        // Test that normal execution works
        let result = panic::catch_unwind(|| {
            Ok::<i32, String>(42)
        });
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), Ok(42));
    }
}