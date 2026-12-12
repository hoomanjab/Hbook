package com.offlinereader.fast.model

enum class BookFormat { EPUB, PDF, TXT, FB2, MD, HTML, CBZ }
enum class ReadingStatus { UNREAD, READING, FINISHED }

enum class SortOption(val label: String) {
    RECENTLY_READ("آخرین مطالعه"),
    RECENTLY_ADDED("جدیدترین"),
    TITLE("عنوان"),
    AUTHOR("نویسنده"),
    PROGRESS("درصد پیشرفت")
}

data class Book(
    val id: Long = 0,
    val title: String,
    val author: String = "ناشناس",
    val description: String = "",
    val format: BookFormat,
    val localPath: String,
    val extractedDir: String = "",
    val coverPath: String? = null,
    val shelf: String = "عمومی",
    val status: ReadingStatus = ReadingStatus.UNREAD,
    val isFavorite: Boolean = false,
    val isTrashed: Boolean = false,
    val currentChapterOrPage: Int = 0,
    val totalChaptersOrPages: Int = 1,
    val progressPercent: Float = 0f,
    val totalReadingSeconds: Long = 0L,
    val addedAt: Long = System.currentTimeMillis(),
    val lastReadAt: Long = 0L
)

data class Bookmark(
    val id: Long = 0,
    val bookId: Long,
    val chapterOrPage: Int,
    val label: String,
    val createdAt: Long = System.currentTimeMillis()
)

data class Highlight(
    val id: Long = 0,
    val bookId: Long,
    val chapterIndex: Int,
    val quoteText: String,
    val note: String = "",
    val colorHex: String = "#FFE082",
    val isUnderline: Boolean = false,
    val createdAt: Long = System.currentTimeMillis()
)
