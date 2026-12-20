//! OPF (Open Packaging Format) package document parsing

use std::path::Path;
use xmltree::{Element, XMLNode};
use crate::xml;
use crate::{EpubError, Result, ManifestItem};

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Collect all descendant text content of an element.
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

/// Parsed OPF package document
#[derive(Debug, Clone, PartialEq)]
pub struct OpfPackage {
    /// Package version (2.0 or 3.0)
    pub version: String,
    /// Unique identifier
    pub unique_identifier: String,
    /// Metadata section
    pub metadata: Metadata,
    /// Manifest items
    pub manifest_items: Vec<ManifestItem>,
    /// Spine item references
    pub spine: SpineData,
    /// Guide (EPUB 2) or landmarks (EPUB 3)
    pub guide: Vec<GuideReference>,
}

/// OPF metadata
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Metadata {
    /// Book title
    pub title: Option<String>,
    /// Book creator/author
    pub creator: Option<String>,
    /// Language
    pub language: Option<String>,
    /// Identifier
    pub identifier: Option<String>,
    /// Publisher
    pub publisher: Option<String>,
    /// Publication date
    pub date: Option<String>,
    /// Description
    pub description: Option<String>,
    /// Subject/tags
    pub subject: Vec<String>,
    /// Contributors
    pub contributor: Vec<String>,
    /// Rights
    pub rights: Option<String>,
    /// Cover image ID reference
    pub cover_id: Option<String>,
}

/// Spine data
#[derive(Debug, Clone, PartialEq)]
pub struct SpineData {
    /// Default page progression direction
    pub page_progression_direction: Option<String>,
    /// Item references in reading order
    pub itemrefs: Vec<SpineItemRef>,
}

/// Spine item reference
#[derive(Debug, Clone, PartialEq)]
pub struct SpineItemRef {
    /// Manifest item ID reference
    pub idref: String,
    /// Linear (true = primary reading order, false = supplementary)
    pub linear: bool,
    /// Properties
    pub properties: Option<String>,
    /// ID
    pub id: Option<String>,
}

/// Guide reference (EPUB 2) or landmark (EPUB 3)
#[derive(Debug, Clone, PartialEq)]
pub struct GuideReference {
    /// Reference type (for example `cover` or `toc`)
    pub type_: String,
    /// Human-readable title of the reference
    pub title: String,
    /// Target href of the reference
    pub href: String,
}

impl OpfPackage {
    /// Parse OPF package from file
    pub fn parse<P: AsRef<Path>>(path: P) -> Result<Self> {
        let root = xml::parse_file(path)?;

        // Verify root element
        if local_name(&root.name) != "package" {
            return Err(EpubError::InvalidStructure(
                "OPF root element is not <package>".to_string(),
            ));
        }

        let version = root
            .attributes
            .get("version")
            .cloned()
            .unwrap_or_else(|| "3.0".to_string());

        let unique_identifier = root
            .attributes
            .get("unique-identifier")
            .cloned()
            .unwrap_or_default();

        // Parse children
        let mut metadata = Metadata::default();
        let mut manifest_items = Vec::new();
        let mut spine = SpineData {
            page_progression_direction: None,
            itemrefs: Vec::new(),
        };
        let mut guide = Vec::new();

        for child in &root.children {
            if let XMLNode::Element(elem) = child {
                match local_name(&elem.name) {
                    "metadata" => {
                        if let Ok(parsed) = Self::parse_metadata(elem) {
                            metadata = parsed;
                        }
                    }
                    "manifest" => manifest_items = Self::parse_manifest(elem)?,
                    "spine" => spine = Self::parse_spine(elem)?,
                    "guide" => guide = Self::parse_guide(elem)?,
                    "landmarks" => guide = Self::parse_landmarks(elem)?,
                    _ => {}
                }
            }
        }

        Ok(Self {
            version,
            unique_identifier,
            metadata,
            manifest_items,
            spine,
            guide,
        })
    }

    /// Parse metadata section
    fn parse_metadata(elem: &Element) -> Result<Metadata> {
        let mut metadata = Metadata::default();
        let mut titles: Vec<String> = Vec::new();
        let mut creators: Vec<String> = Vec::new();

        for child in &elem.children {
            if let XMLNode::Element(child_elem) = child {
                // Handle namespaced elements (dc:title, etc.)
                let local_name = local_name(&child_elem.name);

                let text = element_text(child_elem);
                let trimmed = text.trim().to_string();
                if trimmed.is_empty() {
                    if local_name == "meta" {
                        if let Some(cover) = meta_cover_id(child_elem) {
                            metadata.cover_id = Some(cover);
                        }
                    }
                    continue;
                }

                match local_name {
                    "title" => titles.push(trimmed),
                    "creator" => creators.push(trimmed),
                    "language" => {
                        if metadata.language.is_none() {
                            metadata.language = Some(trimmed);
                        }
                    }
                    "identifier" => {
                        if metadata.identifier.is_none() {
                            metadata.identifier = Some(trimmed);
                        }
                    }
                    "publisher" => {
                        if metadata.publisher.is_none() {
                            metadata.publisher = Some(trimmed);
                        }
                    }
                    "date" => {
                        if metadata.date.is_none() {
                            metadata.date = Some(trimmed);
                        }
                    }
                    "description" => {
                        if metadata.description.is_none() {
                            metadata.description = Some(trimmed);
                        }
                    }
                    "subject" => metadata.subject.push(trimmed),
                    "contributor" => metadata.contributor.push(trimmed),
                    "rights" => {
                        if metadata.rights.is_none() {
                            metadata.rights = Some(trimmed);
                        }
                    }
                    "cover" => {
                        if let Some(cover) = meta_cover_id(child_elem) {
                            metadata.cover_id = Some(cover);
                        }
                    }
                    "meta" => {
                        if let Some(cover) = meta_cover_id(child_elem) {
                            metadata.cover_id = Some(cover);
                        }
                    }
                    _ => {}
                }
            }
        }

        if let Some(title) = titles.into_iter().next() {
            metadata.title = Some(title);
        }
        if !creators.is_empty() {
            metadata.creator = Some(creators.join(", "));
        }

        Ok(metadata)
    }

    /// Parse manifest section
    fn parse_manifest(elem: &Element) -> Result<Vec<ManifestItem>> {
        let mut items = Vec::new();

        for child in &elem.children {
            if let XMLNode::Element(item_elem) = child {
                if local_name(&item_elem.name) == "item" {
                    if let Some(item) = ManifestItem::from_element(item_elem) {
                        items.push(item);
                    }
                }
            }
        }

        Ok(items)
    }

    /// Parse spine section
    fn parse_spine(elem: &Element) -> Result<SpineData> {
        let mut spine = SpineData {
            page_progression_direction: elem
                .attributes
                .get("page-progression-direction")
                .cloned(),
            itemrefs: Vec::new(),
        };

        for child in &elem.children {
            if let XMLNode::Element(itemref_elem) = child {
                if local_name(&itemref_elem.name) == "itemref" {
                    let Some(idref) = itemref_elem
                        .attributes
                        .get("idref")
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                    else {
                        // Skip malformed itemref instead of rejecting the book.
                        log::warn!("Skipping OPF spine itemref without idref");
                        continue;
                    };

                    let linear = itemref_elem
                        .attributes
                        .get("linear")
                        .map(|v| {
                            let value = v.trim().to_ascii_lowercase();
                            value == "yes" || value == "true"
                        })
                        .unwrap_or(true);

                    spine.itemrefs.push(SpineItemRef {
                        idref,
                        linear,
                        properties: itemref_elem.attributes.get("properties").cloned(),
                        id: itemref_elem.attributes.get("id").cloned(),
                    });
                }
            }
        }

        Ok(spine)
    }

    /// Parse guide section (EPUB 2)
    fn parse_guide(elem: &Element) -> Result<Vec<GuideReference>> {
        let mut guide = Vec::new();

        for child in &elem.children {
            if let XMLNode::Element(ref_elem) = child {
                if local_name(&ref_elem.name) == "reference" {
                    let type_ = ref_elem
                        .attributes
                        .get("type")
                        .cloned()
                        .unwrap_or_default();
                    let title = ref_elem
                        .attributes
                        .get("title")
                        .cloned()
                        .unwrap_or_default();
                    let href = ref_elem
                        .attributes
                        .get("href")
                        .cloned()
                        .unwrap_or_default();

                    guide.push(GuideReference { type_, title, href });
                }
            }
        }

        Ok(guide)
    }

    /// Parse landmarks section (EPUB 3 nav)
    fn parse_landmarks(elem: &Element) -> Result<Vec<GuideReference>> {
        let mut guide = Vec::new();

        for child in &elem.children {
            if let XMLNode::Element(landmark_elem) = child {
                let type_ = landmark_elem
                    .attributes
                    .get("type")
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
                    .or_else(|| {
                        landmark_elem
                            .attributes
                            .get("epub:type")
                            .map(|v| v.trim().to_string())
                            .filter(|v| !v.is_empty())
                    })
                    .unwrap_or_default();
                let title = landmark_elem
                    .attributes
                    .get("title")
                    .cloned()
                    .unwrap_or_default();
                let href = landmark_elem
                    .attributes
                    .get("href")
                    .cloned()
                    .unwrap_or_default();
                if !href.is_empty() {
                    guide.push(GuideReference { type_, title, href });
                }
                // EPUB 3 landmarks nest the anchors inside <li> elements.
                for nested in &landmark_elem.children {
                    if let XMLNode::Element(nested_elem) = nested {
                        let href = nested_elem
                            .attributes
                            .get("href")
                            .cloned()
                            .unwrap_or_default();
                        if href.is_empty() {
                            continue;
                        }
                        let type_ = nested_elem
                            .attributes
                            .get("type")
                            .cloned()
                            .or_else(|| nested_elem.attributes.get("epub:type").cloned())
                            .unwrap_or_default();
                        let title = element_text(nested_elem).trim().to_string();
                        guide.push(GuideReference { type_, title, href });
                    }
                }
            }
        }

        Ok(guide)
    }
}

/// Extract a cover image manifest ID from an OPF `<meta>` or `<cover>` element.
fn meta_cover_id(elem: &Element) -> Option<String> {
    let name = elem.attributes.get("name").map(String::as_str)?;
    if name != "cover" {
        return None;
    }
    elem.attributes
        .get("content")
        .or_else(|| elem.attributes.get("value"))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_parse_opf_v3() {
        let dir = tempfile::tempdir().unwrap();
        let opf_path = dir.path().join("content.opf");
        let mut file = std::fs::File::create(&opf_path).unwrap();
        file.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test Book</dc:title>
    <dc:creator>Test Author</dc:creator>
    <dc:identifier id="bookid">urn:uuid:test123</dc:identifier>
    <dc:language>en</dc:language>
    <dc:publisher>Test Publisher</dc:publisher>
    <dc:date>2024-01-01</dc:date>
    <dc:description>A test book</dc:description>
    <dc:subject>Fiction</dc:subject>
    <dc:subject>Sci-Fi</dc:subject>
    <meta name="cover" content="cover-image"/>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="ch2.xhtml" media-type="application/xhtml+xml"/>
    <item id="css" href="style.css" media-type="text/css"/>
    <item id="cover-image" href="cover.jpg" media-type="image/jpeg"/>
  </manifest>
  <spine page-progression-direction="ltr">
    <itemref idref="ch1" linear="yes"/>
    <itemref idref="ch2" linear="yes"/>
  </spine>
  <guide>
    <reference type="cover" title="Cover" href="cover.jpg"/>
  </guide>
</package>"#,
        )
        .unwrap();

        let opf = OpfPackage::parse(&opf_path).unwrap();

        assert_eq!(opf.version, "3.0");
        assert_eq!(opf.unique_identifier, "bookid");
        assert_eq!(opf.metadata.title, Some("Test Book".to_string()));
        assert_eq!(opf.metadata.creator, Some("Test Author".to_string()));
        assert_eq!(opf.metadata.language, Some("en".to_string()));
        assert_eq!(opf.metadata.publisher, Some("Test Publisher".to_string()));
        assert_eq!(opf.metadata.date, Some("2024-01-01".to_string()));
        assert_eq!(opf.metadata.description, Some("A test book".to_string()));
        assert_eq!(opf.metadata.subject, vec!["Fiction", "Sci-Fi"]);
        assert_eq!(opf.metadata.cover_id, Some("cover-image".to_string()));
        assert_eq!(opf.manifest_items.len(), 4);
        assert_eq!(opf.spine.itemrefs.len(), 2);
        assert_eq!(opf.spine.page_progression_direction, Some("ltr".to_string()));
        assert_eq!(opf.guide.len(), 1);
    }

    #[test]
    fn test_parse_opf_v2() {
        let dir = tempfile::tempdir().unwrap();
        let opf_path = dir.path().join("content.opf");
        let mut file = std::fs::File::create(&opf_path).unwrap();
        file.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="2.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>EPUB 2 Book</dc:title>
    <dc:creator>EPUB 2 Author</dc:creator>
    <dc:identifier id="bookid">test2</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"#,
        )
        .unwrap();

        let opf = OpfPackage::parse(&opf_path).unwrap();

        assert_eq!(opf.version, "2.0");
        assert_eq!(opf.metadata.title, Some("EPUB 2 Book".to_string()));
        assert_eq!(opf.spine.page_progression_direction, None);
    }
}