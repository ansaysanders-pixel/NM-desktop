use anyhow::{ensure, Context, Result};
use iroh::endpoint::{RecvStream, SendStream};
use sha2::{Digest, Sha256};
use std::{path::{Path, PathBuf}, time::Duration};
use tokio::{fs::{self, File, OpenOptions}, io::AsyncReadExt, time::timeout};

const IDLE: Duration = Duration::from_secs(30);
const MAX_FILE: u64 = 1024 * 1024 * 1024;
const BLOCK: usize = 64 * 1024;

pub fn validate_name(name: &str) -> Result<()> {
    ensure!(!name.is_empty() && name.len() <= 240 && !name.starts_with('.') &&
        !name.ends_with(['.', ' ']) && !name.chars().any(|c| {
            c.is_control() || c.is_whitespace() && c != ' ' ||
                matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }), "invalid file name");
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    ensure!(!matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") &&
        !stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(|suffix| {
            matches!(suffix, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        }), "reserved file name");
    Ok(())
}

pub async fn send(writer: SendStream, reader: RecvStream, path: &Path) -> Result<u64> {
    let name = path.file_name().and_then(|name| name.to_str()).context("unsupported file name")?;
    validate_name(name)?;
    let metadata = fs::metadata(path).await?;
    ensure!(metadata.is_file() && metadata.len() <= MAX_FILE, "select a regular file of at most 1 GiB");
    let size = metadata.len();
    let file = File::open(path).await?;
    ensure!(file.metadata().await?.len() == size, "file changed before reading");
    send_stream(writer, reader, file, name, size).await
}

pub async fn send_stream(mut writer: SendStream, mut reader: RecvStream, mut file: File, name: &str, size: u64) -> Result<u64> {
    validate_name(name)?;
    ensure!(size <= MAX_FILE, "select a regular file of at most 1 GiB");

    let mut header = b"FILE".to_vec();
    header.extend_from_slice(&(name.len() as u16).to_be_bytes());
    header.extend_from_slice(&size.to_be_bytes());
    header.extend_from_slice(name.as_bytes());
    timeout(IDLE, writer.write_all(&header)).await??;
    let mut reply = [0u8; 4];
    timeout(IDLE, reader.read_exact(&mut reply)).await??;
    ensure!(&reply == b"OKAY", "remote device did not accept the file");

    let mut remaining = size;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; BLOCK];
    while remaining > 0 {
        let count = remaining.min(BLOCK as u64) as usize;
        timeout(IDLE, file.read_exact(&mut buffer[..count])).await??;
        hash.update(&buffer[..count]);
        timeout(IDLE, writer.write_all(&buffer[..count])).await??;
        remaining -= count as u64;
    }
    if let Ok(meta) = file.metadata().await {
        if meta.is_file() {
            ensure!(meta.len() == size, "file changed during transfer");
        }
    }
    timeout(IDLE, writer.write_all(&hash.finalize())).await??;
    writer.finish()?;
    timeout(IDLE, reader.read_exact(&mut reply)).await??;
    ensure!(&reply == b"DONE", "receiver did not confirm save");
    Ok(size)
}

struct Incomplete(PathBuf);
impl Drop for Incomplete {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}

pub async fn receive(reader: RecvStream, writer: SendStream, folder: &Path) -> Result<u64> {
    let (_, size) = receive_named(reader, writer, folder).await?;
    Ok(size)
}

pub async fn receive_named(mut reader: RecvStream, mut writer: SendStream, folder: &Path) -> Result<(String, u64)> {
    let mut header = [0u8; 10];
    timeout(IDLE, reader.read_exact(&mut header)).await??;
    let length = u16::from_be_bytes(header[..2].try_into()?) as usize;
    let size = u64::from_be_bytes(header[2..].try_into()?);
    ensure!((1..=240).contains(&length) && size <= MAX_FILE, "invalid file size or name length");
    let mut name_bytes = vec![0u8; length];
    timeout(IDLE, reader.read_exact(&mut name_bytes)).await??;
    let name = String::from_utf8(name_bytes)?;
    validate_name(&name)?;

    let folder = fs::canonicalize(folder).await?;
    ensure!(fs::metadata(&folder).await?.is_dir(), "receive directory missing");
    let destination = folder.join(&name);
    match fs::symlink_metadata(&destination).await {
        Ok(_) => anyhow::bail!("file already exists"),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    let temporary = folder.join(format!(".nm-transfer-{}.part", iroh::SecretKey::generate().public()));
    let file = OpenOptions::new().write(true).create_new(true).open(&temporary).await?;
    let incomplete = Incomplete(temporary);
    let mut file = file;
    timeout(IDLE, writer.write_all(b"OKAY")).await??;

    use tokio::io::AsyncWriteExt;
    let mut remaining = size;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; BLOCK];
    while remaining > 0 {
        let count = remaining.min(BLOCK as u64) as usize;
        timeout(IDLE, reader.read_exact(&mut buffer[..count])).await??;
        hash.update(&buffer[..count]);
        timeout(IDLE, file.write_all(&buffer[..count])).await??;
        remaining -= count as u64;
    }
    let mut expected = [0u8; 32];
    timeout(IDLE, reader.read_exact(&mut expected)).await??;
    ensure!(hash.finalize()[..] == expected, "file hash mismatch");
    ensure!(timeout(IDLE, reader.read_to_end(1)).await??.is_empty(), "unexpected extra bytes");
    file.sync_all().await?;
    drop(file);
    let source = incomplete.0.clone();
    #[cfg(windows)]
    tokio::task::spawn_blocking(move || {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
        let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let source = wide(&source);
        let destination = wide(&destination);
        if unsafe { MoveFileExW(source.as_ptr(), destination.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }).await??;
    #[cfg(not(windows))]
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        match std::fs::hard_link(&source, &destination) {
            Ok(()) => {
                let _ = std::fs::remove_file(&source);
                Ok(())
            }
            Err(_) => {
                match std::fs::symlink_metadata(&destination) {
                    Ok(_) => Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "file already exists")),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => std::fs::rename(&source, &destination),
                    Err(err) => Err(err),
                }
            }
        }
    }).await??;
    drop(incomplete);
    timeout(IDLE, writer.write_all(b"DONE")).await??;
    writer.finish()?;
    let _ = timeout(IDLE, writer.stopped()).await;
    Ok((name, size))
}

/// How the receiver handles a name collision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// Fail the item if the destination already exists (default, matches v1).
    #[default]
    Reject,
    /// Append ` (2)`, ` (3)`, ... before the extension.
    Rename,
    /// Replace an existing regular file atomically via the `.part` staging file.
    Overwrite,
}

/// Callback invoked with (bytes_transferred, total_bytes) as a batch progresses.
pub trait Progress: Fn(u64, u64) + Send {}
impl<F: Fn(u64, u64) + Send> Progress for F {}

const BATCH_TAG: &[u8; 4] = b"FIL2";
const ITEM_TAG: &[u8; 4] = b"ITEM";
const END_TAG: &[u8; 4] = b"END!";
const MAX_BATCH_FILES: usize = 512;

fn unique_destination(folder: &Path, name: &str, policy: ConflictPolicy) -> Result<PathBuf> {
    let destination = folder.join(name);
    match std::fs::symlink_metadata(&destination) {
        Ok(meta) if !meta.is_file() => anyhow::bail!("destination is not a regular file"),
        Ok(_) => match policy {
            ConflictPolicy::Reject => anyhow::bail!("file already exists"),
            ConflictPolicy::Overwrite => Ok(destination),
            ConflictPolicy::Rename => {
                let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or("file");
                let ext = Path::new(name).extension().and_then(|s| s.to_str()).unwrap_or("");
                for index in 2..=9999 {
                    let candidate = if ext.is_empty() {
                        format!("{stem} ({index})")
                    } else {
                        format!("{stem} ({index}).{ext}")
                    };
                    validate_name(&candidate)?;
                    let path = folder.join(&candidate);
                    if std::fs::symlink_metadata(&path).is_err() { return Ok(path); }
                }
                anyhow::bail!("too many conflicting files")
            }
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(destination),
        Err(err) => Err(err.into()),
    }
}

fn commit_staging(temporary: &Path, destination: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
        let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let source = wide(temporary);
        let target = wide(destination);
        let flags = MOVEFILE_WRITE_THROUGH | if destination.exists() { MOVEFILE_REPLACE_EXISTING } else { 0 };
        if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), flags) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = std::fs::remove_file(destination);
        std::fs::rename(temporary, destination)?;
        Ok(())
    }
}

/// Send a batch of regular files over one authenticated bidirectional stream.
/// Returns the number of bytes sent across all items.
pub async fn send_batch<P: Progress>(
    mut writer: SendStream,
    mut reader: RecvStream,
    paths: &[PathBuf],
    progress: Option<P>,
) -> Result<u64> {
    ensure!(!paths.is_empty() && paths.len() <= MAX_BATCH_FILES, "invalid batch size");
    let mut prepared = Vec::with_capacity(paths.len());
    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).context("unsupported file name")?;
        validate_name(name)?;
        let metadata = fs::metadata(path).await?;
        ensure!(metadata.is_file() && metadata.len() <= MAX_FILE, "select regular files of at most 1 GiB");
        prepared.push((name.to_string(), metadata.len(), path.clone()));
    }
    let total: u64 = prepared.iter().map(|item| item.1).sum();
    let mut header = BATCH_TAG.to_vec();
    header.extend_from_slice(&(prepared.len() as u32).to_be_bytes());
    timeout(IDLE, writer.write_all(&header)).await??;
    let mut reply = [0u8; 4];
    timeout(IDLE, reader.read_exact(&mut reply)).await??;
    ensure!(&reply == b"OKAY", "receiver did not accept the batch");

    let mut done = 0u64;
    for (name, size, path) in prepared {
        let mut item = ITEM_TAG.to_vec();
        item.extend_from_slice(&(name.len() as u16).to_be_bytes());
        item.extend_from_slice(&size.to_be_bytes());
        item.extend_from_slice(name.as_bytes());
        timeout(IDLE, writer.write_all(&item)).await??;
        timeout(IDLE, reader.read_exact(&mut reply)).await??;
        if &reply == b"SKIP" { continue; }
        ensure!(&reply == b"OKAY", "receiver rejected an item");

        let mut file = File::open(&path).await?;
        ensure!(file.metadata().await?.len() == size, "file changed before reading");
        let mut remaining = size;
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; BLOCK];
        while remaining > 0 {
            let count = remaining.min(BLOCK as u64) as usize;
            timeout(IDLE, file.read_exact(&mut buffer[..count])).await??;
            hash.update(&buffer[..count]);
            timeout(IDLE, writer.write_all(&buffer[..count])).await??;
            done += count as u64;
            remaining -= count as u64;
            if let Some(ref cb) = progress { cb(done, total); }
        }
        ensure!(file.metadata().await?.len() == size, "file changed during transfer");
        timeout(IDLE, writer.write_all(&hash.finalize())).await??;
        timeout(IDLE, reader.read_exact(&mut reply)).await??;
        ensure!(&reply == b"NEXT", "receiver did not confirm the item");
    }
    timeout(IDLE, writer.write_all(END_TAG)).await??;
    timeout(IDLE, reader.read_exact(&mut reply)).await??;
    ensure!(&reply == b"DONE", "receiver did not confirm the batch");
    writer.finish()?;
    Ok(done)
}

/// Receive a batch of files into `folder`, enforcing hash and conflict checks.
pub async fn receive_batch<P: Progress>(
    mut reader: RecvStream,
    mut writer: SendStream,
    folder: &Path,
    policy: ConflictPolicy,
    progress: Option<P>,
) -> Result<Vec<String>> {
    let mut header = [0u8; 8];
    timeout(IDLE, reader.read_exact(&mut header)).await??;
    ensure!(&header[..4] == BATCH_TAG, "invalid batch header");
    let count = u32::from_be_bytes(header[4..].try_into()?) as usize;
    ensure!((1..=MAX_BATCH_FILES).contains(&count), "invalid batch file count");
    let folder = fs::canonicalize(folder).await?;
    ensure!(fs::metadata(&folder).await?.is_dir(), "receive directory missing");
    timeout(IDLE, writer.write_all(b"OKAY")).await??;

    use tokio::io::AsyncWriteExt;
    let mut saved = Vec::new();
    for _ in 0..count {
        let mut item = [0u8; 14];
        timeout(IDLE, reader.read_exact(&mut item)).await??;
        ensure!(&item[..4] == ITEM_TAG, "invalid item header");
        let length = u16::from_be_bytes(item[4..6].try_into()?) as usize;
        let size = u64::from_be_bytes(item[6..14].try_into()?);
        ensure!((1..=240).contains(&length) && size <= MAX_FILE, "invalid item size or name length");
        let mut name_bytes = vec![0u8; length];
        timeout(IDLE, reader.read_exact(&mut name_bytes)).await??;
        let name = String::from_utf8(name_bytes)?;
        validate_name(&name)?;

        match unique_destination(&folder, &name, policy) {
            Ok(destination) => {
                let temporary = folder.join(format!(".nm-transfer-{}.part", iroh::SecretKey::generate().public()));
                let mut file = OpenOptions::new().write(true).create_new(true).open(&temporary).await?;
                let incomplete = Incomplete(temporary.clone());
                timeout(IDLE, writer.write_all(b"OKAY")).await??;
                let mut remaining = size;
                let mut hash = Sha256::new();
                let mut buffer = vec![0u8; BLOCK];
                while remaining > 0 {
                    let bytes = remaining.min(BLOCK as u64) as usize;
                    timeout(IDLE, reader.read_exact(&mut buffer[..bytes])).await??;
                    hash.update(&buffer[..bytes]);
                    timeout(IDLE, file.write_all(&buffer[..bytes])).await??;
                    remaining -= bytes as u64;
                    if let Some(ref cb) = progress { cb(size - remaining, size); }
                }
                let mut expected = [0u8; 32];
                timeout(IDLE, reader.read_exact(&mut expected)).await??;
                ensure!(hash.finalize()[..] == expected, "file hash mismatch");
                file.sync_all().await?;
                drop(file);
                commit_staging(&temporary, &destination)?;
                drop(incomplete);
                saved.push(destination.file_name().and_then(|n| n.to_str()).unwrap_or(&name).to_string());
                timeout(IDLE, writer.write_all(b"NEXT")).await??;
            }
            Err(_) => timeout(IDLE, writer.write_all(b"SKIP")).await??,
        }
    }
    let mut end = [0u8; 4];
    timeout(IDLE, reader.read_exact(&mut end)).await??;
    ensure!(&end == END_TAG, "invalid batch end marker");
    timeout(IDLE, writer.write_all(b"DONE")).await??;
    writer.finish()?;
    let _ = timeout(IDLE, writer.stopped()).await;
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_windows_path_and_device_names() {
        for value in ["../escape", "A:alternate", "C:\\target", "COM1.txt", "lpt³.log", "CON .txt", "a. ", "path/name", "dot.", ".hidden"] {
            assert!(validate_name(value).is_err(), "{value:?}");
        }
        assert!(validate_name("传输记录 01.txt").is_ok());
    }
    #[test]
    fn conflict_policies_produce_safe_names() {
        let dir = std::env::temp_dir().join(format!("nm-ft-test-{}", iroh::SecretKey::generate().public()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("demo.txt");
        std::fs::write(&target, b"x").unwrap();
        assert_eq!(unique_destination(&dir, "demo.txt", ConflictPolicy::Reject).unwrap_err().to_string(), "file already exists");
        assert_eq!(unique_destination(&dir, "demo.txt", ConflictPolicy::Rename).unwrap().file_name().unwrap(), "demo (2).txt");
        assert_eq!(unique_destination(&dir, "demo.txt", ConflictPolicy::Overwrite).unwrap(), target);
        assert_eq!(unique_destination(&dir, "other.txt", ConflictPolicy::Reject).unwrap().file_name().unwrap(), "other.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
