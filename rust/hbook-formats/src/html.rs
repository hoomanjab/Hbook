//! Small HTML, encoding and byte-scanning helpers shared by the parsers.

/// Escape text for inclusion in HTML element content or a double-quoted attribute.
pub(crate) fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Look up a named HTML entity (without the leading `&` and trailing `;`).
pub(crate) fn named_entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{00A0}'),
        "mdash" => Some('\u{2014}'),
        "ndash" => Some('\u{2013}'),
        "hellip" => Some('\u{2026}'),
        "lsquo" => Some('\u{2018}'),
        "rsquo" => Some('\u{2019}'),
        "ldquo" => Some('\u{201C}'),
        "rdquo" => Some('\u{201D}'),
        "laquo" => Some('\u{00AB}'),
        "raquo" => Some('\u{00BB}'),
        "copy" => Some('\u{00A9}'),
        "reg" => Some('\u{00AE}'),
        "trade" => Some('\u{2122}'),
        "bull" => Some('\u{2022}'),
        "middot" => Some('\u{00B7}'),
        "times" => Some('\u{00D7}'),
        "divide" => Some('\u{00F7}'),
        "deg" => Some('\u{00B0}'),
        "plusmn" => Some('\u{00B1}'),
        "frac12" => Some('\u{00BD}'),
        "frac14" => Some('\u{00BC}'),
        "frac34" => Some('\u{00BE}'),
        "sup2" => Some('\u{00B2}'),
        "sup3" => Some('\u{00B3}'),
        "shy" => Some('\u{00AD}'),
        "zwnj" => Some('\u{200C}'),
        "zwj" => Some('\u{200D}'),
        _ => None,
    }
}

/// Decode decimal or hexadecimal numeric entities (`&#123;` / `&#x1F600;`).
fn numeric_entity(body: &str) -> Option<char> {
    let digits = body.strip_prefix('#')?;
    let value = if let Some(hex) = digits.strip_prefix('x').or_else(|| digits.strip_prefix('X')) {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        digits.parse::<u32>().ok()?
    };
    char::from_u32(value)
}

/// Decode numeric and common named HTML entities in `text`.
pub(crate) fn unescape_html(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let mut decoded = false;
        if let Some(semi) = after.find(';') {
            if semi <= 32 {
                let body = &after[..semi];
                let replacement = if body.starts_with('#') {
                    numeric_entity(body)
                } else {
                    named_entity(body)
                };
                if let Some(ch) = replacement {
                    out.push(ch);
                    rest = &after[semi + 1..];
                    decoded = true;
                }
            }
        }
        if !decoded {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Collapse runs of whitespace into single spaces and trim the result.
pub(crate) fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Case-insensitive ASCII byte search starting at `from`.
pub(crate) fn find_ci(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return Some(from.min(haystack.len()));
    }
    if from > haystack.len() || needle.len() > haystack.len() {
        return None;
    }
    let last_start = haystack.len() - needle.len();
    let mut i = from;
    while i <= last_start {
        if haystack[i..i + needle.len()].eq_ignore_ascii_case(needle) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Find the `>` terminating a tag starting at `start` (respecting quotes).
fn find_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start.saturating_add(1);
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Extract the lowercased tag name from the bytes of a tag starting with `<`.
fn tag_name_lower(bytes: &[u8]) -> String {
    let mut i = 1;
    if bytes.get(i) == Some(&b'/') {
        i += 1;
    }
    while bytes.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
        i += 1;
    }
    let start = i;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphanumeric() || b == b':' || b == b'-' {
            i += 1;
        } else {
            break;
        }
    }
    String::from_utf8_lossy(&bytes[start..i]).to_ascii_lowercase()
}

/// Tags that should contribute a separating space when stripped.
fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "br" | "p"
            | "div"
            | "hr"
            | "li"
            | "tr"
            | "td"
            | "th"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "title"
            | "section"
            | "article"
            | "blockquote"
            | "pre"
            | "table"
            | "ul"
            | "ol"
            | "body"
            | "head"
            | "html"
    )
}

/// Strip all markup from an HTML fragment, decode entities and collapse
/// whitespace. Script and style contents are dropped.
pub(crate) fn strip_tags(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0;
    let mut text_start = 0;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // Comment or declaration.
        if bytes.get(i + 1..i + 4) == Some(b"!--") {
            let end = find_ci(bytes, b"-->", i + 4)
                .map(|p| p + 3)
                .unwrap_or(bytes.len());
            out.push_str(&unescape_html(&html[text_start..i]));
            out.push(' ');
            i = end;
            text_start = end;
            continue;
        }
        let next = bytes.get(i + 1).copied().unwrap_or(0);
        let is_markup = next.is_ascii_alphabetic() || next == b'/' || next == b'!' || next == b'?';
        if !is_markup {
            i += 1;
            continue;
        }
        let Some(end) = find_tag_end(bytes, i) else {
            // Unterminated tag: treat the rest as text.
            break;
        };
        let is_closing = bytes.get(i + 1) == Some(&b'/');
        let name = tag_name_lower(&bytes[i..=end]);
        out.push_str(&unescape_html(&html[text_start..i]));

        if !is_closing && (name == "script" || name == "style") {
            // Skip everything until the matching closing tag.
            let close_needle = format!("</{name}");
            if let Some(close_start) = find_ci(bytes, close_needle.as_bytes(), end + 1) {
                if let Some(close_end) = find_tag_end(bytes, close_start) {
                    i = close_end + 1;
                    text_start = i;
                    out.push(' ');
                    continue;
                }
            }
            // No closing tag: drop the remainder.
            i = bytes.len();
            text_start = i;
            out.push(' ');
            continue;
        }

        if is_block_tag(&name) || name == "img" {
            out.push(' ');
        }
        i = end + 1;
        text_start = i;
    }

    if text_start < html.len() {
        out.push_str(&unescape_html(&html[text_start..]));
    }
    collapse_whitespace(&out)
}

/// Decode a base64 string (standard alphabet; whitespace and missing padding
/// are tolerated). Returns `None` for invalid input.
pub(crate) fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    fn value(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }

    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut quad = [0u8; 4];
    let mut len = 0usize;
    let mut pads = 0usize;

    for &b in input {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            pads += 1;
            continue;
        }
        if pads > 0 {
            return None;
        }
        let v = value(b)?;
        quad[len] = v;
        len += 1;
        if len == 4 {
            out.push((quad[0] << 2) | (quad[1] >> 4));
            out.push(((quad[1] & 0x0F) << 4) | (quad[2] >> 2));
            out.push(((quad[2] & 0x03) << 6) | quad[3]);
            len = 0;
        }
    }

    match len {
        0 => Some(out),
        1 => None,
        2 => {
            out.push((quad[0] << 2) | (quad[1] >> 4));
            Some(out)
        }
        3 => {
            out.push((quad[0] << 2) | (quad[1] >> 4));
            out.push(((quad[1] & 0x0F) << 4) | (quad[2] >> 2));
            Some(out)
        }
        _ => None,
    }
}

/// Decode a Kindle-style base32 number using the `0-9A-V` alphabet.
pub(crate) fn base32_decode(text: &str) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    let mut value: u64 = 0;
    for ch in text.chars() {
        let up = ch.to_ascii_uppercase();
        let digit = match up {
            '0'..='9' => up as u64 - '0' as u64,
            'A'..='V' => up as u64 - 'A' as u64 + 10,
            _ => return None,
        };
        value = value.checked_mul(32)?.checked_add(digit)?;
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_and_unescape_roundtrip() {
        let raw = "Tom & Jerry <3 \"quoted\" 'single'";
        let escaped = escape_html(raw);
        assert_eq!(
            escaped,
            "Tom &amp; Jerry &lt;3 &quot;quoted&quot; &#39;single&#39;"
        );
        assert_eq!(unescape_html(&escaped), raw);
    }

    #[test]
    fn unescape_named_and_numeric_entities() {
        assert_eq!(
            unescape_html("a&mdash;b&#8212;c&#x2014;d&nbsp;e"),
            "a\u{2014}b\u{2014}c\u{2014}d\u{00A0}e"
        );
        // Unknown entities stay literal.
        assert_eq!(unescape_html("x&unknown;y"), "x&unknown;y");
        assert_eq!(unescape_html("no entities"), "no entities");
    }

    #[test]
    fn strip_tags_drops_markup_and_scripts() {
        let html = "<h1>Hello <em>Big</em></h1><script>alert('<p>')</script><p>World &amp; more</p>";
        assert_eq!(strip_tags(html), "Hello Big World & more");
        assert_eq!(strip_tags("<title>  My   Book </title>"), "My Book");
        assert_eq!(strip_tags("<p>unterminated"), "unterminated");
        assert_eq!(strip_tags("<!-- comment -->text"), "text");
    }

    #[test]
    fn base64_decode_handles_padding_and_invalid() {
        assert_eq!(base64_decode(b"SGVsbG8=").unwrap(), b"Hello");
        assert_eq!(base64_decode(b"SGVsbG8").unwrap(), b"Hello");
        assert_eq!(base64_decode(b"TQ==").unwrap(), b"M");
        assert_eq!(base64_decode(b"TWE=").unwrap(), b"Ma");
        assert_eq!(base64_decode(b"SGVs bG8=\n").unwrap(), b"Hello");
        assert!(base64_decode(b"A").is_none());
        assert!(base64_decode(b"SGVs!bG8=").is_none());
        assert!(base64_decode(b"SGVs=G8=").is_none());
    }

    #[test]
    fn base32_decode_kindle_alphabet() {
        assert_eq!(base32_decode("0005"), Some(5));
        assert_eq!(base32_decode("001H"), Some(49));
        assert_eq!(base32_decode("0050"), Some(160));
        assert_eq!(base32_decode(""), None);
        assert_eq!(base32_decode("00-5"), None);
    }

    #[test]
    fn find_ci_is_ascii_case_insensitive() {
        assert_eq!(find_ci(b"xx<MBP:PageBreak>", b"<mbp:pagebreak", 0), Some(2));
        assert_eq!(find_ci(b"abc", b"zzz", 0), None);
        assert_eq!(find_ci(b"abc", b"", 0), Some(0));
        assert_eq!(find_ci(b"abc", b"c", 3), None);
    }
}
