package com.hooman.hbook

import android.content.Context

class ReaderStore(context: Context) {
    private val p = context.getSharedPreferences("hbook_reader", Context.MODE_PRIVATE)
    fun saveProgress(key: String, chapter: Int, scrollY: Int) =
        p.edit().putInt("$key.chapter", chapter).putInt("$key.scroll", scrollY).apply()
    fun chapter(key: String) = p.getInt("$key.chapter", 0)
    fun scroll(key: String) = p.getInt("$key.scroll", 0)
    fun saveMark(book: String, type: String, text: String, note: String = "") {
        val k = "$book.marks"
        val old = p.getString(k, "").orEmpty()
        val line = listOf(cleanField(type), cleanField(text), cleanField(note)).joinToString("\t")
        p.edit().putString(k, (old + "\n" + line).trim()).apply()
    }
    fun marks(book: String) = p.getString("$book.marks", "").orEmpty().lines().filter { it.isNotBlank() }

    private fun cleanField(value: String): String =
        value.replace(Regex("[\\t\\r\\n]+"), " ").trim()
}
