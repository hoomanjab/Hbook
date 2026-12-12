package com.offlinereader.fast.data

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import com.offlinereader.fast.model.*
import org.json.JSONArray
import org.json.JSONObject

class ReaderDbHelper private constructor(context: Context) :
    SQLiteOpenHelper(context.applicationContext, "offline_reader_fast.db", null, 1) {

    companion object {
        @Volatile private var instance: ReaderDbHelper? = null
        fun get(context: Context): ReaderDbHelper =
            instance ?: synchronized(this) { instance ?: ReaderDbHelper(context).also { instance = it } }
    }

    override fun onConfigure(db: SQLiteDatabase) {
        super.onConfigure(db)
        db.setForeignKeyConstraintsEnabled(true)
    }

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL("""
            CREATE TABLE books (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                author TEXT NOT NULL,
                description TEXT NOT NULL,
                format TEXT NOT NULL,
                localPath TEXT NOT NULL,
                extractedDir TEXT NOT NULL,
                coverPath TEXT,
                shelf TEXT NOT NULL,
                status TEXT NOT NULL,
                isFavorite INTEGER NOT NULL DEFAULT 0,
                isTrashed INTEGER NOT NULL DEFAULT 0,
                currentChapterOrPage INTEGER NOT NULL DEFAULT 0,
                totalChaptersOrPages INTEGER NOT NULL DEFAULT 1,
                progressPercent REAL NOT NULL DEFAULT 0,
                totalReadingSeconds INTEGER NOT NULL DEFAULT 0,
                addedAt INTEGER NOT NULL,
                lastReadAt INTEGER NOT NULL
            )
        """.trimIndent())

        db.execSQL("CREATE TABLE shelves (name TEXT PRIMARY KEY, createdAt INTEGER NOT NULL)")
        db.execSQL("INSERT INTO shelves (name, createdAt) VALUES ('عمومی', ${System.currentTimeMillis()})")

        db.execSQL("""
            CREATE TABLE bookmarks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                bookId INTEGER NOT NULL,
                chapterOrPage INTEGER NOT NULL,
                label TEXT NOT NULL,
                createdAt INTEGER NOT NULL,
                FOREIGN KEY(bookId) REFERENCES books(id) ON DELETE CASCADE
            )
        """.trimIndent())

        db.execSQL("""
            CREATE TABLE highlights (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                bookId INTEGER NOT NULL,
                chapterIndex INTEGER NOT NULL,
                quoteText TEXT NOT NULL,
                note TEXT NOT NULL,
                colorHex TEXT NOT NULL,
                isUnderline INTEGER NOT NULL DEFAULT 0,
                createdAt INTEGER NOT NULL,
                FOREIGN KEY(bookId) REFERENCES books(id) ON DELETE CASCADE
            )
        """.trimIndent())
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {}

    fun insertBook(b: Book): Long {
        val cv = ContentValues().apply {
            put("title", b.title)
            put("author", b.author)
            put("description", b.description)
            put("format", b.format.name)
            put("localPath", b.localPath)
            put("extractedDir", b.extractedDir)
            put("coverPath", b.coverPath)
            put("shelf", b.shelf)
            put("status", b.status.name)
            put("isFavorite", if (b.isFavorite) 1 else 0)
            put("isTrashed", if (b.isTrashed) 1 else 0)
            put("currentChapterOrPage", b.currentChapterOrPage)
            put("totalChaptersOrPages", b.totalChaptersOrPages)
            put("progressPercent", b.progressPercent)
            put("totalReadingSeconds", b.totalReadingSeconds)
            put("addedAt", b.addedAt)
            put("lastReadAt", b.lastReadAt)
        }
        return writableDatabase.insert("books", null, cv)
    }

    fun getBooks(trashed: Boolean = false): List<Book> {
        val list = mutableListOf<Book>()
        readableDatabase.rawQuery(
            "SELECT * FROM books WHERE isTrashed = ? ORDER BY lastReadAt DESC, addedAt DESC",
            arrayOf(if (trashed) "1" else "0")
        ).use { c ->
            while (c.moveToNext()) {
                list.add(
                    Book(
                        id = c.getLong(c.getColumnIndexOrThrow("id")),
                        title = c.getString(c.getColumnIndexOrThrow("title")),
                        author = c.getString(c.getColumnIndexOrThrow("author")),
                        description = c.getString(c.getColumnIndexOrThrow("description")),
                        format = BookFormat.valueOf(c.getString(c.getColumnIndexOrThrow("format"))),
                        localPath = c.getString(c.getColumnIndexOrThrow("localPath")),
                        extractedDir = c.getString(c.getColumnIndexOrThrow("extractedDir")),
                        coverPath = c.getString(c.getColumnIndexOrThrow("coverPath")),
                        shelf = c.getString(c.getColumnIndexOrThrow("shelf")),
                        status = ReadingStatus.valueOf(c.getString(c.getColumnIndexOrThrow("status"))),
                        isFavorite = c.getInt(c.getColumnIndexOrThrow("isFavorite")) == 1,
                        isTrashed = c.getInt(c.getColumnIndexOrThrow("isTrashed")) == 1,
                        currentChapterOrPage = c.getInt(c.getColumnIndexOrThrow("currentChapterOrPage")),
                        totalChaptersOrPages = c.getInt(c.getColumnIndexOrThrow("totalChaptersOrPages")),
                        progressPercent = c.getFloat(c.getColumnIndexOrThrow("progressPercent")),
                        totalReadingSeconds = c.getLong(c.getColumnIndexOrThrow("totalReadingSeconds")),
                        addedAt = c.getLong(c.getColumnIndexOrThrow("addedAt")),
                        lastReadAt = c.getLong(c.getColumnIndexOrThrow("lastReadAt"))
                    )
                )
            }
        }
        return list
    }

    fun getBookById(id: Long): Book? = (getBooks(false) + getBooks(true)).firstOrNull { it.id == id }

    fun updateMetadata(id: Long, title: String, author: String, shelf: String, desc: String) {
        addShelf(shelf)
        val cv = ContentValues().apply {
            put("title", title); put("author", author); put("shelf", shelf); put("description", desc)
        }
        writableDatabase.update("books", cv, "id = ?", arrayOf(id.toString()))
    }

    fun toggleFavorite(id: Long, fav: Boolean) {
        val cv = ContentValues().apply { put("isFavorite", if (fav) 1 else 0) }
        writableDatabase.update("books", cv, "id = ?", arrayOf(id.toString()))
    }

    fun setTrashed(id: Long, trashed: Boolean) {
        val cv = ContentValues().apply { put("isTrashed", if (trashed) 1 else 0) }
        writableDatabase.update("books", cv, "id = ?", arrayOf(id.toString()))
    }

    fun deletePermanently(id: Long) {
        writableDatabase.delete("books", "id = ?", arrayOf(id.toString()))
    }

    fun updateProgress(id: Long, chapterOrPage: Int, progress: Float, status: ReadingStatus) {
        val cv = ContentValues().apply {
            put("currentChapterOrPage", chapterOrPage)
            put("progressPercent", progress)
            put("status", status.name)
            put("lastReadAt", System.currentTimeMillis())
        }
        writableDatabase.update("books", cv, "id = ?", arrayOf(id.toString()))
    }

    fun addReadingSeconds(id: Long, seconds: Long) {
        writableDatabase.execSQL("UPDATE books SET totalReadingSeconds = totalReadingSeconds + ? WHERE id = ?", arrayOf(seconds, id))
    }

    fun getShelves(): List<String> {
        val out = mutableListOf<String>()
        readableDatabase.rawQuery("SELECT name FROM shelves ORDER BY createdAt ASC", null).use { c ->
            while (c.moveToNext()) out.add(c.getString(0))
        }
        return out
    }

    fun addShelf(name: String) {
        if (name.isBlank()) return
        val cv = ContentValues().apply { put("name", name.trim()); put("createdAt", System.currentTimeMillis()) }
        writableDatabase.insertWithOnConflict("shelves", null, cv, SQLiteDatabase.CONFLICT_IGNORE)
    }

    fun deleteShelf(name: String) {
        if (name == "عمومی") return
        writableDatabase.execSQL("UPDATE books SET shelf = 'عمومی' WHERE shelf = ?", arrayOf(name))
        writableDatabase.delete("shelves", "name = ?", arrayOf(name))
    }

    fun insertBookmark(bookId: Long, chapterOrPage: Int, label: String) {
        val cv = ContentValues().apply {
            put("bookId", bookId); put("chapterOrPage", chapterOrPage)
            put("label", label); put("createdAt", System.currentTimeMillis())
        }
        writableDatabase.insert("bookmarks", null, cv)
    }

    fun getBookmarks(bookId: Long): List<Bookmark> {
        val out = mutableListOf<Bookmark>()
        readableDatabase.rawQuery("SELECT * FROM bookmarks WHERE bookId = ? ORDER BY createdAt DESC", arrayOf(bookId.toString())).use { c ->
            while (c.moveToNext()) {
                out.add(Bookmark(c.getLong(0), c.getLong(1), c.getInt(2), c.getString(3), c.getLong(4)))
            }
        }
        return out
    }

    fun deleteBookmark(id: Long) {
        writableDatabase.delete("bookmarks", "id = ?", arrayOf(id.toString()))
    }

    fun insertHighlight(bookId: Long, chapterIdx: Int, quote: String, note: String, colorHex: String, underline: Boolean) {
        val cv = ContentValues().apply {
            put("bookId", bookId); put("chapterIndex", chapterIdx); put("quoteText", quote)
            put("note", note); put("colorHex", colorHex); put("isUnderline", if (underline) 1 else 0)
            put("createdAt", System.currentTimeMillis())
        }
        writableDatabase.insert("highlights", null, cv)
    }

    fun getHighlights(bookId: Long): List<Highlight> {
        val out = mutableListOf<Highlight>()
        readableDatabase.rawQuery("SELECT * FROM highlights WHERE bookId = ? ORDER BY createdAt DESC", arrayOf(bookId.toString())).use { c ->
            while (c.moveToNext()) {
                out.add(Highlight(c.getLong(0), c.getLong(1), c.getInt(2), c.getString(3), c.getString(4), c.getString(5), c.getInt(6) == 1, c.getLong(7)))
            }
        }
        return out
    }

    fun deleteHighlight(id: Long) {
        writableDatabase.delete("highlights", "id = ?", arrayOf(id.toString()))
    }

    fun exportBackupJson(): String {
        val root = JSONObject()
        root.put("version", 2)
        root.put("exportedAt", System.currentTimeMillis())
        val arr = JSONArray()
        for (b in getBooks(false)) {
            val obj = JSONObject().apply {
                put("title", b.title)
                put("author", b.author)
                put("shelf", b.shelf)
                put("progressPercent", b.progressPercent.toDouble())
                put("totalReadingSeconds", b.totalReadingSeconds)
                put("bookmarks", JSONArray().apply {
                    getBookmarks(b.id).forEach { bm -> put(JSONObject().put("chapterOrPage", bm.chapterOrPage).put("label", bm.label)) }
                })
                put("highlights", JSONArray().apply {
                    getHighlights(b.id).forEach { hl ->
                        put(JSONObject().put("chapter", hl.chapterIndex).put("quote", hl.quoteText).put("note", hl.note).put("color", hl.colorHex))
                    }
                })
            }
            arr.put(obj)
        }
        root.put("books", arr)
        return root.toString(2)
    }
}
