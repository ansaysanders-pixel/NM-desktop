//! Authenticated remote terminal over an Iroh bidirectional QUIC stream.
//!
//! Handshake:
//!   client -> b"TTY!" | cols[u16 BE] | rows[u16 BE]
//!   server -> b"RDY!" | shell_name_len[u8] | shell_name
//! Then full-duplex framed packets:
//!   kind[u8] | len[u32 BE] | payload[len]
//!   kind 1 = shell output / stdin input, 2 = resize (cols[u16] rows[u16]),
//!   3 = exit/signal (payload is exit reason), 4 = keepalive

use anyhow::{bail, ensure, Context, Result};
use iroh::endpoint::{ConnectionError, ReadError, ReadExactError, RecvStream, SendStream};
use std::time::Duration;
use tokio::time::timeout;

pub const TAG: &[u8; 4] = b"TTY!";
pub const READY: &[u8; 4] = b"RDY!";
pub const KIND_DATA: u8 = 1;
pub const KIND_RESIZE: u8 = 2;
pub const KIND_EXIT: u8 = 3;
pub const KIND_KEEPALIVE: u8 = 4;
pub const MAX_PACKET: usize = 256 * 1024;
pub const MAX_SHELL_NAME: usize = 64;
const IDLE: Duration = Duration::from_secs(60);

pub fn encode(kind: u8, payload: &[u8]) -> Result<Vec<u8>> {
    ensure!(matches!(kind, KIND_DATA | KIND_RESIZE | KIND_EXIT | KIND_KEEPALIVE), "invalid terminal packet kind");
    ensure!(payload.len() <= MAX_PACKET, "terminal packet too large");
    let mut out = Vec::with_capacity(5 + payload.len());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

pub fn decode(bytes: &[u8]) -> Result<(u8, &[u8])> {
    ensure!(bytes.len() >= 5, "truncated terminal packet");
    let kind = bytes[0];
    let len = u32::from_be_bytes(bytes[1..5].try_into()?) as usize;
    ensure!(len <= MAX_PACKET && bytes.len() == 5 + len, "invalid terminal packet length");
    ensure!(matches!(kind, KIND_DATA | KIND_RESIZE | KIND_EXIT | KIND_KEEPALIVE), "invalid terminal packet kind");
    Ok((kind, &bytes[5..]))
}

pub async fn send_packet(writer: &mut SendStream, kind: u8, payload: &[u8]) -> Result<()> {
    let packet = encode(kind, payload)?;
    timeout(IDLE, writer.write_all(&packet)).await??;
    Ok(())
}

/// Returns `None` when the peer closes the stream cleanly.
pub async fn recv_packet(reader: &mut RecvStream) -> Result<Option<(u8, Vec<u8>)>> {
    let mut prefix = [0u8; 5];
    match timeout(IDLE, reader.read_exact(&mut prefix)).await {
        Err(_) => bail!("terminal read timed out"),
        Ok(Err(ReadExactError::FinishedEarly(0))) => return Ok(None),
        Ok(Err(ReadExactError::ReadError(ReadError::ConnectionLost(ConnectionError::LocallyClosed | ConnectionError::ApplicationClosed(_))))) => return Ok(None),
        Ok(Err(err)) => return Err(err.into()),
        Ok(Ok(())) => {}
    }
    let kind = prefix[0];
    let len = u32::from_be_bytes(prefix[1..5].try_into()?) as usize;
    ensure!(len <= MAX_PACKET, "terminal packet exceeds limit");
    ensure!(matches!(kind, KIND_DATA | KIND_RESIZE | KIND_EXIT | KIND_KEEPALIVE), "invalid terminal packet kind");
    let mut payload = vec![0u8; len];
    timeout(IDLE, reader.read_exact(&mut payload)).await??;
    Ok(Some((kind, payload)))
}

pub async fn client_open(connection: &iroh::endpoint::Connection, cols: u16, rows: u16) -> Result<(SendStream, RecvStream, String)> {
    let (mut send, mut recv) = connection.open_bi().await?;
    let mut hello = TAG.to_vec();
    hello.extend_from_slice(&cols.to_be_bytes());
    hello.extend_from_slice(&rows.to_be_bytes());
    timeout(IDLE, send.write_all(&hello)).await??;
    let mut header = [0u8; 5];
    timeout(IDLE, recv.read_exact(&mut header)).await??;
    ensure!(&header[..4] == READY, "peer does not offer a terminal");
    let name_len = header[4] as usize;
    ensure!(name_len <= MAX_SHELL_NAME, "invalid shell name length");
    let mut name = vec![0u8; name_len];
    timeout(IDLE, recv.read_exact(&mut name)).await??;
    Ok((send, recv, String::from_utf8(name)?))
}

pub async fn server_accept(connection: &iroh::endpoint::Connection, shell_name: &str) -> Result<(SendStream, RecvStream, u16, u16)> {
    let (send, mut recv) = connection.accept_bi().await?;
    let mut tag = [0u8; 4];
    timeout(IDLE, recv.read_exact(&mut tag)).await??;
    ensure!(&tag == TAG, "invalid terminal handshake");
    serve_accepted(send, recv, shell_name).await
}

/// Continue a terminal handshake on a stream whose 4-byte `TTY!` tag was
/// already consumed by the session dispatcher.
pub async fn serve_accepted(mut send: SendStream, mut recv: RecvStream, shell_name: &str) -> Result<(SendStream, RecvStream, u16, u16)> {
    let mut hello = [0u8; 4];
    timeout(IDLE, recv.read_exact(&mut hello)).await??;
    let cols = u16::from_be_bytes([hello[0], hello[1]]);
    let rows = u16::from_be_bytes([hello[2], hello[3]]);
    ensure!((20..=500).contains(&cols) && (4..=200).contains(&rows), "invalid terminal size");
    ensure!(shell_name.len() <= MAX_SHELL_NAME, "shell name too long");
    let mut ready = READY.to_vec();
    ready.push(shell_name.len() as u8);
    ready.extend_from_slice(shell_name.as_bytes());
    timeout(IDLE, send.write_all(&ready)).await??;
    Ok((send, recv, cols, rows))
}

/// Resolve cmd.exe by absolute path so a binary planted in the working
/// directory cannot hijack shell spawning on Windows.
#[cfg(windows)]
fn windows_cmd_path() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    let candidate = std::path::Path::new(&root).join("System32").join("cmd.exe");
    if candidate.exists() { candidate.to_string_lossy().into_owned() } else { "cmd.exe".to_string() }
}

/// Spawn the platform shell and bridge it to an authenticated terminal stream.
pub async fn serve_shell(mut send: SendStream, mut recv: RecvStream, cols: u16, rows: u16) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    #[cfg(windows)]
    let (program, name) = (windows_cmd_path(), "cmd.exe");
    #[cfg(not(windows))]
    let (program, name) = ("/bin/sh".to_string(), "/bin/sh");
    let mut child = tokio::process::Command::new(program)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    send_packet(&mut send, KIND_DATA, format!("NM Desktop terminal · {name} · {cols}x{rows}\r\n").as_bytes()).await?;
    let mut stdin = child.stdin.take().context("shell stdin unavailable")?;
    let mut stdout = child.stdout.take().context("shell stdout unavailable")?;
    let mut stderr = child.stderr.take().context("shell stderr unavailable")?;
    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
    let pump_out = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut buf = [0u8; 8192];
        loop {
            let n = match stdout.read(&mut buf).await { Ok(0) | Err(_) => break, Ok(n) => n };
            if out_tx.send(buf[..n].to_vec()).await.is_err() { break; }
        }
        let mut err_buf = [0u8; 8192];
        while let Ok(n) = stderr.read(&mut err_buf).await {
            if n == 0 { break; }
            if out_tx.send(err_buf[..n].to_vec()).await.is_err() { break; }
        }
    });
    let result = loop {
        tokio::select! {
            Some(bytes) = out_rx.recv() => {
                if send_packet(&mut send, KIND_DATA, &bytes).await.is_err() { break Ok(()); }
            }
            incoming = recv_packet(&mut recv) => {
                match incoming {
                    Ok(Some((KIND_DATA, data))) => {
                        if stdin.write_all(&data).await.is_err() { break Ok(()); }
                        let _ = stdin.flush().await;
                    }
                    Ok(Some((KIND_RESIZE, _))) => {},
                    Ok(Some((KIND_EXIT, reason))) => {
                        let _ = send_packet(&mut send, KIND_EXIT, &reason).await;
                        break Ok(());
                    }
                    Ok(Some((KIND_KEEPALIVE, _))) => {},
                    Ok(Some(_)) => {},
                    Ok(None) => break Ok(()),
                    Err(err) => break Err(err),
                }
            }
            status = child.wait() => {
                let code = status.map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
                let _ = send_packet(&mut send, KIND_EXIT, format!("exited {code}").as_bytes()).await;
                break Ok(());
            }
        }
    };
    pump_out.abort();
    let _ = child.kill().await;
    let _ = send.finish();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_roundtrip() -> Result<()> {
        for (kind, payload) in [
            (KIND_DATA, "hello 终端".as_bytes()),
            (KIND_RESIZE, &[0x00, 0x80, 0x00, 0x18]),
            (KIND_EXIT, b"done".as_slice()),
            (KIND_KEEPALIVE, b"".as_slice()),
        ] {
            let bytes = encode(kind, payload)?;
            assert_eq!(decode(&bytes)?, (kind, payload));
        }
        Ok(())
    }

    #[test]
    fn rejects_invalid_packets() {
        assert!(encode(99, b"x").is_err());
        assert!(encode(KIND_DATA, &vec![0; MAX_PACKET + 1]).is_err());
        assert!(decode(&[KIND_DATA, 0, 0, 0, 1]).is_err());
        assert!(decode(&[99, 0, 0, 0, 0]).is_err());
    }
}
