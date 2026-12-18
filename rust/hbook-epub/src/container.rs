//! EPUB container.xml parsing

use std::path::Path;
use xmltree::{Element, XMLNode};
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
        let file = std::fs::File::open(path)?;
        let root = Element::parse(file)?;

        // Verify root element
        if root.name != "container" {
            return Err(EpubError::InvalidStructure(
                "container.xml root element is not <container>".to_string(),
            ));
        }

        let mut rootfiles = Vec::new();

        // Find rootfiles element
        for child in &root.children {
            if let XMLNode::Element(elem) = child {
                if elem.name == "rootfiles" {
                    for rootfile_child in &elem.children {
                        if let XMLNode::Element(rf_elem) = rootfile_child {
                            if rf_elem.name == "rootfile" {
                                let full_path = rf_elem
                                    .attributes
                                    .get("full-path")
                                    .cloned()
                                    .ok_or_else(|| {
                                        EpubError::InvalidStructure(
                                            "rootfile missing full-path attribute".to_string(),
                                        )
                                    })?;

                                let media_type = rf_elem
                                    .attributes
                                    .get("media-type")
                                    .cloned()
                                    .unwrap_or_else(|| {
                                        "application/oebps-package+xml".to_string()
                                    });

                                rootfiles.push(Rootfile {
                                    full_path,
                                    media_type,
                                });
                            }
                        }
                    }
                }
            }
        }

        if rootfiles.is_empty() {
            return Err(EpubError::InvalidStructure(
                "No rootfile elements found in container.xml".to_string(),
            ));
        }

        Ok(Self { rootfiles })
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
}