//! INPUT:  a seekable ZIP/APK/XAPK file and strict safety caps
//! OUTPUT:  validated central-directory entries and O(1)-memory streaming extraction with CRC-32 verification
//! POS:    zero-unsafe ZIP/ZIP64 reader enforcing Zip Slip rejection, symlink denial, size caps and CRC-32 checks
#![forbid(unsafe_code)]

use crate::archive::crc32::Crc32Writer;
use crate::archive::deflate::{inflate_raw_stream, STREAM_CHUNK_BYTES};
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

const EOCD_SIG: u32 = 0x0605_4b50;
const ZIP64_EOCD_LOC_SIG: u32 = 0x0706_4b50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4b50;
const CD_SIG: u32 = 0x0201_4b50;
const LFH_SIG: u32 = 0x0403_4b50;

pub const MAX_ENTRIES_DEFAULT: usize = 32_000;
pub const MAX_MEMBER_BYTES_DEFAULT: u64 = 512 * 1024 * 1024;
pub const MAX_TOTAL_BYTES_DEFAULT: u64 = 4 * 1024 * 1024 * 1024;
pub const MAX_TEMP_BYTES_DEFAULT: u64 = 2 * 1024 * 1024 * 1024;

/// Safety limits for archive inspection & extraction (safe defaults, overridable via CLI/recipe).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractLimits {
    pub max_entries: usize,
    pub max_member_bytes: u64,
    pub max_total_bytes: u64,
    pub max_temp_bytes: u64,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_ENTRIES_DEFAULT,
            max_member_bytes: MAX_MEMBER_BYTES_DEFAULT,
            max_total_bytes: MAX_TOTAL_BYTES_DEFAULT,
            max_temp_bytes: MAX_TEMP_BYTES_DEFAULT,
        }
    }
}

/// Parse an integer byte count with optional K/M/G (or KiB/MiB/GiB) binary suffix.
pub fn parse_byte_size(raw: &str) -> Result<u64, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("empty byte size".to_owned());
    }
    let split = s
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(s.len());
    let (num_str, unit_raw) = s.split_at(split);
    if num_str.is_empty() {
        return Err(format!("invalid byte size `{raw}`"));
    }
    let base: u64 = num_str
        .parse()
        .map_err(|_| format!("invalid byte size `{raw}`"))?;
    let mult: u64 = match unit_raw.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => 1024,
        "m" | "mb" | "mib" => 1024 * 1024,
        "g" | "gb" | "gib" => 1024 * 1024 * 1024,
        other => return Err(format!("unsupported size suffix `{other}` in `{raw}`")),
    };
    base.checked_mul(mult)
        .ok_or_else(|| format!("byte size overflow `{raw}`"))
}

#[derive(Debug, Clone)]
pub struct ZipEntry {
    pub name: String,
    pub flags: u16,
    pub method: u16,
    pub crc32: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    pub is_dir: bool,
}

pub struct ZipArchive {
    file: File,
    file_len: u64,
    entries: Vec<ZipEntry>,
}

fn read_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn read_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ])
}

/// Strictly validates a ZIP member path against Zip Slip, NULs, backslashes and absolute paths.
pub fn validate_member_path(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') || raw.starts_with('/') {
        return Err(format!("unsafe ZIP entry path: {raw:?}"));
    }
    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    for comp in trimmed.split('/') {
        if comp.is_empty() || comp == "." || comp == ".." {
            return Err(format!("unsafe ZIP path segment in {raw:?}"));
        }
    }
    Ok(trimmed.to_owned())
}

impl ZipArchive {
    pub fn open(path: &Path, max_entries: usize) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file_len = file
            .metadata()
            .map_err(|e| format!("{}: {e}", path.display()))?
            .len();
        if file_len < 22 {
            return Err("file too small to be a ZIP/APK archive".to_owned());
        }
        let tail_len = file_len.min(65557) as usize;
        let tail_start = file_len - tail_len as u64;
        file.seek(SeekFrom::Start(tail_start))
            .map_err(|e| format!("seek EOCD failed: {e}"))?;
        let mut tail = vec![0u8; tail_len];
        file.read_exact(&mut tail)
            .map_err(|e| format!("read EOCD failed: {e}"))?;

        let mut eocd_pos = None;
        for pos in (0..=tail_len - 22).rev() {
            if read_u32(&tail, pos) == EOCD_SIG {
                let comment_len = read_u16(&tail, pos + 20) as usize;
                if pos + 22 + comment_len == tail_len {
                    eocd_pos = Some(pos);
                    break;
                }
            }
        }
        let eocd_rel = eocd_pos.ok_or("ZIP End-of-Central-Directory record not found")?;
        let eocd_abs = tail_start + eocd_rel as u64;

        let mut entry_count = u64::from(read_u16(&tail, eocd_rel + 10));
        let mut cd_size = u64::from(read_u32(&tail, eocd_rel + 12));
        let mut cd_offset = u64::from(read_u32(&tail, eocd_rel + 16));

        // Handle ZIP64 EOCD when standard fields saturate.
        if entry_count == 0xffff || cd_size == 0xffff_ffff || cd_offset == 0xffff_ffff {
            if eocd_abs < 20 {
                return Err("truncated ZIP64 EOCD locator".to_owned());
            }
            let mut loc = [0u8; 20];
            file.seek(SeekFrom::Start(eocd_abs - 20))
                .map_err(|e| format!("seek ZIP64 locator: {e}"))?;
            file.read_exact(&mut loc)
                .map_err(|e| format!("read ZIP64 locator: {e}"))?;
            if read_u32(&loc, 0) != ZIP64_EOCD_LOC_SIG {
                return Err("missing ZIP64 EOCD locator signature".to_owned());
            }
            let z64_off = read_u64(&loc, 8);
            let mut z64 = [0u8; 56];
            file.seek(SeekFrom::Start(z64_off))
                .map_err(|e| format!("seek ZIP64 EOCD: {e}"))?;
            file.read_exact(&mut z64)
                .map_err(|e| format!("read ZIP64 EOCD: {e}"))?;
            if read_u32(&z64, 0) != ZIP64_EOCD_SIG {
                return Err("invalid ZIP64 EOCD signature".to_owned());
            }
            entry_count = read_u64(&z64, 32);
            cd_size = read_u64(&z64, 40);
            cd_offset = read_u64(&z64, 48);
        }

        if entry_count as usize > max_entries {
            return Err(format!(
                "ZIP entry count {entry_count} exceeds cap {max_entries}"
            ));
        }
        if cd_size > 64 * 1024 * 1024
            || cd_offset.checked_add(cd_size).is_none_or(|e| e > file_len)
        {
            return Err("ZIP central directory out of bounds".to_owned());
        }

        let mut cd = vec![0u8; cd_size as usize];
        file.seek(SeekFrom::Start(cd_offset))
            .map_err(|e| format!("seek central directory: {e}"))?;
        file.read_exact(&mut cd)
            .map_err(|e| format!("read central directory: {e}"))?;

        let mut entries = Vec::with_capacity(entry_count as usize);
        let mut seen = HashSet::new();
        let mut cursor = 0usize;
        for _ in 0..entry_count {
            if cursor + 46 > cd.len() || read_u32(&cd, cursor) != CD_SIG {
                return Err("malformed ZIP central directory header".to_owned());
            }
            let version_made_by = read_u16(&cd, cursor + 4);
            let flags = read_u16(&cd, cursor + 8);
            let method = read_u16(&cd, cursor + 10);
            let crc32 = read_u32(&cd, cursor + 16);
            let mut comp_size = u64::from(read_u32(&cd, cursor + 20));
            let mut uncomp_size = u64::from(read_u32(&cd, cursor + 24));
            let name_len = read_u16(&cd, cursor + 28) as usize;
            let extra_len = read_u16(&cd, cursor + 30) as usize;
            let comment_len = read_u16(&cd, cursor + 32) as usize;
            let ext_attr = read_u32(&cd, cursor + 38);
            let mut lfh_off = u64::from(read_u32(&cd, cursor + 42));

            let name_start = cursor + 46;
            let extra_start = name_start + name_len;
            let next = extra_start + extra_len + comment_len;
            if next > cd.len() {
                return Err("truncated ZIP central directory variable fields".to_owned());
            }
            let raw_name = std::str::from_utf8(&cd[name_start..extra_start])
                .map_err(|_| "non-UTF-8 ZIP entry name")?;
            let is_dir = raw_name.ends_with('/');
            if (flags & 0x0001) != 0 {
                return Err(format!("encrypted ZIP entry unsupported: {raw_name:?}"));
            }
            // Reject UNIX (3) and macOS/Darwin (19) symlinks inside APK/XAPK archives (mode 0120000).
            if matches!(version_made_by >> 8, 3 | 19) && ((ext_attr >> 16) & 0o170000) == 0o120000 {
                return Err(format!("symlink ZIP entry rejected: {raw_name:?}"));
            }
            let normalized = validate_member_path(raw_name)?;
            if !is_dir && !seen.insert(normalized.clone()) {
                return Err(format!("duplicate ZIP entry rejected: {normalized:?}"));
            }

            // Parse ZIP64 extra field (0x0001) if needed. Fail explicitly if sentinel fields
            // remain unresolved (missing or truncated ZIP64 extra block).
            let need_uncomp = uncomp_size == 0xffff_ffff;
            let need_comp = comp_size == 0xffff_ffff;
            let need_lfh = lfh_off == 0xffff_ffff;
            if need_uncomp || need_comp || need_lfh {
                let extra = &cd[extra_start..extra_start + extra_len];
                let mut ep = 0usize;
                let mut resolved_uncomp = !need_uncomp;
                let mut resolved_comp = !need_comp;
                let mut resolved_lfh = !need_lfh;
                while ep + 4 <= extra.len() {
                    let id = read_u16(extra, ep);
                    let sz = read_u16(extra, ep + 2) as usize;
                    ep += 4;
                    if ep + sz > extra.len() {
                        break;
                    }
                    if id == 0x0001 {
                        let mut p = ep;
                        if need_uncomp && p + 8 <= ep + sz {
                            uncomp_size = read_u64(extra, p);
                            p += 8;
                            resolved_uncomp = true;
                        }
                        if need_comp && p + 8 <= ep + sz {
                            comp_size = read_u64(extra, p);
                            p += 8;
                            resolved_comp = true;
                        }
                        if need_lfh && p + 8 <= ep + sz {
                            lfh_off = read_u64(extra, p);
                            resolved_lfh = true;
                        }
                        break;
                    }
                    ep += sz;
                }
                if !resolved_uncomp || !resolved_comp || !resolved_lfh {
                    return Err(format!(
                        "missing or truncated ZIP64 extra field for entry `{normalized}`"
                    ));
                }
            }

            entries.push(ZipEntry {
                name: normalized,
                flags,
                method,
                crc32,
                compressed_size: comp_size,
                uncompressed_size: uncomp_size,
                local_header_offset: lfh_off,
                is_dir,
            });
            cursor = next;
        }
        Ok(Self {
            file,
            file_len,
            entries,
        })
    }

    pub fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    /// Stream-extract `entry` into `sink` using bounded 64 KiB buffers, verifying both
    /// exact uncompressed byte count and IEEE CRC-32 against the ZIP headers.
    pub fn extract_to_writer<W: Write>(
        &mut self,
        entry: &ZipEntry,
        max_bytes: u64,
        sink: &mut W,
    ) -> Result<u64, String> {
        if entry.is_dir {
            return Ok(0);
        }
        if entry.uncompressed_size > max_bytes {
            return Err(format!(
                "entry `{}` declared size {} exceeds limit {}",
                entry.name, entry.uncompressed_size, max_bytes
            ));
        }
        self.file
            .seek(SeekFrom::Start(entry.local_header_offset))
            .map_err(|e| format!("seek local header `{}`: {e}", entry.name))?;
        let mut lfh = [0u8; 30];
        self.file
            .read_exact(&mut lfh)
            .map_err(|e| format!("read local header `{}`: {e}", entry.name))?;
        if read_u32(&lfh, 0) != LFH_SIG {
            return Err(format!("invalid local file header for `{}`", entry.name));
        }
        let lfh_flags = read_u16(&lfh, 6);
        let lfh_method = read_u16(&lfh, 8);
        if lfh_method != entry.method {
            return Err(format!(
                "ZIP local/central method mismatch for `{}` ({lfh_method} != {})",
                entry.name, entry.method
            ));
        }
        // When bit 3 (data descriptor) is not set, local header CRC/sizes must agree with central directory.
        if (lfh_flags & 0x0008) == 0 && (entry.flags & 0x0008) == 0 {
            let lfh_crc = read_u32(&lfh, 14);
            let lfh_comp = read_u32(&lfh, 18);
            let lfh_uncomp = read_u32(&lfh, 22);
            if lfh_crc != entry.crc32 {
                return Err(format!(
                    "ZIP local/central CRC-32 mismatch for `{}` (0x{lfh_crc:08x} != 0x{:08x})",
                    entry.name, entry.crc32
                ));
            }
            if lfh_comp != 0xffff_ffff && u64::from(lfh_comp) != entry.compressed_size {
                return Err(format!(
                    "ZIP local/central compressed size mismatch for `{}`",
                    entry.name
                ));
            }
            if lfh_uncomp != 0xffff_ffff && u64::from(lfh_uncomp) != entry.uncompressed_size {
                return Err(format!(
                    "ZIP local/central uncompressed size mismatch for `{}`",
                    entry.name
                ));
            }
        }

        let name_len = u64::from(read_u16(&lfh, 26));
        let extra_len = u64::from(read_u16(&lfh, 28));
        let data_off = entry
            .local_header_offset
            .checked_add(30)
            .and_then(|v| v.checked_add(name_len))
            .and_then(|v| v.checked_add(extra_len))
            .ok_or("local header offset overflow")?;
        let data_end = data_off
            .checked_add(entry.compressed_size)
            .ok_or("member payload offset overflow")?;
        if data_end > self.file_len {
            return Err(format!(
                "ZIP member `{}` payload out of archive bounds",
                entry.name
            ));
        }
        self.file
            .seek(SeekFrom::Start(data_off))
            .map_err(|e| format!("seek member payload `{}`: {e}", entry.name))?;

        let mut crc_sink = Crc32Writer::new(sink, max_bytes);
        let written = match entry.method {
            0 => {
                if entry.compressed_size != entry.uncompressed_size {
                    return Err(format!(
                        "stored entry `{}` compressed size ({}) != uncompressed size ({})",
                        entry.name, entry.compressed_size, entry.uncompressed_size
                    ));
                }
                let mut remaining = entry.compressed_size;
                let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
                while remaining > 0 {
                    let take = (remaining as usize).min(buf.len());
                    self.file
                        .read_exact(&mut buf[..take])
                        .map_err(|e| format!("read stored `{}`: {e}", entry.name))?;
                    crc_sink
                        .write_all(&buf[..take])
                        .map_err(|e| format!("write `{}`: {e}", entry.name))?;
                    remaining -= take as u64;
                }
                crc_sink.written()
            }
            8 => {
                let mut limited = (&mut self.file).take(entry.compressed_size);
                inflate_raw_stream(&mut limited, max_bytes, &mut crc_sink)
                    .map_err(|e| format!("inflate `{}`: {e}", entry.name))?
            }
            other => {
                return Err(format!(
                    "unsupported ZIP compression method {other} for `{}`",
                    entry.name
                ));
            }
        };

        if written != entry.uncompressed_size {
            return Err(format!(
                "uncompressed size mismatch for `{}`: expected {} bytes, got {} bytes",
                entry.name, entry.uncompressed_size, written
            ));
        }
        let actual_crc = crc_sink.finish_crc32();
        if actual_crc != entry.crc32 {
            return Err(format!(
                "CRC-32 mismatch for `{}`: expected 0x{:08x}, got 0x{:08x}",
                entry.name, entry.crc32, actual_crc
            ));
        }
        Ok(written)
    }
}
