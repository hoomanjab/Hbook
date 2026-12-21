package com.hooman.hbook

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.text.LineBreaker
import android.text.Layout
import android.text.StaticLayout
import android.text.TextDirectionHeuristic
import android.text.TextDirectionHeuristics
import android.text.TextPaint
import android.text.TextUtils
import androidx.core.text.TextDirectionHeuristicsCompat

/**
 * Renders the 1080 x 1080 shareable quote card with plain Canvas + StaticLayout calls.
 *
 * Visual reference: `.qc` in design-system/preview/app.css and quoteCard() in
 * design-system/preview/app.js. The card is editorial: a short accent rule and the HBOOK
 * wordmark sit in the top padding band, the quote is centred in the body region, and the
 * attribution stack (rule, book title, author) is anchored to the bottom padding.
 *
 * Persian/Arabic quotes mirror the whole card: the header rule moves to the right, the
 * wordmark to the left, and the footer stack hugs the right edge.
 */
object QuoteCardRenderer {

    data class Params(
        val text: String,
        val bookTitle: String,
        val author: String,
        val theme: ThemeTokens.PaperTheme
    )

    // Header metrics in design pixels on the 1080 canvas.
    private const val HEADER_RULE_WIDTH = 72f
    private const val HEADER_RULE_HEIGHT = 8f
    private const val HEADER_RULE_RADIUS = 4f
    private const val HEADER_TO_BODY_GAP = 64f
    private const val BRAND_SIZE = 21f
    private const val BRAND_TRACKING = 0.22f
    private const val BRAND_TEXT = "HBOOK"

    // Footer metrics.
    private const val FOOTER_RULE_WIDTH = 50f
    private const val FOOTER_RULE_HEIGHT = 6f
    private const val FOOTER_RULE_RADIUS = 3f
    private const val FOOTER_TITLE_SIZE = 30f
    private const val FOOTER_AUTHOR_SIZE = 21f
    private const val FOOTER_AUTHOR_TRACKING = 0.12f
    private const val GAP_TITLE_TO_AUTHOR = 12f
    private const val GAP_RULE_TO_TITLE = 18f
    private const val GAP_BODY_TO_FOOTER = 48f

    private const val ELLIPSIS = "\u2026"

    // Typefaces are created once; Typeface.create is not free.
    private val serifNormal: Typeface = Typeface.create("serif", Typeface.NORMAL)
    private val serifBold: Typeface = Typeface.create("serif", Typeface.BOLD)
    private val sansBold: Typeface = Typeface.create("sans-serif", Typeface.BOLD)

    /**
     * Renders [params] onto an opaque ARGB_8888 square of [size] pixels (1080 by default).
     */
    fun render(params: Params, size: Int = ThemeTokens.quoteSize): Bitmap {
        val side = size.coerceAtLeast(1)
        val bitmap = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val theme = params.theme
        canvas.drawColor(theme.bg)

        val pad = ThemeTokens.quotePadding.toFloat()
        val contentWidth = (side - 2f * pad).toInt().coerceAtLeast(1)
        val rtl = isRtl(params.text)
        val accentPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = theme.accent }

        drawHeader(canvas, theme, side, pad, rtl, accentPaint)

        // Footer layouts are built first because the body region ends above them.
        val titlePaint = textPaint(theme.fg, serifBold, FOOTER_TITLE_SIZE)
        val authorPaint = textPaint(theme.muted, sansBold, FOOTER_AUTHOR_SIZE, FOOTER_AUTHOR_TRACKING)
        val titleLayout = singleLineLayout(params.bookTitle.trim(), titlePaint, contentWidth)
        val authorLayout = singleLineLayout(params.author.trim().uppercase(), authorPaint, contentWidth)

        // Stack the footer bottom-up: author, 12px, title, 18px, rule.
        var cursor = side - pad
        var authorTop = 0f
        if (authorLayout != null) {
            authorTop = cursor - authorLayout.height
            cursor = authorTop - GAP_TITLE_TO_AUTHOR
        }
        var titleTop = 0f
        if (titleLayout != null) {
            titleTop = cursor - titleLayout.height
            cursor = titleTop - GAP_RULE_TO_TITLE
        }
        val footerRuleTop = cursor - FOOTER_RULE_HEIGHT
        val bodyTop = pad + HEADER_RULE_HEIGHT + HEADER_TO_BODY_GAP
        val bodyBottom = footerRuleTop - GAP_BODY_TO_FOOTER
        val bodyHeight = (bodyBottom - bodyTop).coerceAtLeast(0f)

        // Auto-fit the quote between the token bounds so it never collides with the footer.
        val quote = cappedQuote(params.text)
        val bodyPaint = textPaint(theme.fg, serifNormal, ThemeTokens.quoteMaxFontSize)
        val minFontSize = ThemeTokens.quoteMinFontSize.toInt()
        var fontSize = ThemeTokens.quoteMaxFontSize.toInt()
        var body = bodyLayout(quote, bodyPaint, contentWidth, fontSize.toFloat(), rtl)
        while (body.height > bodyHeight && fontSize > minFontSize) {
            fontSize--
            body = bodyLayout(quote, bodyPaint, contentWidth, fontSize.toFloat(), rtl)
        }

        // Centre the fitted block inside the body region.
        val bodyOffset = ((bodyHeight - body.height) / 2f).coerceAtLeast(0f)
        canvas.save()
        canvas.translate(pad, bodyTop + bodyOffset)
        body.draw(canvas)
        canvas.restore()

        val footerRuleLeft = if (rtl) side - pad - FOOTER_RULE_WIDTH else pad
        canvas.drawRoundRect(
            footerRuleLeft,
            footerRuleTop,
            footerRuleLeft + FOOTER_RULE_WIDTH,
            footerRuleTop + FOOTER_RULE_HEIGHT,
            FOOTER_RULE_RADIUS,
            FOOTER_RULE_RADIUS,
            accentPaint
        )
        if (titleLayout != null) {
            drawLineLayout(canvas, titleLayout, pad, titleTop, contentWidth.toFloat(), rtl)
        }
        if (authorLayout != null) {
            drawLineLayout(canvas, authorLayout, pad, authorTop, contentWidth.toFloat(), rtl)
        }
        return bitmap
    }

    /** First-strong direction detection used for both the card mirroring and the layouts. */
    fun isRtl(text: String): Boolean =
        text.isNotEmpty() && TextDirectionHeuristicsCompat.FIRSTSTRONG_RTL.isRtl(text, 0, text.length)

    private fun drawHeader(
        canvas: Canvas,
        theme: ThemeTokens.PaperTheme,
        side: Int,
        pad: Float,
        rtl: Boolean,
        accentPaint: Paint
    ) {
        val ruleLeft = if (rtl) side - pad - HEADER_RULE_WIDTH else pad
        canvas.drawRoundRect(
            ruleLeft,
            pad,
            ruleLeft + HEADER_RULE_WIDTH,
            pad + HEADER_RULE_HEIGHT,
            HEADER_RULE_RADIUS,
            HEADER_RULE_RADIUS,
            accentPaint
        )

        val brandPaint = textPaint(theme.muted, sansBold, BRAND_SIZE, BRAND_TRACKING)
        val metrics = brandPaint.fontMetrics
        val baseline = pad + HEADER_RULE_HEIGHT / 2f - (metrics.ascent + metrics.descent) / 2f
        val brandLeft = if (rtl) pad else side - pad - brandPaint.measureText(BRAND_TEXT)
        canvas.drawText(BRAND_TEXT, brandLeft, baseline, brandPaint)
    }

    /**
     * Draws a one-line footer layout against the card's reading edge. Each layout keeps its
     * own paragraph direction (Persian shaping, ellipsis side), while the line is nudged so
     * the footer mirrors the header when the card itself is RTL.
     */
    private fun drawLineLayout(
        canvas: Canvas,
        layout: StaticLayout,
        left: Float,
        top: Float,
        width: Float,
        rtl: Boolean
    ) {
        if (layout.lineCount == 0) return
        val x = if (rtl) left + width - layout.getLineRight(0) else left - layout.getLineLeft(0)
        canvas.save()
        canvas.translate(x, top)
        layout.draw(canvas)
        canvas.restore()
    }

    private fun textPaint(color: Int, typeface: Typeface, size: Float, tracking: Float = 0f): TextPaint =
        TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
            this.color = color
            this.typeface = typeface
            textSize = size
            letterSpacing = tracking
            isSubpixelText = true
        }

    private fun singleLineLayout(text: String, paint: TextPaint, width: Int): StaticLayout? {
        if (text.isBlank()) return null
        return StaticLayout.Builder.obtain(text, 0, text.length, paint, width)
            .setAlignment(Layout.Alignment.ALIGN_NORMAL)
            .setTextDirection(direction(isRtl(text)))
            .setIncludePad(false)
            .setMaxLines(1)
            .setEllipsize(TextUtils.TruncateAt.END)
            .build()
    }

    private fun bodyLayout(
        text: String,
        paint: TextPaint,
        width: Int,
        fontSize: Float,
        rtl: Boolean
    ): StaticLayout {
        paint.textSize = fontSize
        // Target fontSize * quoteLineHeight, but never tighten below the font's own spacing.
        val targetLineHeight = fontSize * ThemeTokens.quoteLineHeight
        val extraSpacing = (targetLineHeight - paint.fontSpacing).coerceAtLeast(0f)
        return StaticLayout.Builder.obtain(text, 0, text.length, paint, width)
            .setAlignment(Layout.Alignment.ALIGN_NORMAL)
            .setTextDirection(direction(rtl))
            .setLineSpacing(extraSpacing, 1f)
            .setIncludePad(false)
            .setBreakStrategy(LineBreaker.BREAK_STRATEGY_HIGH_QUALITY)
            .setHyphenationFrequency(Layout.HYPHENATION_FREQUENCY_NONE)
            .build()
    }

    private fun direction(rtl: Boolean): TextDirectionHeuristic =
        if (rtl) TextDirectionHeuristics.FIRSTSTRONG_RTL else TextDirectionHeuristics.FIRSTSTRONG_LTR

    /** Trims the passage and caps it at [ThemeTokens.quoteMaxChars], ellipsis included. */
    private fun cappedQuote(raw: String): String {
        val text = raw.trim()
        val max = ThemeTokens.quoteMaxChars
        if (text.length <= max) return text
        return text.take((max - 1).coerceAtLeast(0)).trimEnd() + ELLIPSIS
    }
}
