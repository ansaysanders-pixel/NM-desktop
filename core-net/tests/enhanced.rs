use anyhow::{Context, Result};
use iroh::{endpoint::presets, Endpoint, EndpointAddr, RelayMode, TransportAddr};
use iroh_tickets::endpoint::EndpointTicket;
use nm_core_net_probe::{audio, auth, clipboard::{self, ClipboardItem}, file_transfer::{self, ConflictPolicy}, terminal, portmap, sysctl, totp, windows_display};
use std::{sync::{Arc, Mutex}, time::Duration};

const ALPN: &[u8] = b"nm-desktop/enhanced-test/1";

async fn pair() -> Result<(Endpoint, Endpoint, EndpointTicket)> {
    let server = Endpoint::builder(presets::N0)
        .relay_mode(RelayMode::Disabled).clear_ip_transports()
        .bind_addr("127.0.0.1:0")?.alpns(vec![ALPN.to_vec()]).bind().await?;
    let client = Endpoint::builder(presets::N0)
        .relay_mode(RelayMode::Disabled).clear_ip_transports()
        .bind_addr("127.0.0.1:0")?.bind().await?;
    let socket = *server.bound_sockets().first().context("missing socket")?;
    let ticket = EndpointTicket::new(EndpointAddr::from_parts(server.id(), [TransportAddr::Ip(socket)]));
    Ok((server, client, ticket))
}

#[tokio::test]
async fn clipboard_syncs_both_directions_over_authenticated_stream() -> Result<()> {
    let (server, client, ticket) = pair().await?;
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let receiver = async {
        let conn = server.accept().await.context("closed")?.await?;
        auth::server(&conn, server.id(), b"AB23CD", &Default::default()).await?;
        let (mut send, mut recv) = clipboard::accept(&conn).await?;
        assert_eq!(clipboard::pull(&mut recv, &mut send).await?, Some(ClipboardItem::Text("来自主控端".into())));
        clipboard::push(&mut send, &mut recv, &ClipboardItem::Text("来自被控端".into())).await?;
        let _ = done_tx.send(());
        Ok::<(), anyhow::Error>(())
    };
    let sender = async {
        let conn = client.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client(&conn, client.id(), b"AB23CD").await?;
        let (mut send, mut recv) = clipboard::offer(&conn).await?;
        clipboard::push(&mut send, &mut recv, &ClipboardItem::Text("来自主控端".into())).await?;
        assert_eq!(clipboard::pull(&mut recv, &mut send).await?, Some(ClipboardItem::Text("来自被控端".into())));
        done_rx.await?;
        Ok::<(), anyhow::Error>(())
    };
    let (a, b) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(receiver, sender) }).await?;
    a?; b?;
    client.close().await; server.close().await;
    Ok(())
}

#[tokio::test]
async fn batch_transfer_renames_conflicts_and_reports_progress() -> Result<()> {
    let (server, client, ticket) = pair().await?;
    let unique = iroh::SecretKey::generate().public().to_string();
    let src = std::env::temp_dir().join(format!("nm-batch-src-{unique}"));
    let dst = std::env::temp_dir().join(format!("nm-batch-dst-{unique}"));
    std::fs::create_dir_all(&src)?;
    std::fs::create_dir_all(&dst)?;
    std::fs::write(src.join("说明.txt"), "中文内容")?;
    std::fs::write(src.join("payload.bin"), vec![7u8; 200 * 1024])?;
    std::fs::write(src.join("empty.dat"), b"")?;
    std::fs::write(dst.join("说明.txt"), "旧内容")?;
    let paths = vec![src.join("说明.txt"), src.join("payload.bin"), src.join("empty.dat")];
    let progress = Arc::new(Mutex::new(Vec::<u64>::new()));
    let progress_cb = progress.clone();

    let receiver = async {
        let conn = server.accept().await.context("closed")?.await?;
        auth::server(&conn, server.id(), b"AB23CD", &Default::default()).await?;
        let (send, mut recv) = conn.accept_bi().await?;
        let mut tag = [0u8; 4]; recv.read_exact(&mut tag).await?;
        assert_eq!(&tag, b"FIL2");
        file_transfer::receive_batch(recv, send, &dst, ConflictPolicy::Rename, None::<fn(u64, u64)>).await
    };
    let sender = async {
        let conn = client.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client(&conn, client.id(), b"AB23CD").await?;
        let (mut send, recv) = conn.open_bi().await?;
        send.write_all(b"FIL2").await?;
        file_transfer::send_batch(send, recv, &paths, Some(move |done: u64, total: u64| {
            progress_cb.lock().unwrap().push(done * 100 / total);
        })).await
    };
    let (saved, bytes) = tokio::time::timeout(Duration::from_secs(30), async { tokio::join!(receiver, sender) }).await?;
    let saved = saved?;
    let bytes = bytes?;
    assert_eq!(saved.len(), 3);
    assert_eq!(bytes, "中文内容".len() as u64 + 200 * 1024);
    assert_eq!(std::fs::read_to_string(dst.join("说明 (2).txt"))?, "中文内容");
    assert_eq!(std::fs::read_to_string(dst.join("说明.txt"))?, "旧内容");
    assert_eq!(std::fs::read(dst.join("payload.bin"))?.len(), 200 * 1024);
    assert!(std::fs::read(dst.join("empty.dat"))?.is_empty());
    let pct = progress.lock().unwrap().clone();
    assert!(!pct.is_empty() && *pct.last().unwrap() == 100);
    let _ = std::fs::remove_dir_all(&src);
    let _ = std::fs::remove_dir_all(&dst);
    client.close().await; server.close().await;
    Ok(())
}

#[tokio::test]
async fn terminal_handshake_and_bidirectional_data() -> Result<()> {
    let (server, client, ticket) = pair().await?;
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let receiver = async {
        let conn = server.accept().await.context("closed")?.await?;
        auth::server(&conn, server.id(), b"AB23CD", &Default::default()).await?;
        let (mut send, mut recv, cols, rows) = terminal::server_accept(&conn, "test-sh").await?;
        assert_eq!((cols, rows), (120, 30));
        assert_eq!(terminal::recv_packet(&mut recv).await?, Some((terminal::KIND_DATA, b"echo hi".to_vec())));
        terminal::send_packet(&mut send, terminal::KIND_DATA, b"hi\r\n").await?;
        terminal::send_packet(&mut send, terminal::KIND_EXIT, b"done").await?;
        done_rx.await?;
        Ok::<(), anyhow::Error>(())
    };
    let sender = async {
        let conn = client.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client(&conn, client.id(), b"AB23CD").await?;
        let (mut send, mut recv, shell) = terminal::client_open(&conn, 120, 30).await?;
        assert_eq!(shell, "test-sh");
        terminal::send_packet(&mut send, terminal::KIND_DATA, b"echo hi").await?;
        assert_eq!(terminal::recv_packet(&mut recv).await?, Some((terminal::KIND_DATA, b"hi\r\n".to_vec())));
        assert_eq!(terminal::recv_packet(&mut recv).await?, Some((terminal::KIND_EXIT, b"done".to_vec())));
        let _ = done_tx.send(());
        Ok::<(), anyhow::Error>(())
    };
    let (a, b) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(receiver, sender) }).await?;
    a?; b?;
    client.close().await; server.close().await;
    Ok(())
}

#[tokio::test]
async fn portmap_forwards_tcp_payload() -> Result<()> {
    let echo = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let echo_port = echo.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = echo.accept().await {
            tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let mut buf = [0u8; 1024];
                while let Ok(n) = stream.read(&mut buf).await {
                    if n == 0 || stream.write_all(&buf[..n]).await.is_err() { break; }
                }
            });
        }
    });
    let (server, client, ticket) = pair().await?;
    let receiver = async {
        let conn = server.accept().await.context("closed")?.await?;
        auth::server(&conn, server.id(), b"AB23CD", &Default::default()).await?;
        portmap::serve(&conn).await
    };
    let sender = async {
        let conn = client.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client(&conn, client.id(), b"AB23CD").await?;
        let (mut send, mut recv) = portmap::open_direct(&conn, "127.0.0.1", echo_port).await?;
        tokio::io::AsyncWriteExt::write_all(&mut send, b"ping-through-quic").await?;
        let mut buf = [0u8; 17];
        tokio::io::AsyncReadExt::read_exact(&mut recv, &mut buf).await?;
        assert_eq!(&buf, b"ping-through-quic");
        Ok::<(), anyhow::Error>(())
    };
    let (_, b) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(receiver, sender) }).await?;
    b?;
    client.close().await; server.close().await;
    Ok(())
}

#[test]
fn totp_and_sysctl_helpers_work() -> Result<()> {
    let secret = totp::parse_secret(&totp::generate_secret())?;
    assert!(totp::verify(&secret, &totp::current_code(&secret)?)?);
    assert_eq!(sysctl::magic_packet(&sysctl::parse_mac("AA:BB:CC:DD:EE:FF")?).len(), 102);
    Ok(())
}

#[tokio::test]
async fn audio_channel_handshake_and_pcm() -> Result<()> {
    let (server, client, ticket) = pair().await?;
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let receiver = async {
        let conn = server.accept().await.context("closed")?.await?;
        auth::server(&conn, server.id(), b"AB23CD", &Default::default()).await?;
        let (mut ws, mut wr, format) = audio::server_accept(&conn, &audio::AudioFormat::default()).await?;
        assert_eq!(format, audio::AudioFormat::default());
        assert_eq!(audio::recv_frame(&mut wr).await?, Some((audio::KIND_PCM, b"\x00\x64hello".to_vec())));
        audio::send_frame(&mut ws, audio::KIND_PCM, b"\x00\x64world").await?;
        done_rx.await?;
        Ok::<(), anyhow::Error>(())
    };
    let sender = async {
        let conn = client.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client(&conn, client.id(), b"AB23CD").await?;
        let (mut ws, mut wr, _) = audio::client_open(&conn, &audio::AudioFormat::default()).await?;
        audio::send_frame(&mut ws, audio::KIND_PCM, b"\x00\x64hello").await?;
        assert_eq!(audio::recv_frame(&mut wr).await?, Some((audio::KIND_PCM, b"\x00\x64world".to_vec())));
        let _ = done_tx.send(());
        Ok::<(), anyhow::Error>(())
    };
    let (a, b) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(receiver, sender) }).await?;
    a?; b?;
    client.close().await; server.close().await;
    Ok(())
}

#[tokio::test]
async fn dispatch_paths_continue_after_consumed_tag() -> Result<()> {
    // Mirrors session.rs/agent.rs dispatch: the server accepts the stream and
    // reads the 4-byte tag before handing the same stream to the service fn.
    let (server, client, ticket) = pair().await?;
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let receiver = async {
        let conn = server.accept().await.context("closed")?.await?;
        auth::server(&conn, server.id(), b"AB23CD", &Default::default()).await?;
        let (send, mut recv) = conn.accept_bi().await?;
        let mut tag = [0u8; 4];
        recv.read_exact(&mut tag).await?;
        assert_eq!(&tag, b"TTY!");
        let (mut ws, mut wr, cols, rows) = terminal::serve_accepted(send, recv, "sh-test").await?;
        assert_eq!((cols, rows), (100, 30));
        assert_eq!(terminal::recv_packet(&mut wr).await?, Some((terminal::KIND_DATA, b"ls".to_vec())));
        terminal::send_packet(&mut ws, terminal::KIND_DATA, b"ok\r\n").await?;
        done_rx.await?;
        Ok::<(), anyhow::Error>(())
    };
    let sender = async {
        let conn = client.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client(&conn, client.id(), b"AB23CD").await?;
        let (mut ws, mut wr, shell) = terminal::client_open(&conn, 100, 30).await?;
        assert_eq!(shell, "sh-test");
        terminal::send_packet(&mut ws, terminal::KIND_DATA, b"ls").await?;
        assert_eq!(terminal::recv_packet(&mut wr).await?, Some((terminal::KIND_DATA, b"ok\r\n".to_vec())));
        let _ = done_tx.send(());
        Ok::<(), anyhow::Error>(())
    };
    let (a, b) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(receiver, sender) }).await?;
    a?; b?;
    client.close().await; server.close().await;
    Ok(())
}

#[tokio::test]
async fn dispatch_paths_audio_and_portmap_after_consumed_tag() -> Result<()> {
    let (server, client, ticket) = pair().await?;
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let receiver = async {
        let conn = server.accept().await.context("closed")?.await?;
        auth::server(&conn, server.id(), b"AB23CD", &Default::default()).await?;
        let (send, mut recv) = conn.accept_bi().await?;
        let mut tag = [0u8; 4];
        recv.read_exact(&mut tag).await?;
        assert_eq!(&tag, b"AUD!");
        let format = audio::AudioFormat::default();
        let (mut ws, mut wr, _) = audio::server_accept_stream(send, recv, &format).await?;
        assert_eq!(audio::recv_frame(&mut wr).await?, Some((audio::KIND_PCM, b"\x00\x64pcm".to_vec())));
        audio::send_frame(&mut ws, audio::KIND_PCM, b"\x00\x64ret").await?;
        done_rx.await?;
        Ok::<(), anyhow::Error>(())
    };
    let sender = async {
        let conn = client.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client(&conn, client.id(), b"AB23CD").await?;
        let (mut ws, mut wr, _) = audio::client_open(&conn, &audio::AudioFormat::default()).await?;
        audio::send_frame(&mut ws, audio::KIND_PCM, b"\x00\x64pcm").await?;
        assert_eq!(audio::recv_frame(&mut wr).await?, Some((audio::KIND_PCM, b"\x00\x64ret".to_vec())));
        let _ = done_tx.send(());
        Ok::<(), anyhow::Error>(())
    };
    let (a, b) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(receiver, sender) }).await?;
    a?; b?;
    client.close().await; server.close().await;
    Ok(())
}

#[test]
fn display_selection_helpers() -> Result<()> {
    assert_eq!(windows_display::parse_selection("1:2")?, (1, 2));
    assert_eq!(windows_display::enumerate()?.len() >= 1, cfg!(windows));
    Ok(())
}

#[tokio::test]
async fn clipboard_rejects_wrong_code() -> Result<()> {
    let (server, client, ticket) = pair().await?;
    let receiver = async {
        let conn = server.accept().await.context("closed")?.await?;
        Ok::<bool, anyhow::Error>(auth::server(&conn, server.id(), b"AB23CD", &Default::default()).await.is_err())
    };
    let sender = async {
        let conn = client.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        Ok::<bool, anyhow::Error>(auth::client(&conn, client.id(), b"WRONG1").await.is_err())
    };
    let (a, b) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(receiver, sender) }).await?;
    assert!(a? && b?);
    client.close().await; server.close().await;
    Ok(())
}
