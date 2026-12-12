package com.hooman.hbook

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.webkit.WebView
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast

class MainActivity : Activity() {
    private lateinit var root: LinearLayout
    private lateinit var title: TextView
    private lateinit var web: WebView
    private val pickerRequest = 41

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.statusBarColor = Color.rgb(246, 243, 235)
        window.navigationBarColor = Color.rgb(246, 243, 235)
        window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or
            View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
        buildHome()
    }

    private fun buildHome() {
        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.rgb(246, 243, 235))
        }
        title = TextView(this).apply {
            text = "Hbook"
            textSize = 25f
            setTextColor(Color.rgb(38, 39, 35))
            gravity = Gravity.CENTER_VERTICAL
            setPadding(26, 24, 26, 8)
        }
        val subtitle = TextView(this).apply {
            text = "A quiet place for reading."
            textSize = 14f
            setTextColor(Color.rgb(117, 112, 101))
            setPadding(26, 0, 26, 24)
        }
        val open = Button(this).apply {
            text = "Open an EPUB"
            isAllCaps = false
            setOnClickListener { openBookPicker() }
        }
        root.addView(title)
        root.addView(subtitle)
        root.addView(open, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { setMargins(26, 8, 26, 0) })
        setContentView(root)
    }

    private fun openBookPicker() {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/epub+zip"
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
        }
        startActivityForResult(intent, pickerRequest)
    }

    @Deprecated("Legacy result API retained for broad Android compatibility")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != pickerRequest || resultCode != RESULT_OK) return
        val uri: Uri = data?.data ?: return
        try {
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (_: SecurityException) { }
        Thread {
            try {
                val book = EpubBook.open(this, uri)
                runOnUiThread { showChapter(book) }
            } catch (e: Exception) {
                runOnUiThread {
                    Toast.makeText(this, "Could not open EPUB: ${e.message}", Toast.LENGTH_LONG).show()
                }
            }
        }.start()
    }

    private fun showChapter(book: EpubBook) {
        root.removeAllViews()
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(12, 8, 18, 8)
        }
        val back = Button(this).apply {
            text = "‹"
            textSize = 24f
            setOnClickListener { buildHome() }
        }
        title = TextView(this).apply {
            text = book.title
            textSize = 16f
            setTextColor(Color.rgb(38, 39, 35))
            setPadding(12, 0, 0, 0)
        }
        header.addView(back)
        header.addView(title, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        web = WebView(this).apply {
            settings.javaScriptEnabled = false
            settings.domStorageEnabled = false
            setBackgroundColor(Color.rgb(246, 243, 235))
        }
        root.addView(header)
        root.addView(web, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))
        web.loadDataWithBaseURL(book.baseUrl, book.firstChapter, "text/html", "UTF-8", null)
    }
}
