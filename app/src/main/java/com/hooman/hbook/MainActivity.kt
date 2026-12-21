package com.hooman.hbook

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.text.InputType
import android.text.TextUtils
import android.util.Base64
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.animation.AccelerateInterpolator
import android.view.animation.PathInterpolator
import android.view.inputmethod.InputMethodManager
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.view.doOnLayout
import java.io.ByteArrayOutputStream
import java.io.File
import java.lang.ref.WeakReference
import java.util.Locale
import org.json.JSONObject

class MainActivity : AppCompatActivity() {

    private enum class Screen { HOME, READER }

    private data class MarkEntry(val type: String, val text: String, val note: String)

    private val store by lazy { RustStore(this) }
    private val settings by lazy { ReaderSettings(this) }
    private var book: EpubBook? = null
    private var pdfBook: PdfBook? = null
    private var bookKey = ""
    private var chapterIndex = 0
    private var readerMode = ReaderMode.SCROLL
    private var themeIndex = ThemeTokens.defaultThemeIndex
    private var fontSize = ThemeTokens.readerFontSize
    private var lineHeight = ThemeTokens.readerLineHeight
    private var justified = false
    private var customFontPath: String? = null
    private var customFontName: String? = null
    private var screen = Screen.HOME
    private var loadingBook = false

    private var windowHost: FrameLayout? = null
    private var root: FrameLayout? = null
    private var content: FrameLayout? = null
    private var overlay: FrameLayout? = null
    private var sheetHost: FrameLayout? = null
    private var sheetView: View? = null
    private var sheetClosing = false
    private var sheetOnDismiss: (() -> Unit)? = null
    private var sheetReturnFocus: View? = null
    private var sheetReturnInputFocus: View? = null
    private var sheetReclamp: (() -> Unit)? = null
    private var lastTriggerRef: WeakReference<View>? = null
    private var insetLeft = 0
    private var insetTop = 0
    private var insetRight = 0
    private var insetBottom = 0

    private var web: ReaderWebView? = null
    private var pdfView: PdfReaderView? = null
    private var topBar: View? = null
    private var bottomBar: View? = null
    private var prevBarItem: View? = null
    private var nextBarItem: View? = null
    private var chapterSubtitle: TextView? = null
    private var chromeVisible = true
    private var lastScrollY = 0
    private var lastAnchor = 0
    private var pageIndex = 0
    private var pageCount = 0
    private var loadGeneration = 0
    private val progressSaver = Runnable { persistProgress() }

    private var fontCachePath: String? = null
    private var fontCacheCss: String? = null

    private var liveSelection = ""
    private var liveSelectionStart = -1
    private var liveSelectionEnd = -1
    private var selectionRect = Rect()
    private var selectionRectValid = false
    private var suppressTapUntil = 0L

    private var noticeView: View? = null
    private var noticeRunnable: Runnable? = null

    private val sheetDecelerate = PathInterpolator(0.2f, 0.7f, 0.2f, 1f)
    private val sheetAccelerate = AccelerateInterpolator(1.6f)

    private val backCallback = object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
            when {
                overlay != null -> dismissSheet()
                screen == Screen.READER -> buildHome()
                else -> {
                    isEnabled = false
                    onBackPressedDispatcher.onBackPressed()
                    isEnabled = true
                }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            window.isNavigationBarContrastEnforced = false
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
        }
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)

        val h = FrameLayout(this)
        val r = FrameLayout(this)
        val c = FrameLayout(this)
        r.addView(c, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        h.addView(r, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        setContentView(h)
        windowHost = h
        root = r
        content = c
        ViewCompat.setOnApplyWindowInsetsListener(h) { _, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
            )
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            val bottom = maxOf(bars.bottom, ime.bottom)
            insetLeft = bars.left
            insetTop = bars.top
            insetRight = bars.right
            insetBottom = bottom
            r.setPadding(bars.left, bars.top, bars.right, bottom)
            sheetHost?.setPadding(bars.left, bars.top, bars.right, bottom)
            sheetReclamp?.invoke()
            insets
        }
        ViewCompat.requestApplyInsets(h)
        onBackPressedDispatcher.addCallback(this, backCallback)

        // Restore reader position after process death / rotation.
        readerMode = settings.mode()
        justified = settings.justified()
        customFontPath = managedFontFile(settings.customFontPath())?.absolutePath
        customFontName = if (customFontPath != null) settings.customFontName() else null
        if (customFontPath == null && settings.customFontPath() != null) {
            settings.saveCustomFont(null, null)
        }
        cleanupFontFiles(customFontPath)
        savedInstanceState?.let { state ->
            chapterIndex = state.getInt("readerChapterIndex", 0)
            lastScrollY = state.getInt("readerScrollY", 0)
            lastAnchor = state.getInt("readerAnchor", 0)
            bookKey = state.getString("readerBookKey", "")
        }

        buildHome()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putInt("readerChapterIndex", chapterIndex)
        outState.putInt("readerScrollY", lastScrollY)
        outState.putInt("readerAnchor", lastAnchor)
        outState.putString("readerBookKey", bookKey)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        removeOverlayImmediate()
        clearNotice()
        if (screen == Screen.READER && (book != null || pdfBook != null)) {
            if (book != null) buildReader(lastAnchor) else buildReader(lastScrollY)
        } else {
            buildHome()
        }
    }

    override fun onPause() {
        persistProgress()
        super.onPause()
    }

    override fun onDestroy() {
        clearNotice()
        destroyWeb()
        destroyPdf()
        super.onDestroy()
    }

    private fun appliedTheme(): ThemeTokens.PaperTheme = ThemeTokens.themes[themeIndex]

    internal fun recordTrigger(view: View) {
        lastTriggerRef = WeakReference(view)
    }

    private fun destroyWeb() {
        val old = web
        web = null
        if (old != null) {
            old.removeCallbacks(progressSaver)
            old.removeJavascriptInterface("Hbook")
            runCatching { old.finishSelectionActionMode() }
            (old.parent as? ViewGroup)?.removeView(old)
            old.stopLoading()
            old.destroy()
        }
    }

    private fun destroyPdf() {
        val old = pdfView
        pdfView = null
        if (old != null) {
            old.removeCallbacks(progressSaver)
            (old.parent as? ViewGroup)?.removeView(old)
            runCatching { old.close() }
        }
    }

    private fun applyWindowSurface(color: Int, dark: Boolean) {
        root?.setBackgroundColor(color)
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        controller.isAppearanceLightStatusBars = !dark
        controller.isAppearanceLightNavigationBars = !dark
    }

    private fun applyAppliedWindowSurface() {
        val t = appliedTheme()
        applyWindowSurface(t.bg, t.dark)
    }

    // ---------------------------------------------------------------------
    // Library / home
    // ---------------------------------------------------------------------

    private fun buildHome() {
        persistProgress()
        removeOverlayImmediate()
        clearNotice()
        screen = Screen.HOME
        topBar = null
        bottomBar = null
        prevBarItem = null
        nextBarItem = null
        chapterSubtitle = null
        chromeVisible = true
        clearSelectionState()
        pageIndex = 0
        pageCount = 0
        val t = appliedTheme()
        applyWindowSurface(t.bg, t.dark)
        val host = content ?: return
        host.removeAllViews()
        destroyWeb()
        destroyPdf()

        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(t.bg)
        }
        val scroll = ScrollView(this).apply {
            isVerticalScrollBarEnabled = false
            overScrollMode = View.OVER_SCROLL_IF_CONTENT_SCROLLS
            clipToPadding = false
        }
        val inner = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(22), dp(24), dp(24))
        }

        inner.addView(
            hbText("HBOOK", 12f, t.muted, HbookType.sansBold, 0.18f),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )

        inner.addView(
            hbText("A quiet place\nfor reading.", 30f, t.fg, HbookType.serifBold, -0.006f),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(14)
            }
        )

        inner.addView(
            hbText(
                "Your books stay on this device. Notes and reading position are saved locally.",
                15f, t.muted, HbookType.sans, 0f, 1.15f
            ).apply { maxWidth = dp(300) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(12)
            }
        )

        inner.addView(
            View(this).apply { setBackgroundColor(t.border) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)).apply {
                topMargin = dp(26)
            }
        )

        val sectionHead = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        sectionHead.addView(
            hbText("LIBRARY", 12f, t.muted, HbookType.sansBold, 0.12f),
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        )
        sectionHead.addView(
            hbText(if (book != null || pdfBook != null) "1 book" else "0 books", 12f, t.muted, HbookType.sansMedium, 0f),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        inner.addView(
            sectionHead,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(24)
            }
        )

        val hasBook = book != null || pdfBook != null
        if (!hasBook) {
            inner.addView(buildEmptyLibrary(t))
        } else {
            inner.addView(buildBookRow(t))
            inner.addView(buildImportLink(t, hasBook = true))
        }

        scroll.addView(
            inner,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        column.addView(
            scroll,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
        )
        column.addView(
            hbText("EPUB \u00B7 PDF \u00B7 MOBI \u00B7 FB2 \u00B7 TXT \u00B7 CBZ \u00B7 On-device", 12f, t.muted, HbookType.sansMedium).apply {
                gravity = Gravity.CENTER
                setPadding(dp(24), dp(12), dp(24), dp(14))
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        host.addView(
            column,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
    }

    private fun buildEmptyLibrary(t: ThemeTokens.PaperTheme): View {
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.START
        }
        box.addView(
            hbIcon(R.drawable.ic_book, 42, t.accent),
            LinearLayout.LayoutParams(dp(42), dp(42)).apply { bottomMargin = dp(14) }
        )
        box.addView(
            hbText("No book open yet.", 20f, t.fg, HbookType.serifBold),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        box.addView(
            hbText(
                "Import an EPUB, PDF, MOBI, FB2, TXT, or comic from this device to begin reading.",
                15f, t.muted, HbookType.sans, 0f, 1.15f
            ).apply { maxWidth = dp(280) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(6)
                bottomMargin = dp(22)
            }
        )
        val button = HbPrimaryButton(this)
        button.configure(
            t,
            label = if (loadingBook) "Opening\u2026" else "Open a book",
            iconRes = if (loadingBook) null else R.drawable.ic_open,
            loading = loadingBook
        )
        if (!loadingBook) button.bindHbookClick { pickBook() }
        box.addView(
            button,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        if (loadingBook) {
            box.addView(
                hbText("Preparing your book\u2026", 12f, t.muted, HbookType.sansMedium).apply {
                    gravity = Gravity.CENTER
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = dp(12)
                }
            )
        }
        return box.apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { topMargin = dp(28) }
        }
    }

    private fun buildBookRow(t: ThemeTokens.PaperTheme): View {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(16), 0, dp(16))
            isClickable = true
            isFocusable = true
            foreground = ripple(t.tint)
        }
        val pdf = pdfBook
        val current = book
        val title = current?.title ?: pdf?.title ?: "Untitled"
        val author = current?.author.orEmpty()
        val chapterCount = (if (current == null && pdf != null) pdf.pageCount else current?.chapters?.size ?: 1)
            .coerceAtLeast(1)
        val chapterNow = (chapterIndex + 1).coerceIn(1, chapterCount)
        val isPdf = current == null && pdf != null
        val unit = if (isPdf) "page" else "chapter"
        val byline = if (author.isNotBlank()) " by $author" else ""
        val label = "Continue reading $title$byline, $unit $chapterNow of $chapterCount"
        row.markAsButton(label)

        val cover = FrameLayout(this).apply {
            background = roundedBg(t.surface, ThemeTokens.radiusXs, t.border, 1)
        }
        val initial = title.trim().firstOrNull()?.uppercaseChar()?.toString() ?: "H"
        cover.addView(
            hbText(initial, 25f, t.accent, HbookType.serifBold).apply {
                gravity = Gravity.CENTER
            },
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
        cover.addView(
            View(this).apply {
                setBackgroundColor(t.border)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            FrameLayout.LayoutParams(dp(1), ViewGroup.LayoutParams.MATCH_PARENT).apply {
                gravity = Gravity.START or Gravity.CENTER_VERTICAL
                marginStart = dp(7)
                topMargin = dp(11)
                bottomMargin = dp(11)
            }
        )
        row.addView(cover, LinearLayout.LayoutParams(dp(58), dp(80)))

        val meta = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }
        meta.addView(
            hbText(title, 19f, t.fg, HbookType.serifBold).apply {
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                textAlignment = View.TEXT_ALIGNMENT_TEXT_START
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        if (author.isNotBlank()) {
            meta.addView(
                hbText(author, 13f, t.muted, HbookType.sans).apply {
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                    textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                    textAlignment = View.TEXT_ALIGNMENT_TEXT_START
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = dp(2)
                }
            )
        }
        meta.addView(
            hbText(
                if (isPdf) "PAGE $chapterNow OF $chapterCount" else "CHAPTER $chapterNow OF $chapterCount",
                12f, t.accent, HbookType.sansBold, 0.06f
            ),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        )
        row.addView(
            meta,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginStart = dp(16)
            }
        )
        row.addView(
            hbIcon(R.drawable.ic_next, 20, t.muted).apply {
                layoutParams = LinearLayout.LayoutParams(dp(20), dp(20)).apply { marginStart = dp(12) }
            }
        )
        row.hideFromAccessibility()
        row.markAsButton(label)
        row.bindHbookClick {
            if (pdfBook != null && book == null) {
                val pageCount = pdfBook?.pageCount ?: return@bindHbookClick
                chapterIndex = store.chapter(bookKey).coerceIn(0, pageCount - 1)
                lastScrollY = store.scroll(bookKey).coerceAtLeast(0)
                buildReader()
            } else {
                val loaded = book ?: return@bindHbookClick
                chapterIndex = store.chapter(bookKey).coerceIn(0, loaded.chapters.lastIndex)
                lastAnchor = store.scroll(bookKey).coerceAtLeast(0)
                buildReader()
            }
        }
        val wrapper = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }
        wrapper.addView(
            row,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        )
        wrapper.addView(
            View(this).apply { setBackgroundColor(t.border) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
        )
        return wrapper
    }

    private fun buildImportLink(t: ThemeTokens.PaperTheme, hasBook: Boolean): View {
        val link = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(4), 0, dp(8), 0)
            minimumHeight = dp(ThemeTokens.layoutTouch)
            isClickable = !loadingBook
            isFocusable = !loadingBook
            foreground = ripple(t.tint, ThemeTokens.radiusSm)
        }
        val label = if (loadingBook) "Opening\u2026" else if (hasBook) "Import another book" else "Open a book"
        if (!loadingBook) {
            link.addView(
                hbIcon(R.drawable.ic_open, 20, t.accent).apply {
                    layoutParams = LinearLayout.LayoutParams(dp(20), dp(20))
                }
            )
        }
        link.addView(
            hbText(label, 14f, t.accent, HbookType.sansBold, 0.01f).apply {
                if (!loadingBook) {
                    layoutParams = LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT
                    ).apply { marginStart = dp(8) }
                }
            }
        )
        link.markAsButton(label)
        if (!loadingBook) link.bindHbookClick { pickBook() }
        return link.apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = if (hasBook) dp(14) else dp(0)
            }
        }
    }

    private fun pickBook() {
        startActivityForResult(
            Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                // Allow providers to surface EPUB, PDF, MOBI/AZW3, FB2, plain
                // text, and comic files regardless of how each provider labels
                // their MIME type. Many providers report unknown ebooks as
                // application/octet-stream, so that type is included too.
                type = "*/*"
                putExtra(
                    Intent.EXTRA_MIME_TYPES,
                    arrayOf(
                        "application/epub+zip",
                        "application/pdf",
                        "application/x-mobipocket-ebook",
                        "application/vnd.amazon.ebook",
                        "application/x-fictionbook+xml",
                        "application/x-fictionbook",
                        "text/plain",
                        "text/markdown",
                        "application/vnd.comicbook+zip",
                        "application/zip",
                        "application/octet-stream"
                    )
                )
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            },
            REQUEST_PICK
        )
    }

    private fun pickFont() {
        startActivityForResult(
            Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = "*/*"
                putExtra(
                    Intent.EXTRA_MIME_TYPES,
                    arrayOf(
                        "font/ttf",
                        "font/otf",
                        "font/woff",
                        "font/woff2",
                        "application/font-sfnt",
                        "application/x-font-ttf",
                        "application/x-font-opentype",
                        "application/octet-stream"
                    )
                )
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            },
            REQUEST_PICK_FONT
        )
    }

    private fun importFontFromUri(uri: Uri) {
        val appContext = applicationContext
        Thread({
            var target: File? = null
            try {
                val bytes = appContext.contentResolver.openInputStream(uri)?.use { input ->
                    val out = ByteArrayOutputStream()
                    val buffer = ByteArray(64 * 1024)
                    var total = 0
                    while (true) {
                        val read = input.read(buffer)
                        if (read < 0) break
                        total += read
                        if (total > MAX_CUSTOM_FONT_BYTES) {
                            throw IllegalArgumentException("Font is larger than 2 MB")
                        }
                        out.write(buffer, 0, read)
                    }
                    out.toByteArray()
                } ?: throw IllegalArgumentException("Cannot read the selected font")
                val mime = detectFontMime(bytes)
                    ?: throw IllegalArgumentException("Choose a TTF, OTF, WOFF, or WOFF2 font")
                val dir = File(appContext.filesDir, "fonts")
                if (!dir.isDirectory && !dir.mkdirs()) {
                    throw IllegalStateException("Cannot store the font")
                }
                val name = BookLoader.displayName(appContext, uri)
                    .replace(Regex("[\\t\\r\\n]+"), " ")
                    .trim()
                    .take(60)
                    .ifBlank { "Custom font" }
                val file = File(
                    dir,
                    "reader-${System.currentTimeMillis()}.${fontExtensionFor(mime)}"
                )
                target = file
                file.outputStream().use { out -> out.write(bytes) }
                runOnUiThread {
                    if (isFinishing || isDestroyed) return@runOnUiThread
                    invalidateFontCache()
                    if (overlay != null && screen == Screen.READER) {
                        appearanceFontPath = file.absolutePath
                        appearanceFontName = name
                        showAppearanceSheet(animate = false)
                    } else {
                        customFontPath = file.absolutePath
                        customFontName = name
                        settings.saveCustomFont(customFontPath, customFontName)
                        cleanupFontFiles(customFontPath)
                        if (screen == Screen.READER && book != null) {
                            captureEpubAnchor { anchor -> buildReader(anchor) }
                        }
                    }
                    showNotice("Font imported", R.drawable.ic_check)
                }
            } catch (t: Throwable) {
                Log.w("Hbook", "Could not import font", t)
                target?.delete()
                val detail = t.message?.takeIf { it.isNotBlank() } ?: t.javaClass.simpleName
                runOnUiThread {
                    if (!isFinishing && !isDestroyed) showNotice(detail)
                }
            }
        }, "hbook-font-import").start()
    }

    @Deprecated("Uses the platform document picker result")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (resultCode != android.app.Activity.RESULT_OK) return
        when (requestCode) {
            REQUEST_PICK -> handleBookPick(data?.data ?: return)
            REQUEST_PICK_FONT -> data?.data?.let { importFontFromUri(it) }
        }
    }

    private fun handleBookPick(uri: Uri) {
        try {
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (_: Exception) {
            // Some providers grant only a temporary read permission; BookLoader caches the file.
        }
        loadingBook = true
        if (screen == Screen.HOME) buildHome()
        val appContext = applicationContext
        Thread({
            try {
                val loaded = BookLoader.open(appContext, uri)
                runOnUiThread {
                    if (isFinishing || isDestroyed) return@runOnUiThread
                    loadingBook = false
                    when (loaded) {
                        is LoadedBook.Reflowable -> {
                            pdfBook = null
                            book = loaded.book
                            bookKey = "${loaded.book.title}:${loaded.book.author}"
                            chapterIndex = store.chapter(bookKey).coerceIn(0, loaded.book.chapters.lastIndex)
                            lastAnchor = store.scroll(bookKey).coerceAtLeast(0)
                            buildReader()
                        }
                        is LoadedBook.Pdf -> {
                            book = null
                            pdfBook = loaded.book
                            bookKey = "${loaded.book.title}:"
                            chapterIndex = store.chapter(bookKey).coerceIn(0, loaded.book.pageCount - 1)
                            lastScrollY = store.scroll(bookKey).coerceAtLeast(0)
                            buildReader()
                        }
                    }
                }
            } catch (e: Exception) {
                Log.w("Hbook", "Could not open book", e)
                val detail = e.message?.takeIf { it.isNotBlank() } ?: e.javaClass.simpleName
                runOnUiThread {
                    if (isFinishing || isDestroyed) return@runOnUiThread
                    loadingBook = false
                    if (screen == Screen.HOME) buildHome()
                    showErrorSheet(detail)
                }
            }
        }, "hbook-book-open").start()
    }

    // ---------------------------------------------------------------------
    // Reader
    // ---------------------------------------------------------------------

    private val readerHost = object : ReaderWebView.Host {
        override fun readerMode(): ReaderMode = this@MainActivity.readerMode

        override fun isReaderActive(): Boolean =
            screen == Screen.READER && overlay == null && book != null

        override fun hasSelection(): Boolean = liveSelection.isNotBlank()

        override fun selectionContainsPoint(x: Float, y: Float): Boolean =
            selectionRectValid && selectionRect.contains(x.toInt(), y.toInt())

        override fun clearSelectionFromOutsideTap() {
            suppressTapUntil = SystemClock.uptimeMillis() + 400L
            clearWebSelection()
        }

        override fun suppressNextTap() {
            suppressTapUntil = SystemClock.uptimeMillis() + 400L
        }

        override fun toggleChrome() {
            this@MainActivity.toggleChrome()
        }

        override fun turnPage(forward: Boolean) {
            this@MainActivity.turnPage(forward)
        }

        override fun onSelectionAction(action: SelectionAction) {
            handleSelectionAction(action)
        }

        override fun selectionContentRect(outRect: Rect): Boolean {
            if (!selectionRectValid || selectionRect.isEmpty) return false
            val wv = web ?: return false
            val left = selectionRect.left.coerceIn(0, wv.width.coerceAtLeast(0))
            val top = selectionRect.top.coerceIn(0, wv.height.coerceAtLeast(0))
            val right = selectionRect.right.coerceIn(left, wv.width.coerceAtLeast(0))
            val bottom = selectionRect.bottom.coerceIn(top, wv.height.coerceAtLeast(0))
            if (right <= left || bottom <= top) return false
            outRect.set(left, top, right, bottom)
            return true
        }
    }

    private fun buildReader(anchorOverride: Int? = null) {
        val pdf = pdfBook
        if (pdf != null && book == null) {
            buildPdfReader(pdf, anchorOverride)
            return
        }
        val b = book ?: return
        removeOverlayImmediate()
        clearNotice()
        screen = Screen.READER
        clearSelectionState()
        pageIndex = 0
        pageCount = 0
        val t = appliedTheme()
        applyWindowSurface(t.bg, t.dark)
        val host = content ?: return
        host.removeAllViews()
        destroyWeb()
        destroyPdf()

        val layer = FrameLayout(this).apply { setBackgroundColor(t.bg) }
        val wv = ReaderWebView(this).apply {
            this.host = readerHost
            setBackgroundColor(t.bg)
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = false
            settings.allowFileAccess = true
            settings.allowContentAccess = false
            settings.allowFileAccessFromFileURLs = false
            settings.allowUniversalAccessFromFileURLs = false
            settings.blockNetworkLoads = true
            settings.mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            settings.safeBrowsingEnabled = true
            settings.builtInZoomControls = false
            settings.displayZoomControls = false
            settings.setSupportZoom(false)
            settings.setSupportMultipleWindows(false)
            settings.javaScriptCanOpenWindowsAutomatically = false
            webChromeClient = WebChromeClient()
            webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(
                    view: WebView?,
                    request: WebResourceRequest?,
                ): Boolean {
                    val url = request?.url?.toString().orEmpty()
                    return !(url.startsWith("file://", ignoreCase = true) ||
                        url.startsWith("about:", ignoreCase = true))
                }
            }
            overScrollMode = View.OVER_SCROLL_IF_CONTENT_SCROLLS
        }
        wv.addJavascriptInterface(Bridge(wv), "Hbook")
        web = wv
        layer.addView(
            wv,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )

        val top = buildReaderTopBar(b.title, t)
        val bottom = buildReaderBottomBar(t)
        layer.addView(
            top,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(ThemeTokens.layoutToolbar), Gravity.TOP
            )
        )
        layer.addView(
            bottom,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(ThemeTokens.layoutBottombar), Gravity.BOTTOM
            )
        )
        host.addView(
            layer,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
        topBar = top
        bottomBar = bottom
        chromeVisible = true
        top.translationY = 0f
        top.alpha = 1f
        bottom.translationY = 0f
        bottom.alpha = 1f

        val restored = (anchorOverride ?: store.scroll(bookKey)).coerceAtLeast(0)
        lastAnchor = restored
        loadChapter(restored)
    }

    private fun buildPdfReader(pdf: PdfBook, scrollOverride: Int? = null) {
        removeOverlayImmediate()
        clearNotice()
        screen = Screen.READER
        clearSelectionState()
        pageIndex = 0
        pageCount = 0
        val t = appliedTheme()
        applyWindowSurface(t.bg, t.dark)
        val host = content ?: return
        host.removeAllViews()
        destroyWeb()
        destroyPdf()

        val layer = FrameLayout(this).apply { setBackgroundColor(t.bg) }
        val pv = try {
            PdfReaderView(
                this,
                pdf.file,
                pdf.ratios,
                onProgress = { page, offset ->
                    if (pdfView != null && screen == Screen.READER && pdfBook != null) {
                        val clamped = page.coerceIn(0, pdf.pageCount - 1)
                        if (chapterIndex != clamped || lastScrollY != offset) {
                            chapterIndex = clamped
                            lastScrollY = offset
                            updateReaderSubtitle()
                            updateChapterNav()
                            if (bookKey.isNotEmpty()) scheduleProgressSave()
                        }
                    }
                },
                onTap = {
                    if (overlay == null && screen == Screen.READER) toggleChrome()
                },
                onTurnPage = { forward -> turnPage(forward) }
            )
        } catch (e: Exception) {
            Log.w("Hbook", "Could not render PDF", e)
            val detail = e.message?.takeIf { it.isNotBlank() } ?: e.javaClass.simpleName
            pdfBook = null
            book = null
            bookKey = ""
            buildHome()
            showErrorSheet(detail)
            return
        }
        pv.applyTheme(t)
        pv.setReaderMode(readerMode)
        pdfView = pv
        layer.addView(
            pv,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )

        chapterIndex = chapterIndex.coerceIn(0, pdf.pageCount - 1)
        val restored = if (readerMode.paged) {
            0
        } else {
            (scrollOverride ?: store.scroll(bookKey)).coerceAtLeast(0)
        }
        lastScrollY = restored

        val top = buildReaderTopBar(pdf.title, t)
        val bottom = buildReaderBottomBar(t)
        layer.addView(
            top,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(ThemeTokens.layoutToolbar), Gravity.TOP
            )
        )
        layer.addView(
            bottom,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(ThemeTokens.layoutBottombar), Gravity.BOTTOM
            )
        )
        host.addView(
            layer,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
        topBar = top
        bottomBar = bottom
        chromeVisible = true
        top.translationY = 0f
        top.alpha = 1f
        bottom.translationY = 0f
        bottom.alpha = 1f

        updateReaderSubtitle()
        updateChapterNav()
        pv.scrollToPage(chapterIndex, restored)
    }

    private fun updateReaderSubtitle() {
        val t = appliedTheme()
        val pdf = pdfBook
        val text = if (pdf != null && book == null) {
            "Page ${chapterIndex + 1} of ${pdf.pageCount} \u00B7 PDF"
        } else {
            val b = book
            val c = b?.chapters?.getOrNull(chapterIndex)
            if (b != null && c != null) {
                if (readerMode.paged && pageCount > 0) {
                    "Chapter ${chapterIndex + 1} of ${b.chapters.size} \u00B7 Page " +
                        "${pageIndex + 1} of $pageCount \u00B7 ${c.title}"
                } else {
                    "Chapter ${chapterIndex + 1} of ${b.chapters.size} \u00B7 ${c.title}"
                }
            } else {
                ""
            }
        }
        chapterSubtitle?.text = text
        chapterSubtitle?.setTextColor(t.muted)
    }

    /** Debounce scroll persistence: one write after scrolling settles instead of per frame. */
    private fun scheduleProgressSave() {
        val owner: View = web ?: pdfView ?: return
        owner.removeCallbacks(progressSaver)
        owner.postDelayed(progressSaver, 300L)
    }

    private fun cancelPendingProgressSave() {
        web?.removeCallbacks(progressSaver)
        pdfView?.removeCallbacks(progressSaver)
    }

    private fun persistProgress() {
        web?.removeCallbacks(progressSaver)
        pdfView?.removeCallbacks(progressSaver)
        if (screen == Screen.READER && (book != null || pdfBook != null) && bookKey.isNotEmpty()) {
            val value = if (book != null) lastAnchor else lastScrollY
            store.saveProgress(bookKey, chapterIndex, value)
        }
    }

    private fun buildReaderTopBar(title: String, t: ThemeTokens.PaperTheme): View {
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(t.surface)
        }
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(8), 0, dp(8), 0)
        }
        row.addView(
            hbIconButton(R.drawable.ic_back, "Back to library", t.fg, t.tint) { buildHome() }
        )
        val meta = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(4), 0, dp(4), 0)
        }
        meta.addView(
            hbText(title, 16f, t.fg, HbookType.serifBold).apply {
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                textAlignment = View.TEXT_ALIGNMENT_TEXT_START
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        val sub = hbText("", 12f, t.muted, HbookType.sans).apply {
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            textDirection = View.TEXT_DIRECTION_FIRST_STRONG
            textAlignment = View.TEXT_ALIGNMENT_TEXT_START
        }
        meta.addView(
            sub,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(1)
            }
        )
        chapterSubtitle = sub
        row.addView(
            meta,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        )
        row.addView(
            hbIconButton(R.drawable.ic_more, "More options", t.fg, t.tint) { showMenuSheet() }
        )
        bar.addView(
            row,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
        )
        bar.addView(
            View(this).apply { setBackgroundColor(t.border) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
        )
        return bar
    }

    private fun buildReaderBottomBar(t: ThemeTokens.PaperTheme): View {
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(t.surface)
        }
        bar.addView(
            View(this).apply { setBackgroundColor(t.border) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
        )
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(4), 0, dp(4), 0)
        }
        val isPdf = pdfBook != null && book == null
        val count = (if (isPdf) pdfBook?.pageCount else book?.chapters?.size) ?: 1
        val prev = buildBarItem(t, "Prev", R.drawable.ic_back, chapterIndex > 0) {
            moveChapter(-1, openAtEnd = readerMode.paged)
        }
        val next = buildBarItem(t, "Next", R.drawable.ic_next, chapterIndex < count - 1) { moveChapter(1) }
        prevBarItem = prev
        nextBarItem = next
        row.addView(prev)
        row.addView(
            buildBarItem(
                t,
                if (isPdf) "Pages" else "Contents",
                R.drawable.ic_contents,
                true
            ) {
                if (isPdf) showPdfPagesSheet() else showContentsSheet()
            }
        )
        row.addView(
            buildBarItem(t, "Appearance", null, true, showAa = true) {
                showAppearanceSheet(initial = true)
            }
        )
        if (!isPdf) {
            row.addView(
                buildBarItem(t, "Notes", R.drawable.ic_note, true) { showNotesSheet() }
            )
        }
        row.addView(next)
        bar.addView(
            row,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
        )
        return bar
    }

    private fun buildBarItem(
        t: ThemeTokens.PaperTheme,
        label: String,
        iconRes: Int?,
        enabled: Boolean,
        showAa: Boolean = false,
        onClick: () -> Unit,
    ): View {
        val item = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(2), dp(4), dp(2), dp(4))
            minimumWidth = dp(ThemeTokens.layoutTouch)
            minimumHeight = dp(ThemeTokens.layoutTouch)
            isEnabled = enabled
            isClickable = enabled
            isFocusable = enabled
            alpha = if (enabled) 1f else 0.35f
            foreground = ripple(t.tint, 14)
        }
        val glyph: View = if (showAa) {
            hbText("Aa", 16f, t.muted, HbookType.serifBold, -0.02f).apply {
                gravity = Gravity.CENTER
            }
        } else {
            hbIcon(iconRes ?: R.drawable.ic_book, 22, t.muted)
        }
        val glyphParams = LinearLayout.LayoutParams(dp(22), dp(22))
        glyph.layoutParams = glyphParams
        item.addView(glyph)
        item.addView(
            hbText(label, 12f, t.muted, HbookType.sansMedium).apply {
                gravity = Gravity.CENTER
                maxLines = 1
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(2)
            }
        )
        item.hideFromAccessibility()
        item.markAsButton(label)
        item.bindHbookClick { if (item.isEnabled) onClick() }
        item.isClickable = enabled
        item.isFocusable = enabled
        item.layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f)
        return item
    }

    private fun updateChapterNav() {
        val count = if (pdfBook != null && book == null) {
            pdfBook?.pageCount ?: 0
        } else {
            book?.chapters?.size ?: 0
        }
        setBarItemEnabled(prevBarItem, chapterIndex > 0)
        setBarItemEnabled(nextBarItem, chapterIndex < count - 1)
    }

    private fun setBarItemEnabled(item: View?, enabled: Boolean) {
        if (item == null) return
        item.isEnabled = enabled
        item.isClickable = enabled
        item.isFocusable = enabled
        item.alpha = if (enabled) 1f else 0.35f
    }

    private fun moveChapter(delta: Int, openAtEnd: Boolean = false) {
        val pdf = pdfBook
        if (pdf != null && book == null) {
            val next = (chapterIndex + delta).coerceIn(0, pdf.pageCount - 1)
            if (next == chapterIndex) return
            cancelPendingProgressSave()
            chapterIndex = next
            lastScrollY = 0
            if (bookKey.isNotEmpty()) store.saveProgress(bookKey, chapterIndex, 0)
            pdfView?.scrollToPage(next, 0)
            updateReaderSubtitle()
            updateChapterNav()
            return
        }
        val b = book ?: return
        val next = (chapterIndex + delta).coerceIn(0, b.chapters.lastIndex)
        if (next == chapterIndex) return
        cancelPendingProgressSave()
        clearWebSelection()
        chapterIndex = next
        pageIndex = 0
        pageCount = 0
        lastAnchor = 0
        val target = if (openAtEnd && readerMode.paged) OPEN_AT_END else 0
        if (target >= 0 && bookKey.isNotEmpty()) {
            store.saveProgress(bookKey, chapterIndex, target)
        }
        loadChapter(target)
    }

    private fun turnPage(forward: Boolean) {
        if (screen != Screen.READER || overlay != null) return
        if (!readerMode.paged) return
        if (book == null) {
            if (pdfBook != null) moveChapter(if (forward) 1 else -1)
            return
        }
        val b = book ?: return
        if (pageCount <= 0) return
        val wv = web ?: return
        if (liveSelection.isNotBlank()) clearWebSelection()
        if (forward) {
            if (pageIndex < pageCount - 1) {
                wv.evaluateJavascript(
                    "window.HbookPager && HbookPager.goToPage(${pageIndex + 1});", null
                )
            } else if (chapterIndex < b.chapters.lastIndex) {
                moveChapter(1)
            }
        } else {
            if (pageIndex > 0) {
                wv.evaluateJavascript(
                    "window.HbookPager && HbookPager.goToPage(${pageIndex - 1});", null
                )
            } else if (chapterIndex > 0) {
                moveChapter(-1, openAtEnd = true)
            }
        }
    }

    private fun loadChapter(anchor: Int = 0) {
        val b = book ?: return
        val wv = web ?: return
        val c = b.chapters.getOrNull(chapterIndex) ?: return
        if (liveSelection.isNotBlank()) clearWebSelection()
        updateChapterNav()
        val t = appliedTheme()
        pageIndex = 0
        pageCount = 0
        lastAnchor = if (anchor >= 0) anchor else 0
        updateReaderSubtitle()
        wv.setBackgroundColor(t.bg)
        loadGeneration += 1
        val html = buildChapterHtml(c, t, anchor, loadGeneration)
        wv.loadDataWithBaseURL(c.baseUrl, html, "text/html", "UTF-8", null)
    }

    private fun buildChapterHtml(
        c: EpubChapter,
        t: ThemeTokens.PaperTheme,
        startAnchor: Int,
        generation: Int,
    ): String {
        val fontScale = resources.configuration.fontScale.takeIf { it > 0f } ?: 1f
        val fontPx = fontSize * fontScale
        val bg = hex(t.bg)
        val fg = hex(t.fg)
        val muted = hex(t.muted)
        val accent = hex(t.accent)
        val border = hex(t.border)
        val surface = hex(t.surface)
        val selection = hex(t.selection)
        val fontPxText = String.format(Locale.US, "%.2f", fontPx)
        val lineHeightText = String.format(Locale.US, "%.2f", lineHeight)
        val colorScheme = if (t.dark) "dark" else "light"
        val customCss = customFontCss()
        val hasCustomFont = customCss.isNotEmpty()
        val fontStack = if (hasCustomFont) {
            "\"HbookCustom\", ${ThemeTokens.readerFontStack}"
        } else {
            ThemeTokens.readerFontStack
        }
        val rtlFontStack = if (hasCustomFont) {
            "\"HbookCustom\", \"Noto Naskh Arabic\", \"Noto Serif\", serif"
        } else {
            "\"Noto Naskh Arabic\", \"Noto Serif\", serif"
        }
        val bodyAlign = if (justified) "justify" else "start"
        val baseCss = """
            html { background: $bg; }
            * { box-sizing: border-box; }
            html, body { -webkit-text-size-adjust: 100%; text-size-adjust: 100%; }
            html, body { margin: 0; padding: 0; }
            body {
              max-width: ${ThemeTokens.readerMeasureCh}ch;
              box-sizing: content-box;
              margin: 0 auto;
              padding: 80px 24px 104px;
              background: $bg;
              color: $fg;
              font-family: $fontStack;
              font-size: ${fontPxText}px;
              line-height: $lineHeightText;
              text-align: $bodyAlign;
              overflow-wrap: break-word;
              word-wrap: break-word;
            }
            body[dir="rtl"] { font-family: $rtlFontStack; }
            body > *:first-child { margin-top: 0 !important; }
            h1, h2, h3, h4, h5, h6 {
              font-family: inherit;
              font-weight: 600;
              line-height: 1.25;
              letter-spacing: -0.1px;
              margin: 1.3em 0 0.55em;
              color: $fg;
              text-align: start;
            }
            h1 { font-size: 1.47em; line-height: 1.22; letter-spacing: -0.2px; }
            h2 { font-size: 1.25em; }
            h3 { font-size: 1.1em; }
            p { margin: 0 0 1.05em; }
            blockquote {
              margin: 1.2em 0;
              padding-inline-start: 16px;
              border-inline-start: 2px solid $accent;
              color: $muted;
              font-style: italic;
            }
            a { color: $accent; text-decoration-thickness: 1px; text-underline-offset: 3px; }
            img, svg, video, canvas { max-width: 100% !important; height: auto !important; }
            figure { margin: 1.4em 0; }
            figcaption {
              font-family: system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
              font-size: 0.73em;
              line-height: 1.5;
              color: $muted;
              margin-top: 0.5em;
              text-align: start;
            }
            hr { border: 0; height: 1px; background: $border; margin: 2em 0; }
            pre {
              white-space: pre-wrap;
              overflow-wrap: break-word;
              font-family: monospace;
              font-size: 0.82em;
              line-height: 1.55;
              background: $surface;
              padding: 12px 14px;
              border-radius: 12px;
              overflow-x: auto;
              text-align: start;
            }
            code { font-family: monospace; font-size: 0.88em; }
            table { width: 100%; border-collapse: collapse; font-size: 0.86em; }
            th, td { text-align: start; padding: 8px 6px; border-bottom: 1px solid $border; }
            caption { color: $muted; text-align: start; font-size: 0.86em; padding-bottom: 6px; }
            ul, ol { padding-inline-start: 1.25em; margin: 0 0 1em; }
            li { margin-bottom: 0.35em; }
            ::selection { background: $selection; color: $fg; }
        """.trimIndent()
        val pagedCss = if (readerMode.paged) {
            val direction = if (readerMode.rtl) "rtl" else "ltr"
            val rtlFont = if (readerMode.rtl) {
                "font-family: $rtlFontStack;"
            } else {
                ""
            }
            """
            html {
              width: 100%;
              height: 100%;
              overflow: hidden;
              background: $bg;
            }
            body {
              direction: $direction;
              $rtlFont
              width: 100vw;
              height: 100vh;
              max-width: none;
              box-sizing: border-box;
              margin: 0;
              padding: 80px 24px 104px;
              column-width: 100vw;
              column-gap: 48px;
              -webkit-column-gap: 48px;
              column-fill: auto;
              overflow: visible;
              transform: translateX(0px);
              will-change: transform;
            }
            """.trimIndent()
        } else {
            ""
        }
        val css = listOf(customCss, baseCss, pagedCss)
            .filter { it.isNotEmpty() }
            .joinToString("\n")
        val head = "<meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">" +
            "<meta name=\"color-scheme\" content=\"$colorScheme\"><style id=\"hbook-style\">$css</style>"
        val config = "<script id=\"hbook-config\">" +
            "window.__HBOOK_MODE__=\"${readerMode.id}\";" +
            "window.__HBOOK_START_ANCHOR__=$startAnchor;" +
            "window.__HBOOK_GEN__=$generation;" +
            "</script>"
        val script = config +
            "<script id=\"hbook-bridge\">$bridgeJs</script>" +
            "<script id=\"hbook-pager\">${ReaderPagerJs.source}</script>"
        var html = c.html
        val headClose = html.indexOf("</head>", ignoreCase = true)
        html = if (headClose >= 0) {
            html.substring(0, headClose) + head + html.substring(headClose)
        } else {
            val bodyTag = Regex("<body\\b[^>]*>", RegexOption.IGNORE_CASE).find(html)
            when {
                bodyTag != null ->
                    html.substring(0, bodyTag.range.first) + "<head>$head</head>" + html.substring(bodyTag.range.first)
                else -> {
                    val htmlTag = Regex("<html\\b[^>]*>", RegexOption.IGNORE_CASE).find(html)
                    if (htmlTag != null) {
                        val at = htmlTag.range.last + 1
                        html.substring(0, at) + "<head>$head</head>" + html.substring(at)
                    } else {
                        "<html><head>$head</head><body>$html</body></html>"
                    }
                }
            }
        }
        val bodyClose = html.lastIndexOf("</body>", ignoreCase = true)
        html = if (bodyClose >= 0) {
            html.substring(0, bodyClose) + script + html.substring(bodyClose)
        } else {
            val htmlClose = html.lastIndexOf("</html>", ignoreCase = true)
            if (htmlClose >= 0) {
                html.substring(0, htmlClose) + script + html.substring(htmlClose)
            } else {
                html + script
            }
        }
        return html
    }

    private fun hex(color: Int): String = String.format(Locale.US, "#%06X", 0xFFFFFF and color)

    /** Only fonts copied into the app's private `files/fonts` directory are loaded. */
    private fun managedFontFile(path: String?): File? {
        if (path.isNullOrBlank()) return null
        val file = runCatching { File(path).canonicalFile }.getOrNull() ?: return null
        val root = runCatching { File(filesDir, "fonts").canonicalFile }.getOrNull() ?: return null
        if (file.parentFile?.path != root.path) return null
        if (!file.isFile || file.length() <= 0L || file.length() > MAX_CUSTOM_FONT_BYTES) return null
        return file
    }

    private fun detectFontMime(bytes: ByteArray): String? {
        if (bytes.size < 4) return null
        val b0 = bytes[0].toInt() and 0xFF
        val b1 = bytes[1].toInt() and 0xFF
        val b2 = bytes[2].toInt() and 0xFF
        val b3 = bytes[3].toInt() and 0xFF
        return when {
            b0 == 0x77 && b1 == 0x4F && b2 == 0x46 && b3 == 0x46 -> "font/woff"
            b0 == 0x77 && b1 == 0x4F && b2 == 0x46 && b3 == 0x32 -> "font/woff2"
            b0 == 0x4F && b1 == 0x54 && b2 == 0x54 && b3 == 0x4F -> "font/otf"
            b0 == 0x74 && b1 == 0x72 && b2 == 0x75 && b3 == 0x65 -> "font/ttf"
            b0 == 0x00 && b1 == 0x01 && b2 == 0x00 && b3 == 0x00 -> "font/ttf"
            else -> null
        }
    }

    private fun fontExtensionFor(mime: String): String = when (mime) {
        "font/woff2" -> "woff2"
        "font/woff" -> "woff"
        "font/otf" -> "otf"
        else -> "ttf"
    }

    private fun fontFormatFor(mime: String): String = when (mime) {
        "font/woff2" -> "woff2"
        "font/woff" -> "woff"
        "font/otf" -> "opentype"
        else -> "truetype"
    }

    private fun invalidateFontCache() {
        fontCachePath = null
        fontCacheCss = null
    }

    /** Build a cached `@font-face` rule for the imported font, or "" for the built-in serif. */
    private fun customFontCss(): String {
        val file = managedFontFile(customFontPath) ?: return ""
        if (fontCachePath == file.path && fontCacheCss != null) return fontCacheCss.orEmpty()
        val bytes = runCatching { file.readBytes() }.getOrNull() ?: return ""
        if (bytes.size > MAX_CUSTOM_FONT_BYTES) return ""
        val mime = detectFontMime(bytes) ?: return ""
        val encoded = Base64.encodeToString(bytes, Base64.NO_WRAP)
        val format = fontFormatFor(mime)
        val css = "@font-face{font-family:'HbookCustom';src:url(data:$mime;base64,$encoded) " +
            "format('$format');font-style:normal;font-weight:normal;font-display:swap;}"
        fontCachePath = file.path
        fontCacheCss = css
        return css
    }

    private fun cleanupFontFiles(keepPath: String?) {
        val root = File(filesDir, "fonts")
        val keep = keepPath?.let { path ->
            runCatching { File(path).canonicalPath }.getOrNull()
        }
        root.listFiles()?.forEach { file ->
            if (!file.isFile) return@forEach
            val canonical = runCatching { file.canonicalPath }.getOrNull() ?: return@forEach
            if (keep == null || canonical != keep) file.delete()
        }
    }

    private fun toggleChrome() {
        val top = topBar ?: return
        val bottom = bottomBar ?: return
        chromeVisible = !chromeVisible
        val topTarget = if (chromeVisible) 0f else -dp(ThemeTokens.layoutToolbar).toFloat()
        val bottomTarget = if (chromeVisible) 0f else dp(ThemeTokens.layoutBottombar).toFloat()
        val alpha = if (chromeVisible) 1f else 0f
        top.animate().cancel()
        top.animate()
            .translationY(topTarget)
            .alpha(alpha)
            .setDuration(ThemeTokens.motionBase.toLong())
            .setInterpolator(PathInterpolator(0.2f, 0.7f, 0.2f, 1f))
            .start()
        bottom.animate().cancel()
        bottom.animate()
            .translationY(bottomTarget)
            .alpha(alpha)
            .setDuration(ThemeTokens.motionBase.toLong())
            .setInterpolator(PathInterpolator(0.2f, 0.7f, 0.2f, 1f))
            .start()
    }

    private inner class Bridge(private val owner: ReaderWebView) {
        @JavascriptInterface
        fun selected(text: String) {
            runOnUiThread {
                if (web === owner) onJsSelection(text)
            }
        }

        @JavascriptInterface
        fun selection(
            text: String,
            start: Int,
            end: Int,
            left: Double,
            top: Double,
            right: Double,
            bottom: Double,
        ) {
            runOnUiThread {
                if (web === owner) {
                    onJsSelectionRange(text, start, end, left, top, right, bottom)
                }
            }
        }

        @JavascriptInterface
        fun tap() {
            runOnUiThread {
                if (web === owner && screen == Screen.READER && overlay == null) toggleChrome()
            }
        }

        @JavascriptInterface
        fun tapAt(x: Double, width: Double) {
            runOnUiThread {
                if (web === owner) onJsTap(x, width)
            }
        }

        @JavascriptInterface
        fun anchor(generation: Int, offset: Int) {
            runOnUiThread {
                if (web !== owner || screen != Screen.READER || book == null) return@runOnUiThread
                if (generation != loadGeneration) return@runOnUiThread
                lastAnchor = offset.coerceAtLeast(0)
                if (bookKey.isNotEmpty()) scheduleProgressSave()
            }
        }

        @JavascriptInterface
        fun pager(generation: Int, page: Int, count: Int, anchor: Int) {
            runOnUiThread {
                if (web !== owner || screen != Screen.READER || book == null) return@runOnUiThread
                if (generation != loadGeneration) return@runOnUiThread
                val safeCount = count.coerceAtLeast(1)
                pageIndex = page.coerceIn(0, safeCount - 1)
                pageCount = safeCount
                lastAnchor = anchor.coerceAtLeast(0)
                updateReaderSubtitle()
                if (bookKey.isNotEmpty()) scheduleProgressSave()
            }
        }
    }

    private fun onJsSelection(raw: String) {
        if (screen != Screen.READER) return
        val text = raw.replace(Regex("\\s+"), " ").trim().take(MAX_MARK_TEXT_CHARS)
        if (text.isBlank()) {
            clearSelectionState()
            return
        }
        liveSelection = text
    }

    private fun onJsSelectionRange(
        raw: String,
        start: Int,
        end: Int,
        left: Double,
        top: Double,
        right: Double,
        bottom: Double,
    ) {
        if (screen != Screen.READER) return
        val text = raw.replace(Regex("\\s+"), " ").trim().take(MAX_MARK_TEXT_CHARS)
        if (text.isBlank()) {
            clearSelectionState()
            return
        }
        liveSelection = text
        liveSelectionStart = start
        liveSelectionEnd = end
        val density = resources.displayMetrics.density
        val l = (left * density).toInt()
        val t = (top * density).toInt()
        val r = (right * density).toInt()
        val b = (bottom * density).toInt()
        if (r > l && b > t) {
            selectionRect.set(l, t, r, b)
            selectionRectValid = true
        } else {
            selectionRect.setEmpty()
            selectionRectValid = false
        }
        web?.invalidateSelectionRect()
    }

    private fun clearSelectionState() {
        liveSelection = ""
        liveSelectionStart = -1
        liveSelectionEnd = -1
        selectionRect.setEmpty()
        selectionRectValid = false
    }

    private fun clearWebSelection() {
        clearSelectionState()
        web?.finishSelectionActionMode()
        web?.evaluateJavascript(
            "(function(){try{window.getSelection().removeAllRanges();}catch(e){}})();",
            null
        )
    }

    private fun onJsTap(x: Double, width: Double) {
        if (screen != Screen.READER || overlay != null || book == null) return
        if (liveSelection.isNotBlank()) return
        if (SystemClock.uptimeMillis() <= suppressTapUntil) {
            suppressTapUntil = 0L
            return
        }
        val mode = readerMode
        if (!mode.paged) {
            toggleChrome()
            return
        }
        val frac = if (width > 0.0) x / width else 0.5
        when {
            frac <= 0.25 -> turnPage(forward = mode.rtl)
            frac >= 0.75 -> turnPage(forward = !mode.rtl)
            else -> toggleChrome()
        }
    }

    private fun saveSelectionAnchor(type: String, text: String, start: Int, end: Int) {
        if (bookKey.isEmpty() || text.isBlank()) return
        val anchorStart = if (start >= 0) start else lastAnchor
        val anchorEnd = if (end >= anchorStart) end else anchorStart
        settings.saveMarkAnchor(
            bookKey,
            type,
            text,
            SelectionAnchor(chapterIndex, anchorStart, anchorEnd)
        )
    }

    private fun handleSelectionAction(action: SelectionAction) {
        if (screen != Screen.READER || book == null) return
        val text = liveSelection.trim()
        if (text.isBlank()) {
            clearWebSelection()
            return
        }
        val start = liveSelectionStart
        val end = liveSelectionEnd
        when (action) {
            SelectionAction.COPY -> {
                val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                clipboard.setPrimaryClip(ClipData.newPlainText("Book selection", text))
                clearWebSelection()
                showNotice("Copied", R.drawable.ic_check)
            }
            SelectionAction.HIGHLIGHT -> {
                store.saveMark(bookKey, "Highlight", text)
                saveSelectionAnchor("Highlight", text, start, end)
                clearWebSelection()
                showNotice("Highlighted", R.drawable.ic_check)
            }
            SelectionAction.NOTE -> {
                clearWebSelection()
                showNoteSheet(text, start, end)
            }
            SelectionAction.QUOTE -> {
                clearWebSelection()
                showQuoteSheet(text, start, end)
            }
        }
    }

    private val bridgeJs = """
        (function(){
          function reportSelection(){
            var info = null;
            try {
              if (window.HbookPager && HbookPager.selectionInfo) info = HbookPager.selectionInfo();
            } catch (e) {}
            var s = window.getSelection();
            var text = info ? info.text : (s ? s.toString().replace(/\s+/g, ' ').trim() : '');
            if (!window.Hbook) return;
            if (info && typeof Hbook.selection === 'function') {
              Hbook.selection(
                text, info.start, info.end,
                info.left, info.top, info.right, info.bottom
              );
              return;
            }
            if (typeof Hbook.selected === 'function') Hbook.selected(text);
          }
          var selectionScheduled = false;
          function scheduleSelection(){
            if (selectionScheduled) return;
            selectionScheduled = true;
            var run = function(){
              selectionScheduled = false;
              reportSelection();
            };
            if (window.requestAnimationFrame) window.requestAnimationFrame(run);
            else setTimeout(run, 16);
          }
          document.addEventListener('selectionchange', scheduleSelection, false);
          document.addEventListener('click', function(e){
            var s = window.getSelection();
            if (s && s.toString().trim().length > 0) return;
            var el = e.target;
            while (el && el !== document.body && el !== document.documentElement) {
              var tag = el.tagName ? el.tagName.toUpperCase() : '';
              if (tag === 'A' || tag === 'IMG' || tag === 'BUTTON' || tag === 'INPUT' ||
                  tag === 'TEXTAREA' || tag === 'SELECT' || tag === 'VIDEO' ||
                  tag === 'AUDIO' || tag === 'IFRAME' || tag === 'LABEL') return;
              el = el.parentElement;
            }
            if (window.Hbook) {
              var w = window.innerWidth || document.documentElement.clientWidth || 0;
              if (typeof Hbook.tapAt === 'function') Hbook.tapAt(e.clientX, w);
              else if (typeof Hbook.tap === 'function') Hbook.tap();
            }
          }, false);
          var mode = window.__HBOOK_MODE__ || '';
          if (mode === 'paged_rtl') {
            document.documentElement.setAttribute('dir', 'rtl');
            if (document.body) document.body.setAttribute('dir', 'rtl');
          } else if (mode === 'paged_ltr') {
            document.documentElement.setAttribute('dir', 'ltr');
            if (document.body) document.body.setAttribute('dir', 'ltr');
          } else if (document.body && !document.documentElement.hasAttribute('dir') &&
              !document.body.hasAttribute('dir')) {
            document.body.setAttribute('dir', 'auto');
          }
        })();
    """.trimIndent()

    // ---------------------------------------------------------------------
    // Bottom sheets (in-activity overlays: insets and IME keep working)
    // ---------------------------------------------------------------------

    private fun showSheet(
        theme: ThemeTokens.PaperTheme,
        title: String?,
        subtitle: String? = null,
        headless: Boolean = false,
        bodyContent: View,
        footer: View? = null,
        animate: Boolean = true,
        onDismiss: (() -> Unit)? = null,
        returnFocus: View? = null,
    ): ScrollView? {
        val host = windowHost ?: return null
        removeOverlayImmediate(preserveReturnFocus = true)
        if (sheetReturnInputFocus == null || sheetReturnInputFocus?.isAttachedToWindow != true) {
            sheetReturnInputFocus = currentFocus
        }
        val existingReturn = sheetReturnFocus
        if (existingReturn == null || !existingReturn.isAttachedToWindow) {
            val trigger = lastTriggerRef?.get()
            val focused = currentFocus
            sheetReturnFocus = when {
                returnFocus != null && returnFocus.isAttachedToWindow && returnFocus.isShown -> returnFocus
                trigger != null && trigger.isAttachedToWindow && trigger.isShown -> trigger
                focused != null && focused.isAttachedToWindow && focused.isShown -> focused
                else -> null
            }
        }

        val availWidth = ((if (host.width > 0) {
            host.width
        } else {
            resources.displayMetrics.widthPixels
        }) - insetLeft - insetRight).coerceAtLeast(dp(280))
        val availHeight = ((if (host.height > 0) {
            host.height
        } else {
            resources.displayMetrics.heightPixels
        }) - insetTop - insetBottom).coerceAtLeast(dp(360))

        val sheet = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, 0, 0, dp(24))
            background = roundedBg(theme.surface, ThemeTokens.radiusLg, theme.border, 1, topOnly = true)
            clipToOutline = true
            elevation = dpF(8)
            isClickable = true
        }

        val grab = View(this).apply {
            background = roundedBg(theme.border, ThemeTokens.radiusPill)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        sheet.addView(
            grab,
            LinearLayout.LayoutParams(dp(36), dp(4)).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                topMargin = dp(8)
            }
        )

        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.TOP
            setPadding(dp(24), dp(12), dp(12), dp(10))
        }
        var titleView: TextView? = null
        if (!headless) {
            val titleColumn = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
            val heading = hbText(title.orEmpty(), 22f, theme.fg, HbookType.serifBold).apply {
                maxLines = 2
                ellipsize = TextUtils.TruncateAt.END
                textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                textAlignment = View.TEXT_ALIGNMENT_TEXT_START
            }
            titleView = heading
            titleColumn.addView(
                heading,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            )
            if (!subtitle.isNullOrBlank()) {
                titleColumn.addView(
                    hbText(subtitle, 12f, theme.muted, HbookType.sans, 0f, 1.15f).apply {
                        maxLines = 1
                        ellipsize = TextUtils.TruncateAt.END
                        textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                        textAlignment = View.TEXT_ALIGNMENT_TEXT_START
                    },
                    LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
                    ).apply { topMargin = dp(3) }
                )
            }
            header.addView(
                titleColumn,
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            )
        } else {
            header.addView(
                View(this),
                LinearLayout.LayoutParams(0, dp(1), 1f)
            )
        }
        val closeButton = hbIconButton(R.drawable.ic_close, "Close", theme.fg, theme.tint) { dismissSheet() }
        header.addView(closeButton)
        sheet.addView(
            header,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )

        val contentWidth = (availWidth - dp(48)).coerceAtLeast(1)
        val widthExact = View.MeasureSpec.makeMeasureSpec(contentWidth, View.MeasureSpec.EXACTLY)
        bodyContent.measure(widthExact, View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED))
        val headerWidthExact = View.MeasureSpec.makeMeasureSpec(availWidth, View.MeasureSpec.EXACTLY)
        header.measure(headerWidthExact, View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED))
        footer?.measure(headerWidthExact, View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED))
        val fixedHeight = dp(12) + header.measuredHeight + (footer?.measuredHeight ?: 0) + dp(24)
        val maxSheetHeight = (availHeight * ThemeTokens.layoutSheetMaxRatio).toInt().coerceAtLeast(dp(200))
        val maxBodyHeight = (maxSheetHeight - fixedHeight).coerceAtLeast(dp(72))
        val desiredBodyHeight = bodyContent.measuredHeight + dp(8)
        val bodyHeight = desiredBodyHeight.coerceAtMost(maxBodyHeight)

        val scroll = ScrollView(this).apply {
            isVerticalScrollBarEnabled = false
            overScrollMode = View.OVER_SCROLL_IF_CONTENT_SCROLLS
            clipToPadding = false
            setPadding(dp(24), 0, dp(24), dp(8))
        }
        scroll.addView(
            bodyContent,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        sheet.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, bodyHeight))
        if (footer != null) {
            sheet.addView(
                footer,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            )
        }

        fun clampBody(available: Int) {
            if (available <= 0) return
            val cap = (available * ThemeTokens.layoutSheetMaxRatio).toInt().coerceAtLeast(dp(200))
            val maxBody = (cap - fixedHeight).coerceAtLeast(dp(72))
            val target = desiredBodyHeight.coerceAtMost(maxBody)
            val lp = scroll.layoutParams
            if (lp != null && lp.height != target) {
                lp.height = target
                scroll.layoutParams = lp
            }
        }

        val ov = FrameLayout(this)
        val scrim = View(this).apply {
            background = ColorDrawable(Color.argb(128, 0, 0, 0))
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            isClickable = true
            isFocusable = false
            setOnClickListener { dismissSheet() }
        }
        ov.addView(
            scrim,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
        val insetHost = FrameLayout(this).apply {
            setPadding(insetLeft, insetTop, insetRight, insetBottom)
            clipToPadding = false
        }
        insetHost.addView(
            sheet,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM
            )
        )
        ov.addView(
            insetHost,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
        if (animate) {
            scrim.alpha = 0f
            sheet.translationY = availHeight.toFloat()
        }
        overlay = ov
        sheetView = sheet
        sheetHost = insetHost
        sheetClosing = false
        sheetOnDismiss = onDismiss
        ViewCompat.setAccessibilityPaneTitle(sheet, title ?: "Dialog")
        host.addView(
            ov,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
        content?.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        content?.descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
        val openFocus: View = titleView ?: closeButton
        openFocus.isFocusable = true
        openFocus.isFocusableInTouchMode = true
        openFocus.requestFocus()
        openFocus.post {
            if (overlay === ov && openFocus.isAttachedToWindow) {
                openFocus.performAccessibilityAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
            }
        }
        if (animate) {
            scrim.animate().alpha(1f).setDuration(ThemeTokens.motionFast.toLong()).start()
            sheet.animate()
                .translationY(0f)
                .setDuration(ThemeTokens.motionBase.toLong())
                .setInterpolator(sheetDecelerate)
                .start()
        }
        sheetReclamp = {
            val h = if (host.height > 0) host.height else resources.displayMetrics.heightPixels
            clampBody(h - insetTop - insetBottom)
        }
        ov.addOnLayoutChangeListener { _, _, top, _, bottom, _, _, _, _ ->
            clampBody((bottom - top) - insetTop - insetBottom)
        }
        return scroll
    }

    private fun dismissSheet(after: (() -> Unit)? = null) {
        val ov = overlay
        if (ov == null) {
            after?.invoke()
            return
        }
        if (sheetClosing) return
        sheetClosing = true
        hideKeyboard()
        val sh = sheetView
        val scrim = ov.getChildAt(0)
        scrim?.setOnClickListener(null)
        if (sh == null) {
            finishDismiss(ov, after)
            return
        }
        scrim?.animate()?.alpha(0f)?.setDuration(ThemeTokens.motionFast.toLong())?.start()
        sh.animate()
            .translationY(ov.height.coerceAtLeast(dp(320)).toFloat())
            .setDuration(ThemeTokens.motionFast.toLong())
            .setInterpolator(sheetAccelerate)
            .withEndAction { finishDismiss(ov, after) }
            .start()
    }

    private fun finishDismiss(ov: FrameLayout, after: (() -> Unit)?) {
        if (overlay !== ov) return
        val onDismiss = sheetOnDismiss
        windowHost?.removeView(ov)
        overlay = null
        sheetHost = null
        sheetView = null
        sheetReclamp = null
        sheetClosing = false
        sheetOnDismiss = null
        content?.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
        content?.descendantFocusability = ViewGroup.FOCUS_BEFORE_DESCENDANTS
        applyAppliedWindowSurface()
        onDismiss?.invoke()
        after?.invoke()
        if (overlay == null) {
            val returnTo = sheetReturnFocus
            val returnInput = sheetReturnInputFocus
            sheetReturnFocus = null
            sheetReturnInputFocus = null
            if (returnInput != null && returnInput.isAttachedToWindow) {
                returnInput.requestFocus()
            }
            if (returnTo != null && returnTo.isAttachedToWindow) {
                returnTo.performAccessibilityAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
            }
        }
    }

    private fun removeOverlayImmediate(preserveReturnFocus: Boolean = false) {
        val ov = overlay
        if (!preserveReturnFocus) {
            sheetReturnFocus = null
            sheetReturnInputFocus = null
        }
        if (ov == null) return
        hideKeyboard()
        val sh = sheetView
        val onDismiss = sheetOnDismiss
        overlay = null
        sheetHost = null
        sheetView = null
        sheetReclamp = null
        sheetClosing = false
        sheetOnDismiss = null
        sh?.animate()?.cancel()
        ov.removeAllViews()
        windowHost?.removeView(ov)
        content?.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
        content?.descendantFocusability = ViewGroup.FOCUS_BEFORE_DESCENDANTS
        applyAppliedWindowSurface()
        onDismiss?.invoke()
    }

    private fun hideKeyboard() {
        val focused = currentFocus
        if (focused != null) {
            val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
            imm?.hideSoftInputFromWindow(focused.windowToken, 0)
            focused.clearFocus()
        }
    }

    private fun sheetFooter(content: View): View =
        LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(12), dp(24), 0)
            addView(
                content,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            )
        }

    // ---------------------------------------------------------------------
    // Appearance sheet
    // ---------------------------------------------------------------------

    private var appearanceThemeIndex = ThemeTokens.defaultThemeIndex
    private var appearanceFontSize = ThemeTokens.readerFontSize
    private var appearanceLineHeight = ThemeTokens.readerLineHeight
    private var appearanceReaderMode = ReaderMode.SCROLL
    private var appearanceJustified = false
    private var appearanceFontPath: String? = null
    private var appearanceFontName: String? = null
    private var appearanceSession = 0

    private fun lineOptions(): List<Float> {
        val steps = ThemeTokens.readerLineSteps.coerceAtLeast(1)
        val span = ThemeTokens.readerMaxLineHeight - ThemeTokens.readerMinLineHeight
        return (0..steps).map { index ->
            ThemeTokens.readerMinLineHeight + span * index / steps
        }
    }

    private fun showAppearanceSheet(animate: Boolean = true, initial: Boolean = false) {
        if (initial) {
            appearanceThemeIndex = themeIndex
            appearanceFontSize = fontSize
            appearanceLineHeight = lineHeight
            appearanceReaderMode = readerMode
            appearanceJustified = justified
            appearanceFontPath = customFontPath
            appearanceFontName = customFontName
        }
        val draft = ThemeTokens.themes[appearanceThemeIndex.coerceIn(0, ThemeTokens.themes.lastIndex)]
        val isPdfMode = pdfBook != null && book == null
        val session = ++appearanceSession
        val body = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }

        body.addView(
            hbText("READING MODE", 12f, draft.muted, HbookType.sansBold, 0.12f),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(4)
                bottomMargin = dp(8)
            }
        )
        val modes = ReaderMode.entries
        body.addView(
            segmentControl(
                draft,
                modes.indexOf(appearanceReaderMode).coerceAtLeast(0),
                modes.map { it.shortLabel },
                modes.map { it.label }
            ) { index ->
                appearanceReaderMode = modes[index]
                showAppearanceSheet(animate = false)
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )

        body.addView(
            hbText("PAPER", 12f, draft.muted, HbookType.sansBold, 0.12f),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(18)
                bottomMargin = dp(10)
            }
        )

        val themes = ThemeTokens.themes
        themes.chunked(3).forEachIndexed { rowIndex, rowThemes ->
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                setBaselineAligned(false)
            }
            rowThemes.forEachIndexed { colIndex, tileTheme ->
                val selected = tileTheme.id == draft.id
                val tile = FrameLayout(this).apply {
                    background = if (selected) roundedBg(tileTheme.tint, ThemeTokens.radiusSm, tileTheme.accent, 2)
                    else roundedBg(tileTheme.bg, ThemeTokens.radiusSm, tileTheme.border, 1)
                    foreground = ripple(tileTheme.pressed, ThemeTokens.radiusSm)
                    isClickable = true
                    isFocusable = true
                }
                val tileInner = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    gravity = Gravity.CENTER
                    setPadding(dp(4), dp(7), dp(4), dp(6))
                }
                val swatch = FrameLayout(this).apply {
                    background = roundedBg(tileTheme.bg, ThemeTokens.radiusPill, tileTheme.accent, 2)
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                }
                val dot = View(this).apply {
                    background = roundedBg(tileTheme.accent, ThemeTokens.radiusPill)
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                }
                swatch.addView(dot, FrameLayout.LayoutParams(dp(8), dp(8), Gravity.CENTER))
                tileInner.addView(swatch, LinearLayout.LayoutParams(dp(24), dp(24)))
                tileInner.addView(
                    hbText(tileTheme.name, 12f, tileTheme.fg, HbookType.sansBold).apply {
                        gravity = Gravity.CENTER
                        maxLines = 1
                    },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = dp(5)
                    }
                )
                tile.addView(
                    tileInner,
                    FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
                )
                if (selected) {
                    tile.addView(
                        hbIcon(R.drawable.ic_check, 14, tileTheme.accent),
                        FrameLayout.LayoutParams(dp(14), dp(14), Gravity.TOP or Gravity.END).apply {
                            topMargin = dp(4)
                            marginEnd = dp(4)
                        }
                    )
                }
                tile.hideFromAccessibility()
                tile.markAsButton("${tileTheme.name} paper, ${tileTheme.tagline}")
                tile.isSelected = selected
                tile.bindHbookClick {
                    appearanceThemeIndex = ThemeTokens.themes.indexOfFirst { it.id == tileTheme.id }
                        .coerceAtLeast(0)
                    showAppearanceSheet(animate = false)
                }
                val lp = LinearLayout.LayoutParams(0, dp(64), 1f)
                if (colIndex > 0) lp.marginStart = dp(8)
                row.addView(tile, lp)
            }
            body.addView(
                row,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    if (rowIndex > 0) topMargin = dp(8)
                }
            )
        }

        if (!isPdfMode) {
        val previewCard = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(14), dp(16), dp(14))
            background = roundedBg(draft.bg, ThemeTokens.radiusMd, draft.border, 1)
        }
        previewCard.addView(
            hbText("CHAPTER ONE", 10f, draft.accent, HbookType.sansBold, 0.16f),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        val previewText = hbText(
            "A quiet place for reading, made of paper and attention.",
            appearanceFontSize, draft.fg, HbookType.serif
        ).apply {
            maxLines = 3
            ellipsize = TextUtils.TruncateAt.END
            textDirection = View.TEXT_DIRECTION_FIRST_STRONG
            val targetLinePx = TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_SP, appearanceFontSize * appearanceLineHeight,
                resources.displayMetrics
            )
            setLineSpacing((targetLinePx - paint.fontSpacing).coerceAtLeast(0f), 1f)
        }
        previewCard.addView(
            previewText,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(6)
            }
        )
        body.addView(
            previewCard,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(14)
            }
        )

        val sizeRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(56)
        }
        sizeRow.addView(
            hbText("Text size", 14f, draft.fg, HbookType.sansBold),
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        )
        val stepper = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val canDecrease = appearanceFontSize > ThemeTokens.readerMinFontSize + 0.001f
        val canIncrease = appearanceFontSize < ThemeTokens.readerMaxFontSize - 0.001f
        stepper.addView(
            circleStepButton(
                draft, R.drawable.ic_minus, "Decrease text size", canDecrease
            ) {
                appearanceFontSize = (appearanceFontSize - 1f).coerceAtLeast(ThemeTokens.readerMinFontSize)
                showAppearanceSheet(animate = false)
            }
        )
        stepper.addView(
            hbText(appearanceFontSize.toInt().toString(), 20f, draft.fg, HbookType.serifBold).apply {
                gravity = Gravity.CENTER
                minimumWidth = dp(44)
                setPadding(dp(4), 0, dp(4), 0)
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                marginStart = dp(4)
                marginEnd = dp(4)
            }
        )
        stepper.addView(
            circleStepButton(
                draft, R.drawable.ic_plus, "Increase text size", canIncrease
            ) {
                appearanceFontSize = (appearanceFontSize + 1f).coerceAtMost(ThemeTokens.readerMaxFontSize)
                showAppearanceSheet(animate = false)
            }
        )
        sizeRow.addView(
            stepper,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        body.addView(
            sizeRow,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        )

        val lineRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(56)
        }
        lineRow.addView(
            hbText("Line spacing", 14f, draft.fg, HbookType.sansBold),
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        )
        val segmented = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(4), dp(4), dp(4), dp(4))
            background = roundedBg(draft.bg, 14, draft.border, 1)
        }
        lineOptions().forEach { value ->
            val selected = kotlin.math.abs(value - appearanceLineHeight) < 0.01f
            val optionLabel = String.format(Locale.US, "%.1f", value)
            val seg = hbText(optionLabel, 13f, if (selected) draft.onAccent else draft.fg, HbookType.sansBold).apply {
                gravity = Gravity.CENTER
                background = if (selected) roundedBg(draft.accent, 10) else null
                isClickable = true
                isFocusable = true
                isSelected = selected
                foreground = ripple(draft.tint, 10)
                markAsButton("Line spacing $optionLabel")
                bindHbookClick {
                    appearanceLineHeight = value
                    showAppearanceSheet(animate = false)
                }
            }
            segmented.addView(
                seg,
                LinearLayout.LayoutParams(dp(48), dp(48)).apply {
                    if (segmented.childCount > 0) marginStart = dp(4)
                }
            )
        }
        lineRow.addView(
            segmented,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        body.addView(
            lineRow,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        )

        body.addView(
            hbText("TEXT ALIGNMENT", 12f, draft.muted, HbookType.sansBold, 0.12f),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(18)
                bottomMargin = dp(8)
            }
        )
        body.addView(
            segmentControl(
                draft,
                if (appearanceJustified) 1 else 0,
                listOf("Ragged", "Justify"),
                listOf("Ragged text", "Justified text")
            ) { index ->
                appearanceJustified = index == 1
                showAppearanceSheet(animate = false)
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )

        body.addView(
            hbText("READING FONT", 12f, draft.muted, HbookType.sansBold, 0.12f),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(18)
                bottomMargin = dp(4)
            }
        )
        val fontRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(56)
        }
        val fontMeta = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        fontMeta.addView(
            hbText("Reading font", 14f, draft.fg, HbookType.sansBold),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        fontMeta.addView(
            hbText(
                appearanceFontName ?: "Built-in serif",
                12f, draft.muted, HbookType.sans
            ).apply {
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                textAlignment = View.TEXT_ALIGNMENT_TEXT_START
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(2)
            }
        )
        fontRow.addView(
            fontMeta,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        )
        fontRow.addView(
            hbTextButton(if (appearanceFontPath != null) "Change" else "Import", draft, draft.accent) {
                pickFont()
            }
        )
        if (appearanceFontPath != null) {
            fontRow.addView(
                hbTextButton("Reset", draft, draft.muted) {
                    appearanceFontPath = null
                    appearanceFontName = null
                    showAppearanceSheet(animate = false)
                }
            )
        }
        body.addView(
            fontRow,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        }

        val applyButton = HbPrimaryButton(this).apply {
            configure(draft, "Apply")
            bindHbookClick {
                isEnabled = false
                alpha = 0.6f
                applyAppearance()
            }
        }
        showSheet(
            theme = draft,
            title = "Appearance",
            subtitle = book?.title ?: pdfBook?.title,
            bodyContent = body,
            footer = sheetFooter(applyButton),
            animate = animate,
            onDismiss = {
                // Sheet re-renders bump the session, so this only runs when the
                // sheet truly closes and removes any imported-but-unapplied font.
                if (appearanceSession == session) cleanupFontFiles(customFontPath)
            }
        )
    }

    private fun applyAppearance() {
        val targetMode = appearanceReaderMode
        val isPdfMode = pdfBook != null && book == null
        val targetFontPath = appearanceFontPath
        val targetFontName = appearanceFontName
        themeIndex = appearanceThemeIndex
        fontSize = appearanceFontSize
        lineHeight = appearanceLineHeight
        readerMode = targetMode
        settings.saveMode(targetMode)
        if (!isPdfMode) {
            justified = appearanceJustified
            settings.saveJustified(justified)
            if (targetFontPath != customFontPath || targetFontName != customFontName) {
                customFontPath = targetFontPath
                customFontName = targetFontName
                settings.saveCustomFont(targetFontPath, targetFontName)
                invalidateFontCache()
                cleanupFontFiles(targetFontPath)
            }
        }
        if (isPdfMode) {
            val y = lastScrollY
            dismissSheet {
                if (screen == Screen.READER && pdfBook != null && book == null) {
                    buildReader(y)
                } else {
                    buildHome()
                }
            }
        } else {
            captureEpubAnchor { anchor ->
                dismissSheet {
                    if (screen == Screen.READER && book != null) buildReader(anchor) else buildHome()
                }
            }
        }
    }

    /** Read the current DOM character anchor before a relayout changes metrics. */
    private fun captureEpubAnchor(onCaptured: (Int) -> Unit) {
        val wv = web
        if (wv == null || book == null) {
            onCaptured(lastAnchor)
            return
        }
        var delivered = false
        fun deliver(value: Int) {
            if (delivered) return
            delivered = true
            if (isFinishing || isDestroyed) return
            onCaptured(if (value >= 0) value else lastAnchor)
        }
        try {
            wv.evaluateJavascript(
                "(function(){try{return (window.HbookPager&&HbookPager.capture)?" +
                    "HbookPager.capture():null;}catch(e){return null;}})()"
            ) { raw ->
                val parsed = raw?.trim()?.removeSurrounding("\"")?.toIntOrNull()
                deliver(parsed ?: lastAnchor)
            }
            wv.postDelayed({ deliver(lastAnchor) }, 250L)
        } catch (_: Exception) {
            deliver(lastAnchor)
        }
    }

    private fun segmentControl(
        theme: ThemeTokens.PaperTheme,
        selectedIndex: Int,
        labels: List<String>,
        descriptions: List<String>,
        onSelect: (Int) -> Unit,
    ): LinearLayout {
        val outer = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(4), dp(4), dp(4), dp(4))
            background = roundedBg(theme.bg, 14, theme.border, 1)
        }
        labels.forEachIndexed { index, label ->
            val selected = index == selectedIndex
            val seg = hbText(
                label,
                13f,
                if (selected) theme.onAccent else theme.fg,
                HbookType.sansBold
            ).apply {
                gravity = Gravity.CENTER
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                background = if (selected) roundedBg(theme.accent, 10) else null
                isClickable = true
                isFocusable = true
                isSelected = selected
                foreground = ripple(theme.tint, 10)
                val description = descriptions.getOrElse(index) { label }
                markAsButton(description + if (selected) ", selected" else "")
                bindHbookClick { onSelect(index) }
            }
            outer.addView(
                seg,
                LinearLayout.LayoutParams(0, dp(48), 1f).apply {
                    if (outer.childCount > 0) marginStart = dp(4)
                }
            )
        }
        return outer
    }

    private fun circleStepButton(
        theme: ThemeTokens.PaperTheme,
        iconRes: Int,
        label: String,
        enabled: Boolean,
        onClick: () -> Unit,
    ): View {
        val button = android.widget.ImageButton(this)
        button.setImageResource(iconRes)
        button.imageTintList = android.content.res.ColorStateList.valueOf(if (enabled) theme.fg else theme.muted)
        button.contentDescription = label
        button.scaleType = ImageView.ScaleType.FIT_CENTER
        button.background = roundedBg(Color.TRANSPARENT, ThemeTokens.radiusPill, theme.muted, 1)
        button.stateListAnimator = null
        button.setPadding(dp(13), dp(13), dp(13), dp(13))
        button.foreground = ripple(theme.tint, ThemeTokens.radiusPill)
        button.isEnabled = enabled
        button.alpha = if (enabled) 1f else 0.35f
        button.layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
        if (enabled) button.bindHbookClick { onClick() }
        return button
    }

    // ---------------------------------------------------------------------
    // Contents, notes, selection, note editor, quote card, menu, errors
    // ---------------------------------------------------------------------

    private fun actionRows(
        theme: ThemeTokens.PaperTheme,
        actions: List<Triple<Int, String, () -> Unit>>,
    ): View {
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        actions.forEachIndexed { index, action ->
            val iconRes = action.first
            val label = action.second
            val run = action.third
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(56)
                setPadding(dp(4), 0, dp(4), 0)
                isClickable = true
                isFocusable = true
                foreground = ripple(theme.tint, ThemeTokens.radiusSm)
            }
            row.addView(
                hbIcon(iconRes, 22, theme.accent),
                LinearLayout.LayoutParams(dp(22), dp(22))
            )
            row.addView(
                hbText(label, 15f, theme.fg, HbookType.sansMedium).apply {
                    textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                    textAlignment = View.TEXT_ALIGNMENT_TEXT_START
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginStart = dp(14)
                }
            )
            row.hideFromAccessibility()
            row.markAsButton(label)
            row.bindHbookClick { run() }
            column.addView(
                row,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            )
            if (index < actions.lastIndex) {
                column.addView(
                    View(this).apply { setBackgroundColor(theme.border) },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
                )
            }
        }
        return column
    }

    private fun passageBox(theme: ThemeTokens.PaperTheme, passage: String): View {
        val rtl = QuoteCardRenderer.isRtl(passage)
        val frame = FrameLayout(this).apply {
            background = roundedBg(theme.bg, ThemeTokens.radiusSm)
            clipToOutline = true
            layoutDirection = if (rtl) View.LAYOUT_DIRECTION_RTL else View.LAYOUT_DIRECTION_LTR
        }
        frame.addView(
            View(this).apply {
                setBackgroundColor(theme.accent)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            FrameLayout.LayoutParams(dp(3), ViewGroup.LayoutParams.MATCH_PARENT, Gravity.START)
        )
        val text = hbText(passage, 16f, theme.fg, HbookType.serif, 0f, 1.15f).apply {
            maxLines = 3
            ellipsize = TextUtils.TruncateAt.END
            textDirection = View.TEXT_DIRECTION_FIRST_STRONG
            setPadding(dp(14), dp(12), dp(14), dp(12))
        }
        frame.addView(
            text,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                marginStart = dp(3)
            }
        )
        return frame
    }

    private fun showPdfPagesSheet() {
        val pdf = pdfBook ?: return
        val t = appliedTheme()
        val body = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        body.addView(
            hbText("Jump to page", 15f, t.fg, HbookType.sansMedium),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        body.addView(
            hbText("Page 1\u2013${pdf.pageCount}", 13f, t.muted, HbookType.sans).apply {
                textDirection = View.TEXT_DIRECTION_LTR
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(4)
            }
        )
        val input = EditText(this).apply {
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
            setTextColor(t.fg)
            setHintTextColor(t.muted)
            hint = "Page number"
            typeface = HbookType.sans
            inputType = InputType.TYPE_CLASS_NUMBER
            setSingleLine(true)
            includeFontPadding = false
            setPadding(dp(14), dp(12), dp(14), dp(12))
            background = roundedBg(t.bg, 14, t.muted, 1)
            setText((chapterIndex + 1).coerceIn(1, pdf.pageCount).toString())
            setSelection(text.length)
        }
        body.addView(
            input,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(14)
            }
        )
        val go = HbPrimaryButton(this).apply {
            configure(t, "Go to page")
            bindHbookClick {
                val page = input.text.toString().trim().toIntOrNull()
                if (page == null || page !in 1..pdf.pageCount) {
                    showNotice("Enter a page between 1 and ${pdf.pageCount}")
                } else {
                    val target = page - 1
                    cancelPendingProgressSave()
                    chapterIndex = target
                    lastScrollY = 0
                    if (bookKey.isNotEmpty()) store.saveProgress(bookKey, chapterIndex, 0)
                    dismissSheet {
                        if (screen == Screen.READER && pdfBook != null && book == null) {
                            pdfView?.scrollToPage(target, 0)
                            updateReaderSubtitle()
                            updateChapterNav()
                        }
                    }
                }
            }
        }
        showSheet(t, "Pages", pdf.title, bodyContent = body, footer = sheetFooter(go))
        input.requestFocus()
        input.postDelayed({
            if (!sheetClosing && input.isAttachedToWindow) {
                val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
                imm.showSoftInput(input, InputMethodManager.SHOW_IMPLICIT)
            }
        }, 260L)
    }

    private fun showContentsSheet() {
        val b = book ?: return
        val t = appliedTheme()
        val body = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val list = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        var activeRow: View? = null
        b.chapters.forEachIndexed { index, chapter ->
            val active = index == chapterIndex
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(56)
                setPadding(dp(12), dp(10), dp(12), dp(10))
                if (active) background = roundedBg(t.tint, ThemeTokens.radiusSm)
                foreground = ripple(t.tint, ThemeTokens.radiusSm)
                isClickable = true
                isFocusable = true
            }
            row.addView(
                hbText(String.format(Locale.US, "%02d", index + 1), 14f, t.accent, HbookType.serifBold).apply {
                    gravity = Gravity.CENTER
                },
                LinearLayout.LayoutParams(dp(24), ViewGroup.LayoutParams.WRAP_CONTENT)
            )
            row.addView(
                hbText(
                    chapter.title,
                    15f,
                    t.fg,
                    if (active) HbookType.sansBold else HbookType.sansMedium
                ).apply {
                    maxLines = 2
                    ellipsize = TextUtils.TruncateAt.END
                    textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                    textAlignment = View.TEXT_ALIGNMENT_TEXT_START
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginStart = dp(12)
                }
            )
            if (active) {
                row.addView(
                    hbIcon(R.drawable.ic_check, 20, t.accent),
                    LinearLayout.LayoutParams(dp(20), dp(20)).apply { marginStart = dp(12) }
                )
            }
            row.hideFromAccessibility()
            row.markAsButton(
                "Chapter ${index + 1}, ${chapter.title}" + if (active) ", current" else ""
            )
            row.bindHbookClick {
                cancelPendingProgressSave()
                chapterIndex = index
                store.saveProgress(bookKey, chapterIndex, 0)
                lastScrollY = 0
                dismissSheet {
                    if (screen == Screen.READER && book != null) loadChapter(0)
                }
            }
            list.addView(
                row,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            )
            if (active) activeRow = row
            if (!active && index < b.chapters.lastIndex) {
                list.addView(
                    View(this).apply { setBackgroundColor(t.border) },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
                )
            }
        }
        body.addView(
            list,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        val sub = if (b.author.isNotBlank()) "${b.title} \u00B7 ${b.author}" else b.title
        val scroll = showSheet(t, "Contents", sub, bodyContent = body)
        val active = activeRow
        if (scroll != null && active != null) {
            scroll.doOnLayout { view ->
                if (active.parent != null) {
                    val target = (active.top - dp(80)).coerceAtLeast(0)
                    if (target > 0) view.scrollTo(0, target)
                }
            }
        }
    }

    private fun parseMarks(raw: List<String>): List<MarkEntry> {
        val out = ArrayList<MarkEntry>()
        for (line in raw) {
            if (line.isBlank()) continue
            val parts = line.split('\t')
            val type = parts.getOrNull(0).orEmpty().ifBlank { "Note" }
            val text = parts.getOrNull(1).orEmpty()
            val note = if (parts.size > 2) parts.subList(2, parts.size).joinToString("\t") else ""
            if (text.isBlank() && note.isBlank()) continue
            out.add(MarkEntry(type, text, note))
        }
        return out
    }

    private fun showNotesSheet() {
        val b = book ?: return
        val t = appliedTheme()
        val marks = parseMarks(store.marks(bookKey))
        val body = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        if (marks.isEmpty()) {
            val empty = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER_HORIZONTAL
                setPadding(dp(8), dp(34), dp(8), dp(36))
            }
            val iconWrap = FrameLayout(this).apply {
                background = roundedBg(t.tint, ThemeTokens.radiusPill)
            }
            iconWrap.addView(
                hbIcon(R.drawable.ic_bookmark, 24, t.accent),
                FrameLayout.LayoutParams(dp(24), dp(24), Gravity.CENTER)
            )
            empty.addView(
                iconWrap,
                LinearLayout.LayoutParams(dp(56), dp(56)).apply { bottomMargin = dp(6) }
            )
            empty.addView(
                hbText("Nothing saved yet.", 19f, t.fg, HbookType.serifBold).apply {
                    gravity = Gravity.CENTER
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            )
            empty.addView(
                hbText(
                    "Highlight a passage or add a note while reading and it will appear here.",
                    14f, t.muted, HbookType.sans, 0f, 1.15f
                ).apply {
                    gravity = Gravity.CENTER
                    maxWidth = dp(264)
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = dp(8)
                }
            )
            body.addView(
                empty,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            )
        } else {
            marks.forEachIndexed { index, mark ->
                val row = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(0, dp(14), 0, dp(14))
                }
                row.addView(
                    hbText(mark.type.uppercase(Locale.ROOT), 12f, t.accent, HbookType.sansBold, 0.05f).apply {
                        setPadding(dp(10), dp(4), dp(10), dp(4))
                        background = roundedBg(t.tint, ThemeTokens.radiusPill)
                        gravity = Gravity.CENTER
                    },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                )
                if (mark.text.isNotBlank()) {
                    row.addView(
                        hbText(mark.text, 16f, t.fg, HbookType.serif, 0f, 1.15f).apply {
                            maxLines = 3
                            ellipsize = TextUtils.TruncateAt.END
                            textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                            textAlignment = View.TEXT_ALIGNMENT_TEXT_START
                        },
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
                        ).apply { topMargin = dp(8) }
                    )
                }
                if (mark.note.isNotBlank()) {
                    val rtl = QuoteCardRenderer.isRtl(mark.note)
                    val noteBox = FrameLayout(this).apply {
                        layoutDirection = if (rtl) View.LAYOUT_DIRECTION_RTL else View.LAYOUT_DIRECTION_LTR
                    }
                    noteBox.addView(
                        View(this).apply {
                            setBackgroundColor(t.accent)
                            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                        },
                        FrameLayout.LayoutParams(dp(2), ViewGroup.LayoutParams.MATCH_PARENT, Gravity.START)
                    )
                    noteBox.addView(
                        hbText(mark.note, 14f, t.muted, HbookType.sans, 0f, 1.15f).apply {
                            maxLines = 4
                            ellipsize = TextUtils.TruncateAt.END
                            textDirection = View.TEXT_DIRECTION_FIRST_STRONG
                            setPaddingRelative(dp(10), 0, 0, 0)
                        },
                        FrameLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
                        ).apply { marginStart = dp(2) }
                    )
                    row.addView(
                        noteBox,
                        LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
                        ).apply { topMargin = dp(8) }
                    )
                }
                body.addView(
                    row,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                )
                if (index < marks.lastIndex) {
                    body.addView(
                        View(this).apply { setBackgroundColor(t.border) },
                        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
                    )
                }
            }
        }
        showSheet(
            t,
            "Notes & highlights",
            "${b.title} \u00B7 ${marks.size} saved",
            bodyContent = body
        )
    }

    private fun showNoteSheet(passage: String, start: Int = -1, end: Int = -1) {
        val safePassage = passage.take(MAX_MARK_TEXT_CHARS)
        val t = appliedTheme()
        val body = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        body.addView(
            passageBox(t, safePassage),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(2)
                bottomMargin = dp(12)
            }
        )
        val input = EditText(this).apply {
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            setTextColor(t.fg)
            setHintTextColor(t.muted)
            hint = "Write a note\u2026"
            typeface = HbookType.sans
            includeFontPadding = false
            setLineSpacing(0f, 1.15f)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or
                InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            gravity = Gravity.TOP or Gravity.START
            minLines = 4
            maxLines = 6
            minimumHeight = dp(132)
            setPadding(dp(14), dp(12), dp(14), dp(12))
            textDirection = View.TEXT_DIRECTION_FIRST_STRONG
            isFocusableInTouchMode = true
            overScrollMode = View.OVER_SCROLL_IF_CONTENT_SCROLLS
        }
        val styleInput: (Boolean) -> Unit = { focused ->
            input.background = roundedBg(
                t.bg, 14,
                if (focused) t.accent else t.muted,
                if (focused) 2 else 1
            )
        }
        styleInput(false)
        input.setOnFocusChangeListener { _, hasFocus -> styleInput(hasFocus) }
        body.addView(
            input,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(4)
            }
        )

        val actions = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val cancel = hbTextButton("Cancel", t, t.fg) {
            dismissSheet()
        }
        actions.addView(
            cancel,
            LinearLayout.LayoutParams(0, dp(52), 1f)
        )
        actions.addView(
            View(this),
            LinearLayout.LayoutParams(dp(12), dp(1))
        )
        val save = HbPrimaryButton(this).apply {
            configure(t, "Save note")
            bindHbookClick {
                val noteText = input.text.toString().replace(Regex("\\s+"), " ").trim()
                    .take(MAX_MARK_TEXT_CHARS)
                store.saveMark(bookKey, "Note", safePassage, noteText)
                saveSelectionAnchor("Note", safePassage, start, end)
                dismissSheet { showNotice("Note saved", R.drawable.ic_check) }
            }
        }
        actions.addView(
            save,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        )
        showSheet(
            t,
            "Add note",
            bodyContent = body,
            footer = sheetFooter(actions),
            onDismiss = { clearWebSelection() }
        )
        input.requestFocus()
        input.postDelayed({
            if (!sheetClosing && input.isAttachedToWindow) {
                val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
                imm.showSoftInput(input, InputMethodManager.SHOW_IMPLICIT)
            }
        }, 260L)
    }

    private fun showQuoteSheet(passage: String, start: Int = -1, end: Int = -1) {
        val b = book ?: return
        val safePassage = passage.take(MAX_MARK_TEXT_CHARS)
        val t = appliedTheme()
        val bitmap = QuoteCardRenderer.render(
            QuoteCardRenderer.Params(safePassage, b.title, b.author, t)
        )
        val body = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val frame = SquareFrameLayout(this).apply {
            background = roundedBg(t.bg, 14)
            clipToOutline = true
        }
        frame.addView(
            ImageView(this).apply {
                setImageBitmap(bitmap)
                scaleType = ImageView.ScaleType.FIT_CENTER
                contentDescription = "Quote card preview"
            },
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
        frame.addView(
            View(this).apply {
                background = roundedBg(Color.TRANSPARENT, 14, t.border, 1)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
        body.addView(
            frame,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        body.addView(
            hbText("1080 \u00D7 1080 \u00B7 PNG", 12f, t.muted, HbookType.sansMedium).apply {
                gravity = Gravity.CENTER
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(10)
            }
        )
        val share = HbPrimaryButton(this).apply {
            configure(t, "Share quote card", R.drawable.ic_share)
            bindHbookClick {
                try {
                    val quotesDir = File(cacheDir, "quotes").apply { mkdirs() }
                    val file = File(quotesDir, "quote-${System.currentTimeMillis()}.png")
                    file.outputStream().use { out ->
                        bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
                    }
                    val uri = FileProvider.getUriForFile(
                        this@MainActivity, "${this@MainActivity.packageName}.files", file
                    )
                    if (bookKey.isNotEmpty()) {
                        store.saveMark(bookKey, "Quote", safePassage)
                        saveSelectionAnchor("Quote", safePassage, start, end)
                    }
                    clearWebSelection()
                    val send = Intent(Intent.ACTION_SEND).apply {
                        type = "image/png"
                        putExtra(Intent.EXTRA_STREAM, uri)
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    }
                    val chooser = Intent.createChooser(send, "Share quote card")
                    dismissSheet { startActivity(chooser) }
                } catch (e: Exception) {
                    Log.w("Hbook", "Could not share quote card", e)
                    showNotice("Could not create quote card")
                }
            }
        }
        showSheet(t, "Quote card", b.title, bodyContent = body, footer = sheetFooter(share))
    }

    private fun showMenuSheet() {
        val title = book?.title ?: pdfBook?.title ?: return
        val isPdf = pdfBook != null && book == null
        val t = appliedTheme()
        val body = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val actions = buildList {
            if (!isPdf) {
                add(
                    Triple(R.drawable.ic_quote, "Create quote card") {
                        val passage = liveSelection.trim()
                        val start = liveSelectionStart
                        val end = liveSelectionEnd
                        if (passage.isBlank()) {
                            dismissSheet { showNotice("Select a passage, then create a quote card.") }
                        } else {
                            clearWebSelection()
                            dismissSheet { showQuoteSheet(passage, start, end) }
                        }
                    }
                )
            }
            add(
                Triple(R.drawable.ic_book, "Back to library") {
                    dismissSheet { buildHome() }
                }
            )
            add(
                Triple(R.drawable.ic_info, "Open source licenses") {
                    dismissSheet { showLicensesSheet() }
                }
            )
        }
        body.addView(
            actionRows(t, actions),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        showSheet(t, "More", title, bodyContent = body)
    }

    private fun showLicensesSheet() {
        val t = appliedTheme()
        val notices = try {
            assets.open("third_party_notices.txt").bufferedReader(Charsets.UTF_8).use { it.readText() }
        } catch (_: Exception) {
            "Third-party license information is unavailable."
        }
        val body = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(4), 0, dp(8))
        }
        body.addView(
            hbText(
                "Hbook is released under the MIT License. Open-source components bundled with the app are listed below.",
                13f, t.muted, HbookType.sans, 0f, 1.3f
            ).apply {
                setPadding(0, 0, 0, dp(12))
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        body.addView(
            hbText(notices, 11.5f, t.fg, HbookType.sans, 0f, 1.35f).apply {
                setTextIsSelectable(true)
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        showSheet(t, "Open source licenses", bodyContent = body)
    }

    private fun showErrorSheet(detail: String? = null) {
        val t = appliedTheme()
        val raw = detail.orEmpty()
        val lower = raw.lowercase(Locale.ROOT)
        val protected = listOf("drm", "encrypted", "password protected", "encryption type").any { it in lower }
        val tooLarge = listOf("too large", "exceeds size limit", "exceeds", "too many pages", "too many entries").any { it in lower }
        val title = when {
            protected -> "This book is protected"
            tooLarge -> "This file is too large"
            else -> "Could not open book"
        }
        val message = when {
            protected -> "Hbook can only open DRM-free books. Choose a DRM-free copy of this title."
            tooLarge -> "This book exceeds the safe size or page limit on this device. Try a smaller or optimized copy."
            else -> "This file doesn\u2019t look like a readable book. Try an EPUB, PDF, MOBI, AZW3, FB2, TXT, or CBZ file."
        }
        val body = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(4), dp(8), dp(4), dp(6))
        }
        val iconWrap = FrameLayout(this).apply {
            background = roundedBg(t.tint, ThemeTokens.radiusPill)
        }
        iconWrap.addView(
            hbIcon(R.drawable.ic_alert, 24, t.accent),
            FrameLayout.LayoutParams(dp(24), dp(24), Gravity.CENTER)
        )
        body.addView(
            iconWrap,
            LinearLayout.LayoutParams(dp(56), dp(56)).apply { bottomMargin = dp(14) }
        )
        body.addView(
            hbText(title, 22f, t.fg, HbookType.serifBold).apply {
                gravity = Gravity.CENTER
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        body.addView(
            hbText(message, 15f, t.muted, HbookType.sans, 0f, 1.15f).apply {
                gravity = Gravity.CENTER
                maxWidth = dp(282)
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        )
        if (!detail.isNullOrBlank()) {
            body.addView(
                hbText("Details: $detail", 11.5f, t.muted, HbookType.sans, 0f, 1.25f).apply {
                    gravity = Gravity.CENTER
                    maxWidth = dp(282)
                    setTextIsSelectable(true)
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = dp(8)
                }
            )
        }
        val button = HbPrimaryButton(this).apply {
            configure(t, "Choose another file", R.drawable.ic_open)
            bindHbookClick { dismissSheet { pickBook() } }
        }
        showSheet(
            t,
            title,
            headless = true,
            bodyContent = body,
            footer = sheetFooter(button)
        )
    }

    private fun clearNotice() {
        val view = noticeView
        noticeRunnable?.let { runnable ->
            view?.removeCallbacks(runnable)
            root?.removeCallbacks(runnable)
        }
        noticeRunnable = null
        noticeView = null
        view?.let { (it.parent as? ViewGroup)?.removeView(it) }
    }

    private fun showNotice(message: String, iconRes: Int? = null) {
        val overOverlay = overlay != null
        val host = overlay ?: root ?: return
        val t = appliedTheme()
        clearNotice()

        val capsule = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            setPadding(dp(16), dp(10), dp(16), dp(10))
            minimumHeight = dp(44)
            background = roundedBg(t.fg, ThemeTokens.radiusPill)
            elevation = dpF(6)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        if (iconRes != null) {
            capsule.addView(
                hbIcon(iconRes, 16, t.bg),
                LinearLayout.LayoutParams(dp(16), dp(16)).apply { marginEnd = dp(8) }
            )
        }
        val avail = ((if (host.width > 0) host.width else resources.displayMetrics.widthPixels) -
            host.paddingLeft - host.paddingRight - (if (overOverlay) insetLeft + insetRight else 0))
        val labelMax = (avail - dp(48) - dp(32) - (if (iconRes != null) dp(24) else 0))
            .coerceAtLeast(dp(120))
        capsule.addView(
            hbText(message, 13f, t.bg, HbookType.sansBold).apply {
                maxLines = 2
                ellipsize = TextUtils.TruncateAt.END
                gravity = Gravity.CENTER
                maxWidth = labelMax
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        )
        capsule.contentDescription = message
        host.addView(
            capsule,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
            ).apply {
                bottomMargin = dp(84) + if (overOverlay) insetBottom else 0
                marginStart = dp(24) + if (overOverlay) insetLeft else 0
                marginEnd = dp(24) + if (overOverlay) insetRight else 0
            }
        )
        noticeView = capsule
        capsule.alpha = 0f
        capsule.translationY = dpF(6)
        capsule.post {
            if (noticeView === capsule && capsule.isAttachedToWindow) {
                capsule.announceForAccessibility(message)
            }
        }
        capsule.animate()
            .alpha(1f)
            .translationY(0f)
            .setDuration(ThemeTokens.motionNotice.toLong())
            .start()
        val fade = Runnable {
            capsule.animate()
                .alpha(0f)
                .translationY(dpF(6))
                .setDuration(ThemeTokens.motionNotice.toLong())
                .withEndAction {
                    if (noticeView === capsule) {
                        (capsule.parent as? ViewGroup)?.removeView(capsule)
                        noticeView = null
                        noticeRunnable = null
                    }
                }
                .start()
        }
        noticeRunnable = fade
        capsule.postDelayed(fade, ThemeTokens.motionNoticeMs.toLong())
    }

    companion object {
        private const val REQUEST_PICK = 41
        private const val REQUEST_PICK_FONT = 42
        private const val OPEN_AT_END = -1
        private const val MAX_CUSTOM_FONT_BYTES = 2 * 1024 * 1024
        private const val MAX_MARK_TEXT_CHARS = 20_000
    }
}
