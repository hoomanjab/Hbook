//! EPUB container.xml parsing

use std::path::Path;
use xmltree::{Element, XMLNode};
use crate::xml;
use crate::{EpubError, Result};

/// Represents the container.xml file which points to the OPF package document
#[derive(Debug, Clone, PartialEq)]
pub struct Container {
    /// List of rootfiles (typically just one)
    pub rootfiles: Vec<Rootfile>,
}

/// A rootfile entry in container.xml
#[derive(Debug, Clone, PartialEq)]
pub struct Rootfile {
    /// Full path to the OPF file relative to EPUB root
    pub full_path: String,
    /// Media type (should be application/oebps-package+xml)
    pub media_type: String,
}

impl Container {
    /// Parse container.xml from the given path
    pub fn parse<P: AsRef<Path>>(path: P) -> Result<Self> {
        let root = xml::parse_file(path)?;

        // Verify root element (xmltree exposes local names without prefixes)
        if local_name(&root.name) != "container" {
            return Err(EpubError::InvalidStructure(
                "container.xml root element is not <container>".to_string(),
            ));
        }

        let mut rootfiles = Vec::new();

        // Walk descendants so namespace prefixes or unexpected wrapper
        // elements do not hide the <rootfile> entries.
        collect_rootfiles(&root, &mut rootfiles);

        if rootfiles.is_empty() {
            return Err(EpubError::InvalidStructure(
                "No rootfile elements found in container.xml".to_string(),
            ));
        }

        Ok(Self { rootfiles })
    }
}

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn collect_rootfiles(elem: &Element, out: &mut Vec<Rootfile>) {
    for child in &elem.children {
        if let XMLNode::Element(child_elem) = child {
            if local_name(&child_elem.name) == "rootfile" {
                let full_path = child_elem
                    .attributes
                    .get("full-path")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if let Some(full_path) = full_path {
                    let media_type = child_elem
                        .attributes
                        .get("media-type")
                        .cloned()
                        .unwrap_or_else(|| "application/oebps-package+xml".to_string());
                    out.push(Rootfile {
                        full_path,
                        media_type,
                    });
                    continue;
                }
            }
            collect_rootfiles(child_elem, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_parse_container() {
        let dir = tempfile::tempdir().unwrap();
        let container_path = dir.path().join("container.xml");
        let mut file = std::fs::File::create(&container_path).unwrap();
        file.write_all(
            br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
        )
        .unwrap();

        let container = Container::parse(&container_path).unwrap();
        assert_eq!(container.rootfiles.len(), 1);
        assert_eq!(container.rootfiles[0].full_path, "OEBPS/content.opf");
        assert_eq!(
            container.rootfiles[0].media_type,
            "application/oebps-package+xml"
        );
    }

    #[test]
    fn test_parse_multiple_rootfiles() {
        let dir = tempfile::tempdir().unwrap();
        let container_path = dir.path().join("container.xml");
        let mut file = std::fs::File::create(&container_path).unwrap();
        file.write_all(
            br#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
    <rootfile full-path="OEBPS/content2.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
        )
        .unwrap();

        let container = Container::parse(&container_path).unwrap();
        assert_eq!(container.rootfiles.len(), 2);
    }

    #[test]
    fn test_parse_prefixed_container_with_bom() {
        let dir = tempfile::tempdir().unwrap();
        let container_path = dir.path().join("container.xml");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(
            br#"<?xml version="1.0"?>
<ocf:container version="1.0" xmlns:ocf="urn:oasis:names:tc:opendocument:xmlns:container">
  <ocf:rootfiles>
    <ocf:rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </ocf:rootfiles>
</ocf:container>"#,
        );
        std::fs::write(&container_path, bytes).unwrap();

        let container = Container::parse(&container_path).unwrap();
        assert_eq!(container.rootfiles.len(), 1);
        assert_eq!(container.rootfiles[0].full_path, "OEBPS/content.opf");
    }
}
