//! JNI bindings for Quote functionality

use hbook_quote::{QuoteConfig, QuoteLayout, QuoteTheme, RenderedQuote};
use jni::objects::{JClass, JString};
use jni::sys::{jfloat, jint, jstring};
use jni::JNIEnv;
use serde_json;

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
    let text_str = env.get_string(&text)
        .map_err(|e| hbook_quote::QuoteError::InvalidConfig(format!("Invalid text string: {}", e)))?
        .to_string_lossy()
        .to_string();

    let theme = match theme_ordinal {
        0 => QuoteTheme::Ivory,
        1 => QuoteTheme::White,
        2 => QuoteTheme::Night,
        3 => QuoteTheme::Moss,
        4 => QuoteTheme::Rose,
        5 => QuoteTheme::Petrol,
        _ => QuoteTheme::Ivory,
    };

    let mut config = theme.to_config();
    config.width = width as u32;
    config.height = height as u32;
    config.text_style.font_size = font_size as f32;
    config.line_height = line_height;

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
}