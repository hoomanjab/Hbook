//! Chapter data structure

/// Represents a single chapter/section in an EPUB book
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpubChapter {
    /// Manifest item ID
    pub id: String,
    /// Original href from manifest
    pub href: String,
    /// Chapter title (extracted from heading or generated)
    pub title: String,
    /// Full HTML content of the chapter
    pub html: String,
    /// Base URL for resolving relative resources (images, CSS, etc.)
    pub base_url: String,
}

impl EpubChapter {
    /// Get the chapter's HTML with a custom CSS injection point
    pub fn html_with_css(&self, css: &str) -> String {
        if self.html.contains("</head>") {
            self.html
                .replacen("</head>", &format!("{}</head>", css), 1)
        } else {
            format!("<html><head><meta charset='utf-8'>{}</head><body>{}</body></html>", css, self.html)
        }
    }

    /// Get the chapter's HTML with JavaScript bridge injection
    pub fn html_with_bridge(&self, bridge_script: &str) -> String {
        if self.html.contains("</body>") {
            self.html
                .replacen("</body>", &format!("{}</body>", bridge_script), 1)
        } else {
            self.html.replace("</html>", &format!("{}</html>", bridge_script))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_html_with_css() {
        let chapter = EpubChapter {
            id: "ch1".to_string(),
            href: "ch1.xhtml".to_string(),
            title: "Chapter 1".to_string(),
            html: "<html><head><title>Ch1</title></head><body><p>Content</p></body></html>".to_string(),
            base_url: "".to_string(),
        };

        let css = "<style>body { color: red; }</style>";
        let result = chapter.html_with_css(css);
        assert!(result.contains("<style>body { color: red; }</style></head>"));
    }

    #[test]
    fn test_html_with_css_no_head() {
        let chapter = EpubChapter {
            id: "ch1".to_string(),
            href: "ch1.xhtml".to_string(),
            title: "Chapter 1".to_string(),
            html: "<body><p>Content</p></body>".to_string(),
            base_url: "".to_string(),
        };

        let css = "<style>body { color: red; }</style>";
        let result = chapter.html_with_css(css);
        assert!(result.starts_with("<html><head><meta charset='utf-8'>"));
        assert!(result.contains("<style>body { color: red; }</style>"));
    }

    #[test]
    fn test_html_with_bridge() {
        let chapter = EpubChapter {
            id: "ch1".to_string(),
            href: "ch1.xhtml".to_string(),
            title: "Chapter 1".to_string(),
            html: "<html><body><p>Content</p></body></html>".to_string(),
            base_url: "".to_string(),
        };

        let bridge = "<script>console.log('bridge');</script>";
        let result = chapter.html_with_bridge(bridge);
        assert!(result.contains("<script>console.log('bridge');</script></body>"));
    }
}