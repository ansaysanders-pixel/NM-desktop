//! NM Desktop self-hosted blind relay server.
//!
//! Forwards opaque encrypted byte streams between registered nodes. The relay
//! never sees plaintext: application traffic stays protected end-to-end by the
//! SPAKE2 + QUIC TLS session established directly between peers.
//!
//! Wire protocol (TCP):
//!   hello: b"NMR1" | token[32] | role[u8] (0=register, 1=dial) | node_id[64 hex]
//!   register role: node_id is this node's own id; server replies b"OKAY" and
//!     later sends b"INBO" | dialer_id[64] before each forwarded connection.
//!   dial role: node_id is the target's id, followed by dialer_id[64 hex].
//!     Server replies b"OKAY" or b"NOPE", then forwards raw bytes.
//!
//! Token = SHA-256("nm-relay/v1:" + shared_secret), shareable via
//! `nmrelay://host:port#hex_token`.

use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, env, sync::Arc, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpListener, TcpStream}, sync::{mpsc, Mutex}};

const MAGIC: &[u8; 4] = b"NMR1";
const ROLE_REGISTER: u8 = 0;
const ROLE_DIAL: u8 = 1;
const MAX_NODES: usize = 4096;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

type Registry = Arc<Mutex<HashMap<String, mpsc::Sender<(String, TcpStream)>>>>;

fn token_from_secret(secret: &str) -> [u8; 32] {
    let digest = Sha256::digest(format!("nm-relay/v1:{secret}").as_bytes());
    let mut token = [0u8; 32];
    token.copy_from_slice(&digest);
    token
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes { out.push_str(&format!("{byte:02x}")); }
    out
}

fn valid_id(id: &str) -> bool { id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) }

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() { return false; }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) { diff |= x ^ y; }
    diff == 0
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args().collect();
    if args.len() >= 3 && args[1] == "--gen-share" {
        let token = token_from_secret(&args[2]);
        println!("nmrelay://self-hosted#{}\nrelay_token={}", hex(&token), hex(&token));
        return Ok(());
    }
    let secret = env::var("NM_RELAY_SECRET").context("set NM_RELAY_SECRET to a strong shared secret")?;
    let listen_addr = env::var("NM_RELAY_ADDR").unwrap_or_else(|_| "0.0.0.0:17588".into());
    let expected = token_from_secret(&secret);
    let registry: Registry = Arc::new(Mutex::new(HashMap::new()));
    let listener = TcpListener::bind(&listen_addr).await?;
    println!("NM relay listening on {listen_addr} (token {})", hex(&expected[..8]));
    loop {
        let (stream, peer) = listener.accept().await?;
        let expected = expected;
        let registry = registry.clone();
        tokio::spawn(async move {
            if let Err(err) = handle(stream, &expected, registry).await {
                eprintln!("relay session {peer}: {err:#}");
            }
        });
    }
}

async fn read_hex(stream: &mut TcpStream) -> Result<String> {
    let mut raw = [0u8; 64];
    tokio::time::timeout(HANDSHAKE_TIMEOUT, stream.read_exact(&mut raw)).await??;
    let id = String::from_utf8(raw.to_vec())?;
    ensure!(valid_id(&id), "invalid hex node id");
    Ok(id)
}

async fn handle(mut stream: TcpStream, expected: &[u8; 32], registry: Registry) -> Result<()> {
    let mut hello = [0u8; 4 + 32 + 1];
    tokio::time::timeout(HANDSHAKE_TIMEOUT, stream.read_exact(&mut hello)).await??;
    ensure!(&hello[..4] == MAGIC, "invalid relay magic");
    ensure!(constant_time_eq(&hello[4..36], expected), "invalid relay token");
    match hello[36] {
        ROLE_REGISTER => {
            let node_id = read_hex(&mut stream).await?;
            let (tx, mut rx) = mpsc::channel::<(String, TcpStream)>(8);
            let registration = tx.clone();
            {
                let mut map = registry.lock().await;
                ensure!(map.len() < MAX_NODES, "relay is full");
                map.insert(node_id.clone(), tx);
            }
            println!("node registered: {}", &node_id[..12]);
            stream.write_all(b"OKAY").await?;
            while let Some((dialer, mut inbound)) = rx.recv().await {
                if stream.write_all(b"INBO").await.is_err() { break; }
                if stream.write_all(dialer.as_bytes()).await.is_err() { break; }
                let _ = tokio::io::copy_bidirectional(&mut stream, &mut inbound).await;
                println!("forward completed for {}", &node_id[..12]);
                break;
            }
            {
                let mut map = registry.lock().await;
                let owns_slot = map.get(&node_id).map(|existing| existing.same_channel(&registration)).unwrap_or(false);
                if owns_slot { map.remove(&node_id); }
            }
            println!("node disconnected: {}", &node_id[..12]);
            Ok(())
        }
        ROLE_DIAL => {
            let target_id = read_hex(&mut stream).await?;
            let dialer_id = read_hex(&mut stream).await?;
            let target = registry.lock().await.get(&target_id).cloned();
            if let Some(tx) = target {
                stream.write_all(b"OKAY").await?;
                if tx.send((dialer_id, stream)).await.is_ok() {
                    println!("dial connected to {}", &target_id[..12]);
                    return Ok(());
                }
                bail!("target node queue full");
            }
            stream.write_all(b"NOPE").await?;
            bail!("target node offline")
        }
        _ => bail!("invalid relay role"),
    }
}
