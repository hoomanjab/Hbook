package com.hooman.hbook

import android.content.Context
import android.util.Log

/**
 * Shared one-time initializer for the Rust core (hbook-jni).
 *
 * Keeps [HbookJni.init] behind a single lock so EPUB loading and store calls
 * can both reach it from any thread. Callers treat `false` as "use the Kotlin
 * fallback".
 */
internal object RustCore {
    private const val TAG = "HbookRustCore"

    @Volatile
    private var nativeReady = false

    fun ensure(context: Context): Boolean {
        if (nativeReady) return true
        synchronized(this) {
            if (nativeReady) return true
            try {
                HbookJni.init(context.applicationContext)
                nativeReady = true
            } catch (t: Throwable) {
                Log.w(TAG, "Rust core unavailable", t)
            }
        }
        return nativeReady
    }
}
