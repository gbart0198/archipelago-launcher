//! Pure safe Rust ZIP reader/writer (STORED + DEFLATE) and `.tar.gz` extractor.
//! Keeps dependencies minimal and offline-friendly under `#![forbid(unsafe_code)]`.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use flate2::Compression;
use flate2::read::{DeflateDecoder, GzDecoder};
use flate2::write::DeflateEncoder;

const LOCAL_FILE_HEADER_SIG: u32 = 0x0403_4b50;
const CENTRAL_DIR_HEADER_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;

#[derive(Clone, Debug)]
pub struct ZipEntryInfo {
    pub name: String,
    pub compression_method: u16,
    pub compressed_size: usize,
    pub uncompressed_size: usize,
    pub crc32: u32,
    pub local_header_offset: usize,
}

#[derive(Clone, Debug)]
pub struct ZipArchive {
    bytes: Vec<u8>,
    entries: Vec<ZipEntryInfo>,
}

impl ZipArchive {
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("Failed to read archive '{}': {e}", path.display()))?;
        Self::from_bytes(bytes)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let eocd_pos = find_eocd(&bytes).ok_or_else(|| "Archive appears invalid or damaged.".to_owned())?;
        if eocd_pos + 22 > bytes.len() {
            return Err("Archive appears invalid or damaged.".to_owned());
        }
        let cd_size = read_u32_le(&bytes, eocd_pos + 12) as usize;
        let cd_offset = read_u32_le(&bytes, eocd_pos + 16) as usize;
        let total_entries = read_u16_le(&bytes, eocd_pos + 10) as usize;

        if cd_offset.saturating_add(cd_size) > bytes.len() {
            return Err("Archive central directory out of bounds.".to_owned());
        }

        let mut entries = Vec::with_capacity(total_entries);
        let mut cursor = cd_offset;
        let cd_end = cd_offset + cd_size;

        while cursor < cd_end {
            if cursor + 46 > cd_end {
                return Err("Truncated central directory header.".to_owned());
            }
            let sig = read_u32_le(&bytes, cursor);
            if sig != CENTRAL_DIR_HEADER_SIG {
                return Err("Invalid central directory signature.".to_owned());
            }
            let method = read_u16_le(&bytes, cursor + 10);
            let crc32 = read_u32_le(&bytes, cursor + 16);
            let compressed_size = read_u32_le(&bytes, cursor + 20) as usize;
            let uncompressed_size = read_u32_le(&bytes, cursor + 24) as usize;
            let name_len = read_u16_le(&bytes, cursor + 28) as usize;
            let extra_len = read_u16_le(&bytes, cursor + 30) as usize;
            let comment_len = read_u16_le(&bytes, cursor + 32) as usize;
            let local_offset = read_u32_le(&bytes, cursor + 42) as usize;

            let name_start = cursor + 46;
            let name_end = name_start + name_len;
            if name_end + extra_len + comment_len > cd_end {
                return Err("Truncated central directory entry.".to_owned());
            }
            let name = String::from_utf8_lossy(&bytes[name_start..name_end]).replace('\\', "/");

            entries.push(ZipEntryInfo {
                name,
                compression_method: method,
                compressed_size,
                uncompressed_size,
                crc32,
                local_header_offset: local_offset,
            });
            cursor = name_end + extra_len + comment_len;
        }

        Ok(Self { bytes, entries })
    }

    pub fn entries(&self) -> &[ZipEntryInfo] {
        &self.entries
    }

    /// Top-level directory names present in the archive (matching `zipfile.Path(zip).iterdir()` for dirs).
    pub fn top_level_directories(&self) -> Vec<String> {
        let mut dirs = BTreeSet::new();
        for entry in &self.entries {
            let trimmed = entry.name.trim_start_matches('/');
            if let Some((first, rest)) = trimmed.split_once('/') {
                if !first.is_empty() && (!rest.is_empty() || entry.name.ends_with('/')) {
                    dirs.insert(first.to_owned());
                }
            }
        }
        dirs.into_iter().collect()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.iter().any(|e| e.name == name)
    }

    pub fn read_entry(&self, name: &str) -> Result<Vec<u8>, String> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| format!("Entry '{name}' not found in archive"))?;
        self.extract_entry_bytes(entry)
    }

    pub fn extract_entry_bytes(&self, entry: &ZipEntryInfo) -> Result<Vec<u8>, String> {
        let off = entry.local_header_offset;
        if off + 30 > self.bytes.len() || read_u32_le(&self.bytes, off) != LOCAL_FILE_HEADER_SIG {
            return Err(format!("Corrupt local file header for '{}'", entry.name));
        }
        let name_len = read_u16_le(&self.bytes, off + 26) as usize;
        let extra_len = read_u16_le(&self.bytes, off + 28) as usize;
        let data_start = off + 30 + name_len + extra_len;
        let data_end = data_start.saturating_add(entry.compressed_size);
        if data_end > self.bytes.len() {
            return Err(format!("Truncated entry data for '{}'", entry.name));
        }
        let raw = &self.bytes[data_start..data_end];
        let out = match entry.compression_method {
            0 => raw.to_vec(),
            8 => {
                let mut decoder = DeflateDecoder::new(raw);
                let mut buf = Vec::with_capacity(entry.uncompressed_size);
                decoder
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("Failed to inflate '{}': {e}", entry.name))?;
                buf
            }
            other => return Err(format!("Unsupported zip compression method {other} for '{}'", entry.name)),
        };
        let actual_crc = crc32fast::hash(&out);
        if actual_crc != entry.crc32 {
            return Err(format!("CRC32 mismatch for '{}'", entry.name));
        }
        Ok(out)
    }

    /// Safely extracts all entries into `dest_dir`, rejecting path traversal attempts.
    pub fn extract_to(&self, dest_dir: &Path) -> Result<Vec<PathBuf>, String> {
        fs::create_dir_all(dest_dir)
            .map_err(|e| format!("Failed to create destination '{}': {e}", dest_dir.display()))?;
        let mut written = Vec::new();
        for entry in &self.entries {
            let rel = sanitize_archive_path(&entry.name)?;
            if rel.as_os_str().is_empty() {
                continue;
            }
            let target = dest_dir.join(&rel);
            if entry.name.ends_with('/') {
                fs::create_dir_all(&target)
                    .map_err(|e| format!("Failed to create dir '{}': {e}", target.display()))?;
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create parent '{}': {e}", parent.display()))?;
            }
            let data = self.extract_entry_bytes(entry)?;
            fs::write(&target, &data).map_err(|e| format!("Failed to write '{}': {e}", target.display()))?;
            written.push(target);
        }
        Ok(written)
    }
}

/// Writes a deterministic ZIP archive (DEFLATE compressed) from `(path, bytes)` entries.
pub fn write_zip_bytes(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32fast::hash(data);
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(data)
            .map_err(|e| format!("Failed to deflate '{name}': {e}"))?;
        let compressed = encoder
            .finish()
            .map_err(|e| format!("Failed to finish deflate '{name}': {e}"))?;

        let (method, payload): (u16, &[u8]) = if compressed.len() < data.len() {
            (8, &compressed)
        } else {
            (0, data)
        };

        let local_offset = out.len() as u32;

        // Local file header
        out.extend_from_slice(&LOCAL_FILE_HEADER_SIG.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(payload);

        // Central directory header
        central_dir.extend_from_slice(&CENTRAL_DIR_HEADER_SIG.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&method.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        central_dir.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central_dir.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central_dir);

    // End of central directory record
    out.extend_from_slice(&EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk num
    out.extend_from_slice(&0u16.to_le_bytes()); // start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    Ok(out)
}

/// Safely extracts a `.tar.gz` / `.tgz` archive into `dest_dir` (POSIX ustar + GNU LongName).
pub fn extract_tar_gz(archive_path: &Path, dest_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("Failed to open '{}': {e}", archive_path.display()))?;
    let mut decoder = GzDecoder::new(file);
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create '{}': {e}", dest_dir.display()))?;

    let mut written = Vec::new();
    let mut header = [0u8; 512];
    let mut next_long_name: Option<String> = None;

    loop {
        match read_exact_or_eof(&mut decoder, &mut header) {
            Ok(false) => break,
            Ok(true) => {}
            Err(e) => return Err(format!("Failed reading tar header: {e}")),
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let typeflag = header[156];
        let size = parse_tar_octal(&header[124..136])?;
        let mode = parse_tar_octal(&header[100..108]).unwrap_or(0o644) as u32;
        let name_raw = read_c_str(&header[0..100]);
        let prefix = read_c_str(&header[345..500]);
        let entry_name = if let Some(long) = next_long_name.take() {
            long
        } else if !prefix.is_empty() {
            format!("{prefix}/{name_raw}")
        } else {
            name_raw
        };

        let mut data = vec![0u8; size as usize];
        if size > 0 {
            decoder
                .read_exact(&mut data)
                .map_err(|e| format!("Truncated tar entry '{entry_name}': {e}"))?;
            let rem = (size % 512) as usize;
            if rem != 0 {
                let mut pad = vec![0u8; 512 - rem];
                decoder
                    .read_exact(&mut pad)
                    .map_err(|e| format!("Truncated tar padding for '{entry_name}': {e}"))?;
            }
        }

        if typeflag == b'L' {
            let trimmed = String::from_utf8_lossy(&data).trim_end_matches('\0').to_owned();
            next_long_name = Some(trimmed);
            continue;
        }
        if typeflag == b'x' || typeflag == b'g' {
            // PAX extended headers: skip metadata block cleanly
            continue;
        }

        let rel = sanitize_archive_path(&entry_name)?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dest_dir.join(&rel);
        if typeflag == b'5' || entry_name.ends_with('/') {
            fs::create_dir_all(&target)
                .map_err(|e| format!("Failed to create dir '{}': {e}", target.display()))?;
        } else if typeflag == 0 || typeflag == b'0' {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create parent '{}': {e}", parent.display()))?;
            }
            fs::write(&target, &data).map_err(|e| format!("Failed to write '{}': {e}", target.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if mode & 0o111 != 0 {
                    let _ = fs::set_permissions(&target, fs::Permissions::from_mode(mode & 0o777));
                }
            }
            let _ = mode;
            written.push(target);
        }
    }

    Ok(written)
}

fn sanitize_archive_path(raw: &str) -> Result<PathBuf, String> {
    let mut clean = PathBuf::new();
    for comp in Path::new(raw).components() {
        match comp {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Unsafe path in archive: '{raw}'"));
            }
        }
    }
    Ok(clean)
}

fn find_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let min_pos = bytes.len().saturating_sub(22 + 65535);
    let mut pos = bytes.len() - 22;
    loop {
        if read_u32_le(bytes, pos) == EOCD_SIG {
            return Some(pos);
        }
        if pos == min_pos {
            return None;
        }
        pos -= 1;
    }
}

fn read_u16_le(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn read_exact_or_eof(r: &mut impl Read, buf: &mut [u8]) -> io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = r.read(&mut buf[filled..])?;
        if n == 0 {
            if filled == 0 {
                return Ok(false);
            }
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "unexpected EOF in tar"));
        }
        filled += n;
    }
    Ok(true)
}

fn read_c_str(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn parse_tar_octal(bytes: &[u8]) -> Result<u64, String> {
    let s = read_c_str(bytes);
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(trimmed, 8).map_err(|e| format!("Invalid tar octal '{trimmed}': {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_roundtrip_and_directories() {
        let data = write_zip_bytes(&[
            ("myworld/__init__.py", b"print('hello world')"),
            ("myworld/archipelago.json", br#"{"game":"My World"}"#),
        ])
        .unwrap();
        let archive = ZipArchive::from_bytes(data).unwrap();
        assert_eq!(archive.top_level_directories(), vec!["myworld".to_owned()]);
        assert!(archive.contains("myworld/__init__.py"));
        assert_eq!(archive.read_entry("myworld/__init__.py").unwrap(), b"print('hello world')");
    }

    #[test]
    fn zip_rejects_path_traversal() {
        let data = write_zip_bytes(&[("../evil.txt", b"nope")]).unwrap();
        let archive = ZipArchive::from_bytes(data).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        assert!(archive.extract_to(tmp.path()).is_err());
    }
}
