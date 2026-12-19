//! OPF spine parsing

use crate::OpfPackage;

/// Parsed spine with item references in reading order
#[derive(Debug, Clone, PartialEq)]
pub struct Spine {
    /// Item references in reading order
    pub itemrefs: Vec<SpineItemRef>,
    /// Page progression direction
    pub page_progression_direction: Option<String>,
}

/// Spine item reference
#[derive(Debug, Clone, PartialEq)]
pub struct SpineItemRef {
    /// Manifest item ID reference
    pub idref: String,
    /// Whether this item is part of the primary reading order
    pub linear: bool,
    /// Properties (e.g., "rendition:layout-pre-paginated")
    pub properties: Option<String>,
    /// Optional ID for the itemref itself
    pub id: Option<String>,
}

impl Spine {
    /// Build spine from OPF package
    pub fn from_opf(opf: &OpfPackage) -> Self {
        Self {
            itemrefs: opf
                .spine
                .itemrefs
                .iter()
                .map(|itemref| SpineItemRef {
                    idref: itemref.idref.clone(),
                    linear: itemref.linear,
                    properties: itemref.properties.clone(),
                    id: itemref.id.clone(),
                })
                .collect(),
            page_progression_direction: opf.spine.page_progression_direction.clone(),
        }
    }

    /// Get only linear (primary reading order) itemrefs
    pub fn linear_itemrefs(&self) -> Vec<&SpineItemRef> {
        self.itemrefs.iter().filter(|ir| ir.linear).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OpfPackage;
    use std::io::Write;

    #[test]
    fn test_spine_from_opf() {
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
    <item id="cover" href="cover.xhtml" media-type="application/xhtml+xml" properties="cover"/>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="ch2.xhtml" media-type="application/xhtml+xml"/>
    <item id="notes" href="notes.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine page-progression-direction="ltr">
    <itemref idref="cover" linear="no"/>
    <itemref idref="ch1" linear="yes"/>
    <itemref idref="ch2" linear="yes"/>
    <itemref idref="notes" linear="no"/>
  </spine>
</package>"#,
        )
        .unwrap();

        let opf = OpfPackage::parse(&opf_path).unwrap();
        let spine = Spine::from_opf(&opf);

        assert_eq!(spine.itemrefs.len(), 4);
        assert_eq!(spine.linear_itemrefs().len(), 2);
        assert_eq!(spine.linear_itemrefs()[0].idref, "ch1");
        assert_eq!(spine.linear_itemrefs()[1].idref, "ch2");
        assert_eq!(spine.page_progression_direction, Some("ltr".to_string()));
    }
}