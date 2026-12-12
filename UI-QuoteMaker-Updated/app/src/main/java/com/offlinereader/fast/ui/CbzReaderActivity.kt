package com.offlinereader.fast.ui

import android.graphics.BitmapFactory
import android.os.Bundle
import android.view.ViewGroup
import android.widget.*
import androidx.appcompat.app.AppCompatActivity
import com.google.android.material.appbar.MaterialToolbar
import com.offlinereader.fast.data.ReaderDbHelper
import com.offlinereader.fast.model.Book
import com.offlinereader.fast.model.ReadingStatus
import com.offlinereader.fast.parser.BookParsers
import java.io.File

class CbzReaderActivity : AppCompatActivity() {

    private lateinit var db: ReaderDbHelper
    private lateinit var book: Book
    private lateinit var imageView: ImageView
    private lateinit var pageLabel: TextView
    private var pages: List<File> = emptyList()
    private var currentPage = 0

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        db = ReaderDbHelper.get(this)
        book = db.getBookById(intent.getLongExtra("book_id", -1L)) ?: run { finish(); return }
        pages = BookParsers.parseCbz(File(book.localPath), File(book.extractedDir))
        currentPage = book.currentChapterOrPage.coerceIn(0, (pages.size - 1).coerceAtLeast(0))

        val root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; layoutParams = ViewGroup.LayoutParams(-1, -1) }
        val toolbar = MaterialToolbar(this).apply {
            title = book.title
            setNavigationIcon(android.R.drawable.ic_menu_revert)
            setNavigationOnClickListener { finish() }
        }
        root.addView(toolbar)

        imageView = ImageView(this).apply {
            layoutParams = LinearLayout.LayoutParams(-1, 0, 1f)
            setBackgroundColor(android.graphics.Color.BLACK)
        }
        root.addView(imageView)

        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(24, 12, 24, 12)
            val prev = Button(context).apply { text = "قبلی"; setOnClickListener { if (currentPage > 0) { currentPage--; renderPage() } } }
            pageLabel = TextView(context).apply { layoutParams = LinearLayout.LayoutParams(0, -2, 1f); gravity = android.view.Gravity.CENTER }
            val next = Button(context).apply { text = "بعدی"; setOnClickListener { if (currentPage < pages.lastIndex) { currentPage++; renderPage() } } }
            addView(prev); addView(pageLabel); addView(next)
        }
        root.addView(bar)
        setContentView(root)
        renderPage()
    }

    private fun renderPage() {
        val total = pages.size.coerceAtLeast(1)
        pageLabel.text = "${currentPage + 1} / $total"
        db.updateProgress(book.id, currentPage, ((currentPage + 1).toFloat() / total) * 100f, if (currentPage + 1 >= total) ReadingStatus.FINISHED else ReadingStatus.READING)
        pages.getOrNull(currentPage)?.let { imageView.setImageBitmap(BitmapFactory.decodeFile(it.absolutePath)) }
    }
}
