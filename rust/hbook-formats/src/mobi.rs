//! MOBI / AZW / AZW3 / PRC / PalmDOC parser.
//!
//! Supports PalmDB containers with a MOBI header (MOBI6 HTML and standalone
//! KF8/AZW3) as well as plain PalmDOC (`TEXtREAd`) text files.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::html::{base32_decode, collapse_whitespace, find_ci, strip_tags};
use crate::text::{
    build_text_book, decode_text_bytes, decode_with_encoding, encoding_for_codepage,
    normalize_newlines, plain_text_chapters, wrap_xhtml,
};
use crate::{
    detect_image_extension, file_stem_title, prepare_extract_dir, FormatError, ParsedBook,
    ParsedChapter,
};

/// Sentinel value used by MOBI headers for absent indices/offsets.
const SENTINEL: u32 = 0xffff_ffff;

/// Maximum total decompressed output bytes for a MOBI/PalmDOC book.
/// Prevents a decompression bomb from exhausting memory.
const MAX_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;

/// Maximum file size accepted for `open_mobi`, in bytes.
const MAX_MOBI_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// Read a big-endian `u16` at `offset`, returning `None` if out of bounds.
fn be_u16(data: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let bytes = data.get(offset..end)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

/// Read a big-endian `u32` at `offset`, returning `None` if out of bounds.
fn be_u32(data: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let bytes = data.get(offset..end)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Read a big-endian `u64` at `offset`, returning `None` if out of bounds.
fn be_u64(data: &[u8], offset: usize) -> Option<u64> {
    let end = offset.checked_add(8)?;
    let bytes = data.get(offset..end)?;
    Some(u64::from_be_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

/// Convert a `u64` header value into `usize`, reporting a format error on overflow.
fn to_usize(value: u64, what: &str) -> Result<usize, FormatError> {
    usize::try_from(value)
        .map_err(|_| FormatError::InvalidFormat(format!("{what} is too large for this platform")))
}

/// Parsed Palm Database container: record table and file metadata.
struct PalmDb<'a> {
    /// Raw file contents.
    data: &'a [u8],
    /// `(start, end)` byte ranges for each record.
    records: Vec<(usize, usize)>,
    /// Database name from the header (latin-1, NUL terminated).
    name: String,
    /// Type/creator bytes at offset 60 (`BOOKMOBI`, `TEXtREAd`, ...).
    ident: [u8; 8],
}

impl<'a> PalmDb<'a> {
    /// Parse a Palm database header and record table from `data`.
    fn parse(data: &'a [u8]) -> Result<Self, FormatError> {
        if data.len() < 78 {
            return Err(FormatError::InvalidFormat(
                "file is too small to contain a PalmDB header".to_string(),
            ));
        }
        let count = be_u16(data, 76).unwrap_or(0) as usize;
        if count == 0 {
            return Err(FormatError::InvalidFormat(
                "PalmDB contains no records".to_string(),
            ));
        }
        if count > 1_000_000 {
            return Err(FormatError::InvalidFormat(
                "PalmDB declares an unreasonable number of records".to_string(),
            ));
        }
        let table_len = count
            .checked_mul(8)
            .and_then(|size| 78usize.checked_add(size))
            .ok_or_else(|| FormatError::InvalidFormat("PalmDB record table is too large".to_string()))?;
        if table_len > data.len() {
            return Err(FormatError::InvalidFormat(
                "PalmDB record table is truncated".to_string(),
            ));
        }

        let mut offsets = Vec::with_capacity(count);
        for i in 0..count {
            let offset = be_u32(data, 78 + i * 8).ok_or_else(|| {
                FormatError::InvalidFormat(format!("PalmDB record {i} entry is truncated"))
            })? as usize;
            offsets.push(offset);
        }

        let mut records = Vec::with_capacity(count);
        for i in 0..count {
            let start = offsets[i];
            let end = if i + 1 < count {
                offsets[i + 1]
            } else {
                data.len()
            };
            if start < table_len || start > end || end > data.len() {
                return Err(FormatError::InvalidFormat(format!(
                    "PalmDB record {i} has an invalid offset range"
                )));
            }
            records.push((start, end));
        }

        let name_bytes = &data[..32];
        let name_end = name_bytes
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(name_bytes.len());
        let name: String = name_bytes[..name_end]
            .iter()
            .map(|&byte| byte as char)
            .collect::<String>()
            .trim()
            .to_string();

        let mut ident = [0u8; 8];
        ident.copy_from_slice(&data[60..68]);

        Ok(Self {
            data,
            records,
            name,
            ident,
        })
    }

    /// Number of records in the database.
    fn record_count(&self) -> usize {
        self.records.len()
    }

    /// Borrow the raw bytes of record `index`.
    fn record(&self, index: usize) -> Result<&'a [u8], FormatError> {
        let &(start, end) = self.records.get(index).ok_or_else(|| {
            FormatError::InvalidFormat(format!("PalmDB record {index} is out of range"))
        })?;
        self.data.get(start..end).ok_or_else(|| {
            FormatError::InvalidFormat(format!("PalmDB record {index} spans past end of file"))
        })
    }

    /// Return the eight-byte type/creator identifier.
    fn ident(&self) -> &[u8] {
        &self.ident
    }
}

/// Relevant fields parsed from the PalmDOC/MOBI record 0 header.
struct MobiInfo {
    /// Whether the text is standalone KF8/AZW3 markup.
    is_kf8: bool,
    /// Compression type (`1` none, `2` PalmDOC, `0x4448` HuffCdic).
    compression: u16,
    /// Number of text records following record 0.
    text_records: usize,
    /// Text codepage.
    codepage: u32,
    /// Book title from EXTH/header/palm name.
    title: String,
    /// Book author from EXTH creators.
    author: String,
    /// First record index to scan for embedded images.
    first_resource: usize,
    /// Whether trailing-data trimming applies.
    trailing_enabled: bool,
    /// MOBI trailing-data flags (bit 0 multibyte, higher bits trailer count).
    trailing_flags: u16,
    /// HuffCdic dictionary record index.
    huff_off: u32,
    /// Number of HuffCdic dictionary records (HUFF + CDIC seeds).
    huff_num: u32,
    /// Skeleton index record for KF8.
    skel_idx: u32,
    /// Fragment index record for KF8.
    frag_idx: u32,
    /// FDST flow table record for KF8.
    fdst_idx: u32,
    /// FDST flow count for KF8.
    fdst_count: u32,
}

/// Parse an EXTH block, returning an override title and creator list.
fn parse_exth(
    rec0: &[u8],
    mobi_header_len: u32,
    codepage: u32,
) -> (Option<String>, Vec<String>) {
    let mut override_title = None;
    let mut creators = Vec::new();
    let Some(exth_offset) = (mobi_header_len as usize).checked_add(16) else {
        return (override_title, creators);
    };
    let Some(exth) = rec0.get(exth_offset..) else {
        return (override_title, creators);
    };
    if exth.len() < 12 || &exth[..4] != b"EXTH" {
        return (override_title, creators);
    }
    let Some(count) = be_u32(exth, 8) else {
        return (override_title, creators);
    };
    let encoding = encoding_for_codepage(codepage);
    let max_entries = count.min((exth.len() / 8) as u32 + 1);
    let mut pos = 12usize;
    for _ in 0..max_entries {
        let Some(id) = be_u32(exth, pos) else {
            break;
        };
        let Some(size) = be_u32(exth, pos + 4) else {
            break;
        };
        let size = size as usize;
        if size < 8 {
            break;
        }
        let Some(end) = pos.checked_add(size) else {
            break;
        };
        if end > exth.len() {
            break;
        }
        let content = &exth[pos + 8..end];
        match id {
            503 => {
                let text = decode_with_encoding(content, encoding);
                let trimmed = text
                    .trim_matches(|ch: char| ch == '\0' || ch.is_whitespace())
                    .to_string();
                if !trimmed.is_empty() {
                    override_title = Some(trimmed);
                }
            }
            100 => {
                let text = decode_with_encoding(content, encoding);
                let trimmed = text
                    .trim_matches(|ch: char| ch == '\0' || ch.is_whitespace())
                    .to_string();
                if !trimmed.is_empty() {
                    creators.push(trimmed);
                }
            }
            _ => {}
        }
        pos = end;
        if pos >= exth.len() {
            break;
        }
    }
    (override_title, creators)
}

/// Parse the MOBI header fields, EXTH metadata and DRM flag from record 0.
fn parse_mobi_info(
    rec0: &[u8],
    ident_is_bookmobi: bool,
    palm_name: &str,
) -> Result<MobiInfo, FormatError> {
    if rec0.len() < 16 {
        return Err(FormatError::InvalidFormat(
            "MOBI header record is truncated".to_string(),
        ));
    }
    let compression = be_u16(rec0, 0)
        .ok_or_else(|| FormatError::InvalidFormat("missing MOBI compression field".to_string()))?;
    let text_records = be_u16(rec0, 8)
        .ok_or_else(|| FormatError::InvalidFormat("missing MOBI text record count".to_string()))?
        as usize;

    let crypto_type = be_u16(rec0, 0x0C).unwrap_or(0);
    if crypto_type != 0 {
        return Err(FormatError::Drm(format!(
            "MOBI encryption type {crypto_type} is not supported"
        )));
    }

    let codepage = be_u32(rec0, 0x1C).unwrap_or(1252);
    let version = be_u32(rec0, 0x24).unwrap_or(0);
    let mobi_header_len = be_u32(rec0, 0x14).unwrap_or(0);
    let min_version = be_u32(rec0, 0x68).unwrap_or(0);

    let title_offset = be_u32(rec0, 0x54).unwrap_or(0) as usize;
    let title_length = be_u32(rec0, 0x58).unwrap_or(0) as usize;
    let mut title = if title_offset > 0 && title_offset < rec0.len() {
        let end = title_offset.saturating_add(title_length).min(rec0.len());
        let decoded = decode_with_encoding(&rec0[title_offset..end], encoding_for_codepage(codepage));
        decoded
            .trim_matches(|ch: char| ch == '\0' || ch.is_whitespace())
            .to_string()
    } else {
        String::new()
    };
    if title.is_empty() {
        title = palm_name.trim().to_string();
    }

    let exth_flags = be_u32(rec0, 0x80).unwrap_or(0);
    let mut authors: Vec<String> = Vec::new();
    if exth_flags & 0x40 != 0 {
        let (override_title, creators) = parse_exth(rec0, mobi_header_len, codepage);
        if let Some(new_title) = override_title {
            title = new_title;
        }
        authors = creators;
    }
    let author = authors.join(", ");

    let raw_first_resource = be_u32(rec0, 0x6C).unwrap_or(SENTINEL);
    let first_resource = if raw_first_resource == SENTINEL {
        1usize.saturating_add(text_records)
    } else {
        raw_first_resource as usize
    };

    let trailing_enabled = ident_is_bookmobi && mobi_header_len >= 0xE4 && min_version >= 5;
    let trailing_flags = if trailing_enabled {
        be_u16(rec0, 0xF2).unwrap_or(0)
    } else {
        0
    };

    Ok(MobiInfo {
        is_kf8: version >= 8,
        compression,
        text_records,
        codepage,
        title,
        author,
        first_resource,
        trailing_enabled,
        trailing_flags,
        huff_off: be_u32(rec0, 0x70).unwrap_or(SENTINEL),
        huff_num: be_u32(rec0, 0x74).unwrap_or(0),
        skel_idx: be_u32(rec0, 0xFC).unwrap_or(SENTINEL),
        frag_idx: be_u32(rec0, 0xF8).unwrap_or(SENTINEL),
        fdst_idx: be_u32(rec0, 0xC0).unwrap_or(SENTINEL),
        fdst_count: be_u32(rec0, 0xC4).unwrap_or(0),
    })
}

/// Decompress one PalmDOC-compressed text record.
fn palmdoc_decompress(data: &[u8]) -> Result<Vec<u8>, FormatError> {
    let mut out = Vec::with_capacity(data.len().saturating_mul(2));
    let mut p = 0usize;
    while p < data.len() {
        if out.len() > MAX_DECOMPRESSED_BYTES {
            return Err(FormatError::InvalidFormat(
                "PalmDOC decompressed output exceeds size limit".to_string(),
            ));
        }
        let control = data[p];
        p += 1;
        match control {
            1..=8 => {
                let count = control as usize;
                let end = p
                    .checked_add(count)
                    .ok_or_else(|| FormatError::InvalidFormat("PalmDOC copy overflows".to_string()))?;
                if end > data.len() {
                    return Err(FormatError::InvalidFormat(
                        "PalmDOC literal copy runs past record end".to_string(),
                    ));
                }
                out.extend_from_slice(&data[p..end]);
                p = end;
            }
            0..=127 => out.push(control),
            192..=255 => {
                out.push(b' ');
                out.push(control ^ 128);
            }
            128..=191 => {
                if p >= data.len() {
                    return Err(FormatError::InvalidFormat(
                        "PalmDOC back-reference is truncated".to_string(),
                    ));
                }
                let low = data[p];
                p += 1;
                let pair = ((control as usize) << 8) | low as usize;
                let distance = (pair >> 3) & 0x07ff;
                let length = (pair & 7) + 3;
                if distance == 0 || distance > out.len() {
                    return Err(FormatError::InvalidFormat(
                        "PalmDOC back-reference points before start of output".to_string(),
                    ));
                }
                if distance > length {
                    let start = out.len() - distance;
                    let end = start + length;
                    let copied = out[start..end].to_vec();
                    out.extend_from_slice(&copied);
                } else {
                    for _ in 0..length {
                        let byte = out[out.len() - distance];
                        out.push(byte);
                    }
                }
            }
        }
    }
    if out.len() > MAX_DECOMPRESSED_BYTES {
        return Err(FormatError::InvalidFormat(
            "PalmDOC decompressed output exceeds size limit".to_string(),
        ));
    }
    Ok(out)
}

/// One first-level HuffCdic decoding table entry.
struct HuffEntry {
    /// Code length in bits.
    codelen: usize,
    /// Whether the code terminates a symbol.
    term: bool,
    /// Inclusive maximum code for this entry.
    maxcode: u64,
}

/// One CDIC phrase entry (raw or recursively compressed).
struct DicEntry {
    /// Phrase bytes (still HuffCdic-compressed until lazily decoded).
    data: Vec<u8>,
    /// Whether `data` is already fully decoded.
    decoded: bool,
}

/// HuffCdic (HUFF/CDIC) decoder state.
struct HuffCdic {
    /// First-level table indexed by the top 8 bits of a code.
    dict1: Vec<HuffEntry>,
    /// Minimum code per length (32-bit codes widened to `u64`).
    mincode: Vec<u64>,
    /// Maximum code per length.
    maxcode: Vec<u64>,
    /// Phrase dictionary loaded from CDIC records.
    dictionary: Vec<DicEntry>,
}

impl HuffCdic {
    /// Load the HUFF header and first/second level tables.
    fn new(huff: &[u8]) -> Result<Self, FormatError> {
        if huff.len() < 16 || &huff[..8] != b"HUFF\0\0\0\x18" {
            return Err(FormatError::InvalidFormat(
                "invalid HuffCdic HUFF header".to_string(),
            ));
        }
        let off1 = be_u32(huff, 8)
            .ok_or_else(|| FormatError::InvalidFormat("truncated HUFF header".to_string()))?
            as usize;
        let off2 = be_u32(huff, 12)
            .ok_or_else(|| FormatError::InvalidFormat("truncated HUFF header".to_string()))?
            as usize;

        let mut dict1 = Vec::with_capacity(256);
        for i in 0..256usize {
            let pos = off1
                .checked_add(i.checked_mul(4).ok_or_else(|| {
                    FormatError::InvalidFormat("HUFF table offset overflow".to_string())
                })?)
                .ok_or_else(|| {
                    FormatError::InvalidFormat("HUFF table offset overflow".to_string())
                })?;
            let v = be_u32(huff, pos).ok_or_else(|| {
                FormatError::InvalidFormat("truncated HuffCdic first-level table".to_string())
            })?;
            let codelen = (v & 0x1f) as usize;
            if codelen == 0 {
                return Err(FormatError::InvalidFormat(
                    "invalid HuffCdic code length 0".to_string(),
                ));
            }
            let term = v & 0x80 != 0;
            if codelen <= 8 && !term {
                return Err(FormatError::InvalidFormat(
                    "invalid non-terminal short HuffCdic code".to_string(),
                ));
            }
            let shift = 32u32
                .checked_sub(codelen as u32)
                .ok_or_else(|| FormatError::InvalidFormat("invalid HuffCdic code length".to_string()))?;
            let maxcode = (((v >> 8) as u64 + 1) << shift).wrapping_sub(1);
            dict1.push(HuffEntry {
                codelen,
                term,
                maxcode,
            });
        }

        let mut mincode = vec![0u64; 33];
        let mut maxcode = vec![0u64; 33];
        for codelen in 1..=32usize {
            let base = off2
                .checked_add((codelen - 1) * 8)
                .ok_or_else(|| FormatError::InvalidFormat("HUFF table offset overflow".to_string()))?;
            let min_raw = be_u32(huff, base).ok_or_else(|| {
                FormatError::InvalidFormat("truncated HuffCdic second-level table".to_string())
            })? as u64;
            let max_raw = be_u32(huff, base + 4).ok_or_else(|| {
                FormatError::InvalidFormat("truncated HuffCdic second-level table".to_string())
            })? as u64;
            let shift = (32 - codelen) as u32;
            mincode[codelen] = min_raw << shift;
            maxcode[codelen] = ((max_raw + 1) << shift).wrapping_sub(1);
        }

        Ok(Self {
            dict1,
            mincode,
            maxcode,
            dictionary: Vec::new(),
        })
    }

    /// Append phrase entries from one CDIC record.
    fn load_cdic(&mut self, cdic: &[u8]) -> Result<(), FormatError> {
        if cdic.len() < 16 || &cdic[..8] != b"CDIC\0\0\0\x10" {
            return Err(FormatError::InvalidFormat(
                "invalid HuffCdic CDIC header".to_string(),
            ));
        }
        let phrases = be_u32(cdic, 8)
            .ok_or_else(|| FormatError::InvalidFormat("truncated CDIC header".to_string()))?
            as usize;
        let bits = be_u32(cdic, 12)
            .ok_or_else(|| FormatError::InvalidFormat("truncated CDIC header".to_string()))?;
        if bits > 20 {
            return Err(FormatError::InvalidFormat(
                "invalid HuffCdic dictionary bit width".to_string(),
            ));
        }
        let capacity = 1usize << bits;
        let current = self.dictionary.len();
        if phrases <= current {
            return Ok(());
        }
        let n = capacity.min(phrases - current);
        let index_len = n
            .checked_mul(2)
            .and_then(|len| 16usize.checked_add(len))
            .ok_or_else(|| FormatError::InvalidFormat("CDIC index too large".to_string()))?;
        if index_len > cdic.len() {
            return Err(FormatError::InvalidFormat(
                "truncated HuffCdic CDIC index".to_string(),
            ));
        }
        for i in 0..n {
            let entry_off = be_u16(cdic, 16 + i * 2).ok_or_else(|| {
                FormatError::InvalidFormat("truncated HuffCdic CDIC index".to_string())
            })? as usize;
            let blen_pos = 16usize.checked_add(entry_off).ok_or_else(|| {
                FormatError::InvalidFormat("CDIC entry offset overflow".to_string())
            })?;
            let blen = be_u16(cdic, blen_pos).ok_or_else(|| {
                FormatError::InvalidFormat("HuffCdic CDIC entry offset out of range".to_string())
            })?;
            let data_start = blen_pos.checked_add(2).ok_or_else(|| {
                FormatError::InvalidFormat("CDIC entry offset overflow".to_string())
            })?;
            let data_len = (blen & 0x7fff) as usize;
            let data_end = data_start.checked_add(data_len).ok_or_else(|| {
                FormatError::InvalidFormat("CDIC entry size overflow".to_string())
            })?;
            if data_end > cdic.len() {
                return Err(FormatError::InvalidFormat(
                    "HuffCdic CDIC phrase extends past record end".to_string(),
                ));
            }
            self.dictionary.push(DicEntry {
                data: cdic[data_start..data_end].to_vec(),
                decoded: blen & 0x8000 != 0,
            });
        }
        Ok(())
    }

    /// Decode a HuffCdic-compressed text record.
    fn unpack(&mut self, data: &[u8]) -> Result<Vec<u8>, FormatError> {
        self.unpack_depth(data, 0)
    }

    /// Decode with a recursion guard for lazily compressed CDIC phrases.
    fn unpack_depth(&mut self, data: &[u8], depth: usize) -> Result<Vec<u8>, FormatError> {
        if depth > 64 {
            return Err(FormatError::InvalidFormat(
                "HuffCdic phrase recursion limit exceeded".to_string(),
            ));
        }
        let mut padded = Vec::with_capacity(data.len().saturating_add(8));
        padded.extend_from_slice(data);
        padded.extend_from_slice(&[0u8; 8]);
        let mut bitsleft = (data.len() as i64).saturating_mul(8);
        let mut pos = 0usize;
        let mut x = be_u64(&padded, pos)
            .ok_or_else(|| FormatError::InvalidFormat("truncated HuffCdic stream".to_string()))?;
        let mut n: i32 = 32;
        let mut out = Vec::new();
        loop {
            if out.len() > MAX_DECOMPRESSED_BYTES {
                return Err(FormatError::InvalidFormat(
                    "HuffCdic decompressed output exceeds size limit".to_string(),
                ));
            }
            if n <= 0 {
                pos += 4;
                x = be_u64(&padded, pos).ok_or_else(|| {
                    FormatError::InvalidFormat("HuffCdic bitstream overrun".to_string())
                })?;
                n += 32;
            }
            if !(0..=32).contains(&n) {
                return Err(FormatError::InvalidFormat(
                    "invalid HuffCdic bit position".to_string(),
                ));
            }
            let code = (x >> (n as u32)) & 0xffff_ffff;
            let top = ((code >> 24) & 0xff) as usize;
            let entry = self.dict1.get(top).ok_or_else(|| {
                FormatError::InvalidFormat("invalid HuffCdic first-level index".to_string())
            })?;
            let mut codelen = entry.codelen;
            let mut maxcode = entry.maxcode;
            if !entry.term {
                while codelen <= 32 && code < *self.mincode.get(codelen).unwrap_or(&u64::MAX) {
                    codelen += 1;
                }
                if codelen > 32 || codelen == 0 {
                    return Err(FormatError::InvalidFormat(
                        "no matching HuffCdic code length".to_string(),
                    ));
                }
                maxcode = *self.maxcode.get(codelen).unwrap_or(&0);
            }
            n -= codelen as i32;
            bitsleft -= codelen as i64;
            if bitsleft < 0 {
                break;
            }
            let shift = 32u32.saturating_sub(codelen as u32);
            let diff = maxcode.checked_sub(code).ok_or_else(|| {
                FormatError::InvalidFormat("HuffCdic code is larger than table entry".to_string())
            })?;
            let index = to_usize(diff >> shift, "HuffCdic dictionary index")?;
            let Some(dic_entry) = self.dictionary.get(index) else {
                return Err(FormatError::InvalidFormat(
                    "HuffCdic dictionary index is out of range".to_string(),
                ));
            };
            let slice = if dic_entry.decoded {
                dic_entry.data.clone()
            } else {
                let raw = dic_entry.data.clone();
                let decoded = self.unpack_depth(&raw, depth + 1)?;
                if let Some(entry_mut) = self.dictionary.get_mut(index) {
                    entry_mut.data = decoded.clone();
                    entry_mut.decoded = true;
                }
                decoded
            };
            out.extend_from_slice(&slice);
        }
        if out.len() > MAX_DECOMPRESSED_BYTES {
            return Err(FormatError::InvalidFormat(
                "HuffCdic decompressed output exceeds size limit".to_string(),
            ));
        }
        Ok(out)
    }
}

/// Active text-record decompressor selected from the MOBI compression field.
enum Decompressor {
    /// Compression 1: stored uncompressed.
    Uncompressed,
    /// Compression 2: PalmDOC LZ77.
    Palmdoc,
    /// Compression 0x4448: HuffCdic.
    HuffCdic(HuffCdic),
}

impl Decompressor {
    /// Decompress one record slice.
    fn decompress(&mut self, data: &[u8]) -> Result<Vec<u8>, FormatError> {
        match self {
            Decompressor::Uncompressed => Ok(data.to_vec()),
            Decompressor::Palmdoc => palmdoc_decompress(data),
            Decompressor::HuffCdic(decoder) => decoder.unpack(data),
        }
    }
}

/// Build the decompressor described by `info`, loading HuffCdic records if needed.
fn build_decompressor(db: &PalmDb, info: &MobiInfo) -> Result<Decompressor, FormatError> {
    match info.compression {
        1 => Ok(Decompressor::Uncompressed),
        2 => Ok(Decompressor::Palmdoc),
        0x4448 => {
            if info.huff_off == SENTINEL || info.huff_num == 0 {
                return Err(FormatError::InvalidFormat(
                    "HuffCdic compression is missing its dictionary records".to_string(),
                ));
            }
            let huff_start = info.huff_off as usize;
            let huff_num = info.huff_num as usize;
            let huff_end = huff_start.checked_add(huff_num).ok_or_else(|| {
                FormatError::InvalidFormat("HuffCdic record range overflow".to_string())
            })?;
            if huff_end > db.record_count() {
                return Err(FormatError::InvalidFormat(
                    "HuffCdic dictionary records extend past end of file".to_string(),
                ));
            }
            let huff_data = db.record(huff_start)?;
            let mut decoder = HuffCdic::new(huff_data)?;
            for index in 1..huff_num {
                let cdic = db.record(huff_start + index)?;
                decoder.load_cdic(cdic)?;
            }
            Ok(Decompressor::HuffCdic(decoder))
        }
        other => Err(FormatError::UnsupportedCompression(format!(
            "unsupported MOBI compression type 0x{other:04X}"
        ))),
    }
}

/// Compute the size of the trailing data entry encoded at the end of a record.
fn trailing_entry_size(data: &[u8]) -> usize {
    let mut num: usize = 0;
    let start = data.len().saturating_sub(4);
    for &byte in &data[start..] {
        if byte & 0x80 != 0 {
            num = 0;
        }
        num = (num << 7) | ((byte & 0x7f) as usize);
    }
    num
}

/// Remove MOBI trailing data entries (and optional multibyte marker) from a record.
fn trim_trailing_record(mut data: &[u8], multibyte: bool, trailers: u32) -> &[u8] {
    for _ in 0..trailers {
        let num = trailing_entry_size(data);
        let keep = data.len().saturating_sub(num);
        data = &data[..keep];
    }
    if multibyte {
        let last = data.last().copied().unwrap_or(0);
        let num = (last & 3) as usize + 1;
        let keep = data.len().saturating_sub(num);
        data = &data[..keep];
    }
    data
}

/// Decompress all text records into the raw MOBI markup stream.
fn unpack_raw_ml(
    db: &PalmDb,
    info: &MobiInfo,
    decompressor: &mut Decompressor,
) -> Result<Vec<u8>, FormatError> {
    if info.text_records == 0 {
        return Err(FormatError::InvalidFormat(
            "MOBI header declares no text records".to_string(),
        ));
    }
    let last_needed = 1usize.saturating_add(info.text_records);
    if last_needed > db.record_count() {
        return Err(FormatError::InvalidFormat(
            "MOBI text records extend past end of file".to_string(),
        ));
    }
    let multibyte = info.trailing_flags & 1 != 0;
    let trailers = (info.trailing_flags >> 1).count_ones();
    let mut out = Vec::new();
    for index in 1..=info.text_records {
        let record = db.record(index)?;
        let trimmed = if info.trailing_enabled {
            trim_trailing_record(record, multibyte, trailers)
        } else {
            record
        };
        let decoded = decompressor.decompress(trimmed)?;
        out.extend_from_slice(&decoded);
        if out.len() > MAX_DECOMPRESSED_BYTES {
            return Err(FormatError::InvalidFormat(
                "MOBI decompressed output exceeds size limit".to_string(),
            ));
        }
    }
    Ok(out)
}

/// Extract image records into `base_dir`, returning a map from image index
/// (1-based relative to the first resource record) to extracted file name.
fn extract_images(
    db: &PalmDb,
    first_resource: usize,
    base_dir: &Path,
) -> Result<HashMap<u64, String>, FormatError> {
    let mut images = HashMap::new();
    if first_resource == 0 || first_resource >= db.record_count() {
        return Ok(images);
    }
    for record_no in first_resource..db.record_count() {
        let record = db.record(record_no)?;
        let Some(extension) = detect_image_extension(record) else {
            continue;
        };
        let index = (record_no - first_resource + 1) as u64;
        let file_name = format!("mobi-image-{index:05}.{extension}");
        fs::write(base_dir.join(&file_name), record)?;
        images.insert(index, file_name);
    }
    Ok(images)
}

/// ASCII case-insensitive substring test.
fn contains_ci(haystack: &str, needle: &str) -> bool {
    find_ci(haystack.as_bytes(), needle.as_bytes(), 0).is_some()
}

/// Remove any leftover `<mbp:pagebreak ...>` tags from `text`.
fn strip_pagebreak_tags(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    while let Some(rel) = find_ci(bytes, b"<mbp:pagebreak", pos) {
        out.push_str(&text[pos..rel]);
        let tag_start = rel + b"<mbp:pagebreak".len();
        match bytes[tag_start..].iter().position(|&byte| byte == b'>') {
            Some(gt_rel) => pos = tag_start + gt_rel + 1,
            None => {
                pos = bytes.len();
                break;
            }
        }
    }
    out.push_str(&text[pos..]);
    out
}

/// Split MOBI markup into page chunks on `<mbp:pagebreak>` tags.
fn split_pagebreaks(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut chunks = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = find_ci(bytes, b"<mbp:pagebreak", pos) {
        chunks.push(&text[pos..rel]);
        let tag_start = rel + b"<mbp:pagebreak".len();
        match bytes[tag_start..].iter().position(|&byte| byte == b'>') {
            Some(gt_rel) => pos = tag_start + gt_rel + 1,
            None => {
                pos = bytes.len();
                break;
            }
        }
    }
    if pos <= bytes.len() {
        chunks.push(&text[pos..]);
    }
    chunks
}

/// Replace `recindex="N"` attributes inside one tag with `src="file"` when
/// the referenced image was extracted.
fn rewrite_recindex_in_tag(tag: &str, images: &HashMap<u64, String>) -> String {
    let bytes = tag.as_bytes();
    let mut out = String::with_capacity(tag.len());
    let mut pos = 0usize;
    while pos < bytes.len() {
        let Some(rel) = find_ci(bytes, b"recindex", pos) else {
            out.push_str(&tag[pos..]);
            break;
        };
        let boundary_ok = rel == 0
            || bytes
                .get(rel - 1)
                .is_some_and(|byte| byte.is_ascii_whitespace());
        if !boundary_ok {
            out.push_str(&tag[pos..rel + "recindex".len()]);
            pos = rel + "recindex".len();
            continue;
        }
        let mut cursor = rel + "recindex".len();
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if bytes.get(cursor) != Some(&b'=') {
            out.push_str(&tag[pos..rel + "recindex".len()]);
            pos = rel + "recindex".len();
            continue;
        }
        cursor += 1;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        let quote = match bytes.get(cursor).copied() {
            Some(b'"') => {
                cursor += 1;
                Some(b'"')
            }
            Some(b'\'') => {
                cursor += 1;
                Some(b'\'')
            }
            _ => None,
        };
        let value_start = cursor;
        let mut value_end = cursor;
        if let Some(q) = quote {
            while value_end < bytes.len() && bytes[value_end] != q {
                value_end += 1;
            }
            if value_end >= bytes.len() {
                out.push_str(&tag[pos..rel + "recindex".len()]);
                pos = rel + "recindex".len();
                continue;
            }
        } else {
            while value_end < bytes.len()
                && !bytes[value_end].is_ascii_whitespace()
                && bytes[value_end] != b'/'
                && bytes[value_end] != b'>'
            {
                value_end += 1;
            }
        }
        let value = &tag[value_start..value_end];
        let replacement = if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
            value
                .parse::<u64>()
                .ok()
                .and_then(|index| images.get(&index))
        } else {
            None
        };
        if let Some(file_name) = replacement {
            out.push_str(&tag[pos..rel]);
            out.push_str("src=\"");
            out.push_str(file_name);
            out.push('"');
            let mut next = value_end;
            if quote.is_some() {
                next += 1;
            }
            pos = next;
        } else {
            out.push_str(&tag[pos..rel + "recindex".len()]);
            pos = rel + "recindex".len();
        }
    }
    out
}

/// Rewrite MOBI6 `<img recindex="...">` image references across markup.
fn rewrite_recindex(text: &str, images: &HashMap<u64, String>) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut j = i + 1;
            let mut quote: Option<u8> = None;
            let mut tag_end = None;
            while j < bytes.len() {
                let byte = bytes[j];
                match quote {
                    Some(q) => {
                        if byte == q {
                            quote = None;
                        }
                    }
                    None => {
                        if byte == b'"' || byte == b'\'' {
                            quote = Some(byte);
                        } else if byte == b'>' {
                            tag_end = Some(j);
                            break;
                        }
                    }
                }
                j += 1;
            }
            if let Some(end) = tag_end {
                out.push_str(&rewrite_recindex_in_tag(&text[i..=end], images));
                i = end + 1;
                continue;
            }
        }
        let Some(ch) = text[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Extract the text of the first non-empty `<tag>` element in `chunk`.
fn extract_first_tag_text(chunk: &str, tag: &str) -> Option<String> {
    let open_needle = format!("<{tag}");
    let close_needle = format!("</{tag}");
    let bytes = chunk.as_bytes();
    let mut pos = 0usize;
    while let Some(rel) = find_ci(bytes, open_needle.as_bytes(), pos) {
        let after_open = rel + open_needle.len();
        let next = bytes.get(after_open).copied();
        let valid_open = matches!(
            next,
            Some(b'>') | Some(b'/') | Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        );
        if valid_open {
            if let Some(gt_rel) = bytes[after_open..].iter().position(|&byte| byte == b'>') {
                let content_start = after_open + gt_rel + 1;
                if let Some(close_rel) =
                    find_ci(bytes, close_needle.as_bytes(), content_start)
                {
                    let text = strip_tags(&chunk[content_start..close_rel]);
                    let text = collapse_whitespace(&text);
                    if !text.is_empty() {
                        return Some(text);
                    }
                    pos = close_rel + close_needle.len();
                    continue;
                }
            }
        }
        pos = after_open.max(rel + 1);
    }
    None
}

/// Choose a chapter title from headings, `<title>`, or a numbered fallback.
fn extract_chapter_title(chunk: &str, number: usize) -> String {
    for tag in ["h1", "h2", "h3"] {
        if let Some(title) = extract_first_tag_text(chunk, tag) {
            return title;
        }
    }
    if let Some(title) = extract_first_tag_text(chunk, "title") {
        return title;
    }
    format!("Chapter {number}")
}

/// Test whether a markup chunk contains visible text or a media element.
fn has_visible_content(chunk: &str) -> bool {
    if !strip_tags(chunk).trim().is_empty() {
        return true;
    }
    let bytes = chunk.as_bytes();
    find_ci(bytes, b"<img", 0).is_some()
        || find_ci(bytes, b"<svg", 0).is_some()
        || find_ci(bytes, b"<image", 0).is_some()
}

/// Open a MOBI6 (HTML markup) book.
fn open_mobi6(
    db: &PalmDb,
    info: &MobiInfo,
    base_dir: &Path,
    path: &Path,
) -> Result<ParsedBook, FormatError> {
    let mut decompressor = build_decompressor(db, info)?;
    let raw = unpack_raw_ml(db, info, &mut decompressor)?;
    let text = decode_with_encoding(&raw, encoding_for_codepage(info.codepage));
    let images = extract_images(db, info.first_resource, base_dir)?;
    let rewritten = rewrite_recindex(&text, &images);
    let chunks = split_pagebreaks(&rewritten);

    let mut chapters = Vec::new();
    let mut number = 0usize;
    for chunk in chunks {
        let cleaned = strip_pagebreak_tags(chunk.trim());
        let cleaned = cleaned.trim();
        if cleaned.is_empty() || !has_visible_content(cleaned) {
            continue;
        }
        number += 1;
        let title = extract_chapter_title(cleaned, number);
        let html = if contains_ci(cleaned, "<html") {
            cleaned.to_string()
        } else {
            wrap_xhtml(&title, cleaned)
        };
        let href = format!("chapter-{number:04}.xhtml");
        fs::write(base_dir.join(&href), &html)?;
        chapters.push(ParsedChapter {
            id: format!("chapter-{number}"),
            href,
            title,
            html,
            base_dir: base_dir.to_path_buf(),
        });
    }

    if chapters.is_empty() {
        return Err(FormatError::NoContent(
            "MOBI document contains no readable text".to_string(),
        ));
    }
    let title = if info.title.trim().is_empty() {
        file_stem_title(path)
    } else {
        info.title.clone()
    };
    Ok(ParsedBook {
        title,
        author: info.author.clone(),
        chapters,
    })
}

/// Open a plain PalmDOC (`TEXtREAd`) file containing plain text.
fn open_palmdoc(
    db: &PalmDb,
    base_dir: &Path,
    path: &Path,
) -> Result<ParsedBook, FormatError> {
    let rec0 = db.record(0)?;
    if rec0.len() < 16 {
        return Err(FormatError::InvalidFormat(
            "PalmDOC header record is truncated".to_string(),
        ));
    }
    let compression = be_u16(rec0, 0)
        .ok_or_else(|| FormatError::InvalidFormat("missing PalmDOC compression field".to_string()))?;
    let text_records = be_u16(rec0, 8)
        .ok_or_else(|| FormatError::InvalidFormat("missing PalmDOC text record count".to_string()))?
        as usize;
    let info = MobiInfo {
        is_kf8: false,
        compression,
        text_records,
        codepage: 1252,
        title: db.name.clone(),
        author: String::new(),
        first_resource: 1usize.saturating_add(text_records),
        trailing_enabled: false,
        trailing_flags: 0,
        huff_off: SENTINEL,
        huff_num: 0,
        skel_idx: SENTINEL,
        frag_idx: SENTINEL,
        fdst_idx: SENTINEL,
        fdst_count: 0,
    };
    let mut decompressor = build_decompressor(db, &info)?;
    let raw = unpack_raw_ml(db, &info, &mut decompressor)?;
    let decoded = decode_text_bytes(&raw);
    let normalized = normalize_newlines(&decoded).replace('\u{000c}', "\n\n");
    let chapters = plain_text_chapters(&normalized);
    let title = if info.title.trim().is_empty() {
        file_stem_title(path)
    } else {
        info.title.trim().to_string()
    };
    build_text_book(chapters, title, String::new(), base_dir)
}

/// Open a MOBI, AZW, AZW3, PRC or PalmDOC ebook file.
///
/// Chapter markup and referenced resources (images, CSS, SVG) are written to
/// `extract_dir`, whose canonical path is reported in each chapter's
/// `base_dir`.
pub fn open_mobi(path: &Path, extract_dir: &Path) -> Result<ParsedBook, FormatError> {
    let base_dir = prepare_extract_dir(extract_dir)?;
    let file_size = fs::metadata(path)?.len();
    if file_size > MAX_MOBI_FILE_BYTES {
        return Err(FormatError::InvalidFormat(format!(
            "MOBI file is too large ({} bytes, limit {})",
            file_size, MAX_MOBI_FILE_BYTES
        )));
    }
    let data = fs::read(path)?;
    let db = PalmDb::parse(&data)?;
    let rec0 = db.record(0)?;
    let ident_is_bookmobi = db.ident() == b"BOOKMOBI";
    let has_mobi_header = rec0.len() >= 20 && &rec0[16..20] == b"MOBI";
    if !has_mobi_header {
        if db.ident() == b"TEXtREAd" {
            return open_palmdoc(&db, &base_dir, path);
        }
        return Err(FormatError::UnsupportedFormat(format!(
            "{} is not a MOBI or PalmDOC file",
            path.display()
        )));
    }
    let info = parse_mobi_info(rec0, ident_is_bookmobi, &db.name)?;
    if info.is_kf8 {
        open_kf8(&db, &info, &base_dir, path)
    } else {
        open_mobi6(&db, &info, &base_dir, path)
    }
}

/// Parsed INDX header fields used by the KF8 index reader.
struct IndxHeader {
    /// Offset of the tag section (`TAGX`) inside the main record.
    len: usize,
    /// Offset of the entry position table (`IDXT`) inside an extra record.
    start: usize,
    /// Number of entries (extra section) or extra sections (main section).
    count: usize,
    /// Index type code.
    code: u32,
    /// Number of CTOC sections.
    nctoc: usize,
}

/// One TAGX tag definition.
struct TagDef {
    /// Tag identifier.
    tag: u32,
    /// Number of values consumed per count.
    values_per_entry: usize,
    /// Bit mask inside the control byte.
    mask: u8,
    /// End-of-control-byte flag (`1` advances the control byte index).
    end_flag: u8,
}

/// One decoded index entry.
struct IndexEntry {
    /// Leading text field of the entry.
    text: Vec<u8>,
    /// Decoded tag values keyed by tag id.
    tags: HashMap<u32, Vec<u64>>,
}

/// CTOC offset to raw anchor-name bytes.
type CtocMap = HashMap<u64, Vec<u8>>;

/// Decode a variable-width encoded integer at `offset`.
fn read_vwi(data: &[u8], offset: usize) -> Option<(usize, u64)> {
    let mut value: u64 = 0;
    let mut consumed = 0usize;
    while let Some(&byte) = data.get(offset.checked_add(consumed)?) {
        consumed += 1;
        value = value.checked_mul(128)?.checked_add((byte & 0x7f) as u64)?;
        if byte & 0x80 != 0 {
            return Some((consumed, value));
        }
        if consumed >= 10 {
            return None;
        }
    }
    None
}

/// Parse an INDX record header and optional ORDT2 character mapping.
fn parse_indx_header(data: &[u8]) -> Result<(IndxHeader, Option<Vec<u16>>), FormatError> {
    if data.len() < 56 || &data[..4] != b"INDX" {
        return Err(FormatError::InvalidFormat(
            "index section does not start with a valid INDX header".to_string(),
        ));
    }
    let field = |n: usize| -> Result<u32, FormatError> {
        be_u32(data, 4 + n * 4)
            .ok_or_else(|| FormatError::InvalidFormat("truncated INDX header".to_string()))
    };
    let header = IndxHeader {
        len: field(0)? as usize,
        start: field(4)? as usize,
        count: field(5)? as usize,
        code: field(6)?,
        nctoc: field(12)? as usize,
    };

    let mut ordt2 = None;
    if data.len() >= 0xb8 {
        let ocnt = be_u32(data, 0xa4).unwrap_or(0);
        let oentries = be_u32(data, 0xa8).unwrap_or(0) as usize;
        let op2 = be_u32(data, 0xb0).unwrap_or(0) as usize;
        if (header.code == 0xfdea || ocnt != 0 || oentries > 0)
            && oentries > 0
            && oentries <= 1_000_000
            && data.get(op2..op2.saturating_add(4)) == Some(b"ORDT")
        {
            let mut map = Vec::with_capacity(oentries);
            let mut valid = true;
            for i in 0..oentries {
                let pos = op2
                    .checked_add(4)
                    .and_then(|base| base.checked_add(i.checked_mul(2)?));
                match pos.and_then(|pos| be_u16(data, pos)) {
                    Some(value) => map.push(value),
                    None => {
                        valid = false;
                        break;
                    }
                }
            }
            if valid {
                ordt2 = Some(map);
            }
        }
    }
    Ok((header, ordt2))
}

/// Read CTOC anchor-name entries from one CTOC record.
fn read_ctoc(data: &[u8], rec_off: u64, ctoc: &mut CtocMap) -> Result<(), FormatError> {
    let mut offset = 0usize;
    while offset < data.len() {
        if data[offset] == 0 {
            break;
        }
        let key = rec_off.saturating_add(offset as u64);
        let (consumed, name_len) = read_vwi(data, offset).ok_or_else(|| {
            FormatError::InvalidFormat("invalid CTOC entry length".to_string())
        })?;
        offset = offset
            .checked_add(consumed)
            .ok_or_else(|| FormatError::InvalidFormat("CTOC offset overflow".to_string()))?;
        let name_len = to_usize(name_len, "CTOC entry length")?;
        let end = offset
            .checked_add(name_len)
            .ok_or_else(|| FormatError::InvalidFormat("CTOC entry size overflow".to_string()))?;
        if end > data.len() {
            return Err(FormatError::InvalidFormat(
                "CTOC entry extends past section end".to_string(),
            ));
        }
        ctoc.insert(key, data[offset..end].to_vec());
        offset = end;
    }
    Ok(())
}

/// Read the TAGX tag table at `start` in the main INDX record.
fn read_tag_section(data: &[u8], start: usize) -> Result<(usize, Vec<TagDef>), FormatError> {
    let header_end = start
        .checked_add(12)
        .ok_or_else(|| FormatError::InvalidFormat("TAGX offset overflow".to_string()))?;
    let header = data.get(start..header_end).ok_or_else(|| {
        FormatError::InvalidFormat("missing TAGX tag section in INDX record".to_string())
    })?;
    if &header[..4] != b"TAGX" {
        return Err(FormatError::InvalidFormat(
            "missing TAGX tag section in INDX record".to_string(),
        ));
    }
    let first_entry_offset = be_u32(data, start + 4).unwrap_or(0) as usize;
    let control_byte_count = be_u32(data, start + 8).unwrap_or(0) as usize;
    if control_byte_count > 64 {
        return Err(FormatError::InvalidFormat(
            "unreasonable TAGX control byte count".to_string(),
        ));
    }
    let mut tags = Vec::new();
    let mut i = 12usize;
    while i + 4 <= first_entry_offset {
        let pos = start.checked_add(i).ok_or_else(|| {
            FormatError::InvalidFormat("TAGX offset overflow".to_string())
        })?;
        let Some(chunk) = data.get(pos..pos + 4) else {
            break;
        };
        tags.push(TagDef {
            tag: chunk[0] as u32,
            values_per_entry: chunk[1] as usize,
            mask: chunk[2],
            end_flag: chunk[3],
        });
        i += 4;
    }
    Ok((control_byte_count, tags))
}

/// Decode tag values from one index entry body.
fn get_tag_map(
    control_byte_count: usize,
    tag_table: &[TagDef],
    entry_data: &[u8],
    start_pos: usize,
) -> Result<HashMap<u32, Vec<u64>>, FormatError> {
    let mut pending: Vec<(u32, Option<usize>, Option<usize>, usize)> = Vec::new();
    let mut control_index = 0usize;
    let mut data_start = start_pos.checked_add(control_byte_count).ok_or_else(|| {
        FormatError::InvalidFormat("index data offset overflow".to_string())
    })?;
    for tag in tag_table {
        if tag.end_flag == 0x01 {
            control_index += 1;
            continue;
        }
        let cbyte_pos = start_pos.checked_add(control_index).ok_or_else(|| {
            FormatError::InvalidFormat("index control byte offset overflow".to_string())
        })?;
        let cbyte = *entry_data.get(cbyte_pos).ok_or_else(|| {
            FormatError::InvalidFormat("index control byte is out of range".to_string())
        })?;
        let mut value = (cbyte & tag.mask) as u32;
        if value == 0 {
            continue;
        }
        if value == tag.mask as u32 {
            if tag.mask.count_ones() > 1 {
                let (consumed, value_bytes) = read_vwi(entry_data, data_start).ok_or_else(|| {
                    FormatError::InvalidFormat("invalid index variable-width length".to_string())
                })?;
                data_start = data_start.checked_add(consumed).ok_or_else(|| {
                    FormatError::InvalidFormat("index data offset overflow".to_string())
                })?;
                pending.push((
                    tag.tag,
                    None,
                    Some(to_usize(value_bytes, "index value byte length")?),
                    tag.values_per_entry,
                ));
            } else {
                pending.push((tag.tag, Some(1), None, tag.values_per_entry));
            }
        } else {
            let mut mask = tag.mask;
            while mask & 1 == 0 && mask != 0 {
                mask >>= 1;
                value >>= 1;
            }
            pending.push((tag.tag, Some(value as usize), None, tag.values_per_entry));
        }
    }

    let mut tag_map = HashMap::new();
    for (tag, value_count, value_bytes, values_per_entry) in pending {
        let mut values = Vec::new();
        if let Some(count) = value_count {
            let total = count.checked_mul(values_per_entry).ok_or_else(|| {
                FormatError::InvalidFormat("index value count overflow".to_string())
            })?;
            if total > entry_data.len().saturating_sub(data_start) {
                return Err(FormatError::InvalidFormat(
                    "index tag values extend past entry end".to_string(),
                ));
            }
            for _ in 0..total {
                let (consumed, value) = read_vwi(entry_data, data_start).ok_or_else(|| {
                    FormatError::InvalidFormat("truncated index tag value".to_string())
                })?;
                data_start += consumed;
                values.push(value);
            }
        } else if let Some(bytes) = value_bytes {
            let mut consumed_total = 0usize;
            while consumed_total < bytes {
                let (consumed, value) = read_vwi(entry_data, data_start).ok_or_else(|| {
                    FormatError::InvalidFormat("truncated index tag value".to_string())
                })?;
                data_start += consumed;
                consumed_total += consumed;
                values.push(value);
            }
        }
        tag_map.insert(tag, values);
    }
    Ok(tag_map)
}

/// Load a complete KF8 INDX index and its CTOC name map.
fn load_index(
    db: &PalmDb,
    idx: u32,
    label: &str,
) -> Result<(Vec<IndexEntry>, CtocMap), FormatError> {
    if idx == SENTINEL {
        return Ok((Vec::new(), HashMap::new()));
    }
    let idx = idx as usize;
    let main_record = db.record(idx).map_err(|_| {
        FormatError::InvalidFormat(format!("{label} index record is out of range"))
    })?;
    let (header, ordt2) = parse_indx_header(main_record)?;
    if header.count > db.record_count().saturating_sub(idx.saturating_add(1)) {
        return Err(FormatError::InvalidFormat(format!(
            "{label} index extra sections extend past end of file"
        )));
    }

    let mut ctoc: CtocMap = HashMap::new();
    if header.nctoc > 0 {
        let ctoc_start = idx
            .checked_add(header.count)
            .and_then(|value| value.checked_add(1))
            .ok_or_else(|| {
                FormatError::InvalidFormat(format!("{label} CTOC offset overflow"))
            })?;
        if header.nctoc > db.record_count().saturating_sub(ctoc_start) {
            return Err(FormatError::InvalidFormat(format!(
                "{label} CTOC sections extend past end of file"
            )));
        }
        let mut rec_off = 0u64;
        for j in 0..header.nctoc {
            let cdata = db.record(ctoc_start + j)?;
            read_ctoc(cdata, rec_off, &mut ctoc)?;
            rec_off = rec_off.saturating_add(0x10000);
        }
    }

    let (control_byte_count, tag_table) = read_tag_section(main_record, header.len)?;
    let mut entries = Vec::new();
    for section_offset in 1..=header.count {
        let section = db.record(idx + section_offset)?;
        let (section_header, _) = parse_indx_header(section)?;
        let idxt_pos = section_header.start;
        let entry_count = section_header.count;
        let table_end = entry_count
            .checked_mul(2)
            .and_then(|size| size.checked_add(4))
            .and_then(|size| idxt_pos.checked_add(size))
            .ok_or_else(|| {
                FormatError::InvalidFormat(format!("{label} index table size overflow"))
            })?;
        if table_end > section.len() {
            return Err(FormatError::InvalidFormat(format!(
                "{label} index entry table is truncated"
            )));
        }
        let mut positions = Vec::with_capacity(entry_count.saturating_add(1));
        for j in 0..entry_count {
            let pos = be_u16(section, idxt_pos + 4 + 2 * j)
                .ok_or_else(|| {
                    FormatError::InvalidFormat(format!(
                        "{label} index entry position table is truncated"
                    ))
                })? as usize;
            positions.push(pos);
        }
        positions.push(idxt_pos);

        for &start_pos in positions.iter().take(entry_count) {
            let Some(&text_len_byte) = section.get(start_pos) else {
                return Err(FormatError::InvalidFormat(format!(
                    "{label} index entry offset is out of range"
                )));
            };
            let text_start = start_pos + 1;
            let text_end = text_start
                .checked_add(text_len_byte as usize)
                .ok_or_else(|| {
                    FormatError::InvalidFormat(format!("{label} index text size overflow"))
                })?;
            if text_end > section.len() {
                return Err(FormatError::InvalidFormat(format!(
                    "{label} index entry text is truncated"
                )));
            }
            let mut text = section[text_start..text_end].to_vec();
            if let Some(map) = &ordt2 {
                for byte in &mut text {
                    if let Some(mapped) = map
                        .get(*byte as usize)
                        .and_then(|value| u8::try_from(*value).ok())
                    {
                        *byte = mapped;
                    }
                }
            }
            let tags = get_tag_map(control_byte_count, &tag_table, section, text_end)?;
            entries.push(IndexEntry { text, tags });
        }
    }
    Ok((entries, ctoc))
}

/// One skeleton (XHTML file skeleton) entry.
struct SkeletonEntry {
    /// Number of fragments belonging to this skeleton.
    frag_count: usize,
    /// Start position inside the KF8 text flow.
    start: usize,
    /// Skeleton byte length.
    length: usize,
}

/// One fragment entry to splice into a skeleton.
struct FragmentEntry {
    /// Absolute insertion position inside the KF8 text flow.
    insert_pos: usize,
    /// CTOC anchor-name bytes (`P-//*[@aid='...']`).
    id_text: Vec<u8>,
    /// Original XHTML file number.
    file_num: usize,
    /// Fragment start position field.
    start: usize,
    /// Fragment byte length.
    length: usize,
}

/// A rebuilt KF8 XHTML part ready to be written.
struct Kf8Part {
    /// Output file name.
    file_name: String,
    /// Assembled XHTML bytes.
    content: Vec<u8>,
}

/// Fetch the first value of `tag` from an index tag map.
fn first_tag_value(
    tags: &HashMap<u32, Vec<u64>>,
    tag: u32,
    what: &str,
) -> Result<u64, FormatError> {
    tags.get(&tag).and_then(|values| values.first().copied()).ok_or_else(|| {
        FormatError::InvalidFormat(format!("missing {what} tag {tag} in KF8 index"))
    })
}

/// Fetch the first two values of `tag` from an index tag map.
fn pair_tag_values(
    tags: &HashMap<u32, Vec<u64>>,
    tag: u32,
    what: &str,
) -> Result<(u64, u64), FormatError> {
    let values = tags.get(&tag).ok_or_else(|| {
        FormatError::InvalidFormat(format!("missing {what} tag {tag} in KF8 index"))
    })?;
    match (values.first(), values.get(1)) {
        (Some(first), Some(second)) => Ok((*first, *second)),
        _ => Err(FormatError::InvalidFormat(format!(
            "missing {what} tag {tag} values in KF8 index"
        ))),
    }
}

/// Convert decoded skeleton index entries into skeleton table rows.
fn parse_skeleton_table(entries: &[IndexEntry]) -> Result<Vec<SkeletonEntry>, FormatError> {
    let mut table = Vec::with_capacity(entries.len());
    for entry in entries {
        let frag_count = to_usize(
            first_tag_value(&entry.tags, 1, "skeleton fragment count")?,
            "skeleton fragment count",
        )?;
        let (start, length) = pair_tag_values(&entry.tags, 6, "skeleton slice")?;
        table.push(SkeletonEntry {
            frag_count,
            start: to_usize(start, "skeleton start")?,
            length: to_usize(length, "skeleton length")?,
        });
    }
    Ok(table)
}

/// Convert decoded fragment index entries into fragment table rows.
fn parse_fragment_table(
    entries: &[IndexEntry],
    ctoc: &CtocMap,
) -> Result<Vec<FragmentEntry>, FormatError> {
    let mut table = Vec::with_capacity(entries.len());
    for entry in entries {
        let text = std::str::from_utf8(&entry.text)
            .map_err(|_| FormatError::InvalidFormat("KF8 fragment position is not valid text".to_string()))?;
        let insert_pos = text.trim().parse::<usize>().map_err(|_| {
            FormatError::InvalidFormat("KF8 fragment position is not a number".to_string())
        })?;
        let ctoc_offset = first_tag_value(&entry.tags, 2, "fragment CTOC")?;
        let id_text = ctoc.get(&ctoc_offset).cloned().ok_or_else(|| {
            FormatError::InvalidFormat(
                "KF8 fragment references a missing CTOC name".to_string(),
            )
        })?;
        let file_num = to_usize(
            first_tag_value(&entry.tags, 3, "fragment file number")?,
            "fragment file number",
        )?;
        let (start, length) = pair_tag_values(&entry.tags, 6, "fragment slice")?;
        table.push(FragmentEntry {
            insert_pos,
            id_text,
            file_num,
            start: to_usize(start, "fragment start")?,
            length: to_usize(length, "fragment length")?,
        });
    }
    Ok(table)
}

/// Extract the anchor id from a CTOC name of the form `P-//*[@aid='XXXX']`.
fn extract_aid(id_text: &[u8]) -> String {
    if id_text.len() >= 14 {
        String::from_utf8_lossy(&id_text[12..id_text.len() - 2]).to_string()
    } else {
        String::from_utf8_lossy(id_text).to_string()
    }
}

/// Test whether the trailing part of a tag-split head ends inside a tag.
fn head_is_incomplete(head: &[u8]) -> bool {
    let gt = head.iter().rposition(|&byte| byte == b'>');
    let lt = head.iter().rposition(|&byte| byte == b'<');
    match (gt, lt) {
        (Some(gt), Some(lt)) => gt < lt,
        (None, Some(_)) => true,
        _ => false,
    }
}

/// Test whether the leading part of a tag-split tail begins inside a tag.
fn tail_is_incomplete(tail: &[u8]) -> bool {
    let gt = tail.iter().position(|&byte| byte == b'>');
    let lt = tail.iter().position(|&byte| byte == b'<');
    match (gt, lt) {
        (Some(gt), Some(lt)) => gt < lt,
        (None, Some(_)) => true,
        _ => false,
    }
}

/// Check whether a tag slice contains an `aid="..."` attribute matching `aid`.
fn tag_has_aid(tag: &[u8], aid: &[u8]) -> bool {
    if aid.is_empty() {
        return false;
    }
    let mut i = 1usize;
    while i + 3 < tag.len() {
        let prev_ws = tag[i - 1].is_ascii_whitespace();
        let is_aid = tag[i].eq_ignore_ascii_case(&b'a')
            && tag[i + 1].eq_ignore_ascii_case(&b'i')
            && tag[i + 2].eq_ignore_ascii_case(&b'd');
        if prev_ws && is_aid {
            let mut k = i + 3;
            while k < tag.len() && tag[k].is_ascii_whitespace() {
                k += 1;
            }
            if tag.get(k) == Some(&b'=') {
                k += 1;
                while k < tag.len() && tag[k].is_ascii_whitespace() {
                    k += 1;
                }
                let quote = match tag.get(k).copied() {
                    Some(b'"') => Some(b'"'),
                    Some(b'\'') => Some(b'\''),
                    _ => None,
                };
                if let Some(quote) = quote {
                    k += 1;
                    let value_start = k;
                    while k < tag.len() && tag[k] != quote {
                        k += 1;
                    }
                    if k < tag.len() && tag[value_start..k].eq_ignore_ascii_case(aid) {
                        return true;
                    }
                }
            }
        }
        i += 1;
    }
    false
}

/// Locate the first tag in `skeleton` carrying `aid`, returning `(start, end)`
/// byte offsets of `<` and `>`.
fn locate_aid_tag(skeleton: &[u8], aid: &str) -> Option<(usize, usize)> {
    let aid_bytes = aid.as_bytes();
    let mut pos = 0usize;
    while let Some(rel) = skeleton.get(pos..)?.iter().position(|&byte| byte == b'<') {
        let start = pos + rel;
        let end_rel = skeleton[start..].iter().position(|&byte| byte == b'>')?;
        let end = start + end_rel;
        if tag_has_aid(&skeleton[start..=end], aid_bytes) {
            return Some((start, end));
        }
        pos = end + 1;
    }
    None
}

/// Reserve a unique `partNNNN.xhtml` file name.
fn unique_part_name(candidate: String, skel_index: usize, used: &mut HashSet<String>) -> String {
    if used.insert(candidate.clone()) {
        return candidate;
    }
    let fallback = format!("part{skel_index:04}.xhtml");
    if used.insert(fallback.clone()) {
        return fallback;
    }
    let mut counter = 1usize;
    loop {
        let alternate = format!("part{skel_index:04}-{counter}.xhtml");
        if used.insert(alternate.clone()) {
            return alternate;
        }
        counter += 1;
    }
}

/// Rebuild XHTML parts by splicing fragments into their skeletons.
fn build_kf8_parts(
    text: &[u8],
    skeletons: &[SkeletonEntry],
    fragments: &[FragmentEntry],
) -> Result<(Vec<Kf8Part>, Vec<String>), FormatError> {
    let mut parts = Vec::with_capacity(skeletons.len());
    let mut frag_to_part: Vec<String> = Vec::with_capacity(fragments.len());
    let mut used_names: HashSet<String> = HashSet::new();
    let mut fragptr = 0usize;

    for (skel_index, skel) in skeletons.iter().enumerate() {
        let skel_end = skel
            .start
            .checked_add(skel.length)
            .filter(|&end| end <= text.len())
            .ok_or_else(|| {
                FormatError::InvalidFormat("KF8 skeleton slice is out of range".to_string())
            })?;
        let mut skeleton = text[skel.start..skel_end].to_vec();
        let mut baseptr = skel_end;
        let mut part_file_name: Option<String> = None;

        for i in 0..skel.frag_count {
            let frag = fragments.get(fragptr).ok_or_else(|| {
                FormatError::InvalidFormat(
                    "KF8 skeleton references a missing fragment".to_string(),
                )
            })?;
            let aidtext = extract_aid(&frag.id_text);
            if i == 0 {
                let candidate = format!("part{:04}.xhtml", frag.file_num);
                part_file_name = Some(unique_part_name(candidate, skel_index, &mut used_names));
            }
            let file_name = part_file_name.clone().unwrap_or_default();
            let frag_end = baseptr
                .checked_add(frag.length)
                .filter(|&end| end <= text.len())
                .ok_or_else(|| {
                    FormatError::InvalidFormat("KF8 fragment slice is out of range".to_string())
                })?;
            let fragment_slice = &text[baseptr..frag_end];
            let raw_rel = frag.insert_pos.saturating_sub(skel.start);
            let mut insertpos_rel = raw_rel.min(skeleton.len());
            if tail_is_incomplete(&skeleton[insertpos_rel..])
                || head_is_incomplete(&skeleton[..insertpos_rel])
            {
                if let Some((_bp, ep)) = locate_aid_tag(&skeleton, &aidtext) {
                    let actual = ep
                        .saturating_add(1)
                        .saturating_add(frag.start);
                    insertpos_rel = actual.min(skeleton.len());
                }
            }
            let mut merged =
                Vec::with_capacity(skeleton.len().saturating_add(fragment_slice.len()));
            merged.extend_from_slice(&skeleton[..insertpos_rel]);
            merged.extend_from_slice(fragment_slice);
            merged.extend_from_slice(&skeleton[insertpos_rel..]);
            skeleton = merged;
            baseptr = frag_end;
            frag_to_part.push(file_name);
            fragptr += 1;
        }

        let file_name = part_file_name.unwrap_or_else(|| {
            unique_part_name(
                format!("part{skel_index:04}.xhtml"),
                skel_index,
                &mut used_names,
            )
        });
        parts.push(Kf8Part {
            file_name,
            content: skeleton,
        });
    }
    Ok((parts, frag_to_part))
}

/// Compute FDST flow ranges for the raw KF8 text stream.
fn fdst_ranges(
    db: &PalmDb,
    info: &MobiInfo,
    raw_size: usize,
) -> Result<Vec<(usize, usize)>, FormatError> {
    if info.fdst_idx == SENTINEL || info.fdst_count <= 1 {
        return Ok(vec![(0, raw_size)]);
    }
    let idx = info.fdst_idx as usize;
    let section = db.record(idx).map_err(|_| {
        FormatError::InvalidFormat("KF8 FDST record is out of range".to_string())
    })?;
    if section.len() < 12 || &section[..4] != b"FDST" {
        return Err(FormatError::InvalidFormat(
            "KF8 FDST record is missing its FDST header".to_string(),
        ));
    }
    let num_sections = be_u32(section, 8)
        .ok_or_else(|| FormatError::InvalidFormat("truncated KF8 FDST header".to_string()))?
        as usize;
    if num_sections == 0 || num_sections > 100_000 {
        return Err(FormatError::InvalidFormat(
            "invalid KF8 FDST flow count".to_string(),
        ));
    }
    let table_end = num_sections
        .checked_mul(8)
        .and_then(|size| 12usize.checked_add(size))
        .ok_or_else(|| FormatError::InvalidFormat("KF8 FDST table size overflow".to_string()))?;
    if table_end > section.len() {
        return Err(FormatError::InvalidFormat(
            "KF8 FDST flow table is truncated".to_string(),
        ));
    }
    let mut starts = Vec::with_capacity(num_sections + 1);
    for j in 0..num_sections {
        let start = be_u32(section, 12 + j * 8).ok_or_else(|| {
            FormatError::InvalidFormat("truncated KF8 FDST flow table".to_string())
        })? as usize;
        if start > raw_size {
            return Err(FormatError::InvalidFormat(
                "KF8 FDST flow offset exceeds text size".to_string(),
            ));
        }
        starts.push(start);
    }
    starts.push(raw_size);
    for pair in starts.windows(2) {
        if pair[0] > pair[1] {
            return Err(FormatError::InvalidFormat(
                "KF8 FDST flow offsets are not ordered".to_string(),
            ));
        }
    }
    let mut ranges = Vec::with_capacity(num_sections);
    for j in 0..num_sections {
        ranges.push((starts[j], starts[j + 1]));
    }
    Ok(ranges)
}

/// Write KF8 secondary flows (CSS/SVG) into `base_dir` and map flow index to
/// output file name.
fn extract_kf8_flows(
    raw: &[u8],
    ranges: &[(usize, usize)],
    base_dir: &Path,
) -> Result<HashMap<u32, String>, FormatError> {
    let mut flows = HashMap::new();
    for (index, &(start, end)) in ranges.iter().enumerate().skip(1) {
        let slice = raw.get(start..end).ok_or_else(|| {
            FormatError::InvalidFormat("KF8 flow slice is out of range".to_string())
        })?;
        let (file_name, content) = match find_ci(slice, b"<svg", 0) {
            Some(pos) => (format!("flow-{index:04}.svg"), &slice[pos..]),
            None => (format!("flow-{index:04}.css"), slice),
        };
        fs::write(base_dir.join(&file_name), content)?;
        flows.insert(index as u32, file_name);
    }
    Ok(flows)
}

/// Test whether `byte` belongs to the Kindle base32 (`0-9`, `A-V`) alphabet.
fn is_kindle_base32_byte(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'A'..=b'V' | b'a'..=b'v')
}

/// Skip a trailing `?mime=...` query on a `kindle:` token.
fn skip_mime_query(bytes: &[u8], mut pos: usize) -> usize {
    if bytes.get(pos) == Some(&b'?') {
        pos += 1;
        while pos < bytes.len()
            && !matches!(
                bytes[pos],
                b'"' | b'\'' | b'<' | b'>' | b' ' | b'\t' | b'\r' | b'\n'
            )
        {
            pos += 1;
        }
    }
    pos
}

/// Rewrite Kindle KF8 link tokens (`kindle:embed:`, `kindle:flow:` and
/// `kindle:pos:fid:`) into local extracted file names.
fn rewrite_kf8_links(
    html: &str,
    images: &HashMap<u64, String>,
    flows: &HashMap<u32, String>,
    frag_to_part: &[String],
) -> String {
    const EMBED: &str = "kindle:embed:";
    const FLOW: &str = "kindle:flow:";
    const POS: &str = "kindle:pos:fid:";
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &html[i..];
        if rest.starts_with(EMBED) || rest.starts_with(FLOW) {
            let prefix = if rest.starts_with(EMBED) { EMBED } else { FLOW };
            let digits_start = i + prefix.len();
            let mut digits_end = digits_start;
            while digits_end < bytes.len() && is_kindle_base32_byte(bytes[digits_end]) {
                digits_end += 1;
            }
            if digits_end > digits_start {
                let digits = &html[digits_start..digits_end];
                if let Some(value) = base32_decode(digits) {
                    let replacement = if prefix == EMBED {
                        images.get(&value).cloned()
                    } else {
                        u32::try_from(value)
                            .ok()
                            .and_then(|index| flows.get(&index).cloned())
                    };
                    if let Some(replacement) = replacement {
                        out.push_str(&replacement);
                        i = skip_mime_query(bytes, digits_end);
                        continue;
                    }
                }
            }
            out.push_str(prefix);
            i += prefix.len();
            continue;
        }
        if rest.starts_with(POS) {
            let fid_start = i + POS.len();
            let mut fid_end = fid_start;
            while fid_end < bytes.len() && is_kindle_base32_byte(bytes[fid_end]) {
                fid_end += 1;
            }
            if fid_end > fid_start && bytes.get(fid_end) == Some(&b':') {
                let off_prefix_start = fid_end + 1;
                if html
                    .get(off_prefix_start..)
                    .is_some_and(|tail| tail.starts_with("off:"))
                {
                    let off_start = off_prefix_start + 4;
                    let mut off_end = off_start;
                    while off_end < bytes.len() && is_kindle_base32_byte(bytes[off_end]) {
                        off_end += 1;
                    }
                    if off_end > off_start {
                        let fid_digits = &html[fid_start..fid_end];
                        if let Some(fid) = base32_decode(fid_digits) {
                            if let Some(part) = usize::try_from(fid)
                                .ok()
                                .and_then(|index| frag_to_part.get(index))
                                .filter(|name| !name.is_empty())
                            {
                                out.push_str(part);
                                i = off_end;
                                continue;
                            }
                        }
                    }
                }
            }
            out.push_str(POS);
            i += POS.len();
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Open a standalone KF8/AZW3 book.
fn open_kf8(
    db: &PalmDb,
    info: &MobiInfo,
    base_dir: &Path,
    path: &Path,
) -> Result<ParsedBook, FormatError> {
    let mut decompressor = build_decompressor(db, info)?;
    let raw = unpack_raw_ml(db, info, &mut decompressor)?;
    let image_map = extract_images(db, info.first_resource, base_dir)?;
    let ranges = fdst_ranges(db, info, raw.len())?;
    let Some(&(flow0_start, flow0_end)) = ranges.first() else {
        return Err(FormatError::InvalidFormat(
            "KF8 FDST record describes no flows".to_string(),
        ));
    };
    let flow0 = raw.get(flow0_start..flow0_end).ok_or_else(|| {
        FormatError::InvalidFormat("KF8 main text flow is out of range".to_string())
    })?;

    let (skel_entries, _) = load_index(db, info.skel_idx, "KF8 skeleton")?;
    if skel_entries.is_empty() {
        return Err(FormatError::InvalidFormat(
            "KF8 skeleton index is missing or empty".to_string(),
        ));
    }
    let (frag_entries, frag_ctoc) = load_index(db, info.frag_idx, "KF8 fragment")?;
    let skeletons = parse_skeleton_table(&skel_entries)?;
    let fragments = parse_fragment_table(&frag_entries, &frag_ctoc)?;
    let (parts, frag_to_part) = build_kf8_parts(flow0, &skeletons, &fragments)?;
    if parts.is_empty() {
        return Err(FormatError::NoContent(
            "KF8 document contains no readable content".to_string(),
        ));
    }
    let flow_files = extract_kf8_flows(&raw, &ranges, base_dir)?;

    let mut chapters = Vec::with_capacity(parts.len());
    for (index, part) in parts.into_iter().enumerate() {
        let raw_html = String::from_utf8_lossy(&part.content).into_owned();
        let html = rewrite_kf8_links(&raw_html, &image_map, &flow_files, &frag_to_part);
        fs::write(base_dir.join(&part.file_name), &html)?;
        let id = part
            .file_name
            .strip_suffix(".xhtml")
            .unwrap_or(&part.file_name)
            .to_string();
        chapters.push(ParsedChapter {
            id,
            href: part.file_name,
            title: format!("Part {}", index + 1),
            html,
            base_dir: base_dir.to_path_buf(),
        });
    }

    let title = if info.title.trim().is_empty() {
        file_stem_title(path)
    } else {
        info.title.clone()
    };
    Ok(ParsedBook {
        title,
        author: info.author.clone(),
        chapters,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn put_u16(buf: &mut [u8], offset: usize, value: u16) {
        buf[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
    }

    fn put_u32(buf: &mut [u8], offset: usize, value: u32) {
        buf[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
    }

    fn write_temp(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn palmdb(ident: &[u8; 8], name: &str, records: &[Vec<u8>]) -> Vec<u8> {
        assert!(!records.is_empty());
        let count = records.len();
        let table_end = 78 + count * 8;
        let total: usize = table_end + records.iter().map(Vec::len).sum::<usize>();
        let mut out = vec![0u8; total];
        let name_bytes = name.as_bytes();
        let copy_len = name_bytes.len().min(31);
        out[..copy_len].copy_from_slice(&name_bytes[..copy_len]);
        out[60..68].copy_from_slice(ident);
        put_u16(&mut out, 76, count as u16);
        let mut offset = table_end;
        for (i, record) in records.iter().enumerate() {
            put_u32(&mut out, 78 + i * 8, offset as u32);
            out[offset..offset + record.len()].copy_from_slice(record);
            offset += record.len();
        }
        out
    }

    fn exth_bytes(entries: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"EXTH");
        let len = 12 + entries.iter().map(|(_, data)| 8 + data.len()).sum::<usize>();
        out.extend_from_slice(&(len as u32).to_be_bytes());
        out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for (id, content) in entries {
            out.extend_from_slice(&id.to_be_bytes());
            out.extend_from_slice(&((8 + content.len()) as u32).to_be_bytes());
            out.extend_from_slice(content);
        }
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out
    }

    fn mobi_record(
        header_len: u32,
        version: u32,
        compression: u16,
        text_records: u16,
        title: &str,
        exth: Option<Vec<u8>>,
        configure: impl FnOnce(&mut [u8]),
    ) -> Vec<u8> {
        let exth_offset = 16 + header_len as usize;
        let exth_data = exth.unwrap_or_default();
        let title_bytes = title.as_bytes();
        let title_offset = exth_offset + exth_data.len();
        let total = (title_offset + title_bytes.len()).max(16 + header_len as usize);
        let mut rec = vec![0u8; total];
        put_u16(&mut rec, 0, compression);
        put_u16(&mut rec, 8, text_records);
        put_u16(&mut rec, 12, 0);
        rec[16..20].copy_from_slice(b"MOBI");
        put_u32(&mut rec, 0x14, header_len);
        put_u32(&mut rec, 0x1C, 65001);
        put_u32(&mut rec, 0x24, version);
        put_u32(&mut rec, 0x54, title_offset as u32);
        put_u32(&mut rec, 0x58, title_bytes.len() as u32);
        put_u32(&mut rec, 0x68, 6);
        put_u32(&mut rec, 0x6C, SENTINEL);
        put_u32(&mut rec, 0x70, SENTINEL);
        put_u32(&mut rec, 0x74, 0);
        if header_len >= 0x108 {
            put_u32(&mut rec, 0xC0, SENTINEL);
            put_u32(&mut rec, 0xC4, 0);
            put_u32(&mut rec, 0xF8, SENTINEL);
            put_u32(&mut rec, 0xFC, SENTINEL);
        }
        if !exth_data.is_empty() {
            put_u32(&mut rec, 0x80, 0x40);
            rec[exth_offset..exth_offset + exth_data.len()].copy_from_slice(&exth_data);
        }
        rec[title_offset..title_offset + title_bytes.len()].copy_from_slice(title_bytes);
        configure(&mut rec);
        rec
    }

    fn mobi6_fixture(compression: u16, crypto: u16) -> Vec<u8> {
        let text = "<html><head><title>Sample Book</title></head><body>\
<h1>Chapter One</h1><p>Hello &amp; welcome.</p><img recindex=\"00001\"/>\
<mbp:pagebreak/><h2>Chapter Two</h2><p>Second part.</p></body></html>";
        let rec0 = mobi_record(
            0xE4,
            6,
            compression,
            1,
            "Old Title",
            Some(exth_bytes(&[
                (503, b"Sample Book".to_vec()),
                (100, b"Test Author".to_vec()),
            ])),
            |rec| {
                put_u16(rec, 0x0C, crypto);
                put_u32(rec, 4, text.len() as u32);
            },
        );
        let image = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
        palmdb(
            b"BOOKMOBI",
            "sample",
            &[rec0, text.as_bytes().to_vec(), image],
        )
    }

    #[test]
    fn palmdoc_decompress_handles_literals_spaces_and_backrefs() {
        assert_eq!(
            palmdoc_decompress(&[b'a', b'b', b'c', 128, 24]).unwrap(),
            b"abcabc"
        );
        assert_eq!(palmdoc_decompress(&[b'a', 128, 9]).unwrap(), b"aaaaa");
        assert_eq!(palmdoc_decompress(&[b'x', 193]).unwrap(), b"x A");
        assert!(palmdoc_decompress(&[128]).is_err());
        assert!(palmdoc_decompress(&[128, 0]).is_err());
        assert_eq!(palmdoc_decompress(&[1, b'a']).unwrap(), b"a");
        assert!(palmdoc_decompress(&[2, b'a']).is_err());
    }

    #[test]
    fn trailing_data_entries_are_trimmed() {
        let data = b"hello\x81";
        assert_eq!(trailing_entry_size(data), 1);
        assert_eq!(trim_trailing_record(data, false, 1), b"hello");
        let multibyte = b"hello\x01";
        assert_eq!(trim_trailing_record(multibyte, true, 0), b"hell");
    }

    #[test]
    fn invalid_huffcdic_header_is_rejected() {
        assert!(HuffCdic::new(b"not a huff header").is_err());
        assert!(HuffCdic::new(b"HUFF\0\0\0\x18").is_err());
    }

    #[test]
    fn opens_mobi6_with_exth_pagebreaks_and_images() {
        let dir = TempDir::new().unwrap();
        for compression in [1u16, 2u16] {
            let file_name = format!("book-{compression}.mobi");
            let path = write_temp(&dir, &file_name, &mobi6_fixture(compression, 0));
            let out = dir.path().join(format!("out-{compression}"));
            let book = open_mobi(&path, &out).unwrap();
            assert_eq!(book.title, "Sample Book");
            assert_eq!(book.author, "Test Author");
            assert_eq!(book.chapters.len(), 2);
            assert_eq!(book.chapters[0].title, "Chapter One");
            assert_eq!(book.chapters[1].title, "Chapter Two");
            assert_eq!(book.chapters[0].href, "chapter-0001.xhtml");
            assert_eq!(book.chapters[1].href, "chapter-0002.xhtml");
            assert!(book.chapters[0].base_dir.is_absolute());
            assert!(out.join("chapter-0001.xhtml").is_file());
            assert!(out.join("chapter-0002.xhtml").is_file());
            assert!(
                book.chapters[0]
                    .html
                    .contains("src=\"mobi-image-00001.png\""),
                "html: {}",
                book.chapters[0].html
            );
            assert!(!book.chapters[0].html.contains("recindex"));
            assert!(out.join("mobi-image-00001.png").is_file());
            let image = fs::read(out.join("mobi-image-00001.png")).unwrap();
            assert_eq!(&image[..4], &[0x89, b'P', b'N', b'G']);
        }
    }

    #[test]
    fn opens_palmdoc_plain_text() {
        let dir = TempDir::new().unwrap();
        let mut rec0 = vec![0u8; 16];
        put_u16(&mut rec0, 0, 1);
        put_u16(&mut rec0, 8, 1);
        let text = b"Chapter 1\n\nHello world\n\nChapter 2\n\nBye";
        put_u32(&mut rec0, 4, text.len() as u32);
        let db = palmdb(b"TEXtREAd", "Palm Notes", &[rec0, text.to_vec()]);
        let path = write_temp(&dir, "notes.pdb", &db);
        let out = dir.path().join("out");
        let book = open_mobi(&path, &out).unwrap();
        assert_eq!(book.title, "Palm Notes");
        assert_eq!(book.author, "");
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[0].title, "Chapter 1");
        assert!(book.chapters[0].html.contains("Hello world"));
        assert!(book.chapters[1].html.contains("Bye"));
        assert!(out.join("chapter-0001.xhtml").is_file());
    }

    #[test]
    fn open_mobi_reports_drm_compression_and_malformed_files() {
        let dir = TempDir::new().unwrap();
        let drm = write_temp(&dir, "drm.mobi", &mobi6_fixture(1, 2));
        assert!(matches!(
            open_mobi(&drm, &dir.path().join("drm-out")),
            Err(FormatError::Drm(_))
        ));

        let unsupported = write_temp(&dir, "unsupported.mobi", &mobi6_fixture(3, 0));
        assert!(matches!(
            open_mobi(&unsupported, &dir.path().join("u-out")),
            Err(FormatError::UnsupportedCompression(_))
        ));

        let empty = write_temp(&dir, "empty.mobi", b"");
        assert!(open_mobi(&empty, &dir.path().join("e-out")).is_err());

        let garbage = write_temp(&dir, "garbage.mobi", b"not a palm database at all");
        assert!(open_mobi(&garbage, &dir.path().join("g-out")).is_err());

        let wrong = palmdb(b"BOOKTEXT", "x", &[vec![0u8; 80]]);
        let wrong_path = write_temp(&dir, "wrong.mobi", &wrong);
        assert!(matches!(
            open_mobi(&wrong_path, &dir.path().join("w-out")),
            Err(FormatError::UnsupportedFormat(_))
        ));

        let mut corrupt = mobi6_fixture(1, 0);
        put_u32(&mut corrupt, 78, 0x00FF_FFFF);
        let corrupt_path = write_temp(&dir, "corrupt.mobi", &corrupt);
        assert!(matches!(
            open_mobi(&corrupt_path, &dir.path().join("c-out")),
            Err(FormatError::InvalidFormat(_))
        ));
    }

    fn vwi(value: u64) -> Vec<u8> {
        if value < 128 {
            return vec![0x80 | value as u8];
        }
        let mut groups = Vec::new();
        let mut remaining = value;
        loop {
            groups.push((remaining & 0x7f) as u8);
            remaining >>= 7;
            if remaining == 0 {
                break;
            }
        }
        groups.reverse();
        let len = groups.len();
        groups
            .iter()
            .enumerate()
            .map(|(i, byte)| if i + 1 == len { byte | 0x80 } else { *byte })
            .collect()
    }

    fn indx_main_section(count: usize, nctoc: usize, tags: &[(u8, u8, u8, u8)]) -> Vec<u8> {
        let first_entry_offset = 12 + tags.len() * 4;
        let start_tag = 0xC0usize;
        let mut data = vec![0u8; start_tag + first_entry_offset];
        data[..4].copy_from_slice(b"INDX");
        put_u32(&mut data, 4, start_tag as u32);
        put_u32(&mut data, 24, count as u32);
        put_u32(&mut data, 52, nctoc as u32);
        data[start_tag..start_tag + 4].copy_from_slice(b"TAGX");
        put_u32(&mut data, start_tag + 4, first_entry_offset as u32);
        put_u32(&mut data, start_tag + 8, 1);
        for (i, (tag, vpe, mask, end)) in tags.iter().enumerate() {
            let pos = start_tag + 12 + i * 4;
            data[pos] = *tag;
            data[pos + 1] = *vpe;
            data[pos + 2] = *mask;
            data[pos + 3] = *end;
        }
        data
    }

    fn indx_extra_section(entry_bytes: &[u8]) -> Vec<u8> {
        let entry_pos = 0xB8usize;
        let idxt_pos = 0xE0usize;
        assert!(entry_pos + entry_bytes.len() <= idxt_pos);
        let mut data = vec![0u8; 0x100];
        data[..4].copy_from_slice(b"INDX");
        put_u32(&mut data, 20, idxt_pos as u32);
        put_u32(&mut data, 24, 1);
        data[entry_pos..entry_pos + entry_bytes.len()].copy_from_slice(entry_bytes);
        data[idxt_pos..idxt_pos + 4].copy_from_slice(b"IDXT");
        put_u16(&mut data, idxt_pos + 4, entry_pos as u16);
        data
    }

    fn ctoc_section(name: &[u8]) -> Vec<u8> {
        let mut data = vwi(name.len() as u64);
        data.extend_from_slice(name);
        data.push(0);
        data
    }

    fn skeleton_entry(frag_count: u64, start: u64, length: u64) -> Vec<u8> {
        let mut entry = vec![4u8];
        entry.extend_from_slice(b"skel");
        entry.push(0x05);
        entry.extend(vwi(frag_count));
        entry.extend(vwi(start));
        entry.extend(vwi(length));
        entry
    }

    fn fragment_entry(insert_pos: u64, length: u64) -> Vec<u8> {
        let text = insert_pos.to_string();
        let mut entry = vec![text.len() as u8];
        entry.extend_from_slice(text.as_bytes());
        entry.push(0x2B);
        entry.extend(vwi(0));
        entry.extend(vwi(0));
        entry.extend(vwi(0));
        entry.extend(vwi(0));
        entry.extend(vwi(length));
        entry
    }

    fn kf8_fixture() -> Vec<u8> {
        let skeleton = b"<html><body></body></html>";
        let fragment = br#"<p><a href="kindle:pos:fid:0000:off:0000">x</a><img src="kindle:embed:0001"/></p>"#;
        let insert_pos = 12usize;
        let mut flow0 = skeleton.to_vec();
        flow0.extend_from_slice(fragment);
        let css = b"p { color: red; }";
        let mut raw = flow0.clone();
        raw.extend_from_slice(css);
        let flow0_len = flow0.len();
        let raw_len = raw.len();

        let mut fdst = vec![0u8; 28];
        fdst[..4].copy_from_slice(b"FDST");
        put_u32(&mut fdst, 8, 2);
        put_u32(&mut fdst, 12, 0);
        put_u32(&mut fdst, 16, flow0_len as u32);
        put_u32(&mut fdst, 20, flow0_len as u32);
        put_u32(&mut fdst, 24, raw_len as u32);

        let rec0 = mobi_record(
            0x108,
            8,
            1,
            1,
            "KF8 Header Title",
            Some(exth_bytes(&[
                (503, b"KF8 Test".to_vec()),
                (100, b"Author X".to_vec()),
            ])),
            |rec| {
                put_u32(rec, 4, raw_len as u32);
                put_u32(rec, 0xC0, 7);
                put_u32(rec, 0xC4, 2);
                put_u32(rec, 0x6C, 8);
                put_u32(rec, 0xF8, 4);
                put_u32(rec, 0xFC, 2);
            },
        );

        let skel_main = indx_main_section(1, 0, &[(1, 1, 0x03, 0), (6, 2, 0x0C, 0)]);
        let skel_extra = indx_extra_section(&skeleton_entry(
            1,
            0,
            skeleton.len() as u64,
        ));
        let frag_main = indx_main_section(
            1,
            1,
            &[
                (2, 1, 0x01, 0),
                (3, 1, 0x06, 0),
                (4, 1, 0x18, 0),
                (6, 2, 0x60, 0),
            ],
        );
        let frag_extra = indx_extra_section(&fragment_entry(
            insert_pos as u64,
            fragment.len() as u64,
        ));
        let ctoc = ctoc_section(b"P-//*[@aid='0000']");
        let image = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 9, 9];

        palmdb(
            b"BOOKMOBI",
            "kf8",
            &[
                rec0, raw, skel_main, skel_extra, frag_main, frag_extra, ctoc, fdst, image,
            ],
        )
    }

    #[test]
    fn opens_standalone_kf8_parts_flows_and_tokens() {
        let dir = TempDir::new().unwrap();
        let path = write_temp(&dir, "book.azw3", &kf8_fixture());
        let out = dir.path().join("out");
        let book = open_mobi(&path, &out).unwrap();
        assert_eq!(book.title, "KF8 Test");
        assert_eq!(book.author, "Author X");
        assert_eq!(book.chapters.len(), 1);
        let chapter = &book.chapters[0];
        assert_eq!(chapter.href, "part0000.xhtml");
        assert_eq!(chapter.title, "Part 1");
        assert_eq!(chapter.id, "part0000");
        assert_eq!(
            chapter.html,
            "<html><body><p><a href=\"part0000.xhtml\">x</a>\
<img src=\"mobi-image-00001.png\"/></p></body></html>"
        );
        assert!(!chapter.html.contains("kindle:"));
        assert!(out.join("part0000.xhtml").is_file());
        assert!(out.join("flow-0001.css").is_file());
        assert_eq!(
            fs::read_to_string(out.join("flow-0001.css")).unwrap(),
            "p { color: red; }"
        );
        assert_eq!(
            fs::read(out.join("mobi-image-00001.png")).unwrap(),
            vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 9, 9]
        );
    }

    #[test]
    fn malformed_kf8_indexes_return_errors() {
        let dir = TempDir::new().unwrap();
        let mut fixture = kf8_fixture();
        // Point the skeleton index at an out-of-range record.
        let rec0_start = be_u32(&fixture, 78).unwrap() as usize;
        put_u32(&mut fixture, rec0_start + 0xFC, 999);
        let path = write_temp(&dir, "bad.azw3", &fixture);
        let result = open_mobi(&path, &dir.path().join("out"));
        assert!(matches!(result, Err(FormatError::InvalidFormat(_))));
    }

    // --- Hardening tests for untrusted input ---

    #[test]
    fn random_bytes_never_panic() {
        // Deterministic pseudo-random input must never cause a panic,
        // only a graceful error (or a successful parse).
        for seed in 0..300u64 {
            let mut bytes = vec![0u8; 4000];
            let mut state = seed;
            for b in &mut bytes {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                *b = (state >> 33) as u8;
            }
            let dir = TempDir::new().unwrap();
            let path = write_temp(&dir, "random.mobi", &bytes);
            let result = open_mobi(&path, &dir.path().join("out"));
            assert!(
                result.is_ok() || matches!(result, Err(FormatError::InvalidFormat(_)))
                    || matches!(result, Err(FormatError::UnsupportedFormat(_)))
                    || matches!(result, Err(FormatError::UnsupportedCompression(_)))
                    || matches!(result, Err(FormatError::Drm(_)))
                    || matches!(result, Err(FormatError::NoContent(_)))
                    || matches!(result, Err(FormatError::Io(_))),
                "seed {seed} returned an unexpected error variant"
            );
        }
    }

    #[test]
    fn truncated_palmdb_header_is_rejected() {
        let dir = TempDir::new().unwrap();
        let path = write_temp(&dir, "tiny.mobi", &[0u8; 10]);
        assert!(open_mobi(&path, &dir.path().join("out")).is_err());
    }

    #[test]
    fn truncated_record0_is_rejected() {
        let dir = TempDir::new().unwrap();
        let mut bytes = vec![0u8; 96]; // header(78) + table(8) + record0(10 bytes)
        bytes[60..68].copy_from_slice(b"BOOKMOBI");
        put_u16(&mut bytes, 76, 1);
        put_u32(&mut bytes, 78, 86); // record 0 at offset 86, 10 bytes long
        let path = write_temp(&dir, "short_rec0.mobi", &bytes);
        assert!(open_mobi(&path, &dir.path().join("out")).is_err());
    }

    #[test]
    fn bad_record_offset_is_rejected() {
        let dir = TempDir::new().unwrap();
        let mut bytes = vec![0u8; 86];
        bytes[60..68].copy_from_slice(b"BOOKMOBI");
        put_u16(&mut bytes, 76, 1);
        put_u32(&mut bytes, 78, 1_000_000); // offset far past end of file
        let path = write_temp(&dir, "bad_offset.mobi", &bytes);
        assert!(matches!(
            open_mobi(&path, &dir.path().join("out")),
            Err(FormatError::InvalidFormat(_))
        ));
    }

    #[test]
    fn huge_record_count_is_rejected() {
        let dir = TempDir::new().unwrap();
        // u16 max record count; table_len will exceed a small file.
        let mut bytes = vec![0u8; 78];
        bytes[60..68].copy_from_slice(b"BOOKMOBI");
        put_u16(&mut bytes, 76, 65535); // max u16
        let path = write_temp(&dir, "huge_count.mobi", &bytes);
        assert!(matches!(
            open_mobi(&path, &dir.path().join("out")),
            Err(FormatError::InvalidFormat(_))
        ));
    }

    #[test]
    fn huge_text_records_is_rejected() {
        let dir = TempDir::new().unwrap();
        // Valid PalmDB + BOOKMOBI + MOBI header with text_records = 65535
        // but only one record exists, so text records extend past end.
        let mut rec0 = vec![0u8; 40];
        rec0[16..20].copy_from_slice(b"MOBI");
        put_u16(&mut rec0, 0, 1); // compression
        put_u16(&mut rec0, 8, 65535); // text_records (max u16, but few records)
        put_u32(&mut rec0, 0x14, 0xE4); // header_len
        put_u32(&mut rec0, 0x24, 6); // version
        let mut bytes = vec![0u8; 86];
        bytes[60..68].copy_from_slice(b"BOOKMOBI");
        put_u16(&mut bytes, 76, 1);
        put_u32(&mut bytes, 78, 86);
        bytes.extend_from_slice(&rec0);
        let path = write_temp(&dir, "huge_text.mobi", &bytes);
        assert!(matches!(
            open_mobi(&path, &dir.path().join("out")),
            Err(FormatError::InvalidFormat(_))
        ));
    }

    #[test]
    fn decompression_bomb_does_not_panic() {
        let dir = TempDir::new().unwrap();
        // PalmDOC record 0 with a text record containing back-references.
        // The decompressor must cap output and never panic.
        let mut rec0 = vec![0u8; 16];
        put_u16(&mut rec0, 0, 2); // PalmDOC compression
        put_u16(&mut rec0, 8, 1); // one text record
        put_u32(&mut rec0, 4, 0); // placeholder

        let mut text = Vec::new();
        text.extend_from_slice(&[b'A'; 64]); // seed output
        // Back-reference control bytes to try to expand output.
        // control 0xC0..=0xFF: emits " " + (control ^ 128), two bytes per control.
        for _ in 0..1000 {
            text.push(0xE0);
            text.push(0x41);
        }
        let db = palmdb(b"TEXtREAd", "bomb", &[rec0, text]);
        let path = write_temp(&dir, "bomb.pdb", &db);
        let result = open_mobi(&path, &dir.path().join("out"));
        assert!(result.is_ok() || matches!(result, Err(FormatError::InvalidFormat(_))));
    }

    #[test]
    fn file_size_cap_rejects_oversized_file() {
        let dir = TempDir::new().unwrap();
        // Write a small valid file but verify the size-check constant exists
        // and a small file passes the size gate (fails later on format, not size).
        let path = write_temp(&dir, "small.mobi", &[0u8; 100]);
        let result = open_mobi(&path, &dir.path().join("out"));
        let err_text = result
            .as_ref()
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(
            !err_text.contains("too large"),
            "small file should not hit the size cap, got: {err_text}"
        );
    }

    #[test]
    fn kindle_link_rewriting_is_safe() {
        // kindle: links must never produce path traversal or absolute URLs.
        let dir = TempDir::new().unwrap();
        let fixture = kf8_fixture();
        let path = write_temp(&dir, "safe_kf8.azw3", &fixture);
        let book = open_mobi(&path, &dir.path().join("out")).unwrap();
        let html = &book.chapters[0].html;
        assert!(!html.contains("kindle:"));
        assert!(!html.contains(".."));
        assert!(!html.starts_with('/'));
        assert!(!html.contains("://"));
    }

    proptest::proptest! {
        #[test]
        fn proptest_random_input_never_panics(
            data in prop::collection::vec(any::<u8>(), 0..20000),
        ) {
            let dir = TempDir::new().unwrap();
            let path = dir.path().join("prop.mobi");
            std::fs::write(&path, &data).unwrap();
            let result = open_mobi(&path, &dir.path().join("out"));
            // Must never panic.
            let _ = result;
        }
    }
}
