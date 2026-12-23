use anyhow::{Context, Result};
use iroh::{endpoint::presets, Endpoint, EndpointAddr, RelayMode, TransportAddr};
use iroh_tickets::{endpoint::EndpointTicket, Ticket};
use nm_core_net_probe::auth;
use nm_core_net_probe::video::{self, Frame, Reassembler, DATAGRAM_SIZE};
use std::time::Duration;

async fn endpoint(alpn: Option<&[u8]>) -> Result<Endpoint> {
    let mut builder = Endpoint::builder(presets::N0)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")?;
    if let Some(alpn) = alpn { builder = builder.alpns(vec![alpn.to_vec()]); }
    Ok(builder.bind().await?)
}

async fn authenticate(client_code: &[u8], server_code: &[u8]) -> Result<(bool, bool)> {
    const ALPN: &[u8] = b"nm-desktop/auth-test/1";
    let server = endpoint(Some(ALPN)).await?;
    let client = endpoint(None).await?;
    let socket = *server.bound_sockets().first().context("missing socket")?;
    let addr = EndpointAddr::from_parts(server.id(), [TransportAddr::Ip(socket)]);
    let ticket = EndpointTicket::new(addr);
    let encoded = ticket.encode_string();
    let decoded: EndpointTicket = encoded.parse()?;
    assert_eq!(decoded, ticket);

    let receiver = async {
        let conn = server.accept().await.context("closed")?.await?;
        let limiter = nm_core_net_probe::rate_limit::Limiter::default();
        let success = auth::server(&conn, server.id(), server_code, &limiter).await.is_ok();
        if !success { conn.close(1u32.into(), b"authentication failed"); }
        Ok::<bool, anyhow::Error>(success)
    };
    let sender = async {
        let conn = client.connect(decoded.endpoint_addr().clone(), ALPN).await?;
        Ok::<bool, anyhow::Error>(auth::client(&conn, client.id(), client_code).await.is_ok())
    };
    let (received, sent) = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(receiver, sender)
    }).await?;
    let results = (received?, sent?);
    client.close().await;
    server.close().await;
    Ok(results)
}

#[tokio::test]
async fn matching_code_authenticates_and_ticket_roundtrips() -> Result<()> {
    assert_eq!(authenticate(b"AB23CD", b"AB23CD").await?, (true, true));
    Ok(())
}

#[tokio::test]
async fn wrong_code_is_rejected_by_both_peers() -> Result<()> {
    assert_eq!(authenticate(b"WRONG1", b"AB23CD").await?, (false, false));
    Ok(())
}

#[tokio::test]
async fn authenticated_peers_exchange_fragmented_datagram_frame() -> Result<()> {
    const ALPN: &[u8] = b"nm-desktop/video-test/1";
    let server = endpoint(Some(ALPN)).await?;
    let client = endpoint(None).await?;
    let socket = *server.bound_sockets().first().context("missing socket")?;
    let addr = EndpointAddr::from_parts(server.id(), [TransportAddr::Ip(socket)]);
    let expected = Frame { id: 1, pts_us: 100, keyframe: true, data: vec![42; 4096] };
    let received = async {
        let conn = server.accept().await.context("closed")?.await?;
        auth::server(&conn, server.id(), b"AB23CD", &Default::default()).await?;
        let mut assembler = Reassembler::default();
        loop {
            let bytes = conn.read_datagram().await?;
            if let Some(frame) = assembler.push(&bytes, DATAGRAM_SIZE, std::time::Instant::now())?.frame {
                assert_eq!(frame, expected);
                let (mut send, mut recv) = conn.accept_bi().await?;
                let mut ready = [0; 1]; recv.read_exact(&mut ready).await?;
                send.write_all(b"Y").await?; send.finish()?; send.stopped().await?;
                break;
            }
        }
        Ok::<(), anyhow::Error>(())
    };
    let sent = async {
        let conn = client.connect(addr, ALPN).await?;
        auth::client(&conn, client.id(), b"AB23CD").await?;
        let frame = Frame { id: 1, pts_us: 100, keyframe: true, data: vec![42; 4096] };
        assert!(video::try_send_frame(&conn, &frame)?);
        let (mut send, mut recv) = conn.open_bi().await?;
        send.write_all(b"X").await?;
        let mut response = [0; 1]; recv.read_exact(&mut response).await?;
        assert_eq!(&response, b"Y"); send.finish()?;
        Ok::<(), anyhow::Error>(())
    };
    let (a, b) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(received, sent) }).await?;
    a?; b?;
    client.close().await; server.close().await;
    Ok(())
}
