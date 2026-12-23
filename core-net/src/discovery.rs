//! LAN discovery for NM Desktop hosts (UDP broadcast probe/response).
//!
//! Probe:  b"NMDS1?"  -> reply: b"NMDS1!|" <number> "|" <name> "|" <node> "|" <caps>
//! Discovery only advertises metadata; every real session still requires
//! SPAKE2 authentication with the access code.

use anyhow::{ensure, Result};
use std::{net::{Ipv4Addr, SocketAddrV4}, time::{Duration, Instant}};
use tokio::net::UdpSocket;

pub const PROBE: &[u8] = b"NMDS1?";
pub const REPLY_TAG: &[u8] = b"NMDS1!|";
pub const DEFAULT_PORT: u16 = 17590;
pub const MAX_PACKET: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub address: SocketAddrV4,
    pub number: u64,
    pub name: String,
    pub node: String,
    pub caps: u32,
}

impl Peer {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = REPLY_TAG.to_vec();
        out.extend_from_slice(format!("{}|{}|{}|{}", self.number, self.name.replace('|', " "), self.node, self.caps).as_bytes());
        out
    }

    pub fn decode(address: SocketAddrV4, data: &[u8]) -> Result<Self> {
        ensure!(data.len() > REPLY_TAG.len() && data.len() <= MAX_PACKET && data.starts_with(REPLY_TAG), "invalid discovery reply");
        let text = std::str::from_utf8(&data[REPLY_TAG.len()..])?;
        let fields: Vec<&str> = text.splitn(4, '|').collect();
        ensure!(fields.len() == 4, "incomplete discovery reply");
        ensure!(fields[1].len() <= 128 && !fields[1].chars().any(char::is_control), "invalid discovery name");
        ensure!(fields[2].len() == 64 && fields[2].bytes().all(|b| b.is_ascii_hexdigit()), "invalid discovery node id");
        Ok(Self {
            address,
            number: fields[0].parse().unwrap_or(0),
            name: fields[1].to_string(),
            node: fields[2].to_string(),
            caps: fields[3].parse().unwrap_or(0),
        })
    }
}

pub fn local_peer(bind: SocketAddrV4, node: &str) -> Peer {
    Peer {
        address: bind,
        number: std::env::var("NMDESK_DEVICE_ID").ok().and_then(|v| v.parse().ok()).unwrap_or(0),
        name: std::env::var("NMDESK_DEVICE_NAME").or_else(|_| std::env::var("COMPUTERNAME")).unwrap_or_default(),
        node: node.to_string(),
        caps: 0x7f,
    }
}

/// Send one broadcast probe and collect replies for `window`.
pub async fn scan(window: Duration) -> Result<Vec<Peer>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    socket.set_broadcast(true)?;
    socket.send_to(PROBE, SocketAddrV4::new(Ipv4Addr::BROADCAST, DEFAULT_PORT)).await?;
    let mut peers = Vec::new();
    let mut buffer = [0u8; MAX_PACKET];
    let deadline = Instant::now() + window;
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(remaining, socket.recv_from(&mut buffer)).await {
            Ok(Ok((len, addr))) => {
                if let std::net::SocketAddr::V4(v4) = addr {
                    if let Ok(peer) = Peer::decode(v4, &buffer[..len]) {
                        if peers.len() >= 64 { break; }
                        if !peers.iter().any(|p: &Peer| p.node == peer.node) { peers.push(peer); }
                    }
                }
            }
            _ => break,
        }
    }
    Ok(peers)
}

/// Answer probes until `stop` resolves.
pub async fn announce(bind: SocketAddrV4, node: &str, mut stop: tokio::sync::watch::Receiver<bool>) -> Result<()> {
    let socket = UdpSocket::bind(bind).await?;
    let reply = local_peer(bind, node).encode();
    let mut buffer = [0u8; MAX_PACKET];
    // Bound replies per source address to avoid UDP reflection amplification.
    let mut last_reply: std::collections::HashMap<std::net::IpAddr, Instant> = std::collections::HashMap::new();
    loop {
        tokio::select! {
            changed = stop.changed() => { if changed.is_err() || *stop.borrow() { break; } }
            received = socket.recv_from(&mut buffer) => {
                if let Ok((len, addr)) = received {
                    if len == PROBE.len() && &buffer[..len] == PROBE {
                        let now = Instant::now();
                        let allowed = last_reply.get(&addr.ip()).map(|seen| now.duration_since(*seen) >= Duration::from_millis(250)).unwrap_or(true);
                        if allowed {
                            if last_reply.len() < 512 { last_reply.insert(addr.ip(), now); }
                            let _ = socket.send_to(&reply, addr).await;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_roundtrip_and_validation() -> Result<()> {
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, DEFAULT_PORT);
        let node = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let peer = Peer { address: addr, number: 4829153074, name: "Studio".into(), node: node.into(), caps: 0x7f };
        let decoded = Peer::decode(addr, &peer.encode())?;
        assert_eq!(decoded.number, 4829153074);
        assert_eq!(decoded.name, "Studio");
        assert!(Peer::decode(addr, b"garbage").is_err());
        let mut bad = peer.clone();
        bad.node = "abc".into();
        assert!(Peer::decode(addr, &bad.encode()).is_err());
        let mut bad = peer.clone();
        bad.name = "bad\u{0007}name".into();
        assert!(Peer::decode(addr, &bad.encode()).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn announce_answers_local_probe() -> Result<()> {
        let bind = SocketAddrV4::new(Ipv4Addr::LOCALHOST, DEFAULT_PORT + 1);
        let (tx, rx) = tokio::sync::watch::channel(false);
        let node = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let task = tokio::spawn(announce(bind, node, rx));
        tokio::time::sleep(Duration::from_millis(120)).await;
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        socket.send_to(PROBE, bind).await?;
        let mut buffer = [0u8; MAX_PACKET];
        let (len, from) = tokio::time::timeout(Duration::from_secs(2), socket.recv_from(&mut buffer)).await??;
        if let std::net::SocketAddr::V4(v4) = from {
            let peer = Peer::decode(v4, &buffer[..len])?;
            assert_eq!(peer.node, node);
        } else { anyhow::bail!("expected IPv4 reply"); }
        let _ = tx.send(true);
        let _ = task.await;
        Ok(())
    }
}
