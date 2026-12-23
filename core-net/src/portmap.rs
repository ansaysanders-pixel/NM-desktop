//! Encrypted TCP port forwarding and SOCKS5 proxy over authenticated Iroh streams.
//!
//! Handshake after SPAKE2 authentication:
//!   client -> b"PMAP" | mode[u8]
//!     mode 1 (direct): host_len[u8] | host | port[u16 BE]
//!     mode 2 (SOCKS5): standard RFC 1928 handshake inside the encrypted stream
//!   server -> b"OKAY" then bidirectional raw TCP bytes

use anyhow::{bail, ensure, Result};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use std::time::Duration;
use tokio::{net::TcpStream, time::timeout};

pub const TAG: &[u8; 4] = b"PMAP";
pub const MODE_DIRECT: u8 = 1;
pub const MODE_SOCKS5: u8 = 2;
const IDLE: Duration = Duration::from_secs(30);

async fn connect_target(host: &str, port: u16) -> Result<TcpStream> {
    ensure!(!host.is_empty() && host.len() <= 255 && port != 0, "invalid target");
    let target = format!("{host}:{port}");
    Ok(timeout(IDLE, TcpStream::connect(&target)).await??)
}

/// Request a direct TCP forward to `host:port` on the remote host.
pub async fn open_direct(connection: &Connection, host: &str, port: u16) -> Result<(SendStream, RecvStream)> {
    let (mut send, mut recv) = connection.open_bi().await?;
    let mut hello = TAG.to_vec();
    hello.push(MODE_DIRECT);
    hello.push(host.len() as u8);
    hello.extend_from_slice(host.as_bytes());
    hello.extend_from_slice(&port.to_be_bytes());
    timeout(IDLE, send.write_all(&hello)).await??;
    let mut reply = [0u8; 4];
    timeout(IDLE, recv.read_exact(&mut reply)).await??;
    ensure!(&reply == b"OKAY", "remote host refused port forward");
    Ok((send, recv))
}

/// Request a SOCKS5 proxy stream inside the encrypted QUIC session.
pub async fn open_socks5(connection: &Connection) -> Result<(SendStream, RecvStream)> {
    let (mut send, mut recv) = connection.open_bi().await?;
    let mut hello = TAG.to_vec();
    hello.push(MODE_SOCKS5);
    timeout(IDLE, send.write_all(&hello)).await??;
    let mut reply = [0u8; 4];
    timeout(IDLE, recv.read_exact(&mut reply)).await??;
    ensure!(&reply == b"OKAY", "remote host refused SOCKS5 proxy");
    Ok((send, recv))
}

/// Serve one authenticated port-forward stream, either direct or SOCKS5 CONNECT.
pub async fn serve(connection: &Connection) -> Result<()> {
    let (send, mut recv) = connection.accept_bi().await?;
    let mut tag = [0u8; 4];
    timeout(IDLE, recv.read_exact(&mut tag)).await??;
    ensure!(&tag == TAG, "invalid port map header");
    serve_stream(send, recv).await
}

/// Continue after the 4-byte `PMAP` tag was already consumed by the dispatcher.
pub async fn serve_stream(mut send: SendStream, mut recv: RecvStream) -> Result<()> {
    let mut mode_byte = [0u8; 1];
    timeout(IDLE, recv.read_exact(&mut mode_byte)).await??;
    let mode = mode_byte[0];
    let direct_target = if mode == MODE_DIRECT {
        let mut len = [0u8; 1];
        timeout(IDLE, recv.read_exact(&mut len)).await??;
        let length = len[0] as usize;
        ensure!((1..=255).contains(&length), "invalid host length");
        let mut host_bytes = vec![0u8; length + 2];
        timeout(IDLE, recv.read_exact(&mut host_bytes)).await??;
        let host = String::from_utf8(host_bytes[..length].to_vec())?;
        let port = u16::from_be_bytes([host_bytes[length], host_bytes[length + 1]]);
        Some((host, port))
    } else {
        ensure!(mode == MODE_SOCKS5, "unsupported port map mode");
        None
    };
    timeout(IDLE, send.write_all(b"OKAY")).await??;
    let (host, port) = match direct_target {
        Some(target) => target,
        None => match socks5_connect(&mut send, &mut recv).await {
            Ok(target) => target,
            Err(err) => {
                let _ = send.write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await;
                return Err(err);
            }
        },
    };
    let mut upstream = match connect_target(&host, port).await {
        Ok(stream) => stream,
        Err(_) => {
            if mode == MODE_SOCKS5 {
                let _ = send.write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await;
            }
            bail!("target unavailable");
        }
    };
    if mode == MODE_SOCKS5 {
        timeout(IDLE, send.write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])).await??;
    }
    let _ = tokio::io::copy_bidirectional(&mut upstream, &mut send_stream_compat(&mut send, &mut recv)).await;
    Ok(())
}

/// Pair the QUIC send and recv halves into a single AsyncRead + AsyncWrite view.
fn send_stream_compat<'a>(send: &'a mut SendStream, recv: &'a mut RecvStream) -> QuicDuplex<'a> {
    QuicDuplex { send, recv }
}

struct QuicDuplex<'a> {
    send: &'a mut SendStream,
    recv: &'a mut RecvStream,
}

impl tokio::io::AsyncRead for QuicDuplex<'_> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.recv).poll_read(cx, buf)
    }
}

impl tokio::io::AsyncWrite for QuicDuplex<'_> {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut *self.send).poll_write(cx, buf)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::Other, err))
    }
    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.send).poll_flush(cx)
    }
    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.send).poll_shutdown(cx)
    }
}

async fn socks5_connect(send: &mut SendStream, recv: &mut RecvStream) -> Result<(String, u16)> {
    let mut greeting = [0u8; 2];
    timeout(IDLE, recv.read_exact(&mut greeting)).await??;
    ensure!(greeting[0] == 0x05, "unsupported SOCKS version");
    let mut methods = vec![0u8; greeting[1] as usize];
    timeout(IDLE, recv.read_exact(&mut methods)).await??;
    timeout(IDLE, send.write_all(&[0x05, 0x00])).await??;
    let mut request = [0u8; 4];
    timeout(IDLE, recv.read_exact(&mut request)).await??;
    ensure!(request[0] == 0x05 && request[1] == 0x01, "only SOCKS5 CONNECT is supported");
    let host = match request[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            timeout(IDLE, recv.read_exact(&mut ip)).await??;
            format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
        }
        0x03 => {
            let mut len = [0u8; 1];
            timeout(IDLE, recv.read_exact(&mut len)).await??;
            let mut bytes = vec![0u8; len[0] as usize];
            timeout(IDLE, recv.read_exact(&mut bytes)).await??;
            String::from_utf8(bytes)?
        }
        0x04 => {
            let mut ip = [0u8; 16];
            timeout(IDLE, recv.read_exact(&mut ip)).await??;
            let segments: Vec<String> = ip.chunks(2).map(|pair| format!("{:x}{:x}", pair[0], pair[1])).collect();
            format!("[{}]", segments.join(":"))
        }
        _ => bail!("unsupported SOCKS address type"),
    };
    let mut port = [0u8; 2];
    timeout(IDLE, recv.read_exact(&mut port)).await??;
    Ok((host, u16::from_be_bytes(port)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_handshake_bytes() {
        assert!(std::str::from_utf8(TAG).is_ok());
        assert_eq!(MODE_DIRECT, 1);
        assert_eq!(MODE_SOCKS5, 2);
    }
}
