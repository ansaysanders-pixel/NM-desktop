//! Cross-platform headless agent for Windows, macOS and Linux.
//! Shares the exact same SPAKE2 authentication, E2EE QUIC transport and
//! capability streams as the desktop session, without screen capture.
//! Provides: file transfer, clipboard, PTY terminal, port forwarding,
//! SOCKS5 proxy, WoL/power control and security audit logging.

use anyhow::{bail, Context, Result};
use iroh::{endpoint::presets, Endpoint, EndpointAddr, RelayMode, TransportAddr};
use iroh_tickets::{endpoint::EndpointTicket, Ticket};
use nm_core_net_probe::{audio, auth, audit, clipboard, file_transfer::{self, ConflictPolicy}, identity, portmap, rate_limit::Limiter, sysctl, terminal, totp};
use std::{io::{self, IsTerminal}, path::PathBuf, sync::Arc, time::Duration};
use zeroize::Zeroizing;

const ALPN: &[u8] = b"nm-desktop/session-diagnostic/1";

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() >= 2 && args[1] == "discover" {
        let peers = nm_core_net_probe::discovery::scan(Duration::from_millis(1500)).await?;
        for peer in peers {
            println!("Discovered: {}|{}|{}|{}", peer.address, peer.number, peer.name, peer.node);
        }
        return Ok(());
    }
    if args.len() >= 2 && args[1] == "mcp" {
        return nm_core_net_probe::mcp::Gateway::from_env().serve_stdio();
    }
    if args.len() >= 3 && args[1] == "apk" {
        let info = nm_core_net_probe::apk::inspect(std::path::Path::new(&args[2]))?;
        println!("APK: size={} entries={} manifest={} dex={} signatures={} installable={} sha256={}",
            info.size, info.entries, info.has_manifest, info.has_dex, info.signature_files, info.is_installable(), info.sha256);
        return Ok(());
    }
    if args.len() < 3 { bail!("usage: agent listen|totp <identity-file> | agent ping|send|send-batch|clip|term|forward|proxy|sys <identity-file> <ticket> ..."); }
    let identity_path = PathBuf::from(&args[2]);
    if args[1] == "totp" {
        let secret_hex = totp::generate_secret();
        let bytes = totp::parse_secret(&secret_hex)?;
        println!("TOTP secret: {secret_hex}\nCurrent code: {}", totp::current_code(&bytes)?);
        return Ok(());
    }
    let code = if io::stdin().is_terminal() {
        Zeroizing::new(rpassword::prompt_password("Temporary access code (6-32 characters): ")?)
    } else {
        let mut input = Zeroizing::new(String::new());
        io::stdin().read_line(&mut input)?;
        while input.ends_with(['\r', '\n']) { input.pop(); }
        input
    };
    let (mode, long) = args[1].strip_suffix("-long").map(|m| (m, true)).unwrap_or((&args[1], false));
    let min = if long { 8 } else { 6 };
    if !(min..=32).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_alphanumeric()) { bail!("invalid access code"); }
    let secret = identity::load_or_create(&identity_path)?;
    let audit_dir = identity_path.parent().unwrap_or_else(|| std::path::Path::new(".")).to_path_buf();
    match mode {
        "listen" if (args.len() == 3 || args.len() == 4) && !long => {
            let folder = args.get(3).map(PathBuf::from);
            serve(secret, code, folder, identity::load_long(&identity_path)?, audit_dir).await
        }
        "host" if args.len() == 4 && !long => {
            serve(secret, code, Some(PathBuf::from(&args[3])), identity::load_long(&identity_path)?, audit_dir).await
        }
        "ping" if args.len() == 4 => {
            let (conn, _endpoint) = connect(&secret, &args[3], code.as_bytes(), long).await?;
            let (mut send, mut recv) = conn.open_bi().await?;
            send.write_all(b"PING").await?;
            let mut reply = [0u8; 4];
            recv.read_exact(&mut reply).await?;
            anyhow::ensure!(&reply == b"PONG", "invalid reply");
            println!("Authenticated ping OK");
            conn.close(0u32.into(), b"done");
            Ok(())
        }
        "send" if args.len() == 5 => {
            let (conn, _endpoint) = connect(&secret, &args[3], code.as_bytes(), long).await?;
            let (send, recv) = conn.open_bi().await?;
            let size = file_transfer::send(send, recv, std::path::Path::new(&args[4])).await?;
            println!("Sent file: {size} bytes");
            conn.close(0u32.into(), b"done");
            Ok(())
        }
        "send-batch" if args.len() >= 5 => {
            let (conn, _endpoint) = connect(&secret, &args[3], code.as_bytes(), long).await?;
            let (mut send, recv) = conn.open_bi().await?;
            send.write_all(b"FIL2").await?;
            let paths: Vec<PathBuf> = args[4..].iter().map(PathBuf::from).collect();
            let size = file_transfer::send_batch(send, recv, &paths, None::<fn(u64, u64)>).await?;
            println!("Sent batch: {size} bytes");
            conn.close(0u32.into(), b"done");
            Ok(())
        }
        "term" if args.len() == 4 => {
            let (conn, _endpoint) = connect(&secret, &args[3], code.as_bytes(), long).await?;
            let (mut send, mut recv, shell) = terminal::client_open(&conn, 120, 30).await?;
            println!("Remote terminal ready ({shell})");
            let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
            std::thread::spawn(move || {
                use std::io::Read;
                let mut buf = [0u8; 4096];
                let mut input = io::stdin();
                while let Ok(n) = input.read(&mut buf) {
                    if n == 0 || tx.blocking_send(buf[..n].to_vec()).is_err() { break; }
                }
            });
            loop {
                tokio::select! {
                    Some(bytes) = rx.recv() => {
                        if terminal::send_packet(&mut send, terminal::KIND_DATA, &bytes).await.is_err() { break; }
                    }
                    incoming = terminal::recv_packet(&mut recv) => {
                        match incoming {
                            Ok(Some((terminal::KIND_DATA, data))) => {
                                use tokio::io::AsyncWriteExt;
                                let mut out = tokio::io::stdout();
                                if out.write_all(&data).await.is_err() { break; }
                                let _ = out.flush().await;
                            }
                            Ok(Some((terminal::KIND_EXIT, _))) | Ok(None) => break,
                            Ok(Some(_)) => {},
                            Err(_) => break,
                        }
                    }
                }
            }
            conn.close(0u32.into(), b"done");
            Ok(())
        }
        "clip" if args.len() == 4 => {
            let (conn, _endpoint) = connect(&secret, &args[3], code.as_bytes(), long).await?;
            let (mut send, recv) = conn.open_bi().await?;
            send.write_all(b"CLIP").await?;
            println!("Clipboard synchronization active.");
            clipboard::sync_text_loop(send, recv, Duration::from_millis(400)).await
        }
        "forward" if args.len() == 6 => {
            let port = args[5].parse::<u16>()?;
            forward(&secret, &args[3], code.as_bytes(), long, &args[4], port).await
        }
        "proxy" if args.len() == 5 => {
            let port = args[4].parse::<u16>()?;
            proxy(&secret, &args[3], code.as_bytes(), long, port).await
        }
        "sys" if args.len() >= 5 => {
            sys_command(&secret, &args[3], code.as_bytes(), long, &args[4], args.get(5).map(|s| s.as_str())).await
        }
        _ => bail!("unsupported agent command"),
    }
}

async fn forward(secret: &iroh::SecretKey, raw: &str, code: &[u8], long: bool, remote_host: &str, remote_port: u16) -> Result<()> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(secret)?.bind().await?;
    let conn = Arc::new(tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??);
    tokio::time::timeout(Duration::from_secs(30), auth::client_for(&conn, endpoint.id(), code, long)).await??;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    println!("Local forward ready: {} -> {remote_host}:{remote_port}", listener.local_addr()?);
    loop {
        let (mut local, _) = listener.accept().await?;
        let conn = conn.clone();
        let host = remote_host.to_string();
        tokio::spawn(async move {
            if let Ok((mut send, mut recv)) = portmap::open_direct(&conn, &host, remote_port).await {
                let mut duplex = PortmapDuplex { send: &mut send, recv: &mut recv };
                let _ = tokio::io::copy_bidirectional(&mut local, &mut duplex).await;
            }
        });
    }
}

async fn proxy(secret: &iroh::SecretKey, raw: &str, code: &[u8], long: bool, port: u16) -> Result<()> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(secret)?.bind().await?;
    let conn = Arc::new(tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??);
    tokio::time::timeout(Duration::from_secs(30), auth::client_for(&conn, endpoint.id(), code, long)).await??;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    println!("Encrypted SOCKS5 proxy listening on 127.0.0.1:{port}");
    loop {
        let (mut local, _) = listener.accept().await?;
        let conn = conn.clone();
        tokio::spawn(async move {
            if let Ok((mut send, mut recv)) = portmap::open_socks5(&conn).await {
                let mut duplex = PortmapDuplex { send: &mut send, recv: &mut recv };
                let _ = tokio::io::copy_bidirectional(&mut local, &mut duplex).await;
            }
        });
    }
}

struct PortmapDuplex<'a> {
    send: &'a mut iroh::endpoint::SendStream,
    recv: &'a mut iroh::endpoint::RecvStream,
}
impl tokio::io::AsyncRead for PortmapDuplex<'_> {
    fn poll_read(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>, buf: &mut tokio::io::ReadBuf<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.recv).poll_read(cx, buf)
    }
}
impl tokio::io::AsyncWrite for PortmapDuplex<'_> {
    fn poll_write(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>, buf: &[u8]) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut *self.send).poll_write(cx, buf)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::Other, err))
    }
    fn poll_flush(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.send).poll_flush(cx)
    }
    fn poll_shutdown(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.send).poll_shutdown(cx)
    }
}

async fn sys_command(secret: &iroh::SecretKey, raw: &str, code: &[u8], long: bool, action: &str, value: Option<&str>) -> Result<()> {
    let action_byte = match action {
        "lock" => sysctl::ACTION_LOCK,
        "shutdown" => sysctl::ACTION_SHUTDOWN,
        "reboot" => sysctl::ACTION_REBOOT,
        "sleep" => sysctl::ACTION_SLEEP,
        "wol" => sysctl::ACTION_WOL,
        _ => bail!("usage: sys lock|shutdown|reboot|sleep|wol [mac]"),
    };
    let payload = if action_byte == sysctl::ACTION_WOL {
        sysctl::parse_mac(value.context("WoL requires a MAC address")?).map(|m| m.to_vec())?
    } else { Vec::new() };
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(secret)?.bind().await?;
    let conn = tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??;
    auth::client_for(&conn, endpoint.id(), code, long).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    let mut request = b"SYS!".to_vec();
    request.push(action_byte);
    request.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    request.extend_from_slice(&payload);
    send.write_all(&request).await?;
    println!("System command sent: {action}");
    let _ = tokio::time::timeout(Duration::from_secs(5), recv.read_to_end(64)).await;
    endpoint.close().await;
    Ok(())
}

/// LAN-only mode (NMDESK_LOCAL=1): disable relays and address lookup so
/// peers connect directly on the local network (or loopback for testing).
fn endpoint_builder(secret: &iroh::SecretKey) -> Result<iroh::endpoint::Builder> {
    let mut builder = Endpoint::builder(presets::N0).secret_key(secret.clone());
    if std::env::var("NMDESK_LOCAL").as_deref() == Ok("1") {
        builder = builder.relay_mode(RelayMode::Disabled)
            .clear_ip_transports().bind_addr("127.0.0.1:0")?;
    }
    Ok(builder)
}

async fn connect(secret: &iroh::SecretKey, raw: &str, code: &[u8], long: bool) -> Result<(iroh::endpoint::Connection, iroh::Endpoint)> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(secret)?.bind().await?;
    let conn = tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??;
    auth::client_for(&conn, endpoint.id(), code, long).await?;
    Ok((conn, endpoint))
}

async fn serve(secret: iroh::SecretKey, code: Zeroizing<String>, receive_folder: Option<PathBuf>, long: Option<auth::LongCredential>, audit_dir: PathBuf) -> Result<()> {
    let receive_folder = match receive_folder {
        Some(folder) => {
            let folder = tokio::fs::canonicalize(folder).await?;
            anyhow::ensure!(tokio::fs::metadata(&folder).await?.is_dir(), "receive directory unavailable");
            Some(Arc::new(folder))
        }
        None => None,
    };
    let endpoint = endpoint_builder(&secret)?.alpns(vec![ALPN.to_vec()]).bind().await?;
    let ticket = if std::env::var("NMDESK_LOCAL").as_deref() == Ok("1") {
        let socket = *endpoint.bound_sockets().first().context("missing local socket")?;
        EndpointTicket::new(EndpointAddr::from_parts(endpoint.id(), [TransportAddr::Ip(socket)]))
    } else {
        EndpointTicket::new(endpoint.addr())
    };
    println!("Node: {}\nTicket: {}", endpoint.id(), ticket.encode_string());
    let limiter = Limiter::default();
    let slots = Arc::new(tokio::sync::Semaphore::new(16));
    let code = Arc::new(code);
    let long = long.map(Arc::new);
    while let Some(incoming) = endpoint.accept().await {
        let Ok(permit) = slots.clone().try_acquire_owned() else { continue };
        let local = endpoint.id();
        let limiter = limiter.clone();
        let code = code.clone();
        let long = long.clone();
        let folder = receive_folder.clone();
        let audit_dir = audit_dir.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let result = tokio::time::timeout(Duration::from_secs(90), async {
                let conn = incoming.await?;
                auth::server_with_long(&conn, local, code.as_bytes(), long.as_deref(), &limiter).await?;
                if std::env::var("NMDESK_MANUAL_CONFIRM").as_deref() == Ok("1") {
                    let peer_hex = conn.remote_id().to_string();
                    let trusted = std::env::var("NMDESK_TRUST_PAIRED").as_deref() == Ok("1")
                        && nm_core_net_probe::consent::is_trusted(&audit_dir, &peer_hex);
                    if !trusted {
                        eprintln!("Pending confirmation from {peer_hex}");
                        let allowed = nm_core_net_probe::consent::request(
                            &audit_dir, &peer_hex, nm_core_net_probe::consent::CONSENT_TIMEOUT).await?;
                        let _ = audit::append(&audit_dir, if allowed { "consent_granted" } else { "consent_denied" }, &peer_hex);
                        if !allowed {
                            conn.close(2u32.into(), b"consent denied");
                            anyhow::bail!("consent denied by host operator");
                        }
                    }
                }
                let (send, mut recv) = conn.accept_bi().await?;
                let mut input = [0u8; 4];
                recv.read_exact(&mut input).await?;
                Ok::<_, anyhow::Error>((conn, send, recv, input))
            }).await;
            match result {
                Ok(Ok((conn, mut send, mut recv, tag))) => {
                    let peer = conn.remote_id().to_string();
                    let _ = audit::append(&audit_dir, "auth_ok", &peer);
                    match &tag {
                        b"PING" => {
                            let _ = send.write_all(b"PONG").await;
                            let _ = send.finish();
                            let _ = tokio::time::timeout(Duration::from_secs(5), conn.closed()).await;
                        }
                        b"FILE" => {
                            if let Some(folder) = folder {
                                if let Ok((name, size)) = file_transfer::receive_named(recv, send, &folder).await {
                                    println!("Received file: {name} ({size} bytes)");
                                    let _ = audit::append(&audit_dir, "file_recv", &name);
                                }
                            }
                        }
                        b"FIL2" => {
                            if let Some(folder) = folder {
                                if let Ok(names) = file_transfer::receive_batch(recv, send, &folder, ConflictPolicy::Rename, None::<fn(u64, u64)>).await {
                                    for name in names { println!("Received file: {name}"); }
                                    let _ = audit::append(&audit_dir, "batch_recv", "");
                                }
                            }
                        }
                        b"CLIP" => {
                            let _ = audit::append(&audit_dir, "clipboard_open", &peer);
                            let _ = clipboard::sync_text_loop(send, recv, Duration::from_millis(400)).await;
                        }
                        b"TTY!" => {
                            #[cfg(windows)] let shell = "cmd.exe";
                            #[cfg(not(windows))] let shell = "/bin/sh";
                            let _ = audit::append(&audit_dir, "terminal_open", &peer);
                            if let Ok((s, r, cols, rows)) = terminal::serve_accepted(send, recv, shell).await {
                                let _ = terminal::serve_shell(s, r, cols, rows).await;
                            }
                        }
                        b"PMAP" => { let _ = portmap::serve_stream(send, recv).await; }
                        b"AUD!" => {
                            let format = audio::AudioFormat::default();
                            let use_device = std::env::var("NMDESK_AUDIO").as_deref() != Ok("0");
                            if let Ok((ws, wr, negotiated)) = audio::server_accept_stream(send, recv, &format).await {
                                let _ = audio::bridge(ws, wr, negotiated, use_device).await;
                            }
                        }
                        b"SYS!" => {
                            let mut head = [0u8; 3];
                            if recv.read_exact(&mut head).await.is_ok() {
                                let mut payload = vec![0u8; u16::from_be_bytes([head[1], head[2]]) as usize];
                                if payload.len() <= 256 && recv.read_exact(&mut payload).await.is_ok() {
                                    if let Ok(msg) = sysctl::execute(head[0], &payload) {
                                        let _ = audit::append(&audit_dir, "sysctl", msg);
                                    }
                                }
                            }
                            let _ = conn.close(0u32.into(), b"system action served");
                        }
                        _ => { let _ = conn.close(1u32.into(), b"invalid request"); }
                    }
                }
                _ => { let _ = audit::append(&audit_dir, "auth_fail", ""); }
            }
        });
    }
    Ok(())
}
