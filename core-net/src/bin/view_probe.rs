//! Headless viewer diagnostic. Mirrors the Android viewer's network path
//! (offer, VIEW, capability byte, reliable video stream, VACK) without opening
//! a window, so a host can be measured on a desktop that stays static.
use anyhow::{Context, Result};
use iroh::{endpoint::presets, Endpoint};
use iroh_tickets::endpoint::EndpointTicket;
use nm_core_net_probe::{auth, identity, view_protocol::{self, DeviceInfo}};
use std::{path::PathBuf, time::{Duration, Instant}};

const ALPN: &[u8] = b"nm-desktop/session-diagnostic/1";

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    anyhow::ensure!((4..=5).contains(&args.len()), "usage: view_probe <identity-file> <endpoint-ticket> <code> [seconds]");
    let seconds: u64 = args.get(4).and_then(|value| value.parse().ok()).unwrap_or(12);
    let code = args[3].clone();
    let ticket: EndpointTicket = args[2].parse().context("invalid endpoint ticket")?;
    let secret = identity::load_or_create(&PathBuf::from(&args[1]))?;
    let endpoint = Endpoint::builder(presets::N0).secret_key(secret).bind().await?;
    let conn = endpoint.connect(ticket.endpoint_addr().clone(), ALPN).await?;
    auth::client_for(&conn, endpoint.id(), code.as_bytes(), false).await?;
    let _ = tokio::time::timeout(Duration::from_millis(300), view_protocol::offer(&conn)).await;
    let (mut control, mut reply) = conn.open_bi().await?;
    control.write_all(b"VIEW").await?;
    let mut header = [0u8; 13];
    tokio::time::timeout(Duration::from_secs(10), reply.read_exact(&mut header)).await??;
    let reliable = &header[..4] == view_protocol::RELIABLE;
    anyhow::ensure!(reliable, "probe requires the reliable video transport");
    let width = u32::from_be_bytes(header[4..8].try_into()?);
    let height = u32::from_be_bytes(header[8..12].try_into()?);
    let allow_input = header[12] != 0;
    let device = DeviceInfo::read(&mut reply).await?;
    let caps = view_protocol::read_caps(&mut reply).await;
    println!("Probe: {width}x{height} allow_input={allow_input} caps={caps} device={} {}", device.number, device.name);

    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    tokio::spawn(view_protocol::receive_video(conn.clone(), tx));
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let (mut total, mut window, mut keyframes, mut bytes, mut restarts) = (0u64, 0u64, 0u64, 0u64, 0u64);
    loop {
        tokio::select! {
            _ = conn.closed() => { println!("Probe: connection closed after {:.1}s", started.elapsed().as_secs_f64()); break; }
            item = rx.recv() => match item {
                Some(Some(frame)) => {
                    total += 1; window += 1; bytes += frame.data.len() as u64;
                    if frame.keyframe { keyframes += 1; }
                    let mut ack = [0u8; 12];
                    ack[..4].copy_from_slice(b"VACK");
                    ack[4..].copy_from_slice(&frame.id.to_be_bytes());
                    if control.write_all(&ack).await.is_err() { println!("Probe: control write failed"); break; }
                }
                Some(None) => { restarts += 1; }
                None => { println!("Probe: video stream ended"); break; }
            },
            _ = tick.tick() => {
                println!("Probe: rx={window} fps keyframes={keyframes} kbps={:.0} total={total} restarts={restarts}",
                    bytes as f64 * 8.0 / 1000.0);
                window = 0; keyframes = 0; bytes = 0;
                if started.elapsed() >= Duration::from_secs(seconds) { break; }
            }
        }
    }
    println!("Probe: {total} frames in {:.1}s ({:.1} fps average)", started.elapsed().as_secs_f64(),
        total as f64 / started.elapsed().as_secs_f64().max(0.001));
    endpoint.close().await;
    Ok(())
}
