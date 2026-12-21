package com.hooman.hbook

import android.content.Context
import android.util.Log
import org.json.JSONArray

/**
 * Store facade backed by the Rust core (hbook-jni), with the legacy Kotlin
 * [ReaderStore] as a fallback.
 *
 * Both paths persist to the same `hbook_reader` SharedPreferences file with
 * the same keys and TSV mark format, so existing reading progress and marks
 * survive the switch, and a fallback write stays visible to the Rust path.
 */
class RustStore(context: Context) {
    private val appContext = context.applicationContext
    private val legacy = ReaderStore(context)

    fun saveProgress(key: String, chapter: Int, scrollY: Int) {
        if (RustCore.ensure(appContext)) {
            try {
                if (HbookJni.nativeSaveProgress(key, chapter, scrollY)) return
            } catch (t: Throwable) {
                Log.w(TAG, "nativeSaveProgress failed; using Kotlin store", t)
            }
        }
        legacy.saveProgress(key, chapter, scrollY)
    }

    fun chapter(key: String): Int = readProgress(key)?.first ?: legacy.chapter(key)

    fun scroll(key: String): Int = readProgress(key)?.second ?: legacy.scroll(key)

    fun saveMark(book: String, type: String, text: String, note: String = "") {
        val safeType = cleanTsv(type)
        val safeText = cleanTsv(text)
        val safeNote = cleanTsv(note)
        if (RustCore.ensure(appContext)) {
            try {
                val timestamp = System.currentTimeMillis()
                if (HbookJni.nativeSaveMark(book, safeType, safeText, safeNote, timestamp)) return
            } catch (t: Throwable) {
                Log.w(TAG, "nativeSaveMark failed; using Kotlin store", t)
            }
        }
        legacy.saveMark(book, safeType, safeText, safeNote)
    }

    fun marks(book: String): List<String> {
        if (RustCore.ensure(appContext)) {
            try {
                return parseMarksJson(HbookJni.nativeGetMarks(book))
            } catch (t: Throwable) {
                Log.w(TAG, "nativeGetMarks failed; using Kotlin store", t)
            }
        }
        return legacy.marks(book)
    }

    private fun readProgress(key: String): Pair<Int, Int>? {
        if (!RustCore.ensure(appContext)) return null
        return try {
            val packed = HbookJni.nativeGetProgress(key)
            Pair((packed shr 32).toInt(), packed.toInt())
        } catch (t: Throwable) {
            Log.w(TAG, "nativeGetProgress failed; using Kotlin store", t)
            null
        }
    }

    /**
     * Convert the Rust `Mark` JSON array into the legacy TSV lines consumed by
     * `MainActivity.parseMarks` (`type\ttext\tnote`).
     */
    private fun parseMarksJson(raw: String): List<String> {
        val arr = JSONArray(raw)
        val out = ArrayList<String>(arr.length())
        for (i in 0 until arr.length()) {
            val mark = arr.getJSONObject(i)
            val type = canonicalType(mark.optString("type"))
            val text = mark.optString("text")
            val note = mark.optString("note")
            out += listOf(type, text, note).joinToString("\t")
        }
        return out
    }

    /** Rust serializes mark types in lowercase; restore the legacy labels. */
    private fun canonicalType(raw: String): String = when (raw.lowercase()) {
        "highlight" -> "Highlight"
        "quote" -> "Quote"
        else -> "Note"
    }

    private fun cleanTsv(value: String): String =
        value.replace(Regex("[\\t\\r\\n]+"), " ").trim()

    private companion object {
        const val TAG = "HbookRustStore"
    }
}
