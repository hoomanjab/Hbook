//! Comic book archive (`.cbz`) parser.

use std::cmp::Ordering;
use std::path::Path;

use crate::detect::is_comic_image_name;
use crate::html::escape_html;
use crate::text::{wrap_xhtml, write_chapter_file};
use crate::ziputil::{
    extract_zip_entry, map_zip_error, open_zip, safe_relative_path, MAX_IMAGE_BYTES,
};
use crate::{file_stem_title, prepare_extract_dir, FormatError, ParsedBook, ParsedChapter};

/// Natural, case-insensitive comparison that orders embedded digit runs
/// numerically (so `page2` comes before `page10`).
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a_lower = a.to_ascii_lowercase();
    let b_lower = b.to_ascii_lowercase();
    let ab = a_lower.as_bytes();
    let bb = b_lower.as_bytes();
    let mut i = 0usize;
    let mut j = 0usize;

    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let start_i = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let start_b = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let digits_a = &a_lower[start_i..i];
            let digits_b = &b_lower[start_b..j];
            let stripped_a = digits_a.trim_start_matches('0');
            let stripped_b = digits_b.trim_start_matches('0');
            let ord = stripped_a
                .len()
                .cmp(&stripped_b.len())
                .then_with(|| stripped_a.as_bytes().cmp(stripped_b.as_bytes()));
            if ord != Ordering::Equal {
                return ord;
            }
            let pad_ord = digits_a.len().cmp(&digits_b.len());
            if pad_ord != Ordering::Equal {
                return pad_ord;
            }
        } else {
            let ord = ab[i].cmp(&bb[j]);
            if ord != Ordering::Equal {
                return ord;
            }
            i += 1;
            j += 1;
        }
    }
    let remaining_a = ab.len().saturating_sub(i);
    let remaining_b = bb.len().saturating_sub(j);
    remaining_a.cmp(&remaining_b)
}

/// Archive entry selected as one comic page.
struct PageEntry {
    /// Full archive entry name.
    name: String,
    /// Index inside the ZIP archive.
    index: usize,
    /// Lowercase file extension without the dot.
    extension: String,
}

/// Return the final path component of an archive entry name.
fn base_file_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// Skip macOS resource-fork metadata entries.
fn is_metadata_entry(name: &str) -> bool {
    let lower = name.replace('\\', "/").to_ascii_lowercase();
    if lower.starts_with("__macosx/") || lower.contains("/__macosx/") {
        return true;
    }
    lower
        .rsplit('/')
        .next()
        .is_some_and(|file_name| file_name.starts_with("._"))
}

/// Open a comic book ZIP archive (`.cbz`) containing page images.
pub fn open_comic_zip(path: &Path, extract_dir: &Path) -> Result<ParsedBook, FormatError> {
    let base_dir = prepare_extract_dir(extract_dir)?;
    let mut archive = open_zip(path)?;
    let mut pages: Vec<PageEntry> = Vec::new();

    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if is_metadata_entry(&name) {
            continue;
        }
        if safe_relative_path(&name).is_err() {
            log::warn!("CBZ: ignoring unsafe archive entry name '{name}'");
            continue;
        }
        if !is_comic_image_name(&name) {
            continue;
        }
        let extension = Path::new(&name)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_else(|| "jpg".to_string());
        pages.push(PageEntry {
            name,
            index,
            extension,
        });
    }

    if pages.is_empty() {
        return Err(FormatError::NoContent(
            "CBZ archive contains no readable page images".to_string(),
        ));
    }

    pages.sort_by(|a, b| {
        natural_cmp(base_file_name(&a.name), base_file_name(&b.name))
            .then_with(|| natural_cmp(&a.name, &b.name))
    });

    let book_title = file_stem_title(path);
    let mut body_html = String::new();
    let mut page_files = Vec::with_capacity(pages.len());

    for (page_index, page) in pages.iter().enumerate() {
        let number = page_index + 1;
        let file_name = format!("comic-page-{number:04}.{}", page.extension);
        let destination = base_dir.join(&file_name);
        let mut entry = archive.by_index(page.index).map_err(map_zip_error)?;
        extract_zip_entry(&mut entry, &destination, MAX_IMAGE_BYTES)?;
        body_html.push_str(&format!(
            "<div class=\"comic-page\"><img src=\"{}\" alt=\"Page {}\"/></div>\n",
            escape_html(&file_name),
            number
        ));
        page_files.push(file_name);
    }

    let href = "comic.xhtml".to_string();
    let html = wrap_xhtml(&book_title, &body_html);
    write_chapter_file(&base_dir, &href, &html)?;

    let chapter = ParsedChapter {
        id: "comic".to_string(),
        href,
        title: book_title.clone(),
        html,
        base_dir: base_dir.clone(),
    };

    log::debug!("CBZ: extracted {} pages", page_files.len());
    Ok(ParsedBook {
        title: book_title,
        author: String::new(),
        chapters: vec![chapter],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use tempfile::TempDir;
    use zip::write::FileOptions;
    use zip::ZipWriter;

    fn write_zip(dir: &TempDir, name: &str, entries: &[(&str, &[u8])]) -> std::path::PathBuf {
        let path = dir.path().join(name);
        let file = fs::File::create(&path).unwrap();
        let mut writer = ZipWriter::new(file);
        for (entry_name, bytes) in entries {
            writer
                .start_file(*entry_name, FileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
        path
    }

    #[test]
    fn natural_cmp_orders_numbers_numerically() {
        assert_eq!(natural_cmp("page2.jpg", "page10.jpg"), Ordering::Less);
        assert_eq!(natural_cmp("Page10.jpg", "page2.jpg"), Ordering::Greater);
        assert_eq!(natural_cmp("a001.png", "a1.png"), Ordering::Greater);
        assert_eq!(natural_cmp("img", "img"), Ordering::Equal);
        assert_eq!(natural_cmp("a.jpg", "b.jpg"), Ordering::Less);
    }

    #[test]
    fn sorts_extracts_and_builds_comic_html() {
        let dir = TempDir::new().unwrap();
        let cbz = write_zip(
            &dir,
            "My Comic.cbz",
            &[
                ("page10.jpg", b"ten"),
                ("chapters/Page2.png", b"two"),
                ("page1.gif", b"one"),
                ("page03.webp", b"three"),
                ("notes.txt", b"not an image"),
                ("__MACOSX/._page1.gif", b"metadata"),
                ("../evil.jpg", b"evil"),
            ],
        );
        let out_dir = dir.path().join("out");
        let book = open_comic_zip(&cbz, &out_dir).unwrap();
        assert_eq!(book.title, "My Comic");
        assert_eq!(book.author, "");
        assert_eq!(book.chapters.len(), 1);

        let chapter = &book.chapters[0];
        let expected = [
            "comic-page-0001.gif",
            "comic-page-0002.png",
            "comic-page-0003.webp",
            "comic-page-0004.jpg",
        ];
        for file_name in expected {
            assert!(out_dir.join(file_name).is_file(), "missing {file_name}");
        }
        let pos1 = chapter.html.find("comic-page-0001.gif").unwrap();
        let pos2 = chapter.html.find("comic-page-0002.png").unwrap();
        let pos3 = chapter.html.find("comic-page-0003.webp").unwrap();
        let pos4 = chapter.html.find("comic-page-0004.jpg").unwrap();
        assert!(pos1 < pos2 && pos2 < pos3 && pos3 < pos4);
        assert!(chapter.html.contains("class=\"comic-page\""));
        assert!(book
            .chapters
            .iter()
            .all(|chapter| chapter.base_dir.is_absolute()));
        assert!(!out_dir.join("comic-page-0005.jpg").exists());
        assert!(!dir.path().join("evil.jpg").exists());
        assert_eq!(fs::read(out_dir.join("comic-page-0001.gif")).unwrap(), b"one");
    }

    #[test]
    fn rejects_archive_without_images() {
        let dir = TempDir::new().unwrap();
        let cbz = write_zip(&dir, "empty.cbz", &[("readme.txt", b"no pages")]);
        let result = open_comic_zip(&cbz, &dir.path().join("out"));
        assert!(matches!(result, Err(FormatError::NoContent(_))));
    }

    #[test]
    fn rejects_invalid_archive() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("broken.cbz");
        fs::write(&path, b"not a zip archive").unwrap();
        let result = open_comic_zip(&path, &dir.path().join("out"));
        assert!(matches!(result, Err(FormatError::InvalidArchive(_))));
        assert!(crate::ziputil::safe_relative_path("../evil.jpg").is_err());
    }
}
