package com.hooman.hbook

import android.content.Context
import android.content.ContextWrapper
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.core.view.AccessibilityDelegateCompat
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat

/** Shared visual primitives for the Hbook UI. All colors and metrics come from ThemeTokens. */
internal object HbookType {
    val serif: Typeface = Typeface.create("serif", Typeface.NORMAL)
    val serifBold: Typeface = Typeface.create("serif", Typeface.BOLD)
    val sans: Typeface = Typeface.create("sans-serif", Typeface.NORMAL)
    val sansMedium: Typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    val sansBold: Typeface = Typeface.create("sans-serif", Typeface.BOLD)
}

internal fun Context.dp(value: Number): Int =
    (value.toFloat() * resources.displayMetrics.density + 0.5f).toInt()

internal fun Context.dpF(value: Number): Float =
    value.toFloat() * resources.displayMetrics.density

internal fun Int.withAlpha(fraction: Float): Int =
    Color.argb((Color.alpha(this) * fraction).toInt().coerceIn(0, 255), Color.red(this), Color.green(this), Color.blue(this))

internal fun Context.roundedBg(
    fill: Int,
    radiusDp: Number,
    strokeColor: Int? = null,
    strokeDp: Number = 0,
    topOnly: Boolean = false,
): GradientDrawable {
    val radius = dpF(radiusDp)
    return GradientDrawable().apply {
        shape = GradientDrawable.RECTANGLE
        setColor(fill)
        if (topOnly) {
            cornerRadii = floatArrayOf(radius, radius, radius, radius, 0f, 0f, 0f, 0f)
        } else {
            cornerRadius = radius
        }
        if (strokeColor != null && strokeDp.toFloat() > 0f) {
            setStroke(dp(strokeDp), strokeColor)
        }
    }
}

internal fun Context.ripple(color: Int, radiusDp: Number? = null): RippleDrawable {
    val mask = radiusDp?.let {
        GradientDrawable().apply {
            setColor(Color.WHITE)
            cornerRadius = dpF(it)
        }
    }
    return RippleDrawable(ColorStateList.valueOf(color), null, mask)
}

internal fun Context.hbText(
    text: CharSequence,
    sizeSp: Float,
    color: Int,
    typeface: Typeface = HbookType.sans,
    letterSpacingEm: Float = 0f,
    lineSpacingMult: Float = 1f,
): TextView = TextView(this).apply {
    this.text = text
    setTextSize(TypedValue.COMPLEX_UNIT_SP, sizeSp)
    setTextColor(color)
    this.typeface = typeface
    if (letterSpacingEm != 0f) letterSpacing = letterSpacingEm
    if (lineSpacingMult != 1f) setLineSpacing(0f, lineSpacingMult)
    includeFontPadding = false
    setTextIsSelectable(false)
}

internal fun Context.hbIcon(res: Int, sizeDp: Int, tint: Int): ImageView = ImageView(this).apply {
    setImageResource(res)
    imageTintList = ColorStateList.valueOf(tint)
    scaleType = ImageView.ScaleType.FIT_CENTER
    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    layoutParams = LinearLayout.LayoutParams(dp(sizeDp), dp(sizeDp))
}

/** Records the triggering view so bottom sheets can restore focus when they close. */
internal fun View.bindHbookClick(action: () -> Unit) {
    setOnClickListener { v ->
        var ctx: Context? = v.context
        while (ctx != null) {
            if (ctx is MainActivity) {
                ctx.recordTrigger(v)
                break
            }
            ctx = (ctx as? ContextWrapper)?.baseContext
        }
        action()
    }
}

internal fun View.markAsButton(label: CharSequence? = null) {
    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
    if (label != null) contentDescription = label
    ViewCompat.setAccessibilityDelegate(this, object : AccessibilityDelegateCompat() {
        override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfoCompat) {
            super.onInitializeAccessibilityNodeInfo(host, info)
            info.className = "android.widget.Button"
        }
    })
}

/** Hides descendants from accessibility so a clickable container is announced as one control. */
internal fun View.hideFromAccessibility() {
    if (this is ViewGroup) {
        for (i in 0 until childCount) {
            val child = getChildAt(i)
            child.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            child.hideFromAccessibility()
        }
    }
}

internal fun Context.hbIconButton(
    res: Int,
    label: String,
    color: Int,
    pressed: Int,
    onClick: () -> Unit,
): ImageButton = ImageButton(this).apply {
    setImageResource(res)
    imageTintList = ColorStateList.valueOf(color)
    contentDescription = label
    scaleType = ImageView.ScaleType.FIT_CENTER
    setBackgroundColor(Color.TRANSPARENT)
    stateListAnimator = null
    setPadding(dp(12), dp(12), dp(12), dp(12))
    foreground = ripple(pressed, ThemeTokens.radiusSm)
    layoutParams = LinearLayout.LayoutParams(dp(ThemeTokens.layoutTouch), dp(ThemeTokens.layoutTouch))
    bindHbookClick { onClick() }
}

/**
 * Solid accent action with an optional leading icon and an inline loading spinner.
 * Built from plain views so no stock Material button styling leaks into the design.
 */
internal class HbPrimaryButton(context: Context) : LinearLayout(context) {
    private val iconView: ImageView = ImageView(context).apply {
        scaleType = ImageView.ScaleType.FIT_CENTER
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        layoutParams = LinearLayout.LayoutParams(context.dp(20), context.dp(20))
    }
    private val spinner: ProgressBar = ProgressBar(
        context, null, android.R.attr.progressBarStyleSmall
    ).apply {
        isIndeterminate = true
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        layoutParams = LinearLayout.LayoutParams(context.dp(16), context.dp(16))
    }
    private val labelView: TextView = context.hbText("", 14f, Color.WHITE, HbookType.sansBold, 0.01f)

    init {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER
        minimumHeight = context.dp(52)
        setPadding(context.dp(20), context.dp(12), context.dp(20), context.dp(12))
        isClickable = true
        isFocusable = true
        stateListAnimator = null
        descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
        labelView.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        labelView.maxLines = 1
        labelView.ellipsize = android.text.TextUtils.TruncateAt.END
        addView(spinner)
        addView(iconView)
        addView(labelView)
        markAsButton()
    }

    fun configure(
        theme: ThemeTokens.PaperTheme,
        label: String,
        iconRes: Int? = null,
        loading: Boolean = false,
    ) {
        background = context.roundedBg(theme.accent, ThemeTokens.radiusMd)
        foreground = context.ripple(theme.onAccent.withAlpha(0.22f), ThemeTokens.radiusMd)
        labelView.text = label
        labelView.setTextColor(theme.onAccent)
        contentDescription = label
        (labelView.layoutParams as LinearLayout.LayoutParams).marginStart =
            if (loading || iconRes != null) context.dp(8) else 0
        iconView.imageTintList = ColorStateList.valueOf(theme.onAccent)
        spinner.indeterminateTintList = ColorStateList.valueOf(theme.onAccent)
        if (loading) {
            spinner.visibility = View.VISIBLE
            iconView.visibility = View.GONE
            isEnabled = false
        } else {
            spinner.visibility = View.GONE
            isEnabled = true
            if (iconRes != null) {
                iconView.setImageResource(iconRes)
                iconView.visibility = View.VISIBLE
            } else {
                iconView.visibility = View.GONE
            }
        }
    }

    fun setLabelColor(color: Int) {
        labelView.setTextColor(color)
    }
}

/** FrameLayout that matches its measured height to its width (used for the 1:1 quote preview). */
internal class SquareFrameLayout(context: Context) : FrameLayout(context) {
    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val width = View.MeasureSpec.getSize(widthMeasureSpec)
        super.onMeasure(
            widthMeasureSpec,
            View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY)
        )
    }
}

/** Secondary text-style button used for Cancel and subtle inline actions. */
internal fun Context.hbTextButton(
    label: String,
    theme: ThemeTokens.PaperTheme,
    color: Int = theme.accent,
    onClick: () -> Unit,
): TextView = hbText(label, 14f, color, HbookType.sansBold, 0.01f).apply {
    gravity = Gravity.CENTER
    minimumHeight = dp(ThemeTokens.layoutTouch)
    setPadding(dp(12), 0, dp(12), 0)
    isClickable = true
    isFocusable = true
    background = ripple(theme.tint, ThemeTokens.radiusSm)
    markAsButton(label)
    bindHbookClick { onClick() }
}
