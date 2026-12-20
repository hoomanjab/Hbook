//! OPF manifest parsing

use std::collections::HashMap;
use xmltree::Element;
use crate::OpfPackage;

/// Manifest mapping item ID to (href, media-type)
#[derive(Debug, Clone, Default)]
pub struct Manifest(pub HashMap<String, (String, String)>);

impl Manifest {
    /// Build manifest from OPF package
    pub fn from_opf(opf: &OpfPackage) -> Self {
        let mut manifest = HashMap::new();

        for item in &opf.manifest_items {
            manifest.insert(item.id.clone(), (item.href.clone(), item.media_type.clone()));
        }

        Self(manifest)
    }
}

impl std::ops::Deref for Manifest {
    type Target = HashMap<String, (String, String)>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Manifest {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// OPF manifest item
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestItem {
    /// Unique manifest item identifier
    pub id: String,
    /// Path to the resource, relative to the OPF file
    pub href: String,
    /// MIME media type of the resource
    pub media_type: String,
    /// Space-separated EPUB 3 properties
    pub properties: Option<String>,
    /// Fallback manifest item ID
    pub fallback: Option<String>,
    /// Media overlay manifest item ID
    pub media_overlay: Option<String>,
}

impl ManifestItem {
    /// Parse manifest item from XML element
    pub fn from_element(elem: &Element) -> Option<Self> {
        let id = elem.attributes.get("id")?.trim().to_string();
        let href = elem.attributes.get("href")?.trim().to_string();
        if id.is_empty() || href.is_empty() {
            return None;
        }
        // Some EPUBs omit media-type or leave it empty; callers also check
        // the href extension, so an empty string is preferred over dropping
        // the item from the manifest entirely.
        let media_type = elem
            .attributes
            .get("media-type")
            .map(|value| value.trim().to_string())
            .unwrap_or_default();

        Some(Self {
            id,
            href,
            media_type,
            properties: elem.attributes.get("properties").cloned(),
            fallback: elem.attributes.get("fallback").cloned(),
            media_overlay: elem.attributes.get("media-overlay").cloned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OpfPackage;
    use std::io::Write;

    #[test]
    fn test_manifest_from_opf() {
        let dir = tempfile::tempdir().unwrap();
        let opf_path = dir.path().join("content.opf");
        let mut file = std::fs::File::create(&opf_path).unwrap();
        file.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<package version="3.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test</dc:title>
    <dc:identifier id="bookid">test</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="ch2.xhtml" media-type="application/xhtml+xml"/>
    <item id="css" href="style.css" media-type="text/css"/>
    <item id="cover" href="cover.jpg" media-type="image/jpeg"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
  </spine>
</package>"#,
        )
        .unwrap();

        let opf = OpfPackage::parse(&opf_path).unwrap();
        let manifest = Manifest::from_opf(&opf);

        assert_eq!(manifest.len(), 4);
        assert_eq!(manifest.get("ch1"), Some(&("ch1.xhtml".to_string(), "application/xhtml+xml".to_string())));
        assert_eq!(manifest.get("css"), Some(&("style.css".to_string(), "text/css".to_string())));
    }
}