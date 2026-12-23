//! Minimal APK / APKS inspection for the install flow.
//! Parses the ZIP central directory to confirm an Android package before it is
//! offered for installation, and returns an integrity digest.

use anyhow::{bail, ensure, Result};
use sha2::{Digest, Sha256};
use std::{fs::File, io::{Read, Seek, SeekFrom}, path::Path};

const EOCD_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const CENTRAL_SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const MAX_ENTRIES: usize = 100_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApkInfo {
    pub size: u64,
    pub entries: usize,
    pub has_manifest: bool,
    pub has_dex: bool,
    pub signature_files: usize,
    pub sha256: String,
}

impl ApkInfo {
    pub fn is_installable(&self) -> bool { self.has_manifest && self.has_dex }
}

pub fn is_apk_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".apk") || lower.ends_with(".apks") || lower.ends_with(".xapk")
}

fn read_at(file: &mut File, offset: u64, len: usize) -> Result<Vec<u8>> {
    ensure!(len <= 1024 * 1024, "read too large");
    file.seek(SeekFrom::Start(offset))?;
    let mut buffer = vec![0u8; len];
    file.read_exact(&mut buffer)?;
    Ok(buffer)
}

pub fn inspect(path: &Path) -> Result<ApkInfo> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    ensure!(size > 22, "file is too small to be an APK");
    let tail_len = (size.min(66_000)) as usize;
    let tail = read_at(&mut file, size - tail_len as u64, tail_len)?;
    let position = (0..=tail_len - 22).rev()
        .find(|index| tail[*index..*index + 4] == EOCD_SIGNATURE)
        .ok_or_else(|| anyhow::anyhow!("not a ZIP archive"))?;
    let eocd = &tail[position..];
    let entries = u16::from_le_bytes([eocd[10], eocd[11]]) as usize;
    let directory_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as u64;
    let directory_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as u64;
    ensure!(entries <= MAX_ENTRIES && directory_offset + directory_size <= size, "invalid ZIP directory");

    let mut info = ApkInfo { size, entries, ..ApkInfo::default() };
    let mut cursor = directory_offset;
    for _ in 0..entries {
        let header = read_at(&mut file, cursor, 46)?;
        if header[..4] != CENTRAL_SIGNATURE { bail!("corrupt central directory"); }
        let name_len = u16::from_le_bytes([header[28], header[29]]) as usize;
        let extra_len = u16::from_le_bytes([header[30], header[31]]) as usize;
        let comment_len = u16::from_le_bytes([header[32], header[33]]) as usize;
        let name = String::from_utf8_lossy(&read_at(&mut file, cursor + 46, name_len)?).to_string();
        if name == "AndroidManifest.xml" { info.has_manifest = true; }
        if name.starts_with("classes") && name.ends_with(".dex") { info.has_dex = true; }
        if name.starts_with("META-INF/") && (name.ends_with(".RSA") || name.ends_with(".DSA") || name.ends_with(".EC")) {
            info.signature_files += 1;
        }
        cursor += 46 + (name_len + extra_len + comment_len) as u64;
    }

    file.seek(SeekFrom::Start(0))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 { break; }
        hasher.update(&buffer[..read]);
    }
    info.sha256 = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_apk_extensions() {
        assert!(is_apk_name("demo.apk"));
        assert!(is_apk_name("Bundle.APKS"));
        assert!(!is_apk_name("demo.zip"));
    }

    #[test]
    fn rejects_non_zip_files() {
        let path = std::env::temp_dir().join(format!("nm-apk-{}.bin", iroh::SecretKey::generate().public()));
        std::fs::write(&path, b"not a zip archive at all, just plain bytes here").unwrap();
        assert!(inspect(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
