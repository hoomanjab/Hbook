//! Resilient markup decoding and XML parsing helpers.
//!
//! Real-world EPUB files frequently contain byte-order marks, non-UTF-8
//! declarations, HTML named entities inside XML metadata, or a `<!DOCTYPE>`
//! header. This module normalizes those cases before handing the document to
//! `xmltree` (which uses a strict XML 1.0 parser).

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use encoding_rs::Encoding;
use xmltree::{Element, XMLNode};

use crate::{EpubError, Result};

/// Maximum XML document size accepted for container/OPF parsing.
pub(crate) const MAX_XML_BYTES: u64 = 8 * 1024 * 1024;

/// Maximum length of a character entity name (including `#x...` forms).
const MAX_ENTITY_BYTES: usize = 40;

/// Parse an XML file from disk, tolerating the common malformed-EPUB cases.
///
/// The file is read with a hard size limit so a hostile archive cannot force
/// unbounded memory allocation.
pub(crate) fn parse_file<P: AsRef<Path>>(path: P) -> Result<Element> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_XML_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_XML_BYTES {
        return Err(EpubError::InvalidStructure(format!(
            "XML document exceeds {} bytes",
            MAX_XML_BYTES
        )));
    }
    parse_bytes(&bytes)
}

/// Parse XML from raw bytes.
pub(crate) fn parse_bytes(bytes: &[u8]) -> Result<Element> {
    if bytes.len() as u64 > MAX_XML_BYTES {
        return Err(EpubError::InvalidStructure(format!(
            "XML document exceeds {} bytes",
            MAX_XML_BYTES
        )));
    }
    let decoded = decode_markup(bytes);
    let sanitized = sanitize_xml(&decoded);
    let nodes = Element::parse_all(Cursor::new(sanitized.into_bytes()))?;
    nodes
        .into_iter()
        .find_map(|node| match node {
            XMLNode::Element(element) => Some(element),
            _ => None,
        })
        .ok_or_else(|| {
            EpubError::InvalidStructure("XML document has no root element".to_string())
        })
}

/// Detect BOM-less UTF-16 by the alternating NUL-byte pattern produced by
/// ASCII markup encoded as UTF-16LE/BE.
fn sniff_utf16(bytes: &[u8]) -> Option<&'static Encoding> {
    let sample = &bytes[..bytes.len().min(256)];
    let pairs = sample.len() / 2;
    if pairs < 2 {
        return None;
    }
    let mut even_nul = 0usize;
    let mut odd_nul = 0usize;
    for i in 0..pairs {
        if sample[i * 2] == 0 {
            even_nul += 1;
        }
        if sample[i * 2 + 1] == 0 {
            odd_nul += 1;
        }
    }
    // UTF-16LE ASCII text has NUL in the high (odd) byte; UTF-16BE has NUL in
    // the high (even) byte. Require a strong asymmetric signal.
    if odd_nul * 4 >= pairs && even_nul * 20 <= pairs {
        Some(encoding_rs::UTF_16LE)
    } else if even_nul * 4 >= pairs && odd_nul * 20 <= pairs {
        Some(encoding_rs::UTF_16BE)
    } else {
        None
    }
}

/// Decode XML/HTML bytes using BOM, declared encoding (`encoding=`/`charset=`),
/// strict UTF-8, and finally the HTML default (windows-1252).
///
/// This function never fails: invalid byte sequences are replaced.
pub(crate) fn decode_markup(bytes: &[u8]) -> String {
    if let Some((encoding, bom_len)) = Encoding::for_bom(bytes) {
        let (decoded, _, _) = encoding.decode(&bytes[bom_len..]);
        let text: &str = &decoded;
        return text.to_string();
    }

    // BOM-less UTF-16 is common in Windows-produced EPUBs and would otherwise
    // pass strict UTF-8 validation while leaving NUL bytes between characters.
    if let Some(encoding) = sniff_utf16(bytes) {
        let (decoded, _, _) = encoding.decode(bytes);
        let text: &str = &decoded;
        return text.strip_prefix('\u{feff}').unwrap_or(text).to_string();
    }

    // Try strict UTF-8 first (the overwhelmingly common case).
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.strip_prefix('\u{feff}').unwrap_or(text).to_string();
    }

    // Sniff a declared encoding from the first few kilobytes.
    if let Some(encoding) = sniff_declared_encoding(bytes) {
        let (decoded, _, _) = encoding.decode(bytes);
        let text: &str = &decoded;
        return text.strip_prefix('\u{feff}').unwrap_or(text).to_string();
    }

    let (decoded, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
    decoded.into_owned()
}

/// Look for `encoding="..."` (XML declaration) or `charset=...` (HTML meta) in
/// the ASCII-compatible prefix of a markup document.
fn sniff_declared_encoding(bytes: &[u8]) -> Option<&'static Encoding> {
    let limit = bytes.len().min(4096);
    let mut ascii = String::with_capacity(limit);
    for &byte in &bytes[..limit] {
        if byte.is_ascii() {
            ascii.push(byte.to_ascii_lowercase() as char);
        } else {
            ascii.push(' ');
        }
    }

    for marker in ["encoding=", "charset="] {
        let mut search_from = 0usize;
        while let Some(relative) = ascii[search_from..].find(marker) {
            let pos = search_from + relative + marker.len();
            let rest = ascii[pos..].trim_start();
            let label = if let Some(stripped) = rest.strip_prefix('"') {
                stripped.split('"').next().unwrap_or("")
            } else if let Some(stripped) = rest.strip_prefix('\'') {
                stripped.split('\'').next().unwrap_or("")
            } else {
                rest.split(|c: char| c.is_whitespace() || c == ';' || c == '>' || c == '/')
                    .next()
                    .unwrap_or("")
            };
            if let Some(encoding) = Encoding::for_label(label.trim().as_bytes()) {
                return Some(encoding);
            }
            search_from = pos;
            if search_from >= ascii.len() {
                break;
            }
        }
    }
    None
}

/// Sanitize an XML string into well-formed XML 1.0 accepted by `xmltree`.
fn sanitize_xml(text: &str) -> String {
    let mut working = text.strip_prefix('\u{feff}').unwrap_or(text).to_string();

    // Drop the initial XML declaration; the document is already UTF-8 text.
    let trimmed_start = working.trim_start();
    if trimmed_start.len() >= 6
        && trimmed_start.as_bytes()[..5].eq_ignore_ascii_case(b"<?xml")
        && trimmed_start.as_bytes()[5].is_ascii_whitespace()
    {
        if let Some(end) = trimmed_start.find("?>") {
            working = trimmed_start[end + 2..].to_string();
        }
    }

    let bytes = working.as_bytes();
    let mut output = String::with_capacity(working.len());
    let mut i = 0usize;
    while i < bytes.len() {
        // Skip comments, CDATA sections, and processing instructions verbatim
        // (minus characters that are illegal in XML text).
        if working[i..].starts_with("<!--") {
            if let Some(end) = working[i + 4..].find("-->") {
                let section_end = i + 4 + end + 3;
                output.push_str(&strip_invalid_xml_chars(&working[i..section_end]));
                i = section_end;
                continue;
            }
        }
        if working[i..].starts_with("<![CDATA[") {
            if let Some(end) = working[i + 9..].find("]]>") {
                let section_end = i + 9 + end + 3;
                output.push_str(&strip_invalid_xml_chars(&working[i..section_end]));
                i = section_end;
                continue;
            }
        }
        if working[i..].starts_with("<?") {
            if let Some(end) = working[i + 2..].find("?>") {
                let section_end = i + 2 + end + 2;
                output.push_str(&strip_invalid_xml_chars(&working[i..section_end]));
                i = section_end;
                continue;
            }
        }
        // Remove DOCTYPE declarations (handles internal subsets with brackets).
        if working[i..].len() >= 9
            && working.as_bytes()[i..i + 9].eq_ignore_ascii_case(b"<!DOCTYPE")
        {
            if let Some(end) = find_doctype_end(&working, i) {
                i = end;
                continue;
            }
        }

        let ch = match working[i..].chars().next() {
            Some(ch) => ch,
            None => break,
        };
        if ch == '&' {
            let after = &working[i + 1..];
            if let Some(semi) = find_entity_end(after) {
                let entity = &after[..semi];
                if matches!(entity, "amp" | "lt" | "gt" | "quot" | "apos") {
                    output.push('&');
                    output.push_str(entity);
                    output.push(';');
                } else if let Some(ch) = decode_entity(entity, true) {
                    output.push_str(&escape_xml_char(ch));
                } else {
                    // Unknown entity: keep it as literal text, escaping both
                    // the leading ampersand and any markup-like characters.
                    output.push_str("&amp;");
                    output.push_str(&escape_xml_literal(entity));
                    output.push(';');
                }
                i += 1 + semi + 1;
                continue;
            }
            output.push_str("&amp;");
            i += 1;
            continue;
        }
        if !is_valid_xml_char(ch) {
            i += ch.len_utf8();
            continue;
        }
        output.push(ch);
        i += ch.len_utf8();
    }
    output
}

/// Find the end of a `<!DOCTYPE ...>` declaration, honoring quotes and an
/// internal subset delimited by `[...]`.
fn find_doctype_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut i = start + 9;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b'>' if depth == 0 => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Find the terminating `;` of an entity reference within a strict byte/name
/// budget. Stops at any character that cannot belong to an entity name so a
/// malformed ampersand never swallows the rest of the document.
pub(crate) fn find_entity_end(after: &str) -> Option<usize> {
    for (idx, ch) in after.char_indices() {
        if idx > MAX_ENTITY_BYTES {
            return None;
        }
        if ch == ';' {
            return (idx > 0).then_some(idx);
        }
        if !(ch.is_ascii_alphanumeric() || matches!(ch, '#' | '_' | '-' | '.' | ':')) {
            return None;
        }
    }
    None
}

/// Decode a named or numeric character entity. When `xml_predefined` is true,
/// the five XML built-ins are not handled here (callers keep them verbatim).
pub(crate) fn decode_entity(entity: &str, xml_predefined: bool) -> Option<char> {
    if entity.is_empty() || entity.len() > MAX_ENTITY_BYTES {
        return None;
    }
    if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        return u32::from_str_radix(hex, 16)
            .ok()
            .and_then(char::from_u32)
            .filter(|&ch| is_valid_xml_char(ch));
    }
    if let Some(dec) = entity.strip_prefix('#') {
        return dec
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .filter(|&ch| is_valid_xml_char(ch));
    }
    if xml_predefined && matches!(entity, "amp" | "lt" | "gt" | "quot" | "apos") {
        return None;
    }
    let ch = match entity {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{00A0}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "mdash" => '\u{2014}',
        "ndash" => '\u{2013}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "laquo" => '\u{00AB}',
        "raquo" => '\u{00BB}',
        "bull" => '\u{2022}',
        "middot" => '\u{00B7}',
        "copy" => '\u{00A9}',
        "reg" => '\u{00AE}',
        "trade" => '\u{2122}',
        "deg" => '\u{00B0}',
        "plusmn" => '\u{00B1}',
        "times" => '\u{00D7}',
        "divide" => '\u{00F7}',
        "sect" => '\u{00A7}',
        "para" => '\u{00B6}',
        "dagger" => '\u{2020}',
        "Dagger" => '\u{2021}',
        "euro" => '\u{20AC}',
        "pound" => '\u{00A3}',
        "yen" => '\u{00A5}',
        "cent" => '\u{00A2}',
        "iexcl" => '\u{00A1}',
        "iquest" => '\u{00BF}',
        "shy" => '\u{00AD}',
        "zwnj" => '\u{200C}',
        "zwj" => '\u{200D}',
        "lrm" => '\u{200E}',
        "rlm" => '\u{200F}',
        _ => return None,
    };
    Some(ch)
}

/// Escape a character that came from a decoded entity so the result is safe
/// XML in both element text and quoted attribute values.
fn escape_xml_char(ch: char) -> String {
    match ch {
        '&' => "&amp;".to_string(),
        '<' => "&lt;".to_string(),
        '>' => "&gt;".to_string(),
        '"' => "&quot;".to_string(),
        '\'' => "&apos;".to_string(),
        _ if is_valid_xml_char(ch) => ch.to_string(),
        _ => String::new(),
    }
}

/// Escape literal text (an unrecognized entity body) for XML output, dropping
/// characters that are illegal in XML 1.0.
fn escape_xml_literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        out.push_str(&escape_xml_char(ch));
    }
    out
}

fn strip_invalid_xml_chars(text: &str) -> String {
    text.chars().filter(|&ch| is_valid_xml_char(ch)).collect()
}

fn is_valid_xml_char(ch: char) -> bool {
    let code = ch as u32;
    code == 0x9
        || code == 0xA
        || code == 0xD
        || (0x20..=0xD7FF).contains(&code)
        || (0xE000..=0xFFFD).contains(&code)
        || (0x10000..=0x10FFFF).contains(&code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_utf8_bom() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"<root/>");
        let decoded = decode_markup(&bytes);
        assert_eq!(decoded, "<root/>");
    }

    #[test]
    fn test_decode_declared_windows_1252() {
        let bytes = b"<?xml version=\"1.0\" encoding=\"windows-1252\"?><root>caf\xe9</root>";
        let decoded = decode_markup(bytes);
        assert!(decoded.contains("caf\u{00E9}"));
    }

    #[test]
    fn test_sanitize_doctype_and_unknown_entity() {
        let xml = "<!DOCTYPE package [<!ENTITY x \"y\">]><package><t>a&nbsp;b&unknown;c</t></package>";
        let root = parse_bytes(xml.as_bytes()).unwrap();
        assert_eq!(root.name, "package");
    }

    #[test]
    fn test_parse_empty_document_errors_without_panicking() {
        let result = parse_bytes(b"<!-- only a comment -->");
        assert!(matches!(
            result,
            Err(EpubError::InvalidStructure(_)) | Err(EpubError::Xml(_))
        ));
    }

    fn utf16_bytes(text: &str, little_endian: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len() * 2);
        for unit in text.encode_utf16() {
            let bytes = if little_endian {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            };
            out.extend_from_slice(&bytes);
        }
        out
    }

    #[test]
    fn test_decode_utf16_without_bom() {
        let xml = r#"<?xml version="1.0"?><root><t>سلام دنیا</t></root>"#;
        for little_endian in [true, false] {
            let bytes = utf16_bytes(xml, little_endian);
            assert_eq!(decode_markup(&bytes), xml);
            let root = parse_bytes(&bytes).unwrap();
            assert_eq!(root.name, "root");
        }
    }

    #[test]
    fn test_unknown_entities_cannot_break_attributes() {
        let xml = br#"<root a="&x&quot; onload=&quot;evil">text &foo&bar; more</root>"#;
        let root = parse_bytes(xml).unwrap();
        assert_eq!(
            root.attributes.get("a").map(String::as_str),
            Some("&x\" onload=\"evil")
        );
        assert!(!root.attributes.contains_key("onload"));
        let text: String = root
            .children
            .iter()
            .filter_map(|node| match node {
                XMLNode::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "text &foo&bar; more");
    }

    #[test]
    fn test_numeric_entities_are_validated_and_requoted() {
        let xml =
            br#"<root a="&#34;&#39;&#x22;">&#0;&#1;&#x110000;&#34;&#39;&#x1F600;</root>"#;
        let root = parse_bytes(xml).unwrap();
        assert_eq!(
            root.attributes.get("a").map(String::as_str),
            Some("\"'\"")
        );
        let text: String = root
            .children
            .iter()
            .filter_map(|node| match node {
                XMLNode::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "&#0;&#1;&#x110000;\"'\u{1F600}");
    }

    #[test]
    fn test_unterminated_ampersand_is_literal() {
        let root = parse_bytes(b"<root>a &amp b &unknown c</root>").unwrap();
        assert_eq!(root.name, "root");
    }

    #[test]
    fn test_parse_bytes_enforces_size_limit() {
        let too_big = vec![b' '; MAX_XML_BYTES as usize + 1];
        assert!(matches!(
            parse_bytes(&too_big),
            Err(EpubError::InvalidStructure(_))
        ));
    }
}
