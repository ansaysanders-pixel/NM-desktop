//! Authenticated, end-to-end encrypted bidirectional clipboard synchronization.
//!
//! Runs over a dedicated Iroh bidirectional stream opened *after* SPAKE2
//! authentication, so clipboard payloads inherit the QUIC TLS encryption and
//! peer identity binding of the session. Both ends may push at any time.
//!
//! Wire format (one record per push):
//!   tag[4] = b"CLIP" | kind[1] | len[4 BE] | payload[len] | sha256[32]
//!
//! Kinds:
//!   1 = UTF-8 text (<= 1 MiB)
//!   2 = PNG image (<= 16 MiB)
//!   3 = UTF-8 newline separated relative file names (<= 64 KiB)

use anyhow::{bail, ensure, Context, Result};
use iroh::endpoint::{ConnectionError, ReadError, ReadExactError, RecvStream, SendStream};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::time::timeout;

pub const TAG: &[u8; 4] = b"CLIP";
pub const KIND_TEXT: u8 = 1;
pub const KIND_IMAGE: u8 = 2;
pub const KIND_FILES: u8 = 3;

pub const MAX_TEXT: usize = 1024 * 1024;
pub const MAX_IMAGE: usize = 16 * 1024 * 1024;
pub const MAX_FILES: usize = 64 * 1024;
const MAX_RECORD: usize = 4 + 1 + 4 + MAX_IMAGE + 32;
const IDLE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardItem {
    Text(String),
    Image(Vec<u8>),
    Files(Vec<String>),
}

impl ClipboardItem {
    pub fn kind(&self) -> u8 {
        match self {
            Self::Text(_) => KIND_TEXT,
            Self::Image(_) => KIND_IMAGE,
            Self::Files(_) => KIND_FILES,
        }
    }

    pub fn payload(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Image(bytes) => bytes.as_slice(),
            Self::Files(_) => b"",
        }
    }

    pub fn limit(&self) -> usize {
        match self {
            Self::Text(_) => MAX_TEXT,
            Self::Image(_) => MAX_IMAGE,
            Self::Files(_) => MAX_FILES,
        }
    }
}

/// Encode one clipboard record with an integrity digest.
pub fn encode(item: &ClipboardItem) -> Result<Vec<u8>> {
    let bytes = match item {
        ClipboardItem::Text(text) => text.as_bytes().to_vec(),
        ClipboardItem::Image(data) => data.clone(),
        ClipboardItem::Files(names) => {
            ensure!(!names.is_empty(), "empty clipboard file list");
            let mut joined = String::new();
            for name in names {
                ensure!(!name.is_empty() && !name.contains(['\n', '\r', '\0']), "invalid file name in clipboard");
                crate::file_transfer::validate_name(name)?;
                if !joined.is_empty() { joined.push('\n'); }
                joined.push_str(name);
            }
            joined.into_bytes()
        }
    };
    ensure!(bytes.len() <= item.limit(), "clipboard payload too large");
    let digest = Sha256::digest(&bytes);
    let mut out = Vec::with_capacity(4 + 1 + 4 + bytes.len() + 32);
    out.extend_from_slice(TAG);
    out.push(item.kind());
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(&bytes);
    out.extend_from_slice(&digest);
    Ok(out)
}

/// Decode and verify one clipboard record.
pub fn decode(bytes: &[u8]) -> Result<ClipboardItem> {
    ensure!(bytes.len() >= 4 + 1 + 4 + 32 && bytes.len() <= MAX_RECORD, "invalid clipboard record size");
    ensure!(&bytes[..4] == TAG, "invalid clipboard tag");
    let kind = bytes[4];
    let len = u32::from_be_bytes(bytes[5..9].try_into()?) as usize;
    let end = 9 + len;
    ensure!(end + 32 == bytes.len(), "truncated or trailing clipboard bytes");
    let payload = &bytes[9..end];
    let expected = &bytes[end..];
    ensure!(Sha256::digest(payload)[..] == *expected, "clipboard integrity check failed");
    match kind {
        KIND_TEXT => {
            ensure!(len <= MAX_TEXT, "clipboard text too large");
            Ok(ClipboardItem::Text(String::from_utf8(payload.to_vec())?))
        }
        KIND_IMAGE => {
            ensure!(len <= MAX_IMAGE, "clipboard image too large");
            Ok(ClipboardItem::Image(payload.to_vec()))
        }
        KIND_FILES => {
            ensure!(len <= MAX_FILES, "clipboard file list too large");
            let text = std::str::from_utf8(payload)?;
            let mut names = Vec::new();
            for name in text.lines() {
                crate::file_transfer::validate_name(name)?;
                names.push(name.to_string());
            }
            ensure!(!names.is_empty(), "empty clipboard file list");
            Ok(ClipboardItem::Files(names))
        }
        _ => bail!("unsupported clipboard payload kind"),
    }
}

/// Send one record, waiting for `ACPT` acknowledgement before returning.
pub async fn push(writer: &mut SendStream, reader: &mut RecvStream, item: &ClipboardItem) -> Result<()> {
    let record = encode(item)?;
    timeout(IDLE, writer.write_all(&record)).await??;
    let mut ack = [0u8; 4];
    timeout(IDLE, reader.read_exact(&mut ack)).await??;
    ensure!(&ack == b"ACPT", "clipboard payload was rejected");
    Ok(())
}

/// Receive one record and acknowledge it. Returns `None` when the peer closes.
pub async fn pull(reader: &mut RecvStream, writer: &mut SendStream) -> Result<Option<ClipboardItem>> {
    let mut prefix = [0u8; 9];
    match timeout(IDLE, reader.read_exact(&mut prefix)).await {
        Err(_) => bail!("clipboard read timed out"),
        Ok(Err(ReadExactError::FinishedEarly(0))) => return Ok(None),
        Ok(Err(ReadExactError::ReadError(ReadError::ConnectionLost(ConnectionError::LocallyClosed | ConnectionError::ApplicationClosed(_))))) => return Ok(None),
        Ok(Err(err)) => return Err(err.into()),
        Ok(Ok(())) => {}
    }
    ensure!(&prefix[..4] == TAG, "invalid clipboard tag");
    let len = u32::from_be_bytes(prefix[5..9].try_into()?) as usize;
    let limit = match prefix[4] {
        KIND_TEXT => MAX_TEXT,
        KIND_IMAGE => MAX_IMAGE,
        KIND_FILES => MAX_FILES,
        _ => bail!("unsupported clipboard payload kind"),
    };
    ensure!(len <= limit, "clipboard payload exceeds limit");
    let mut body = vec![0u8; len + 32];
    timeout(IDLE, reader.read_exact(&mut body)).await??;
    let mut full = Vec::with_capacity(prefix.len() + body.len());
    full.extend_from_slice(&prefix);
    full.extend_from_slice(&body);
    let item = decode(&full).context("invalid clipboard payload")?;
    timeout(IDLE, writer.write_all(b"ACPT")).await??;
    Ok(Some(item))
}

/// Open the clipboard handshake on an authenticated connection.
pub async fn offer(connection: &iroh::endpoint::Connection) -> Result<(SendStream, RecvStream)> {
    let (mut send, recv) = connection.open_bi().await?;
    send.write_all(TAG).await?;
    Ok((send, recv))
}

/// Accept the clipboard handshake on an authenticated connection.
pub async fn accept(connection: &iroh::endpoint::Connection) -> Result<(SendStream, RecvStream)> {
    let (send, mut recv) = connection.accept_bi().await?;
    let mut tag = [0u8; 4];
    timeout(IDLE, recv.read_exact(&mut tag)).await??;
    ensure!(&tag == TAG, "invalid clipboard handshake");
    Ok((send, recv))
}

/// Windows system clipboard bridge. Only text is bridged natively; image and
/// file-list payloads travel over the encrypted channel for UI-level handling.
#[cfg(windows)]
pub mod local {
    use super::*;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
        OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_UNICODETEXT: u32 = 13; // Win32 CLIPBOARD_FORMAT, stable ABI value

    /// Snapshot the local text clipboard, if available.
    pub fn read_text() -> Result<Option<String>> {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 { return Ok(None); }
            let outcome = (|| -> Result<Option<String>> {
                if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 { return Ok(None); }
                let handle = GetClipboardData(CF_UNICODETEXT);
                if handle.is_null() { return Ok(None); }
                let ptr = GlobalLock(handle) as *const u16;
                if ptr.is_null() { return Ok(None); }
                let mut len = 0usize;
                while len < MAX_TEXT / 2 && *ptr.add(len) != 0 { len += 1; }
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                GlobalUnlock(handle);
                Ok(Some(text))
            })();
            CloseClipboard();
            outcome
        }
    }

    /// Replace the local text clipboard with `text`.
    pub fn write_text(text: &str) -> Result<()> {
        ensure!(text.len() <= MAX_TEXT, "clipboard text too large");
        let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let bytes = units.len() * 2;
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
            ensure!(!handle.is_null(), "GlobalAlloc failed");
            let ptr = GlobalLock(handle) as *mut u16;
            if ptr.is_null() {
                GlobalFree(handle);
                bail!("GlobalLock failed");
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len());
            GlobalUnlock(handle);
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                GlobalFree(handle);
                bail!("OpenClipboard failed");
            }
            let committed = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, handle).is_null();
            CloseClipboard();
            if !committed {
                // Ownership only transfers to the clipboard on success.
                GlobalFree(handle);
                bail!("SetClipboardData failed");
            }
        }
        Ok(())
    }
}

/// macOS system clipboard bridge via `pbpaste` / `pbcopy` (no shell involved).
#[cfg(target_os = "macos")]
pub mod local {
    use super::*;
    use std::process::{Command, Stdio};

    pub fn read_text() -> Result<Option<String>> {
        let output = Command::new("/usr/bin/pbpaste").output()?;
        if !output.status.success() { return Ok(None); }
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        Ok((!text.is_empty()).then_some(text))
    }

    pub fn write_text(text: &str) -> Result<()> {
        ensure!(text.len() <= MAX_TEXT, "clipboard text too large");
        let mut child = Command::new("/usr/bin/pbcopy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin.write_all(text.as_bytes())?;
        }
        let status = child.wait()?;
        ensure!(status.success(), "pbcopy failed");
        Ok(())
    }
}

/// Keep two ends' text clipboards in sync over one authenticated `CLIP` stream.
/// Remote-applied values are remembered so they are never echoed back.
#[cfg(any(windows, target_os = "macos"))]
pub async fn sync_text_loop(mut writer: SendStream, mut reader: RecvStream, poll: Duration) -> Result<()> {
    let mut tick = tokio::time::interval(poll);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_seen = String::new();
    loop {
        tokio::select! {
            incoming = pull(&mut reader, &mut writer) => {
                match incoming? {
                    Some(ClipboardItem::Text(text)) => {
                        last_seen = text.clone();
                        let _ = tokio::task::spawn_blocking(move || local::write_text(&text)).await;
                    }
                    Some(other) => { let _ = other; }
                    None => return Ok(()),
                }
            }
            _ = tick.tick() => {
                let current = tokio::task::spawn_blocking(local::read_text).await??;
                if let Some(text) = current {
                    if !text.is_empty() && text != last_seen {
                        let item = ClipboardItem::Text(text.clone());
                        push(&mut writer, &mut reader, &item).await?;
                        last_seen = text;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_roundtrip_and_integrity() -> Result<()> {
        let item = ClipboardItem::Text("剪贴板双向同步 · clipboard 测试".into());
        let record = encode(&item)?;
        assert_eq!(decode(&record)?, item);
        let mut corrupted = record.clone();
        let last = corrupted.len() - 1;
        corrupted[last] ^= 1;
        assert!(decode(&corrupted).is_err());
        Ok(())
    }

    #[test]
    fn image_and_file_list_roundtrip() -> Result<()> {
        let image = ClipboardItem::Image(vec![0x89, b'P', b'N', b'G', 0, 1, 2, 3]);
        assert_eq!(decode(&encode(&image)?)?, image);
        let files = ClipboardItem::Files(vec!["报告.pdf".into(), "photo_01.png".into()]);
        assert_eq!(decode(&encode(&files)?)?, files);
        Ok(())
    }

    #[test]
    fn rejects_oversize_and_unsafe_names() {
        assert!(encode(&ClipboardItem::Text("x".repeat(MAX_TEXT + 1))).is_err());
        assert!(encode(&ClipboardItem::Files(vec!["../escape".into()])).is_err());
        assert!(encode(&ClipboardItem::Files(vec!["a\nb".into()])).is_err());
        assert!(decode(b"CLIP").is_err());
    }
}
