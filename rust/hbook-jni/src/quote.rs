//! JNI bindings for Quote functionality

use hbook_quote::{validate_config, QuoteConfig, QuoteLayout, QuoteTheme};
use jni::objects::JString;
use jni::sys::{jfloat, jint, jstring};
use jni::JNIEnv;

/// Convert JNI quote arguments into a validated [`QuoteConfig`].
///
/// Returns an error instead of wrapping negative or oversized values so a
/// malformed call cannot request an unbounded layout or cache-backed bitmap.
pub fn quote_config(
    theme_ordinal: jint,
    width: jint,
    height: jint,
    font_size: jint,
    line_height: jfloat,
) -> Result<QuoteConfig, hbook_quote::QuoteError> {
    let theme = match theme_ordinal {
        0 => QuoteTheme::Ivory,
        1 => QuoteTheme::White,
        2 => QuoteTheme::Night,
        3 => QuoteTheme::Moss,
        4 => QuoteTheme::Rose,
        5 => QuoteTheme::Petrol,
        _ => QuoteTheme::Ivory,
    };

    let width = u32::try_from(width).map_err(|_| {
        hbook_quote::QuoteError::InvalidConfig(format!("width must be non-negative: {width}"))
    })?;
    let height = u32::try_from(height).map_err(|_| {
        hbook_quote::QuoteError::InvalidConfig(format!("height must be non-negative: {height}"))
    })?;
    let font_size = font_size as f32;
    if !font_size.is_finite() {
        return Err(hbook_quote::QuoteError::InvalidConfig(
            "font_size must be finite".to_string(),
        ));
    }

    let mut config = theme.to_config();
    config.width = width;
    config.height = height;
    config.text_style.font_size = font_size;
    config.line_height = line_height;
    validate_config(&config)?;
    Ok(config)
}

/// Create quote layout and return JSON
pub fn create_quote_layout(
    env: &mut JNIEnv,
    text: JString,
    theme_ordinal: jint,
    width: jint,
    height: jint,
    font_size: jint,
    line_height: jfloat,
) -> Result<jstring, hbook_quote::QuoteError> {
    let text_str = env
        .get_string(&text)
        .map_err(|e| hbook_quote::QuoteError::InvalidConfig(format!("Invalid text string: {}", e)))?
        .to_string_lossy()
        .to_string();

    let config = quote_config(theme_ordinal, width, height, font_size, line_height)?;

    let mut layout = QuoteLayout::new(config);
    layout.wrap_text(&text_str)?;

    let render = layout.to_render_data();
    let json = serde_json::to_string(&render)
        .map_err(|_| hbook_quote::QuoteError::InvalidConfig("JSON serialization failed".to_string()))?;

    let jstring = env.new_string(json)
        .map_err(|e| hbook_quote::QuoteError::InvalidConfig(format!("Failed to create Java string: {}", e)))?;

    Ok(jstring.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hbook_quote::{MAX_QUOTE_DIMENSION, MIN_QUOTE_DIMENSION};

    #[test]
    fn test_quote_config_accepts_defaults() {
        let config = quote_config(0, 1080, 1080, 48, 66.0).unwrap();
        assert_eq!(config.width, 1080);
        assert_eq!(config.height, 1080);
        assert_eq!(config.text_style.font_size, 48.0);
        assert_eq!(config.line_height, 66.0);
    }

    #[test]
    fn test_quote_config_rejects_bad_bounds() {
        assert!(quote_config(0, -1, 1080, 48, 66.0).is_err());
        assert!(quote_config(0, 1080, 0, 48, 66.0).is_err());
        assert!(quote_config(0, (MAX_QUOTE_DIMENSION as i32) + 1, 1080, 48, 66.0).is_err());
        assert!(quote_config(0, (MIN_QUOTE_DIMENSION as i32) - 1, 1080, 48, 66.0).is_err());
        assert!(quote_config(0, 1080, 1080, 0, 66.0).is_err());
        assert!(quote_config(0, 1080, 1080, 48, f32::NAN).is_err());
        assert!(quote_config(0, 1080, 1080, 48, 0.0).is_err());
    }
}
