//! Wireless second display over an authenticated Iroh QUIC connection.
//! Reuses the reliable H.264 frame transport (`NMV2`) with a dedicated
//! handshake so the secondary screen can be negotiated independently of
//! the primary remote-desktop session.

use anyhow::{ensure, Result};
use iroh::endpoint::Connection;
use std::time::Duration;
use tokio::{sync::mpsc, time::timeout};
use crate::{video::Frame, view_protocol::VideoSender};

pub const OFFER: &[u8; 4] = b"SECN";
pub const READY: &[u8; 4] = b"RDY!";
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplaySpec {
    pub width: u32,
    pub height: u32,
    pub label: String,
}

impl DisplaySpec {
    pub fn encode(&self) -> Result<Vec<u8>> {
        ensure!((1..=7680).contains(&self.width) && (1..=4320).contains(&self.height), "invalid display size");
        ensure!(self.label.len() <= 64 && !self.label.chars().any(char::is_control), "invalid display label");
        let mut out = OFFER.to_vec();
        out.extend_from_slice(&self.width.to_be_bytes());
        out.extend_from_slice(&self.height.to_be_bytes());
        out.push(self.label.len() as u8);
        out.extend_from_slice(self.label.as_bytes());
        Ok(out)
    }
    pub fn decode(data: &[u8]) -> Result<Self> {
        ensure!(data.len() >= 13 && &data[..4] == OFFER, "invalid second screen handshake");
        let width = u32::from_be_bytes(data[4..8].try_into()?);
        let height = u32::from_be_bytes(data[8..12].try_into()?);
        let len = data[12] as usize;
        ensure!(data.len() == 13 + len && (1..=7680).contains(&width) && (1..=4320).contains(&height), "invalid display handshake");
        let label = String::from_utf8(data[13..].to_vec())?;
        ensure!(!label.chars().any(char::is_control), "invalid display label");
        Ok(Self { width, height, label })
    }
}

/// Host side: negotiate a secondary display and stream H.264 frames from `rx`.
pub async fn serve(connection: &Connection, spec: &DisplaySpec, mut rx: mpsc::Receiver<Frame>) -> Result<()> {
    let (mut control, mut reply) = connection.open_bi().await?;
    timeout(HANDSHAKE_TIMEOUT, control.write_all(&spec.encode()?)).await??;
    let mut ready = [0u8; 4];
    timeout(HANDSHAKE_TIMEOUT, reply.read_exact(&mut ready)).await??;
    ensure!(&ready == READY, "viewer rejected second screen");
    let mut sender = VideoSender::default();
    let mut acknowledged = 0u64;
    while let Some(frame) = rx.recv().await {
        if !sender.send(connection, &frame, acknowledged).await {
            // Wait briefly for a fresh keyframe after a transport restart.
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let mut ack = [0u8; 12];
        if let Ok(Ok(())) = timeout(Duration::from_millis(20), reply.read_exact(&mut ack)).await {
            if &ack[..4] == b"VACK" { acknowledged = u64::from_be_bytes(ack[4..12].try_into()?); }
        }
    }
    let _ = control.finish();
    Ok(())
}

/// Viewer side: accept a secondary display offer and yield incoming frames.
pub async fn accept(connection: &Connection) -> Result<(DisplaySpec, mpsc::Receiver<Option<Frame>>)> {
    let (mut send, mut recv) = connection.accept_bi().await?;
    let mut prefix = [0u8; 13];
    timeout(HANDSHAKE_TIMEOUT, recv.read_exact(&mut prefix)).await??;
    let len = prefix[12] as usize;
    let mut data = prefix.to_vec();
    data.resize(13 + len, 0);
    timeout(HANDSHAKE_TIMEOUT, recv.read_exact(&mut data[13..])).await??;
    let spec = DisplaySpec::decode(&data)?;
    timeout(HANDSHAKE_TIMEOUT, send.write_all(READY)).await??;
    let (tx, rx) = mpsc::channel(4);
    tokio::spawn(crate::view_protocol::receive_video(connection.clone(), tx));
    Ok((spec, rx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_spec_roundtrip() -> Result<()> {
        let spec = DisplaySpec { width: 1920, height: 1080, label: "副屏 · 平板".into() };
        assert_eq!(DisplaySpec::decode(&spec.encode()?)?, spec);
        assert!(DisplaySpec::decode(b"SECN").is_err());
        assert!(DisplaySpec { width: 0, height: 1080, label: "".into() }.encode().is_err());
        Ok(())
    }
}
