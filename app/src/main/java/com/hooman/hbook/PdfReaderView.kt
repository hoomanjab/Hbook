package com.hooman.hbook

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.util.Log
import android.util.LruCache
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import java.io.File
import java.util.Collections
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** A PDF document copied into the app cache and validated with the platform [PdfRenderer]. */
class PdfBook(val file: File, val title: String, val pageCount: Int, val ratios: FloatArray)

private const val PDF_TAG = "HbookPdf"
private const val PDF_MAX_PAGE_WIDTH = 1440
private const val PDF_MAX_PAGE_HEIGHT = 2400
private const val PDF_MAX_PAGES = 10_000

/** Opens and validates PDF files using `android.graphics.pdf.PdfRenderer` (minSdk 26). */
object PdfSupport {
    private const val TAG = PDF_TAG

    fun inspect(file: File, displayName: String): PdfBook {
        val pfd = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
        var renderer: PdfRenderer? = null
        try {
            val opened = PdfRenderer(pfd)
            renderer = opened
            val count = opened.pageCount
            require(count > 0) { "This PDF has no renderable pages" }
            require(count <= PDF_MAX_PAGES) { "This PDF has too many pages (limit $PDF_MAX_PAGES)" }
            val ratios = FloatArray(count)
            for (i in 0 until count) {
                val page = opened.openPage(i)
                try {
                    ratios[i] = if (page.width > 0) {
                        page.height.toFloat() / page.width.toFloat()
                    } else {
                        1.414f
                    }
                } finally {
                    page.close()
                }
            }
            val title = displayName
                .substringAfterLast('/')
                .substringAfterLast('\\')
                .substringBeforeLast('.')
                .trim()
                .ifBlank { "Untitled" }
            return PdfBook(file, title, count, ratios)
        } catch (t: Throwable) {
            Log.w(TAG, "PDF inspection failed", t)
            throw t
        } finally {
            runCatching { renderer?.close() }
            runCatching { pfd.close() }
        }
    }
}

/**
 * Vertically scrolling PDF page view backed by [PdfRenderer].
 *
 * Pages are rendered lazily on a dedicated background thread (PdfRenderer is not
 * thread-safe and is only touched from that thread after construction) into an
 * LRU bitmap cache. Fixed aspect-ratio placeholders keep scroll geometry stable
 * while pages render.
 */
class PdfReaderView(
    context: Context,
    file: File,
    ratiosHint: FloatArray = FloatArray(0),
    private val onProgress: (page: Int, offset: Int) -> Unit = { _, _ -> },
    private val onTap: () -> Unit = {},
    private val onTurnPage: (forward: Boolean) -> Unit = {},
) : ScrollView(context) {

    private val pfd: ParcelFileDescriptor = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    private val renderer: PdfRenderer
    val pageCount: Int
    private val ratios: FloatArray
    private val inner: LinearLayout
    private val pageViews: ArrayList<ImageView>
    private val pageTops: IntArray
    private val executor = Executors.newSingleThreadExecutor { r ->
        Thread(r, "hbook-pdf").apply { isDaemon = true }
    }
    private val mainHandler = Handler(Looper.getMainLooper())
    @Volatile
    private var closed = false
    private val pending: MutableSet<Int> =
        Collections.newSetFromMap(ConcurrentHashMap<Int, Boolean>())
    private val cache: LruCache<Int, Bitmap>
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
    private var downX = 0f
    private var downY = 0f
    private var downTime = 0L
    @Volatile
    private var lastPageWidth = 0
    private var layoutWidth = 0
    private var layoutHeight = 0
    private var layoutPaged = false
    private var pagedMoved = false
    private var pagedClaimed = false
    private var pagedForward = false
    private var lastReportedPage = -1
    private var lastReportedOffset = -1
    private var readerMode = ReaderMode.SCROLL

    private fun dp(value: Number): Int = context.dp(value)

    init {
        val createdRenderer = try {
            PdfRenderer(pfd)
        } catch (t: Throwable) {
            runCatching { pfd.close() }
            executor.shutdownNow()
            throw t
        }
        var count = 0
        var loadedRatios = FloatArray(0)
        try {
            count = createdRenderer.pageCount
            require(count > 0) { "This PDF has no renderable pages" }
            require(count <= PDF_MAX_PAGES) { "This PDF has too many pages (limit $PDF_MAX_PAGES)" }
            loadedRatios = if (ratiosHint.size == count) {
                ratiosHint.copyOf()
            } else {
                FloatArray(count) { index -> ratiosHint.getOrNull(index) ?: 1.414f }
            }
        } catch (t: Throwable) {
            runCatching { createdRenderer.close() }
            runCatching { pfd.close() }
            executor.shutdownNow()
            throw t
        }
        renderer = createdRenderer
        pageCount = count
        ratios = loadedRatios
        pageTops = IntArray(count)
        pageViews = ArrayList(count)

        val maxBytes = (Runtime.getRuntime().maxMemory() / 8L).coerceIn(8L * 1024 * 1024, 48L * 1024 * 1024)
        cache = object : LruCache<Int, Bitmap>((maxBytes / 1024L).toInt()) {
            override fun sizeOf(key: Int, value: Bitmap): Int = value.byteCount / 1024
        }

        isFillViewport = false
        isVerticalScrollBarEnabled = false
        overScrollMode = View.OVER_SCROLL_IF_CONTENT_SCROLLS
        clipToPadding = false
        inner = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(14), dp(16), dp(14), dp(24))
        }
        for (i in 0 until pageCount) {
            val image = ImageView(context).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
                adjustViewBounds = false
                contentDescription = "PDF page ${i + 1} of $pageCount"
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            }
            pageViews += image
            inner.addView(
                image,
                LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    dp(200)
                ).apply {
                    if (i < pageCount - 1) bottomMargin = dp(12)
                }
            )
        }
        addView(
            inner,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
        )
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        updatePageHeights(w, h)
    }

    /** Switch between vertical scrolling and one-page-at-a-time paged reading. */
    fun setReaderMode(mode: ReaderMode) {
        if (readerMode == mode) return
        readerMode = mode
        layoutWidth = 0
        layoutHeight = 0
        if (width > 0 && height > 0) {
            updatePageHeights(width, height)
            scrollToPage(lastReportedPage.coerceAtLeast(0), 0)
        }
    }

    private fun updatePageHeights(viewWidth: Int, viewHeight: Int) {
        if (closed || viewWidth <= 0 || viewHeight <= 0) return
        val paged = readerMode.paged
        if (viewWidth == layoutWidth && viewHeight == layoutHeight && paged == layoutPaged) return
        layoutWidth = viewWidth
        layoutHeight = viewHeight
        layoutPaged = paged
        val horizontalPadding = if (paged) 0 else dp(14)
        val topPadding = if (paged) 0 else dp(16)
        val bottomPadding = if (paged) 0 else dp(24)
        if (inner.paddingLeft != horizontalPadding || inner.paddingRight != horizontalPadding ||
            inner.paddingTop != topPadding || inner.paddingBottom != bottomPadding
        ) {
            inner.setPadding(horizontalPadding, topPadding, horizontalPadding, bottomPadding)
        }
        val pageWidth = viewWidth - paddingLeft - paddingRight - inner.paddingLeft - inner.paddingRight
        val pageHeight = viewHeight - paddingTop - paddingBottom - inner.paddingTop - inner.paddingBottom
        if (pageWidth <= 0 || pageHeight <= 0) return
        lastPageWidth = pageWidth
        val gap = if (paged) 0 else dp(12)
        var y = inner.paddingTop
        for (i in pageViews.indices) {
            val height = if (paged) {
                pageHeight
            } else {
                max(1, (pageWidth * ratios[i]).roundToInt())
            }
            val image = pageViews[i]
            val params = image.layoutParams as? LinearLayout.LayoutParams
            if (params != null) {
                val margin = if (i < pageViews.lastIndex) gap else 0
                if (params.height != height || params.bottomMargin != margin) {
                    params.height = height
                    params.bottomMargin = margin
                    image.layoutParams = params
                }
            }
            pageTops[i] = y
            y += height
            if (i < pageViews.lastIndex) y += gap
        }
        post { renderVisible() }
    }

    fun applyTheme(theme: ThemeTokens.PaperTheme) {
        setBackgroundColor(theme.bg)
        inner.setBackgroundColor(theme.bg)
        for (image in pageViews) {
            image.background = context.roundedBg(theme.surface, ThemeTokens.radiusSm, theme.border, 1)
        }
    }

    override fun onScrollChanged(l: Int, t: Int, oldl: Int, oldt: Int) {
        super.onScrollChanged(l, t, oldl, oldt)
        if (closed || height == 0 || pageViews.isEmpty() || lastPageWidth <= 0) return
        renderVisible()
        reportProgress()
    }

    private fun pageIndexAt(y: Int): Int {
        var lo = 0
        var hi = pageTops.lastIndex
        var result = 0
        while (lo <= hi) {
            val mid = (lo + hi) ushr 1
            if (pageTops[mid] <= y) {
                result = mid
                lo = mid + 1
            } else {
                hi = mid - 1
            }
        }
        return result
    }

    private fun reportProgress() {
        if (closed || pageViews.isEmpty() || height == 0 || lastPageWidth <= 0) return
        val page = pageIndexAt(scrollY + height / 3).coerceIn(0, pageCount - 1)
        val offset = (scrollY - pageTops[page]).coerceAtLeast(0)
        if (page != lastReportedPage || offset != lastReportedOffset) {
            lastReportedPage = page
            lastReportedOffset = offset
            onProgress(page, offset)
        }
    }

    private fun renderVisible() {
        if (closed || height == 0 || pageViews.isEmpty() || lastPageWidth <= 0) return
        val first = pageIndexAt(scrollY)
        val last = pageIndexAt(scrollY + height)
        val from = max(0, first - 1)
        val to = min(pageCount - 1, last + 1)
        for (i in from..to) scheduleRender(i)
        // Drop bitmap references far from the viewport so memory stays bounded
        // even for long PDFs; the LRU cache keeps recent pages ready.
        val keepFrom = from - 3
        val keepTo = to + 3
        for (i in pageViews.indices) {
            if ((i < keepFrom || i > keepTo) && pageViews[i].drawable != null) {
                pageViews[i].setImageDrawable(null)
            }
        }
    }

    private fun scheduleRender(index: Int) {
        if (closed || cache.get(index) != null) return
        if (!pending.add(index)) return
        try {
            executor.execute { renderPage(index) }
        } catch (_: RejectedExecutionException) {
            pending.remove(index)
        }
    }

    private fun renderPage(index: Int) {
        if (closed) {
            pending.remove(index)
            return
        }
        val ratio = ratios.getOrElse(index) { 1.414f }.coerceAtLeast(0.1f)
        var widthPx = lastPageWidth.coerceIn(360, PDF_MAX_PAGE_WIDTH)
        var heightPx = max(1, (widthPx * ratio).roundToInt())
        if (heightPx > PDF_MAX_PAGE_HEIGHT) {
            heightPx = PDF_MAX_PAGE_HEIGHT
            widthPx = max(1, (heightPx / ratio).roundToInt())
        }
        val bitmap = try {
            Bitmap.createBitmap(widthPx, heightPx, Bitmap.Config.ARGB_8888)
        } catch (t: Throwable) {
            Log.w(PDF_TAG, "Could not allocate PDF page bitmap", t)
            pending.remove(index)
            return
        }
        bitmap.eraseColor(Color.WHITE)
        val rendered = try {
            val page = renderer.openPage(index)
            try {
                page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
            } finally {
                page.close()
            }
            true
        } catch (t: Throwable) {
            Log.w(PDF_TAG, "PDF page $index render failed", t)
            false
        }
        if (!rendered || closed) {
            bitmap.recycle()
            pending.remove(index)
            return
        }
        mainHandler.post {
            pending.remove(index)
            if (closed) {
                bitmap.recycle()
                return@post
            }
            cache.put(index, bitmap)
            pageViews.getOrNull(index)?.setImageBitmap(bitmap)
        }
    }

    /** Scroll to a page (and optional pixel offset within it). */
    fun scrollToPage(page: Int, offset: Int = 0) {
        scrollToPageInternal(page, offset, 0)
    }

    private fun scrollToPageInternal(page: Int, offset: Int, attempt: Int) {
        if (closed || pageViews.isEmpty()) return
        val targetPage = page.coerceIn(0, pageCount - 1)
        post {
            if (closed) return@post
            if (pageTops.isEmpty() || lastPageWidth <= 0) {
                if (attempt < 50) {
                    postDelayed({ scrollToPageInternal(targetPage, offset, attempt + 1) }, 16L)
                }
                return@post
            }
            val y = (pageTops[targetPage] + if (readerMode.paged) 0 else offset.coerceAtLeast(0))
                .coerceAtLeast(0)
            scrollTo(0, y)
            renderVisible()
            reportProgress()
        }
    }

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        if (readerMode.paged) return dispatchPagedTouch(ev)
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = ev.x
                downY = ev.y
                downTime = ev.eventTime
            }
            MotionEvent.ACTION_UP -> {
                val dx = ev.x - downX
                val dy = ev.y - downY
                if (dx * dx + dy * dy <= touchSlop * touchSlop && ev.eventTime - downTime <= 300L) {
                    onTap()
                }
            }
        }
        return super.dispatchTouchEvent(ev)
    }

    private fun dispatchPagedTouch(ev: MotionEvent): Boolean {
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = ev.x
                downY = ev.y
                downTime = ev.eventTime
                pagedMoved = false
                pagedClaimed = false
            }
            MotionEvent.ACTION_MOVE -> {
                if (pagedClaimed) return true
                val dx = ev.x - downX
                val dy = ev.y - downY
                if (dx * dx + dy * dy > touchSlop * touchSlop) pagedMoved = true
                val longPress = ev.eventTime - downTime >= ViewConfiguration.getLongPressTimeout()
                if (!longPress && abs(dx) > touchSlop && abs(dx) > abs(dy) * 1.25f) {
                    pagedClaimed = true
                    pagedForward = if (readerMode.rtl) dx > 0f else dx < 0f
                }
            }
            MotionEvent.ACTION_UP -> {
                val elapsed = ev.eventTime - downTime
                val longPress = elapsed >= ViewConfiguration.getLongPressTimeout()
                if (pagedClaimed) {
                    if (!longPress) onTurnPage(pagedForward)
                    pagedClaimed = false
                    return true
                }
                if (!pagedMoved && !longPress && elapsed <= 300L) {
                    val width = width.coerceAtLeast(1)
                    val fraction = ev.x / width
                    when {
                        fraction <= 0.25f -> onTurnPage(readerMode.rtl)
                        fraction >= 0.75f -> onTurnPage(!readerMode.rtl)
                        else -> onTap()
                    }
                }
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                pagedClaimed = false
                return true
            }
        }
        // Consume all paged-mode touches so the ScrollView never scrolls a page
        // halfway; page changes are driven only by gestures and the bottom bar.
        return true
    }

    override fun onDetachedFromWindow() {
        close()
        super.onDetachedFromWindow()
    }

    /** Release native PDF resources. Safe to call multiple times. */
    fun close() {
        if (closed) return
        closed = true
        pending.clear()
        // Queue cleanup behind any in-flight render on the same single thread
        // so the renderer is never closed while it is being used, without
        // blocking the UI thread when leaving the reader.
        val cleanup = Runnable {
            try {
                runCatching { renderer.close() }
            } finally {
                runCatching { pfd.close() }
            }
        }
        try {
            executor.execute(cleanup)
        } catch (_: RejectedExecutionException) {
            cleanup.run()
        }
        executor.shutdown()
    }
}
