//! Android logger initialization
//!
//! This module initializes the `android_logger` crate so that Rust `log` macros
//! (info!, warn!, error!, debug!, trace!) output to Android logcat.

#[cfg(target_os = "android")]
use std::sync::Once;

#[cfg(target_os = "android")]
static LOGGER_INIT: Once = Once::new();

/// Initialize the Android logger.
///
/// This should be called once during library initialization (e.g., from
/// `Java_com_hooman_hbook_HbookJni_initStore`).
/// Safe to call multiple times; subsequent calls are no-ops.
pub fn init_android_logger() {
    #[cfg(target_os = "android")]
    {
        LOGGER_INIT.call_once(|| {
            android_logger::init_once(
                android_logger::Config::default()
                    .with_tag("HbookRust")
                    .with_max_level(log::LevelFilter::Debug),
            );
        });
    }

    #[cfg(not(target_os = "android"))]
    {
        // On non-Android platforms, initialize a simple env_logger for testing
        #[cfg(debug_assertions)]
        {
            use std::sync::Once;
            static INIT: Once = Once::new();
            INIT.call_once(|| {
                env_logger::Builder::from_default_env()
                    .filter_level(log::LevelFilter::Debug)
                    .init();
            });
        }
    }
}

/// Re-export log macros for convenience
pub use log::{debug, error, info, trace, warn};