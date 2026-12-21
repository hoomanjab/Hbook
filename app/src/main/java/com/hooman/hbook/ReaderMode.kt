package com.hooman.hbook

import android.content.Context

/** Reading layout for reflowable books. Persisted as a single global setting. */
enum class ReaderMode(val id: String, val label: String, val shortLabel: String) {
    SCROLL("scroll", "Vertical scroll", "Scroll"),
    PAGED_LTR("paged_ltr", "Pages, left to right", "LTR"),
    PAGED_RTL("paged_rtl", "Pages, right to left", "RTL");

    val paged: Boolean get() = this != SCROLL
    val rtl: Boolean get() = this == PAGED_RTL

    companion object {
        fun fromId(raw: String?): ReaderMode =
            entries.firstOrNull { it.id == raw } ?: SCROLL
    }
}

/** Chapter + character offsets for a saved selection. */
data class SelectionAnchor(
    val chapter: Int,
    val start: Int,
    val end: Int,
)

/**
 * Small Kotlin-side settings store. Kept separate from the Rust-backed store so
 * the frozen JNI signatures and legacy progress/mark schema stay untouched.
 */
class ReaderSettings(context: Context) {
    private val prefs = context.applicationContext
        .getSharedPreferences("hbook_settings", Context.MODE_PRIVATE)

    fun mode(): ReaderMode = ReaderMode.fromId(prefs.getString(KEY_MODE, null))

    fun saveMode(mode: ReaderMode) {
        prefs.edit().putString(KEY_MODE, mode.id).apply()
    }

    fun justified(): Boolean = prefs.getBoolean(KEY_JUSTIFIED, false)

    fun saveJustified(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_JUSTIFIED, enabled).apply()
    }

    fun customFontPath(): String? =
        prefs.getString(KEY_FONT_PATH, null)?.takeIf { it.isNotBlank() }

    fun customFontName(): String? =
        prefs.getString(KEY_FONT_NAME, null)?.takeIf { it.isNotBlank() }

    /** Persist or clear the imported reading font (path lives inside app storage). */
    fun saveCustomFont(path: String?, name: String?) {
        val editor = prefs.edit()
        if (path.isNullOrBlank()) {
            editor.remove(KEY_FONT_PATH)
        } else {
            editor.putString(KEY_FONT_PATH, path.trim())
        }
        val cleanName = name?.replace(Regex("[\\t\\r\\n]+"), " ")?.trim()?.take(60)
        if (cleanName.isNullOrBlank()) {
            editor.remove(KEY_FONT_NAME)
        } else {
            editor.putString(KEY_FONT_NAME, cleanName)
        }
        editor.apply()
    }

    /**
     * Anchors are stored beside the legacy mark log (not inside the TSV/JSON
     * mark payload) so existing marks remain readable by the Rust store.
     */
    fun saveMarkAnchor(bookKey: String, type: String, text: String, anchor: SelectionAnchor) {
        if (bookKey.isEmpty()) return
        val key = "$bookKey.markAnchors"
        val safeType = sanitizeField(type, 32)
        val safeText = sanitizeField(text, 20_000)
        val line = listOf(
            safeType,
            anchor.chapter.toString(),
            anchor.start.toString(),
            anchor.end.toString(),
            safeText,
        ).joinToString("\t")
        val old = prefs.getString(key, "").orEmpty()
        prefs.edit().putString(key, (old + "\n" + line).trim()).apply()
    }

    private fun sanitizeField(value: String, maxChars: Int): String =
        value.replace(Regex("[\\t\\r\\n]+"), " ").trim().take(maxChars)

    private companion object {
        const val KEY_MODE = "reader_mode"
        const val KEY_JUSTIFIED = "reader_justified"
        const val KEY_FONT_PATH = "reader_font_path"
        const val KEY_FONT_NAME = "reader_font_name"
    }
}
