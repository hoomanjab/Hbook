//! Safe ZIP helpers shared by the FBZ and comic archive parsers.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use zip::result::ZipError;
use zip::ZipArchive;

use crate::FormatError;

/// Maximum size accepted for an FB2 document inside an FBZ archive.
pub(crate) const MAX_FB2_BYTES: u64 = 128 * 1024 * 1024;

/// Maximum size accepted for one extracted image.
pub(crate) const MAX_IMAGE_BYTES: u64 = 128 * 1024 * 1024;

/// Convert a `zip` crate error into a user-facing [`FormatError`].
pub(crate) fn map_zip_error(err: ZipError) -> FormatError {
    match err {
        ZipError::Io(io_err) => FormatError::Io(io_err),
        ZipError::InvalidArchive(msg) => FormatError::InvalidArchive(msg.to_string()),
        ZipError::UnsupportedArchive(msg) => {
            if msg == ZipError::PASSWORD_REQUIRED {
                FormatError::Drm("ZIP archive is password protected".to_string())
            } else {
                FormatError::UnsupportedCompression(msg.to_string())
            }
        }
        ZipError::FileNotFound => {
            FormatError::InvalidArchive("requested file not found in archive".to_string())
        }
    }
}

/// Open a ZIP archive from disk.
pub(crate) fn open_zip(path: &Path) -> Result<ZipArchive<File>, FormatError> {
    let file = File::open(path)?;
    ZipArchive::new(file).map_err(map_zip_error)
}

/// Validate an archive entry name and turn it into a safe relative path.
///
/// Rejects absolute paths, drive prefixes, NUL bytes and any `..` component.
/// Both `/` and `\` are treated as separators.
pub(crate) fn safe_relative_path(name: &str) -> Result<PathBuf, FormatError> {
    if name.is_empty() || name.contains('\0') {
        return Err(FormatError::InvalidArchive(
            "archive entry has an empty or invalid name".to_string(),
        ));
    }
    let bytes = name.as_bytes();
    if matches!(bytes.first(), Some(b'/') | Some(b'\\')) {
        return Err(FormatError::InvalidArchive(format!(
            "archive entry uses an absolute path: {name}"
        )));
    }
    if bytes.len() >= 2 && bytes[1] == b':' {
        return Err(FormatError::InvalidArchive(format!(
            "archive entry uses a drive prefix: {name}"
        )));
    }

    let mut out = PathBuf::new();
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(FormatError::InvalidArchive(format!(
                "archive entry attempts path traversal: {name}"
            )));
        }
        if part.contains(':') {
            return Err(FormatError::InvalidArchive(format!(
                "archive entry contains an invalid path component: {name}"
            )));
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        return Err(FormatError::InvalidArchive(format!(
            "archive entry has no usable path: {name}"
        )));
    }
    if !out
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(FormatError::InvalidArchive(format!(
            "archive entry is not a relative path: {name}"
        )));
    }
    Ok(out)
}

/// Read at most `limit` bytes from `reader`, failing if more are present.
pub(crate) fn read_limited<R: Read>(reader: R, limit: u64) -> Result<Vec<u8>, FormatError> {
    let mut buf = Vec::new();
    reader.take(limit.saturating_add(1)).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err(FormatError::InvalidArchive(
            "archive entry is too large to process safely".to_string(),
        ));
    }
    Ok(buf)
}

/// Stream `reader` to `dest`, creating parent directories and enforcing a
/// size limit. On failure the partially written file is removed.
pub(crate) fn write_limited<R: Read>(
    reader: R,
    dest: &Path,
    limit: u64,
) -> Result<u64, FormatError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = File::create(dest)?;
    let written = io::copy(&mut reader.take(limit.saturating_add(1)), &mut file)?;
    if written > limit {
        drop(file);
        let _ = fs::remove_file(dest);
        return Err(FormatError::InvalidArchive(
            "archive entry is too large to extract safely".to_string(),
        ));
    }
    Ok(written)
}

/// Read an archive entry completely into memory with a size limit.
pub(crate) fn read_zip_entry<R: Read>(reader: R, limit: u64) -> Result<Vec<u8>, FormatError> {
    read_limited(reader, limit)
}

/// Extract an archive entry to `dest` with a size limit.
pub(crate) fn extract_zip_entry<R: Read>(
    reader: R,
    dest: &Path,
    limit: u64,
) -> Result<u64, FormatError> {
    let dest = safe_destination(dest)?;
    write_limited(reader, &dest, limit)
}

/// Reject destinations that contain a parent-directory component.
fn safe_destination(dest: &Path) -> Result<PathBuf, FormatError> {
    if dest
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(FormatError::InvalidArchive(
            "refusing to write outside the extraction directory".to_string(),
        ));
    }
    Ok(dest.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_paths_accept_normal_names() {
        assert_eq!(
            safe_relative_path("OEBPS/Images/cover.jpg").unwrap(),
            PathBuf::from("OEBPS").join("Images").join("cover.jpg")
        );
        assert_eq!(
            safe_relative_path("book.fb2").unwrap(),
            PathBuf::from("book.fb2")
        );
        assert_eq!(
            safe_relative_path("./sub\\file.txt").unwrap(),
            PathBuf::from("sub").join("file.txt")
        );
    }

    #[test]
    fn safe_paths_reject_traversal_and_absolute_paths() {
        let bad = [
            "",
            "../evil",
            "a/../../evil",
            "a\\..\\evil",
            "/etc/passwd",
            "\\windows\\system32",
            "C:/evil",
            "C:evil",
            "nul\0byte",
            "a/b:c",
            ".",
            "./",
            "..",
        ];
        for name in bad {
            assert!(
                safe_relative_path(name).is_err(),
                "expected rejection for {name:?}"
            );
        }
    }

    #[test]
    fn read_limited_enforces_limit() {
        let data = b"hello world";
        assert_eq!(read_limited(&data[..], 11).unwrap(), data);
        assert!(read_limited(&data[..], 10).is_err());
    }
}
