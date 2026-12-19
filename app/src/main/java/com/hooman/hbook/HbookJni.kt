package com.hooman.hbook

import android.content.Context
import android.content.SharedPreferences
import android.util.Log
import com.google.gson.Gson
import com.google.gson.reflect.TypeToken
import java.lang.reflect.Type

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
        private val sGson = Gson()

        /**
         * Initialize the JNI bridge.
         * Must be called from Application.onCreate() or MainActivity.onCreate()
         */
        @JvmStatic
        fun init(context: Context) {
            if (sInitialized) return
            sContext = context.applicationContext
            sPrefs = sContext.getSharedPreferences("hbook_rust", Context.MODE_PRIVATE)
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

        @JvmStatic
        fun getProgress(bookKey: String): Pair<Int, Int> {
            val chapter = sPrefs.getInt("${bookKey}.chapter", 0)
            val scroll = sPrefs.getInt("${bookKey}.scroll", 0)
            return Pair(chapter, scroll)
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
                val existingJson = sPrefs.getString(key, "[]") ?: "[]"
                val type = object : TypeToken<List<Mark>>() {}.type
                val marks = sGson.fromJson<List<Mark>>(existingJson, type) ?: mutableListOf()

                marks.add(Mark(markType, text, note, timestamp))

                sPrefs.edit()
                    .putString(key, sGson.toJson(marks))
                    .apply()
                true
            } catch (e: Exception) {
                Log.e(TAG, "saveMark failed", e)
                false
            }
        }

        @JvmStatic
        fun getMarks(bookKey: String): String {
            val key = "${bookKey}.marks"
            val existingJson = sPrefs.getString(key, "[]") ?: "[]"
            return existingJson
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

        @JvmStatic
        private external fun nativeInitStore()
    }

    /**
     * Mark data class matching Rust Mark struct
     */
    data class Mark(
        val type: String,      // "Note", "Highlight", "Quote"
        val text: String,
        val note: String,
        val timestamp: Long
    )
}

/**
 * EpubChapter data class matching Rust EpubChapter struct
 */
data class EpubChapter(
    val id: String,
    val href: String,
    val title: String,
    val html: String,
    val baseUrl: String
)