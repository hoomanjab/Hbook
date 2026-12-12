package com.offlinereader.fast.data

import android.content.Context

enum class ReaderTheme(val label: String, val bgHex: String, val textHex: String) {
    LIGHT("روشن", "#FFFFFF", "#1A1A1A"),
    SEPIA("سپیا", "#F4ECD8", "#433422"),
    EYE_CARE("سبز ملایم", "#CCE8CF", "#1E3320"),
    DARK("تیره", "#1C1C1E", "#E0E0E0"),
    OLED("OLED مشکی", "#000000", "#D0D0D0")
}

data class ReaderSettings(
    val fontSizePx: Int = 18,
    val fontWeight: Int = 400,
    val lineHeight: Float = 1.75f,
    val letterSpacingPx: Float = 0f,
    val paragraphSpacingPx: Int = 14,
    val marginPx: Int = 20,
    val fontFamily: String = "serif",
    val customFontPath: String? = null,
    val theme: ReaderTheme = ReaderTheme.SEPIA,
    val textAlignCss: String = "justify",
    val isRtl: Boolean = true,
    val isPaginated: Boolean = false,
    val volumeKeyTurn: Boolean = true,
    val brightness: Float = -1f,
    val isGridView: Boolean = true
)

class ReaderPrefs(context: Context) {
    private val p = context.getSharedPreferences("fast_reader_prefs", Context.MODE_PRIVATE)

    fun load() = ReaderSettings(
        fontSizePx = p.getInt("font_size", 18),
        fontWeight = p.getInt("font_weight", 400),
        lineHeight = p.getFloat("line_height", 1.75f),
        letterSpacingPx = p.getFloat("letter_spacing", 0f),
        paragraphSpacingPx = p.getInt("para_spacing", 14),
        marginPx = p.getInt("margin_px", 20),
        fontFamily = p.getString("font_family", "serif") ?: "serif",
        customFontPath = p.getString("custom_font", null),
        theme = ReaderTheme.entries.getOrElse(p.getInt("theme", 1)) { ReaderTheme.SEPIA },
        textAlignCss = p.getString("align", "justify") ?: "justify",
        isRtl = p.getBoolean("rtl", true),
        isPaginated = p.getBoolean("paginated", false),
        volumeKeyTurn = p.getBoolean("vol_turn", true),
        brightness = p.getFloat("brightness", -1f),
        isGridView = p.getBoolean("grid", true)
    )

    fun save(s: ReaderSettings) {
        p.edit()
            .putInt("font_size", s.fontSizePx)
            .putInt("font_weight", s.fontWeight)
            .putFloat("line_height", s.lineHeight)
            .putFloat("letter_spacing", s.letterSpacingPx)
            .putInt("para_spacing", s.paragraphSpacingPx)
            .putInt("margin_px", s.marginPx)
            .putString("font_family", s.fontFamily)
            .putString("custom_font", s.customFontPath)
            .putInt("theme", s.theme.ordinal)
            .putString("align", s.textAlignCss)
            .putBoolean("rtl", s.isRtl)
            .putBoolean("paginated", s.isPaginated)
            .putBoolean("vol_turn", s.volumeKeyTurn)
            .putFloat("brightness", s.brightness)
            .putBoolean("grid", s.isGridView)
            .apply()
    }
}
