package com.offlinereader.fast.ui

import android.graphics.Bitmap
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.pdf.PdfRenderer
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.view.ViewGroup
import android.widget.*
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import com.google.android.material.appbar.MaterialToolbar
import com.offlinereader.fast.data.ReaderDbHelper
import com.offlinereader.fast.model.Book
import com.offlinereader.fast.model.ReadingStatus
import java.io.File

class PdfReaderActivity : AppCompatActivity() {

    private lateinit var db: ReaderDbHelper
    private lateinit var book: Book
    private lateinit var pfd: ParcelFileDescriptor
    private lateinit var renderer: PdfRenderer
    private lateinit var imageView: ImageView
    private lateinit var pageLabel: TextView

    private var currentPage = 0
    private var nightMode = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        db = ReaderDbHelper.get(this)
        book = db.getBookById(intent.getLongExtra("book_id", -1L)) ?: run { finish(); return }
        currentPage = book.currentChapterOrPage

        pfd = ParcelFileDescriptor.open(File(book.localPath), ParcelFileDescriptor.MODE_READ_ONLY)
        renderer = PdfRenderer(pfd)

        val root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; layoutParams = ViewGroup.LayoutParams(-1, -1) }
        val toolbar = MaterialToolbar(this).apply {
            title = book.title
            setNavigationIcon(android.R.drawable.ic_menu_revert)
            setNavigationOnClickListener { finish() }
            menu.add("حالت شب").setOnMenuItemClickListener { nightMode = !nightMode; renderPage(); true }
            menu.add("پرش به صفحه").setOnMenuItemClickListener { showGoToDialog(); true }
            menu.add("نشانک").setOnMenuItemClickListener {
                db.insertBookmark(book.id, currentPage, "صفحه ${currentPage + 1}")
                Toast.makeText(this@PdfReaderActivity, "نشانک ذخیره شد", Toast.LENGTH_SHORT).show(); true
            }
        }
        root.addView(toolbar)

        imageView = ImageView(this).apply {
            layoutParams = LinearLayout.LayoutParams(-1, 0, 1f)
            setBackgroundColor(0xFF222222.toInt())
        }
        root.addView(imageView)

        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(24, 12, 24, 12)
            val prev = Button(context).apply { text = "قبلی"; setOnClickListener { if (currentPage > 0) { currentPage--; renderPage() } } }
            pageLabel = TextView(context).apply { layoutParams = LinearLayout.LayoutParams(0, -2, 1f); gravity = android.view.Gravity.CENTER }
            val next = Button(context).apply { text = "بعدی"; setOnClickListener { if (currentPage < renderer.pageCount - 1) { currentPage++; renderPage() } } }
            addView(prev); addView(pageLabel); addView(next)
        }
        root.addView(bar)

        setContentView(root)
        renderPage()
    }

    private fun renderPage() {
        val total = renderer.pageCount.coerceAtLeast(1)
        val idx = currentPage.coerceIn(0, total - 1)
        pageLabel.text = "${idx + 1} / $total"
        db.updateProgress(book.id, idx, ((idx + 1).toFloat() / total) * 100f, if (idx + 1 >= total) ReadingStatus.FINISHED else ReadingStatus.READING)

        renderer.openPage(idx).use { page ->
            val bmp = Bitmap.createBitmap(page.width * 2, page.height * 2, Bitmap.Config.ARGB_8888)
            bmp.eraseColor(android.graphics.Color.WHITE)
            page.render(bmp, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
            imageView.setImageBitmap(bmp)
        }
        imageView.colorFilter = if (nightMode) ColorMatrixColorFilter(ColorMatrix(floatArrayOf(
            -1f, 0f, 0f, 0f, 255f, 0f, -1f, 0f, 0f, 255f, 0f, 0f, -1f, 0f, 255f, 0f, 0f, 0f, 1f, 0f
        ))) else null
    }

    private fun showGoToDialog() {
        val input = EditText(this).apply { setText("${currentPage + 1}") }
        AlertDialog.Builder(this).setTitle("رفتن به صفحه (1 تا ${renderer.pageCount})").setView(input)
            .setPositiveButton("برو") { _, _ ->
                currentPage = ((input.text.toString().toIntOrNull() ?: 1) - 1).coerceIn(0, renderer.pageCount - 1)
                renderPage()
            }.setNegativeButton("لغو", null).show()
    }

    override fun onDestroy() {
        renderer.close(); pfd.close()
        super.onDestroy()
    }
}
