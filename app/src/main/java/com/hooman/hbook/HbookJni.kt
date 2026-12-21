package com.hooman.hbook

import android.content.Context
import android.content.SharedPreferences
import android.util.Log

/**
 * JNI bridge for Hbook Rust modules.
 * This class provides the Kotlin-side implementation of the native methods.
 */
class HbookJni {
    companion object {
        private const val TAG = "HbookJni"
        private var sInitialized = false
        private lateinit var sContext: Context
        private lateinit var sPrefs: SharedPreferences

        /**
         * Initialize the JNI bridge.
         * Must be called from Application.onCreate() or MainActivity.onCreate()
         */
        @JvmStatic
        fun init(context: Context) {
            if (sInitialized) return
            sContext = context.applicationContext
            // Legacy-compatible prefs file shared with Kotlin ReaderStore.
            sPrefs = sContext.getSharedPreferences("hbook_reader", Context.MODE_PRIVATE)
            // Load the native library
            System.loadLibrary("hbook_jni")
            // Initialize Rust store
            nativeInitStore()
            sInitialized = true
            Log.d(TAG, "HbookJni initialized")
        }

        // =====================================================================
        // EPUB Native Methods
        // =====================================================================

        @JvmStatic
        external fun nativeOpenEpub(path: String): Long

        @JvmStatic
        external fun nativeOpenEpubIn(path: String, extractDir: String): Long

        @JvmStatic
        external fun nativeOpenBookIn(path: String, extractDir: String): Long

        @JvmStatic
        external fun nativeFreeEpub(handle: Long)

        @JvmStatic
        external fun nativeGetEpubTitle(handle: Long): String

        @JvmStatic
        external fun nativeGetEpubAuthor(handle: Long): String

        @JvmStatic
        external fun nativeGetEpubChapterCount(handle: Long): Int

        @JvmStatic
        external fun nativeGetEpubChapter(handle: Long, index: Int): EpubChapter

        // =====================================================================
        // Store Native Methods (forward to SharedPreferences)
        // =====================================================================

        @JvmStatic
        external fun nativeSaveProgress(bookKey: String, chapter: Int, scrollY: Int): Boolean

        @JvmStatic
        external fun nativeGetProgress(bookKey: String): Long

        @JvmStatic
        external fun nativeSaveMark(
            bookKey: String,
            markType: String,
            text: String,
            note: String,
            timestamp: Long
        ): Boolean

        @JvmStatic
        external fun nativeGetMarks(bookKey: String): String

        // =====================================================================
        // Quote Native Methods
        // =====================================================================

        @JvmStatic
        external fun nativeCreateQuoteLayout(
            text: String,
            themeOrdinal: Int,
            width: Int,
            height: Int,
            fontSize: Int,
            lineHeight: Float
        ): String

        // =====================================================================
        // Store Implementation (called from Rust via JNI)
        // =====================================================================

        @JvmStatic
        fun saveProgress(bookKey: String, chapter: Int, scrollY: Int): Boolean {
            return try {
                sPrefs.edit()
                    .putInt("${bookKey}.chapter", chapter)
                    .putInt("${bookKey}.scroll", scrollY)
                    .apply()
                true
            } catch (e: Exception) {
                Log.e(TAG, "saveProgress failed", e)
                false
            }
        }

        /** Packed as `chapter shl 32 or (scrollY and 0xFFFFFFFF)` to match nativeGetProgress. */
        @JvmStatic
        fun getProgress(bookKey: String): Long {
            val chapter = sPrefs.getInt("${bookKey}.chapter", 0)
            val scroll = sPrefs.getInt("${bookKey}.scroll", 0)
            return (chapter.toLong() shl 32) or (scroll.toLong() and 0xFFFFFFFFL)
        }

        @JvmStatic
        fun saveMark(
            bookKey: String,
            markType: String,
            text: String,
            note: String,
            timestamp: Long
        ): Boolean {
            return try {
                val key = "${bookKey}.marks"
                val existing = sPrefs.getString(key, "").orEmpty()
                val line = listOf(
                    cleanTsvField(markType),
                    cleanTsvField(text),
                    cleanTsvField(note),
                ).joinToString("\t")
                sPrefs.edit().putString(key, (existing + "\n" + line).trim()).apply()
                true
            } catch (e: Exception) {
                Log.e(TAG, "saveMark failed", e)
                false
            }
        }

        @JvmStatic
        fun getMarks(bookKey: String): String {
            return sPrefs.getString("${bookKey}.marks", "").orEmpty()
        }

        @JvmStatic
        fun clearBook(bookKey: String): Boolean {
            return try {
                sPrefs.edit()
                    .remove("${bookKey}.chapter")
                    .remove("${bookKey}.scroll")
                    .remove("${bookKey}.marks")
                    .apply()
                true
            } catch (e: Exception) {
                Log.e(TAG, "clearBook failed", e)
                false
            }
        }

        @JvmStatic
        fun clearAll(): Boolean {
            return try {
                sPrefs.edit().clear().apply()
                true
            } catch (e: Exception) {
                Log.e(TAG, "clearAll failed", e)
                false
            }
        }

        private fun cleanTsvField(value: String): String =
            value.replace(Regex("[\\t\\r\\n]+"), " ").trim()

        @JvmStatic
        external fun nativeInitStore()
    }
}