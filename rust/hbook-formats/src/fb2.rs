//! FictionBook (FB2) and zipped FictionBook (FBZ) parsers.

use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use encoding_rs::{UTF_16BE, UTF_16LE};
use xmltree::{Element, XMLNode};

use crate::html::{base64_decode, collapse_whitespace, escape_html, named_entity};
use crate::text::{build_text_book, decode_with_encoding, encoding_for_label, TextChapter};
use crate::ziputil::{open_zip, read_zip_entry, safe_relative_path, MAX_FB2_BYTES};
use crate::{detect_image_extension, file_stem_title, prepare_extract_dir, FormatError, ParsedBook};

/// Return the local part of an element or attribute name.
fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Collect all descendant text content (including CDATA).
fn element_text(elem: &Element) -> String {
    let mut out = String::new();
    for child in &elem.children {
        match child {
            XMLNode::Text(text) | XMLNode::CData(text) => out.push_str(text),
            XMLNode::Element(child_elem) => out.push_str(&element_text(child_elem)),
            _ => {}
        }
    }
    out
}

/// Find the first direct child element with the given local name.
fn find_child<'a>(parent: &'a Element, name: &str) -> Option<&'a Element> {
    parent.children.iter().find_map(|child| match child {
        XMLNode::Element(elem) if local_name(&elem.name) == name => Some(elem),
        _ => None,
    })
}

/// Decode FB2 bytes using BOMs, strict UTF-8, a declared XML encoding, or a
/// windows-1251 fallback.
fn decode_fb2_bytes(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_with_encoding(rest, UTF_16LE);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_with_encoding(rest, UTF_16BE);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let head_len = bytes.len().min(512);
    let head = String::from_utf8_lossy(&bytes[..head_len]);
    let encoding = declared_encoding(&head).unwrap_or_else(|| "windows-1251".to_string());
    decode_with_encoding(bytes, encoding_for_label(&encoding))
}

/// Extract an `encoding="..."` value from an XML declaration.
fn declared_encoding(head: &str) -> Option<String> {
    let lower = head.to_ascii_lowercase();
    let pos = lower.find("encoding")?;
    let after = &head[pos + "encoding".len()..];
    let eq = after.find('=')?;
    let after_eq = after[eq + 1..].trim_start();
    let quote = after_eq.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &after_eq[quote.len_utf8()..];
    let end = rest.find(quote)?;
    let value = rest[..end].trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

/// Remove `<!DOCTYPE ...>` declarations, including internal subsets.
fn strip_doctype(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0usize;
    while let Some(rel) = crate::html::find_ci(bytes, b"<!doctype", pos) {
        out.push_str(&input[pos..rel]);
        let mut i = rel + 9;
        let mut bracket_depth = 0usize;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            match quote {
                Some(q) => {
                    if b == q {
                        quote = None;
                    }
                }
                None => match b {
                    b'"' | b'\'' => quote = Some(b),
                    b'[' => bracket_depth += 1,
                    b']' => bracket_depth = bracket_depth.saturating_sub(1),
                    b'>' if bracket_depth == 0 => {
                        i += 1;
                        break;
                    }
                    _ => {}
                },
            }
            i += 1;
        }
        pos = i;
    }
    out.push_str(&input[pos..]);
    out
}

/// Remove characters that are invalid in XML 1.0.
fn strip_invalid_xml_chars(input: &str) -> String {
    input
        .chars()
        .filter(|&ch| {
            ch == '\t'
                || ch == '\n'
                || ch == '\r'
                || ('\u{20}'..='\u{D7FF}').contains(&ch)
                || ('\u{E000}'..='\u{FFFD}').contains(&ch)
                || ('\u{10000}'..='\u{10FFFF}').contains(&ch)
        })
        .collect()
}

/// Convert HTML named entities into literal characters, preserve XML entities,
/// and escape bare ampersands so the document can be parsed by a strict XML
/// parser.
fn sanitize_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        if let Some(cdata_start) = rest.find("<![CDATA[") {
            let amp_before = rest[..cdata_start].find('&');
            if amp_before.is_none() {
                // Copy through the end of the CDATA section untouched.
                if let Some(cdata_end_rel) = rest[cdata_start..].find("]]>") {
                    let end = cdata_start + cdata_end_rel + 3;
                    out.push_str(&rest[..end]);
                    rest = &rest[end..];
                    continue;
                }
            }
        }
        let Some(amp) = rest.find('&') else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let mut handled = false;
        if let Some(semi) = after.find(';') {
            if semi <= 32 {
                let body = &after[..semi];
                let valid_body = !body.is_empty()
                    && body
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '#');
                if valid_body {
                    if let Some(digits) = body.strip_prefix('#') {
                        let numeric_valid = if let Some(hex) =
                            digits.strip_prefix('x').or_else(|| digits.strip_prefix('X'))
                        {
                            !hex.is_empty() && hex.chars().all(|ch| ch.is_ascii_hexdigit())
                        } else {
                            !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit())
                        };
                        if numeric_valid {
                            out.push('&');
                            out.push_str(body);
                            out.push(';');
                            rest = &after[semi + 1..];
                            handled = true;
                        }
                    } else if matches!(body, "amp" | "lt" | "gt" | "quot" | "apos") {
                        out.push('&');
                        out.push_str(body);
                        out.push(';');
                        rest = &after[semi + 1..];
                        handled = true;
                    } else if let Some(ch) = named_entity(body) {
                        if ch == '&' {
                            out.push_str("&amp;");
                        } else if ch == '<' {
                            out.push_str("&lt;");
                        } else if ch == '>' {
                            out.push_str("&gt;");
                        } else {
                            out.push(ch);
                        }
                        rest = &after[semi + 1..];
                        handled = true;
                    } else {
                        out.push_str("&amp;");
                        out.push_str(body);
                        out.push(';');
                        rest = &after[semi + 1..];
                        handled = true;
                    }
                }
            }
        }
        if !handled {
            out.push_str("&amp;");
            rest = after;
        }
    }
    out
}

/// Remove processing instructions other than the XML declaration.
fn strip_extra_processing_instructions(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pos = 0usize;
    while let Some(rel) = input[pos..].find("<?") {
        let start = pos + rel;
        out.push_str(&input[pos..start]);
        let Some(end_rel) = input[start + 2..].find("?>") else {
            out.push_str(&input[start..]);
            return out;
        };
        let end = start + 2 + end_rel + 2;
        let is_xml_decl = input[start..end]
            .get(2..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("xml"))
            && input
                .as_bytes()
                .get(start + 5)
                .is_some_and(|ch| ch.is_ascii_whitespace() || *ch == b'?');
        if is_xml_decl {
            out.push_str(&input[start..end]);
        }
        pos = end;
    }
    out.push_str(&input[pos..]);
    out
}

/// Rewrite the encoding in an XML declaration to `utf-8` because the document
/// has already been decoded into a Rust string.
fn normalize_xml_decl_encoding(input: &str) -> String {
    let Some(decl_start) = input.find("<?xml") else {
        return input.to_string();
    };
    let Some(end_rel) = input[decl_start..].find("?>") else {
        return input.to_string();
    };
    let decl_end = decl_start + end_rel;
    let decl = &input[decl_start..decl_end];
    let lower = decl.to_ascii_lowercase();
    let Some(enc_pos) = lower.find("encoding") else {
        return input.to_string();
    };
    let after = &decl[enc_pos + "encoding".len()..];
    let Some(eq) = after.find('=') else {
        return input.to_string();
    };
    let after_eq = &after[eq + 1..];
    let leading_ws = after_eq.len() - after_eq.trim_start().len();
    let value_part = &after_eq[leading_ws..];
    let Some(quote) = value_part.chars().next() else {
        return input.to_string();
    };
    if quote != '"' && quote != '\'' {
        return input.to_string();
    }
    let Some(close_rel) = value_part[quote.len_utf8()..].find(quote) else {
        return input.to_string();
    };
    let value_start = decl_start + enc_pos + "encoding".len() + eq + 1 + leading_ws + quote.len_utf8();
    let value_end = value_start + close_rel;
    let mut out = String::with_capacity(input.len() + 5);
    out.push_str(&input[..value_start]);
    out.push_str("utf-8");
    out.push_str(&input[value_end..]);
    out
}

/// Sanitize and parse the FB2 XML document.
fn parse_fb2_xml(decoded: &str) -> Result<Element, FormatError> {
    let cleaned = strip_invalid_xml_chars(decoded.trim_start_matches('\u{feff}'));
    let without_doctype = strip_doctype(&cleaned);
    let sanitized = normalize_xml_decl_encoding(&sanitize_entities(&without_doctype));
    match Element::parse(Cursor::new(sanitized.as_bytes())) {
        Ok(root) => Ok(root),
        Err(first_error) => {
            let second = strip_extra_processing_instructions(&sanitized);
            Element::parse(Cursor::new(second.as_bytes())).map_err(|_| {
                FormatError::InvalidFormat(format!("FB2 XML parse error: {first_error}"))
            })
        }
    }
}

/// Sanitize an identifier used in an extracted binary file name.
fn sanitize_binary_name(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(|ch| ch == '.' || ch == '_');
    if trimmed.is_empty() {
        "image".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Extract `<binary>` images into the extraction directory and return a map
/// from binary id to file name.
fn extract_binaries(
    root: &Element,
    base_dir: &Path,
) -> Result<HashMap<String, String>, FormatError> {
    let mut map = HashMap::new();
    let mut used_names: HashMap<String, usize> = HashMap::new();
    for child in &root.children {
        let XMLNode::Element(elem) = child else {
            continue;
        };
        if local_name(&elem.name) != "binary" {
            continue;
        }
        let Some(id) = elem.attributes.get("id") else {
            continue;
        };
        let id = id.trim();
        if id.is_empty() {
            continue;
        }
        let text = element_text(elem);
        let Some(data) = base64_decode(text.as_bytes()) else {
            log::warn!("FB2: skipping binary '{id}' with invalid base64 data");
            continue;
        };
        if data.is_empty() {
            continue;
        }
        let extension = detect_image_extension(&data).unwrap_or("bin");
        let sanitized = sanitize_binary_name(id);
        let sanitized_lower = sanitized.to_ascii_lowercase();
        let has_image_ext = [".jpg", ".jpeg", ".png", ".gif", ".bmp", ".webp", ".svg"]
            .iter()
            .any(|ext| sanitized_lower.ends_with(ext));
        let base_name = if has_image_ext {
            format!("fb2-image-{sanitized}")
        } else {
            format!("fb2-image-{sanitized}.{extension}")
        };
        let count = used_names.entry(base_name.clone()).or_insert(0);
        let file_name = if *count == 0 {
            base_name.clone()
        } else {
            format!("{base_name}-{}", *count + 1)
        };
        *count += 1;
        fs::write(base_dir.join(&file_name), &data)?;
        map.insert(id.to_string(), file_name);
    }
    Ok(map)
}

/// Rendering context for FB2 body content.
struct Fb2Context<'a> {
    /// Binary id -> extracted file name.
    image_files: &'a HashMap<String, String>,
}

/// Format an attribute for HTML output.
fn html_attr(name: &str, value: &str) -> String {
    format!(" {name}=\"{}\"", escape_html(value))
}

/// Render a single FB2 element to HTML.
fn render_element(elem: &Element, ctx: &Fb2Context<'_>, depth: usize) -> String {
    let name = local_name(&elem.name);
    match name {
        "p" => format!("<p>{}</p>\n", render_children(elem, ctx, depth)),
        "emphasis" | "em" => format!("<em>{}</em>", render_children(elem, ctx, depth)),
        "strong" => format!("<strong>{}</strong>", render_children(elem, ctx, depth)),
        "strikethrough" => format!("<del>{}</del>", render_children(elem, ctx, depth)),
        "sub" => format!("<sub>{}</sub>", render_children(elem, ctx, depth)),
        "sup" => format!("<sup>{}</sup>", render_children(elem, ctx, depth)),
        "code" => format!("<code>{}</code>", render_children(elem, ctx, depth)),
        "style" => {
            let class = elem
                .attributes
                .get("name")
                .filter(|name| !name.trim().is_empty())
                .map(|name| html_attr("class", name.trim()))
                .unwrap_or_default();
            format!("<span{class}>{}</span>", render_children(elem, ctx, depth))
        }
        "a" => {
            let href = elem
                .attributes
                .get("href")
                .or_else(|| elem.attributes.get("xlink:href"))
                .map(|value| value.trim())
                .unwrap_or("");
            if href.is_empty() {
                format!("<a>{}</a>", render_children(elem, ctx, depth))
            } else {
                format!(
                    "<a href=\"{}\">{}</a>",
                    escape_html(href),
                    render_children(elem, ctx, depth)
                )
            }
        }
        "image" => {
            let href = elem
                .attributes
                .get("href")
                .or_else(|| elem.attributes.get("xlink:href"))
                .map(|value| value.trim())
                .unwrap_or("");
            let id = href.strip_prefix('#').unwrap_or(href);
            let alt = elem.attributes.get("alt").map(String::as_str).unwrap_or("");
            if let Some(file_name) = ctx.image_files.get(id) {
                format!(
                    "<img src=\"{}\" alt=\"{}\"/>",
                    escape_html(file_name),
                    escape_html(alt)
                )
            } else {
                String::new()
            }
        }
        "binary" => String::new(),
        "poem" => format!(
            "<div class=\"poem\">\n{}</div>\n",
            render_children(elem, ctx, depth)
        ),
        "stanza" => format!(
            "<div class=\"stanza\">\n{}</div>\n",
            render_children(elem, ctx, depth)
        ),
        "v" => format!(
            "<p class=\"verse\">{}</p>\n",
            render_children(elem, ctx, depth)
        ),
        "text-author" => format!(
            "<p class=\"text-author\">{}</p>\n",
            render_children(elem, ctx, depth)
        ),
        "epigraph" => format!(
            "<blockquote class=\"epigraph\">\n{}</blockquote>\n",
            render_children(elem, ctx, depth)
        ),
        "cite" => format!(
            "<blockquote class=\"cite\">\n{}</blockquote>\n",
            render_children(elem, ctx, depth)
        ),
        "subtitle" => format!(
            "<p class=\"subtitle\">{}</p>\n",
            render_children(elem, ctx, depth)
        ),
        "empty-line" => "<br/>\n".to_string(),
        "date" => format!(
            "<p class=\"date\">{}</p>\n",
            render_children(elem, ctx, depth)
        ),
        "annotation" => format!(
            "<div class=\"annotation\">\n{}</div>\n",
            render_children(elem, ctx, depth)
        ),
        "table" => format!("<table>\n{}</table>\n", render_children(elem, ctx, depth)),
        "tr" => format!("<tr>\n{}</tr>\n", render_children(elem, ctx, depth)),
        "td" | "th" => {
            let mut attrs = String::new();
            for attr_name in ["colspan", "rowspan", "align", "valign"] {
                if let Some(value) = elem.attributes.get(attr_name) {
                    attrs.push_str(&html_attr(attr_name, value));
                }
            }
            format!(
                "<{name}{attrs}>{}</{name}>\n",
                render_children(elem, ctx, depth)
            )
        }
        "title" => {
            let text = collapse_whitespace(&element_text(elem));
            if text.is_empty() {
                String::new()
            } else {
                format!("<h4>{}</h4>\n", escape_html(&text))
            }
        }
        "section" => render_section(elem, ctx, depth + 1),
        "body" | "description" | "title-info" | "document-info" | "publish-info" => String::new(),
        _ => render_children(elem, ctx, depth),
    }
}

/// Render the children of an FB2 element.
fn render_children(elem: &Element, ctx: &Fb2Context<'_>, depth: usize) -> String {
    let mut out = String::new();
    for child in &elem.children {
        match child {
            XMLNode::Element(child_elem) => {
                if local_name(&child_elem.name) == "section" {
                    out.push_str(&render_section(child_elem, ctx, depth + 1));
                } else {
                    out.push_str(&render_element(child_elem, ctx, depth));
                }
            }
            XMLNode::Text(text) | XMLNode::CData(text) => out.push_str(&escape_html(text)),
            _ => {}
        }
    }
    out
}

/// Extract the title text of a section's direct `<title>` child.
fn section_title(section: &Element) -> String {
    for child in &section.children {
        if let XMLNode::Element(elem) = child {
            if local_name(&elem.name) == "title" {
                let text = collapse_whitespace(&element_text(elem));
                if !text.is_empty() {
                    return text;
                }
            }
        }
    }
    String::new()
}

/// Render a section (chapter or nested subsection) to HTML.
fn render_section(section: &Element, ctx: &Fb2Context<'_>, depth: usize) -> String {
    let heading_level = (depth + 1).clamp(2, 6);
    let mut out = String::new();
    let mut title_seen = false;
    for child in &section.children {
        match child {
            XMLNode::Element(elem) => {
                let name = local_name(&elem.name);
                if name == "title" {
                    let text = collapse_whitespace(&element_text(elem));
                    if !title_seen {
                        title_seen = true;
                        if !text.is_empty() {
                            out.push_str(&format!(
                                "<h{heading_level}>{}</h{heading_level}>\n",
                                escape_html(&text)
                            ));
                        }
                    } else if !text.is_empty() {
                        let level = (heading_level + 1).min(6);
                        out.push_str(&format!(
                            "<h{level}>{}</h{level}>\n",
                            escape_html(&text)
                        ));
                    }
                } else if name == "section" {
                    out.push_str(&render_section(elem, ctx, depth + 1));
                } else {
                    out.push_str(&render_element(elem, ctx, depth));
                }
            }
            XMLNode::Text(text) => {
                if !text.trim().is_empty() {
                    out.push_str(&escape_html(text));
                }
            }
            XMLNode::CData(text) => out.push_str(&escape_html(text)),
            _ => {}
        }
    }
    out
}

/// Extract book title and author from `<description>/<title-info>`.
fn extract_metadata(root: &Element) -> (String, String) {
    let Some(description) = find_child(root, "description") else {
        return (String::new(), String::new());
    };
    let Some(title_info) = find_child(description, "title-info") else {
        return (String::new(), String::new());
    };
    let title = find_child(title_info, "book-title")
        .map(|elem| collapse_whitespace(&element_text(elem)))
        .unwrap_or_default();
    let mut authors = Vec::new();
    for child in &title_info.children {
        let XMLNode::Element(elem) = child else {
            continue;
        };
        if local_name(&elem.name) != "author" {
            continue;
        }
        let mut parts = Vec::new();
        for field in ["first-name", "middle-name", "last-name"] {
            if let Some(value) = find_child(elem, field) {
                let text = collapse_whitespace(&element_text(value));
                if !text.is_empty() {
                    parts.push(text);
                }
            }
        }
        let mut name = parts.join(" ");
        if name.is_empty() {
            if let Some(nickname) = find_child(elem, "nickname") {
                name = collapse_whitespace(&element_text(nickname));
            }
        }
        if !name.is_empty() {
            authors.push(name);
        }
    }
    (title, authors.join(", "))
}

/// Parse FB2 bytes into a book, writing resources into `base_dir`.
fn parse_fb2_bytes(
    bytes: &[u8],
    fallback_title: &str,
    base_dir: &Path,
) -> Result<ParsedBook, FormatError> {
    let decoded = decode_fb2_bytes(bytes);
    if decoded.trim().is_empty() {
        return Err(FormatError::NoContent(
            "FB2 document is empty".to_string(),
        ));
    }
    let root = parse_fb2_xml(&decoded)?;
    if local_name(&root.name) != "FictionBook" {
        return Err(FormatError::InvalidFormat(format!(
            "expected <FictionBook> root element, found <{}>",
            local_name(&root.name)
        )));
    }
    let (mut title, author) = extract_metadata(&root);
    if title.is_empty() {
        title = fallback_title.to_string();
    }
    let image_files = extract_binaries(&root, base_dir)?;
    let ctx = Fb2Context {
        image_files: &image_files,
    };

    let mut chapters: Vec<TextChapter> = Vec::new();
    let mut chapter_number = 0usize;

    for child in &root.children {
        let XMLNode::Element(body) = child else {
            continue;
        };
        if local_name(&body.name) != "body" {
            continue;
        }
        let sections: Vec<&Element> = body
            .children
            .iter()
            .filter_map(|node| match node {
                XMLNode::Element(elem) if local_name(&elem.name) == "section" => Some(elem),
                _ => None,
            })
            .collect();

        if sections.is_empty() {
            let mut body_html = String::new();
            let mut body_title = String::new();
            for node in &body.children {
                match node {
                    XMLNode::Element(elem) => {
                        let name = local_name(&elem.name);
                        if name == "title" {
                            let text = collapse_whitespace(&element_text(elem));
                            if body_title.is_empty() && !text.is_empty() {
                                body_title = text.clone();
                                body_html.push_str(&format!(
                                    "<h2>{}</h2>\n",
                                    escape_html(&text)
                                ));
                            }
                        } else {
                            body_html.push_str(&render_element(elem, &ctx, 1));
                        }
                    }
                    XMLNode::Text(text) => {
                        if !text.trim().is_empty() {
                            body_html.push_str(&escape_html(text));
                        }
                    }
                    XMLNode::CData(text) => body_html.push_str(&escape_html(text)),
                    _ => {}
                }
            }
            if !body_html.trim().is_empty() {
                chapter_number += 1;
                let title = if body_title.is_empty() {
                    format!("Chapter {chapter_number}")
                } else {
                    body_title
                };
                chapters.push(TextChapter {
                    title,
                    body_html,
                });
            }
            continue;
        }

        for section in sections {
            let sec_title = section_title(section);
            let body_html = render_section(section, &ctx, 1);
            if sec_title.is_empty() && body_html.trim().is_empty() {
                continue;
            }
            chapter_number += 1;
            let title = if sec_title.is_empty() {
                format!("Chapter {chapter_number}")
            } else {
                sec_title
            };
            chapters.push(TextChapter {
                title,
                body_html,
            });
        }
    }

    if chapters.is_empty() {
        return Err(FormatError::NoContent(
            "FB2 document contains no readable sections".to_string(),
        ));
    }

    build_text_book(chapters, title, author, base_dir)
}

/// Open a FictionBook (`.fb2`) file.
pub fn open_fb2(path: &Path, extract_dir: &Path) -> Result<ParsedBook, FormatError> {
    let base_dir = prepare_extract_dir(extract_dir)?;
    let file_size = fs::metadata(path)?.len();
    if file_size > MAX_FB2_BYTES {
        return Err(FormatError::InvalidFormat(format!(
            "FB2 file is too large ({} bytes, limit {})",
            file_size, MAX_FB2_BYTES
        )));
    }
    let bytes = fs::read(path)?;
    let fallback_title = file_stem_title(path);
    parse_fb2_bytes(&bytes, &fallback_title, &base_dir)
}

/// Open a zipped FictionBook (`.fbz`) file.
pub fn open_fbz(path: &Path, extract_dir: &Path) -> Result<ParsedBook, FormatError> {
    let base_dir = prepare_extract_dir(extract_dir)?;
    let mut archive = open_zip(path)?;
    let mut chosen: Option<(String, Vec<u8>)> = None;
    for index in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        let name = entry.name().to_string();
        if !name.to_ascii_lowercase().ends_with(".fb2") {
            continue;
        }
        if safe_relative_path(&name).is_err() {
            log::warn!("FBZ: ignoring unsafe archive entry name '{name}'");
            continue;
        }
        let data = read_zip_entry(&mut entry, MAX_FB2_BYTES)?;
        chosen = Some((name, data));
        break;
    }
    let Some((name, data)) = chosen else {
        return Err(FormatError::NoContent(
            "FBZ archive does not contain an .fb2 document".to_string(),
        ));
    };
    let entry_title = Path::new(&name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| stem.trim().to_string())
        .filter(|stem| !stem.is_empty());
    let fallback_title = entry_title.unwrap_or_else(|| file_stem_title(path));
    parse_fb2_bytes(&data, &fallback_title, &base_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;
    use zip::write::FileOptions;
    use zip::ZipWriter;

    const TINY_PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

    fn sample_fb2() -> String {
        format!(
            r##"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE FictionBook [ <!ENTITY custom "ignored"> ]>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">
  <description>
    <title-info>
      <book-title>Test &amp; Book</book-title>
      <author>
        <first-name>Ada</first-name>
        <middle-name>Middle</middle-name>
        <last-name>Lovelace</last-name>
      </author>
      <author><nickname>Second Author</nickname></author>
    </title-info>
  </description>
  <body>
    <section>
      <title><p>Chapter One</p></title>
      <p>Hello <emphasis>world</emphasis>&nbsp;and <strong>friends</strong>.</p>
      <p><a l:href="https://example.com">Link</a></p>
      <image l:href="#cover.png" alt="Cover"/>
      <section>
        <title>Nested</title>
        <p>Nested text</p>
      </section>
    </section>
    <section>
      <title><p>Chapter Two</p></title>
      <poem>
        <stanza>
          <v>Roses are red</v>
        </stanza>
        <text-author>Poet</text-author>
      </poem>
      <table>
        <tr><td colspan="2">Cell</td></tr>
      </table>
    </section>
  </body>
  <binary id="cover.png" content-type="image/png">{TINY_PNG_B64}</binary>
</FictionBook>"##
        )
    }

    #[test]
    fn parses_metadata_sections_and_binaries() {
        let dir = TempDir::new().unwrap();
        let base = dir.path().join("out");
        fs::create_dir_all(&base).unwrap();
        let book = parse_fb2_bytes(sample_fb2().as_bytes(), "Fallback", &base).unwrap();
        assert_eq!(book.title, "Test & Book");
        assert_eq!(book.author, "Ada Middle Lovelace, Second Author");
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[0].title, "Chapter One");
        assert_eq!(book.chapters[1].title, "Chapter Two");

        let first = &book.chapters[0];
        assert!(first.html.contains("<h2>Chapter One</h2>"));
        assert!(first.html.contains("<em>world</em>"));
        assert!(first.html.contains("<strong>friends</strong>"));
        assert!(first.html.contains("<a href=\"https://example.com\">Link</a>"));
        assert!(first.html.contains("fb2-image-cover.png"));
        assert!(first.html.contains("<h3>Nested</h3>"));
        assert!(first.html.contains("Nested text"));
        assert!(base.join("fb2-image-cover.png").is_file());

        let second = &book.chapters[1];
        assert!(second.html.contains("<div class=\"poem\">"));
        assert!(second.html.contains("<p class=\"verse\">Roses are red</p>"));
        assert!(second.html.contains("<td colspan=\"2\">Cell</td>"));
        assert!(first.base_dir.is_absolute());
    }

    #[test]
    fn handles_windows_1251_declared_encoding() {
        let xml = r#"<?xml version="1.0" encoding="windows-1251"?><FictionBook><description><title-info><book-title>Книга</book-title></title-info></description><body><section><title>Глава</title><p>Текст</p></section></body></FictionBook>"#;
        let encoding = encoding_for_label("windows-1251");
        let (encoded, _, _) = encoding.encode(xml);
        let dir = TempDir::new().unwrap();
        let base = dir.path().join("out");
        fs::create_dir_all(&base).unwrap();
        let book = parse_fb2_bytes(&encoded, "Fallback", &base).unwrap();
        assert_eq!(book.title, "Книга");
        assert_eq!(book.chapters[0].title, "Глава");
        assert!(book.chapters[0].html.contains("Текст"));
    }

    #[test]
    fn malformed_fb2_returns_error() {
        let dir = TempDir::new().unwrap();
        let base = dir.path().join("out");
        fs::create_dir_all(&base).unwrap();
        let result = parse_fb2_bytes(b"<FictionBook><body><p>broken", "x", &base);
        assert!(matches!(result, Err(FormatError::InvalidFormat(_))));
    }

    #[test]
    fn wrong_root_returns_error() {
        let dir = TempDir::new().unwrap();
        let base = dir.path().join("out");
        fs::create_dir_all(&base).unwrap();
        let result = parse_fb2_bytes(b"<html><body>no</body></html>", "x", &base);
        assert!(matches!(result, Err(FormatError::InvalidFormat(_))));
    }

    #[test]
    fn open_fb2_and_open_fbz() {
        let dir = TempDir::new().unwrap();
        let fb2_path = dir.path().join("book.fb2");
        fs::write(&fb2_path, sample_fb2()).unwrap();
        let book = open_fb2(&fb2_path, &dir.path().join("fb2-out")).unwrap();
        assert_eq!(book.title, "Test & Book");
        assert_eq!(book.chapters.len(), 2);
        assert!(dir
            .path()
            .join("fb2-out")
            .join(&book.chapters[0].href)
            .is_file());

        let fbz_path = dir.path().join("book.fbz");
        {
            let file = fs::File::create(&fbz_path).unwrap();
            let mut writer = ZipWriter::new(file);
            writer
                .start_file("content/MyBook.fb2", FileOptions::default())
                .unwrap();
            writer.write_all(sample_fb2().as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let book = open_fbz(&fbz_path, &dir.path().join("fbz-out")).unwrap();
        assert_eq!(book.title, "Test & Book");
        assert_eq!(book.chapters.len(), 2);
    }

    #[test]
    fn open_fbz_without_fb2_returns_no_content() {
        let dir = TempDir::new().unwrap();
        let fbz_path = dir.path().join("empty.fbz");
        {
            let file = fs::File::create(&fbz_path).unwrap();
            let mut writer = ZipWriter::new(file);
            writer
                .start_file("readme.txt", FileOptions::default())
                .unwrap();
            writer.write_all(b"nothing here").unwrap();
            writer.finish().unwrap();
        }
        let result = open_fbz(&fbz_path, &dir.path().join("out"));
        assert!(matches!(result, Err(FormatError::NoContent(_))));
    }

    #[test]
    fn chapter_files_are_written_with_wrapping_document() {
        use crate::text::{wrap_xhtml, write_chapter_file};

        let dir = TempDir::new().unwrap();
        let base = dir.path().join("out");
        fs::create_dir_all(&base).unwrap();
        let book = parse_fb2_bytes(sample_fb2().as_bytes(), "Fallback", &base).unwrap();
        let html = wrap_xhtml(&book.chapters[0].title, "<p>x</p>");
        write_chapter_file(&base, "test.xhtml", &html).unwrap();
        assert!(base.join("test.xhtml").is_file());
        assert!(book.chapters[0].html.starts_with("<!DOCTYPE html>"));
    }
}
