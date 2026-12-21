//! # hbook-quote
//!
//! Text layout and quote card generation for Hbook.
//!
//! This crate provides text wrapping, measurement, and layout logic for
//! creating quote card images. The actual PNG rendering is done on the
//! platform side (Android Canvas, or desktop with image crate).
//!
//! # Safety
//!
//! This crate is `#![forbid(unsafe_code)]`.
//!
//! # Example
//!
//! ```rust
//! use hbook_quote::{QuoteLayout, QuoteConfig, TextStyle};
//!
//! fn main() {
//!     let config = QuoteConfig {
//!         width: 1080,
//!         height: 1080,
//!         padding: 115.0,
//!         line_height: 66.0,
//!         max_lines: 12,
//!         max_chars_per_line: 45,
//!         text_style: TextStyle {
//!             font_size: 48.0,
//!             font_family: "serif".to_string(),
//!             color: 0xFF302D28, // ARGB
//!             bold: false,
//!             italic: false,
//!         },
//!         background_color: 0xFFF6F1E5,
//!     };
//!
//!     let mut layout = QuoteLayout::new(config);
//!     let lines = layout.wrap_text("Your quote text goes here. It can be quite long and will be wrapped automatically.");
//!
//!     for line in lines {
//!         println!("{:?}", line);
//!     }
//! }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::fmt;
use textwrap::wrap;
use thiserror::Error;

/// Errors that can occur during quote layout
#[derive(Debug, Error)]
pub enum QuoteError {
    /// The input text was empty or whitespace only.
    #[error("Text is empty")]
    EmptyText,

    /// The text exceeded the configured maximum character and line limits.
    #[error("Text too long for card: {0} chars, max {1}")]
    TextTooLong(usize, usize),

    /// The quote configuration was invalid or an operation could not be completed.
    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),
}

/// Result type for quote operations
pub type Result<T> = std::result::Result<T, QuoteError>;

/// Minimum accepted card dimension in pixels.
pub const MIN_QUOTE_DIMENSION: u32 = 64;
/// Maximum accepted card dimension in pixels.
pub const MAX_QUOTE_DIMENSION: u32 = 8192;
/// Minimum accepted font size in pixels.
pub const MIN_QUOTE_FONT_SIZE: f32 = 8.0;
/// Maximum accepted font size in pixels.
pub const MAX_QUOTE_FONT_SIZE: f32 = 512.0;
/// Maximum accepted line height in pixels.
pub const MAX_QUOTE_LINE_HEIGHT: f32 = 1024.0;
/// Maximum characters accepted in a single quote request.
pub const MAX_QUOTE_TEXT_CHARS: usize = 20_000;

/// Validate quote layout configuration bounds before laying out text.
pub fn validate_config(config: &QuoteConfig) -> Result<()> {
    if !(MIN_QUOTE_DIMENSION..=MAX_QUOTE_DIMENSION).contains(&config.width) {
        return Err(QuoteError::InvalidConfig(format!(
            "width {} outside {}..={}",
            config.width, MIN_QUOTE_DIMENSION, MAX_QUOTE_DIMENSION
        )));
    }
    if !(MIN_QUOTE_DIMENSION..=MAX_QUOTE_DIMENSION).contains(&config.height) {
        return Err(QuoteError::InvalidConfig(format!(
            "height {} outside {}..={}",
            config.height, MIN_QUOTE_DIMENSION, MAX_QUOTE_DIMENSION
        )));
    }
    if !config.padding.is_finite() || config.padding < 0.0 {
        return Err(QuoteError::InvalidConfig(
            "padding must be a finite non-negative number".to_string(),
        ));
    }
    let width = config.width as f32;
    let height = config.height as f32;
    if config.padding * 2.0 >= width || config.padding * 2.0 >= height {
        return Err(QuoteError::InvalidConfig(
            "padding leaves no room for text".to_string(),
        ));
    }
    let font_size = config.text_style.font_size;
    if !font_size.is_finite() || !(MIN_QUOTE_FONT_SIZE..=MAX_QUOTE_FONT_SIZE).contains(&font_size) {
        return Err(QuoteError::InvalidConfig(format!(
            "font_size {font_size} outside {MIN_QUOTE_FONT_SIZE}..={MAX_QUOTE_FONT_SIZE}"
        )));
    }
    if !config.line_height.is_finite()
        || config.line_height <= 0.0
        || config.line_height > MAX_QUOTE_LINE_HEIGHT
    {
        return Err(QuoteError::InvalidConfig(format!(
            "line_height {} outside (0, {MAX_QUOTE_LINE_HEIGHT}]",
            config.line_height
        )));
    }
    if config.max_lines == 0 || config.max_lines > 200 {
        return Err(QuoteError::InvalidConfig(format!(
            "max_lines {} outside 1..=200",
            config.max_lines
        )));
    }
    if config.max_chars_per_line == 0 || config.max_chars_per_line > 500 {
        return Err(QuoteError::InvalidConfig(format!(
            "max_chars_per_line {} outside 1..=500",
            config.max_chars_per_line
        )));
    }
    Ok(())
}

/// Text style for quote rendering
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    /// Font size in pixels
    pub font_size: f32,
    /// Font family name
    pub font_family: String,
    /// Text color as ARGB u32
    pub color: u32,
    /// Whether text is bold
    pub bold: bool,
    /// Whether text is italic
    pub italic: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_size: 48.0,
            font_family: "serif".to_string(),
            color: 0xFF302D28,
            bold: false,
            italic: false,
        }
    }
}

/// Configuration for quote card layout
#[derive(Debug, Clone, PartialEq)]
pub struct QuoteConfig {
    /// Card width in pixels
    pub width: u32,
    /// Card height in pixels
    pub height: u32,
    /// Horizontal padding from edges
    pub padding: f32,
    /// Line height in pixels
    pub line_height: f32,
    /// Maximum number of lines
    pub max_lines: usize,
    /// Text style
    pub text_style: TextStyle,
    /// Background color as ARGB u32
    pub background_color: u32,
    /// Maximum characters per line (approximate)
    pub max_chars_per_line: usize,
}

impl Default for QuoteConfig {
    fn default() -> Self {
        Self {
            width: 1080,
            height: 1080,
            padding: 115.0,
            line_height: 66.0,
            max_lines: 12,
            text_style: TextStyle::default(),
            background_color: 0xFFF6F1E5,
            max_chars_per_line: 45,
        }
    }
}

/// Calculated layout for a quote card
#[derive(Debug, Clone, PartialEq)]
pub struct QuoteLayout {
    config: QuoteConfig,
    /// Wrapped text lines
    pub lines: Vec<String>,
    /// Total text block height
    pub text_block_height: f32,
    /// Y position of first line (centered vertically)
    pub start_y: f32,
    /// Whether text was truncated
    pub truncated: bool,
}

impl QuoteLayout {
    /// Create a new quote layout calculator
    pub fn new(config: QuoteConfig) -> Self {
        Self {
            config,
            lines: Vec::new(),
            text_block_height: 0.0,
            start_y: 0.0,
            truncated: false,
        }
    }

    /// Wrap text into lines that fit the card
    pub fn wrap_text(&mut self, text: &str) -> Result<&Vec<String>> {
        validate_config(&self.config)?;
        if text.trim().is_empty() {
            return Err(QuoteError::EmptyText);
        }
        let char_count = text.chars().count();
        if char_count > MAX_QUOTE_TEXT_CHARS {
            return Err(QuoteError::TextTooLong(char_count, MAX_QUOTE_TEXT_CHARS));
        }

        // Estimate max characters based on config
        let max_chars = self.config.max_chars_per_line;

        // Normalize each explicit line and wrap it independently
        let mut lines = Self::wrapped_lines(text, max_chars);

        self.truncated = false;
        if lines.len() > self.config.max_lines {
            lines.truncate(self.config.max_lines);
            self.truncated = true;
        }

        self.lines = lines;
        self.calculate_layout();

        Ok(&self.lines)
    }

    /// Calculate vertical positioning
    fn calculate_layout(&mut self) {
        self.text_block_height = self.lines.len() as f32 * self.config.line_height;
        self.start_y = (self.config.height as f32 - self.text_block_height) / 2.0;
    }

    /// Get the Y position for a specific line index
    pub fn line_y(&self, line_index: usize) -> f32 {
        self.start_y + line_index as f32 * self.config.line_height
    }

    /// Get the X position for text (left padding)
    pub fn text_x(&self) -> f32 {
        self.config.padding
    }

    /// Get max text width
    pub fn max_text_width(&self) -> f32 {
        self.config.width as f32 - 2.0 * self.config.padding
    }

    /// Clean and normalize input text
    fn clean_text(text: &str) -> String {
        // Replace various whitespace with single space
        let mut result = String::with_capacity(text.len());
        let mut last_was_space = false;

        for ch in text.chars() {
            if ch.is_whitespace() {
                if !last_was_space {
                    result.push(' ');
                    last_was_space = true;
                }
            } else {
                result.push(ch);
                last_was_space = false;
            }
        }

        result.trim().to_string()
    }

    /// Normalize each explicit line and wrap it to the maximum character width
    fn wrapped_lines(text: &str, max_chars: usize) -> Vec<String> {
        text.lines()
            .map(Self::clean_text)
            .filter(|line| !line.is_empty())
            .flat_map(|line| {
                wrap(line.as_str(), max_chars)
                    .into_iter()
                    .map(|s| s.to_string())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Estimate text dimensions for a given string (approximate)
    /// This is a rough estimation - actual measurement should be done on platform
    pub fn estimate_text_width(&self, text: &str) -> f32 {
        // Rough estimation: average character width ~ 0.6 * font_size
        let avg_char_width = self.config.text_style.font_size * 0.6;
        text.chars().count() as f32 * avg_char_width
    }

    /// Check if text would fit without truncation
    pub fn would_fit(&self, text: &str) -> bool {
        if validate_config(&self.config).is_err() {
            return false;
        }
        let wrapped = Self::wrapped_lines(text, self.config.max_chars_per_line);
        wrapped.len() <= self.config.max_lines
    }
}

use serde::Serialize;

/// Rendered quote card data (platform-agnostic)
#[derive(Debug, Clone, Serialize)]
pub struct RenderedQuote {
    /// Card width
    pub width: u32,
    /// Card height
    pub height: u32,
    /// Background color (ARGB)
    pub background_color: u32,
    /// Text lines with positions
    pub lines: Vec<RenderedLine>,
}

/// A single line of rendered text
#[derive(Debug, Clone, Serialize)]
pub struct RenderedLine {
    /// Line text content
    pub text: String,
    /// X position in pixels
    pub x: f32,
    /// Y position in pixels
    pub y: f32,
    /// Text color as ARGB u32
    pub color: u32,
    /// Font size in pixels
    pub font_size: f32,
    /// Font family name
    pub font_family: String,
    /// Whether the line is bold
    pub bold: bool,
    /// Whether the line is italic
    pub italic: bool,
}

impl QuoteLayout {
    /// Convert layout to platform-agnostic render data
    pub fn to_render_data(&self) -> RenderedQuote {
        let lines = self
            .lines
            .iter()
            .enumerate()
            .map(|(i, text)| RenderedLine {
                text: text.clone(),
                x: self.text_x(),
                y: self.line_y(i),
                color: self.config.text_style.color,
                font_size: self.config.text_style.font_size,
                font_family: self.config.text_style.font_family.clone(),
                bold: self.config.text_style.bold,
                italic: self.config.text_style.italic,
            })
            .collect();

        RenderedQuote {
            width: self.config.width,
            height: self.config.height,
            background_color: self.config.background_color,
            lines,
        }
    }
}

/// Theme colors for quote cards (matching Kotlin PaperTheme)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteTheme {
    /// Warm ivory paper theme
    Ivory,
    /// Clean white theme
    White,
    /// Dark night reading theme
    Night,
    /// Muted green moss theme
    Moss,
    /// Soft rose theme
    Rose,
    /// Deep petrol blue theme
    Petrol,
}

impl QuoteTheme {
    /// Get theme colors as ARGB u32
    pub fn colors(self) -> (u32, u32, u32, u32) {
        // Returns (bg, fg, muted, accent)
        match self {
            QuoteTheme::Ivory => (0xFFF6F1E5, 0xFF302D28, 0xFF8B8172, 0xFF9B6A48),
            QuoteTheme::White => (0xFFFFFFFF, 0xFF252525, 0xFF777777, 0xFF536B78),
            QuoteTheme::Night => (0xFF191B1D, 0xFFE4E0D8, 0xFFA5A29A, 0xFFC49A6C),
            QuoteTheme::Moss => (0xFFE8EBDD, 0xFF30382D, 0xFF77806D, 0xFF647A54),
            QuoteTheme::Rose => (0xFFF2E5E4, 0xFF392F31, 0xFF8B7476, 0xFFA15F68),
            QuoteTheme::Petrol => (0xFFE2ECEB, 0xFF263A3A, 0xFF718684, 0xFF477B78),
        }
    }

    /// Create QuoteConfig from theme
    pub fn to_config(self) -> QuoteConfig {
        let (bg, fg, _muted, _accent) = self.colors();
        QuoteConfig {
            background_color: bg,
            text_style: TextStyle {
                color: fg,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

impl fmt::Display for QuoteTheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QuoteTheme::Ivory => write!(f, "Ivory"),
            QuoteTheme::White => write!(f, "White"),
            QuoteTheme::Night => write!(f, "Night"),
            QuoteTheme::Moss => write!(f, "Moss"),
            QuoteTheme::Rose => write!(f, "Rose"),
            QuoteTheme::Petrol => write!(f, "Petrol"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wrap_short_text() {
        let mut layout = QuoteLayout::new(QuoteConfig::default());
        let lines = layout.wrap_text("Short quote").unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0], "Short quote");
    }

    #[test]
    fn test_wrap_long_text() {
        let mut layout = QuoteLayout::new(QuoteConfig {
            max_chars_per_line: 20,
            max_lines: 5,
            ..Default::default()
        });
        let lines = layout.wrap_text("This is a longer quote that should wrap across multiple lines").unwrap();
        assert!(lines.len() > 1);
        assert!(lines.len() <= 5);
    }

    #[test]
    fn test_wrap_truncation() {
        let mut layout = QuoteLayout::new(QuoteConfig {
            max_chars_per_line: 10,
            max_lines: 2,
            ..Default::default()
        });
        let lines = layout.wrap_text("This is a very long quote that will definitely be truncated because it has too many words").unwrap();
        assert_eq!(lines.len(), 2);
        assert!(layout.truncated);
    }

    #[test]
    fn test_empty_text_error() {
        let mut layout = QuoteLayout::new(QuoteConfig::default());
        let result = layout.wrap_text("");
        assert!(matches!(result, Err(QuoteError::EmptyText)));

        let result = layout.wrap_text("   ");
        assert!(matches!(result, Err(QuoteError::EmptyText)));
    }

    #[test] 
    fn test_clean_text() {
        assert_eq!(QuoteLayout::clean_text("  Hello   World  "), "Hello World");
        assert_eq!(QuoteLayout::clean_text("Line1\n\nLine2\t\tLine3"), "Line1 Line2 Line3");
        assert_eq!(QuoteLayout::clean_text("  \n\t  "), "");
    }

    #[test]
    fn test_theme_colors() {
        let (bg, fg, muted, accent) = QuoteTheme::Ivory.colors();
        assert_eq!(bg, 0xFFF6F1E5);
        assert_eq!(fg, 0xFF302D28);
        assert_eq!(muted, 0xFF8B8172);
        assert_eq!(accent, 0xFF9B6A48);
    }

    #[test]
    fn test_theme_to_config() {
        let config = QuoteTheme::Night.to_config();
        assert_eq!(config.background_color, 0xFF191B1D);
        assert_eq!(config.text_style.color, 0xFFE4E0D8);
    }

    #[test]
    fn test_layout_positions() {
        let mut layout = QuoteLayout::new(QuoteConfig {
            height: 1000,
            line_height: 50.0,
            padding: 100.0,
            ..Default::default()
        });
        layout.wrap_text("Line 1\nLine 2\nLine 3").unwrap();

        assert_eq!(layout.text_x(), 100.0);
        assert_eq!(layout.line_y(0), 425.0); // (1000 - 150) / 2 = 425
        assert_eq!(layout.line_y(1), 475.0);
        assert_eq!(layout.line_y(2), 525.0);
    }

    #[test]
    fn test_to_render_data() {
        let mut layout = QuoteLayout::new(QuoteConfig::default());
        layout.wrap_text("Test quote").unwrap();

        let render = layout.to_render_data();
        assert_eq!(render.width, 1080);
        assert_eq!(render.height, 1080);
        assert_eq!(render.lines.len(), 1);
        assert_eq!(render.lines[0].text, "Test quote");
    }

    #[test]
    fn test_validate_rejects_out_of_bounds_config() {
        validate_config(&QuoteConfig::default()).unwrap();

        let invalid = [
            QuoteConfig { width: 0, ..Default::default() },
            QuoteConfig { width: MAX_QUOTE_DIMENSION + 1, ..Default::default() },
            QuoteConfig { height: MAX_QUOTE_DIMENSION + 1, ..Default::default() },
            QuoteConfig { padding: 600.0, ..Default::default() },
            QuoteConfig {
                text_style: TextStyle { font_size: f32::NAN, ..Default::default() },
                ..Default::default()
            },
            QuoteConfig { line_height: 0.0, ..Default::default() },
            QuoteConfig { max_lines: 0, ..Default::default() },
            QuoteConfig { max_chars_per_line: 0, ..Default::default() },
        ];
        for config in invalid {
            assert!(matches!(validate_config(&config), Err(QuoteError::InvalidConfig(_))));
        }
    }

    #[test]
    fn test_wrap_text_rejects_oversized_input() {
        let mut layout = QuoteLayout::new(QuoteConfig::default());
        let huge = "a".repeat(MAX_QUOTE_TEXT_CHARS + 1);
        assert!(matches!(layout.wrap_text(&huge), Err(QuoteError::TextTooLong(_, _))));
    }

    #[test]
    fn test_wrap_text_rejects_invalid_config() {
        let mut layout = QuoteLayout::new(QuoteConfig {
            width: 0,
            ..Default::default()
        });
        assert!(matches!(layout.wrap_text("hello"), Err(QuoteError::InvalidConfig(_))));
    }

    #[test]
    fn test_would_fit() {
        let layout = QuoteLayout::new(QuoteConfig {
            max_chars_per_line: 20,
            max_lines: 3,
            ..Default::default()
        });

        assert!(layout.would_fit("Short"));
        assert!(layout.would_fit("This fits in three lines"));
        assert!(!layout.would_fit("This is a very long text that definitely won't fit in three lines at all"));
    }
}