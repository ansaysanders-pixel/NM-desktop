//! Windows session process for authenticated desktop access.
use anyhow::{bail, Context, Result};
use iroh::{endpoint::presets, Endpoint, EndpointAddr, RelayMode, TransportAddr};
use iroh_tickets::{endpoint::EndpointTicket, Ticket};
#[cfg_attr(not(windows), allow(unused_imports))]
use nm_core_net_probe::{audio, auth, audit, clipboard, file_transfer::{self, ConflictPolicy}, identity, portmap, rate_limit::Limiter, sysctl, terminal, totp, view_protocol};
#[cfg(windows)]
use nm_core_net_probe::{keymap, view_protocol::DeviceInfo, windows_media::Source, windows_stream::DesktopStream};
#[cfg(not(windows))]
#[derive(Clone, Copy)]
#[allow(dead_code)]
enum Source { Screen, Motion(u32) }
#[cfg(windows)]
type MediaStream = std::sync::Arc<DesktopStream>;
#[cfg(not(windows))]
#[derive(Clone)]
struct MediaStream { width: u32, height: u32 }
#[cfg(not(windows))]
impl MediaStream {
    async fn serve(&self, _conn: iroh::endpoint::Connection, _recv: iroh::endpoint::RecvStream, _send: iroh::endpoint::SendStream) -> Result<()> {
        bail!("screen capture is provided by the NM Desktop app on this platform")
    }
}
#[cfg(windows)]
fn start_media(allow_input: bool, source: Source) -> Result<MediaStream> { DesktopStream::start(allow_input, source) }
#[cfg(not(windows))]
fn start_media(_allow_input: bool, _source: Source) -> Result<MediaStream> {
    bail!("screen capture is provided by the NM Desktop app on this platform")
}
use std::{io::{self, IsTerminal}, path::PathBuf, sync::Arc, time::{Duration, Instant}};
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use zeroize::Zeroizing;

const ALPN: &[u8] = b"nm-desktop/session-diagnostic/1";

#[cfg(feature = "bench-proxy")]
#[path = "session/bench_proxy.rs"]
mod bench_proxy;

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" { fn SetProcessDpiAwarenessContext(value: *mut std::ffi::c_void) -> i32; }

#[tokio::main]
async fn main() -> Result<()> {
    // Run input and DXGI coordinates in physical pixels across mixed-DPI monitors.
    #[cfg(windows)]
    unsafe { if SetProcessDpiAwarenessContext((-4isize) as *mut _) == 0 { SetProcessDpiAwarenessContext((-3isize) as *mut _); } }
    let args: Vec<_> = std::env::args().collect();
    if args.len() >= 2 && args[1] == "mcp" {
        return nm_core_net_probe::mcp::Gateway::from_env().serve_stdio();
    }
    if args.len() >= 3 && args[1] == "apk" {
        let info = nm_core_net_probe::apk::inspect(std::path::Path::new(&args[2]))?;
        println!("APK: size={} entries={} manifest={} dex={} signatures={} installable={} sha256={}",
            info.size, info.entries, info.has_manifest, info.has_dex, info.signature_files, info.is_installable(), info.sha256);
        return Ok(());
    }
    if args.len() >= 2 && args[1] == "discover" {
        let peers = nm_core_net_probe::discovery::scan(Duration::from_millis(1500)).await?;
        for peer in peers {
            println!("Discovered: {}|{}|{}|{}", peer.address, peer.number, peer.name, peer.node);
        }
        return Ok(());
    }
    if args.len() == 4 && args[1] == "probe" {
        return probe_peers(&args[2], &args[3]).await;
    }
    if args.len() < 3 { bail!("usage: session listen|host <identity-file> | session ping|view <identity-file> <endpoint-ticket>"); }
    if args[1] == "ticket-peer" && args.len() == 3 {
        anyhow::ensure!(args[2].len() <= 8192, "ticket too long");
        let ticket: EndpointTicket = args[2].parse().context("invalid endpoint ticket")?;
        println!("{}", ticket.endpoint_addr().id);
        return Ok(());
    }
    let identity_path = PathBuf::from(&args[2]);
    if args[1] == "clear-long" && args.len() == 3 { return identity::clear_long(&identity_path); }
    let code = if io::stdin().is_terminal() {
        Zeroizing::new(rpassword::prompt_password("Temporary access code (6-32 characters): ")?)
    } else {
        let mut input = Zeroizing::new(String::new());
        io::stdin().read_line(&mut input)?;
        while input.ends_with(['\r', '\n']) { input.pop(); }
        input
    };
    if args[1] == "set-long" && args.len() == 3 { return identity::store_long(&identity_path, code.as_bytes()); }
    let (mode, long) = args[1].strip_suffix("-long").map(|mode| (mode, true)).unwrap_or((&args[1], false));
    let min = if long { 8 } else { 6 };
    if !(min..=32).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_alphanumeric()) { bail!("invalid access code"); }
    let secret = identity::load_or_create(&identity_path)?;
    match mode {
        "listen" if args.len() == 3 && !long => listen(secret, code, None, false, None, identity::load_long(&identity_path)?, identity_path_parent(&identity_path)).await,
        "host" | "control" if args.len() == 3 || args.len() == 4 => {
            let folder = args.get(3).map(PathBuf::from);
            anyhow::ensure!(!long, "invalid host command");
            listen(secret, code, Some(Source::Screen), mode == "control", folder, identity::load_long(&identity_path)?, identity_path_parent(&identity_path)).await
        }
        "bench-host" if args.len() == 4 && !long => {
            let fps = args[3].parse::<u32>()?;
            anyhow::ensure!((30..=120).contains(&fps), "unsupported benchmark frame rate");
            listen(secret, code, Some(Source::Motion(fps)), false, None, identity::load_long(&identity_path)?, identity_path_parent(&identity_path)).await
        }
        "ping" if args.len() == 4 => {
            let result = ping(secret, code, &args[3], long).await;
            if result.as_ref().err().is_some_and(is_rejected) {
                println!("Remote authentication rejected.");
            }
            result
        }
        "view" if args.len() == 4 => view(secret, code, &args[3], long).await,
        #[cfg(windows)]
        "remote" | "watch" if args.len() == 4 => {
            let result = remote(secret, code, &args[3], mode == "watch", long).await;
            if result.as_ref().err().is_some_and(is_rejected) {
                println!("Remote authentication rejected.");
            }
            result
        }
        #[cfg(not(windows))]
        "remote" | "watch" if args.len() == 4 => {
            anyhow::bail!("interactive desktop viewing is provided by the NM Desktop app on this platform")
        }
        "send" if args.len() == 5 => {
            let result = send_file(secret, code, &args[3], &args[4], long).await;
            if result.as_ref().err().is_some_and(is_rejected) {
                println!("Remote authentication rejected.");
            }
            result
        }
        "send-batch" if args.len() >= 5 => {
            let result = send_batch(secret, code, &args[3], &args[4..], long).await;
            if result.as_ref().err().is_some_and(is_rejected) {
                println!("Remote authentication rejected.");
            }
            result
        }
        "clip" if args.len() == 4 => {
            let result = clip(secret, code, &args[3], long).await;
            if result.as_ref().err().is_some_and(is_rejected) {
                println!("Remote authentication rejected.");
            }
            result
        }
        "term" if args.len() == 4 => term(secret, code, &args[3], long).await,
        "forward" if args.len() == 6 => {
            let port = args[5].parse::<u16>()?;
            forward(secret, code, &args[3], &args[4], port, long).await
        }
        "proxy" if args.len() == 5 => {
            let port = args[4].parse::<u16>()?;
            proxy(secret, code, &args[3], port, long).await
        }
        "sys" if args.len() >= 5 => sys_command(secret, code, &args[3], &args[4], args.get(5).map(|s| s.as_str()), long).await,
        "totp" if args.len() == 3 => {
            let secret_hex = totp::generate_secret();
            let bytes = totp::parse_secret(&secret_hex)?;
            println!("TOTP secret: {secret_hex}\nCurrent code: {}", totp::current_code(&bytes)?);
            Ok(())
        }
        "sync-export" if args.len() == 5 => {
            let prefs = identity_path.with_file_name("preferences.txt");
            let data = std::fs::read(&prefs).unwrap_or_default();
            let vault = nm_core_net_probe::sync::SyncVault::from_passphrase(&args[3])?;
            let size = vault.export_file(std::path::Path::new(&args[4]), &data)?;
            println!("Exported encrypted configuration: {size} bytes");
            Ok(())
        }
        "sync-import" if args.len() == 5 => {
            let vault = nm_core_net_probe::sync::SyncVault::from_passphrase(&args[3])?;
            let remote = vault.import_file(std::path::Path::new(&args[4]))?;
            let prefs = identity_path.with_file_name("preferences.txt");
            let local = std::fs::read_to_string(&prefs).unwrap_or_default();
            let merged = nm_core_net_probe::sync::merge_snapshots(&local, std::str::from_utf8(&remote)?);
            std::fs::write(&prefs, merged)?;
            println!("Imported and merged encrypted configuration.");
            Ok(())
        }
        _ => bail!("invalid arguments"),
    }
}

fn is_rejected(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| cause.downcast_ref::<auth::Rejected>().is_some())
}

fn clipboard_enabled() -> bool {
    std::env::var("NMDESK_CLIPBOARD").as_deref() != Ok("0")
}

/// LAN-only mode (NMDESK_LOCAL=1): disable relays and address lookup so peers
/// connect directly on the local network (or loopback for testing).
fn endpoint_builder(secret: &iroh::SecretKey) -> Result<iroh::endpoint::Builder> {
    let mut builder = Endpoint::builder(presets::N0).secret_key(secret.clone());
    if std::env::var("NMDESK_LOCAL").as_deref() == Ok("1") {
        builder = builder.relay_mode(RelayMode::Disabled)
            .clear_ip_transports().bind_addr("127.0.0.1:0")?;
    }
    Ok(builder)
}

fn identity_path_parent(path: &std::path::Path) -> PathBuf {
    path.parent().unwrap_or_else(|| std::path::Path::new(".")).to_path_buf()
}

#[cfg(windows)]
struct RemoteSession {
    conn: iroh::endpoint::Connection,
    control: iroh::endpoint::SendStream,
    width: u32,
    height: u32,
    allow_input: bool,
    reliable: bool,
    caps: u8,
    device: DeviceInfo,
}

#[cfg(windows)]
async fn connect_remote(endpoint: &Endpoint, ticket: &EndpointTicket, code: &str, long: bool, timeout: Duration) -> Result<RemoteSession> {
    tokio::time::timeout(timeout, async {
    let conn = endpoint.connect(ticket.endpoint_addr().clone(), ALPN).await?;
    auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await?;
    let _ = tokio::time::timeout(Duration::from_millis(300), view_protocol::offer(&conn)).await;
    let (mut control, mut reply) = conn.open_bi().await?;
    control.write_all(b"VIEW").await?;
    let mut header = [0u8; 13];
    tokio::time::timeout(Duration::from_secs(10), reply.read_exact(&mut header)).await??;
    let reliable = &header[..4] == view_protocol::RELIABLE;
    anyhow::ensure!(reliable || &header[..4] == view_protocol::LEGACY, "peer is not sharing a supported screen");
    let width = u32::from_be_bytes(header[4..8].try_into()?);
    let height = u32::from_be_bytes(header[8..12].try_into()?);
    anyhow::ensure!((1..=4096).contains(&width) && (1..=4096).contains(&height) && u64::from(width) * u64::from(height) <= 3840 * 2160, "unsupported video size");
    let _caps = header[12];
    let allow_input = header[12] & 1 != 0;
    let device = if reliable { DeviceInfo::read(&mut reply).await? } else { DeviceInfo::default() };
    let caps = view_protocol::read_caps(&mut reply).await;
    let _ = control.set_priority(100);
    Ok(RemoteSession { conn, control, width, height, allow_input, reliable, caps, device })
    }).await.context("connection timed out")?
}

#[cfg(windows)]
async fn remote(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, view_only: bool, long: bool) -> Result<()> {
    use nm_core_net_probe::{video::{Frame, Reassembler, DATAGRAM_SIZE}, windows_viewer::{InputEvent, Viewer}};
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let builder = endpoint_builder(&secret)?;
    #[cfg(feature = "bench-proxy")]
    let builder = if ticket.endpoint_addr().addrs.contains(&TransportAddr::Custom(bench_proxy::address(true))) {
        let port = std::env::var("NMDESK_BENCH_PROXY_PORT")?.parse::<u16>()?;
        builder.relay_mode(RelayMode::Disabled).clear_address_lookup().clear_ip_transports()
            .add_custom_transport(Arc::new(bench_proxy::ProxyTransport::new(port, false).await?))
    } else { builder };
    let endpoint = builder.bind().await?;
    let mut session = connect_remote(&endpoint, &ticket, &code, long, Duration::from_secs(30)).await?;
    let RemoteSession { width, height, allow_input, .. } = session;
    let peer = session.conn.remote_id();
    let device = std::mem::take(&mut session.device);
    let caps = session.caps;
    let key_strategy = keymap::Strategy::from_env();
    if caps & view_protocol::CAP_MULTI_DISPLAY != 0 {
        if let Some((adapter, output)) = nm_core_net_probe::windows_display::selection_from_env() {
            if let Some(message) = view_protocol::display_message(adapter as u16, output as u16) {
                let _ = write_control(&mut session.control, &message).await;
            }
        }
    }
    if clipboard_enabled() && caps & view_protocol::CAP_CLIPBOARD != 0 {
        let clip_conn = session.conn.clone();
        tokio::spawn(async move {
            if let Ok((csend, crecv)) = clipboard::offer(&clip_conn).await {
                if let Err(err) = clipboard::sync_text_loop(csend, crecv, Duration::from_millis(400)).await {
                    eprintln!("Clipboard sync ended: {err:#}");
                }
            }
        });
    }
    if caps & view_protocol::CAP_AUDIO != 0 && std::env::var("NMDESK_AUDIO").as_deref() == Ok("1") {
        let audio_conn = session.conn.clone();
        tokio::spawn(async move {
            let format = audio::AudioFormat::default();
            if let Ok((ws, wr, negotiated)) = audio::client_open(&audio_conn, &format).await {
                if let Err(err) = audio::bridge(ws, wr, negotiated, true).await {
                    eprintln!("Audio session ended: {err:#}");
                }
            }
        });
    }
    let (tx, rx) = std::sync::mpsc::sync_channel::<(u64, Frame)>(4);
    let (status_tx, status_rx) = std::sync::mpsc::channel::<String>();
    let (input_tx, mut input_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(256);
    let (done_tx, mut done_rx) = tokio::sync::oneshot::channel::<Result<()>>();
    let connected = Arc::new(AtomicBool::new(true));
    let viewer_connected = connected.clone();
    let reset_decoder = Arc::new(AtomicBool::new(false));
    let viewer_reset = reset_decoder.clone();
    let generation = Arc::new(AtomicU64::new(0));
    let viewer_generation = generation.clone();
    let decoded = Arc::new(AtomicU64::new(0));
    let viewer_decoded = decoded.clone();
    let trace_fps = std::env::var_os("NMDESK_PERF_LOG").is_some();
    std::thread::Builder::new().name("nm-viewer".into()).spawn(move || {
        let result = (|| -> Result<()> {
            let mut viewer = Viewer::new(width, height, allow_input && !view_only)?;
            if device.number != 0 || !device.name.is_empty() {
                println!("Remote device: {}|{}", device.number, device.name);
            }
            if trace_fps { println!("Video format: {width}x{height}"); }
            let mut high_surrogate = None;
            let started = Instant::now();
            let mut last_report = started;
            let mut ready = false;
            let mut last_stats = started;
            let mut decoder_generation = 0;
            loop {
                if !viewer.pump()? { break; }
                for status in status_rx.try_iter() { viewer.set_path(&status)?; }
                while let Some(event) = viewer.next_event()? {
                    if !viewer_connected.load(Ordering::Acquire) { high_surrogate = None; continue; }
                    let (message, droppable) = match event {
                        InputEvent::Mouse(x, y, action) => {
                            let mut m = b"MABS".to_vec(); m.extend_from_slice(&x.to_be_bytes()); m.extend_from_slice(&y.to_be_bytes()); m.push(action);
                            (m, action == 0)
                        },
                        InputEvent::Wheel(x, y, delta) => {
                            // Older hosts reject unknown control tags and would drop
                            // the session, so only scroll when the host announced it.
                            if caps & view_protocol::CAP_WHEEL == 0 { continue; }
                            let Some(message) = view_protocol::wheel_message(x, y, delta) else { continue; };
                            (message, true)
                        },
                        InputEvent::Key(scan, extended, down) => {
                            let (scan, extended) = keymap::remap(scan, extended, key_strategy);
                            let mut m = b"KEYS".to_vec(); m.extend_from_slice(&scan.to_be_bytes()); m.push(u8::from(extended) | (u8::from(down) << 1));
                            (m, false)
                        },
                        InputEvent::TextUnit(unit) => {
                            if (0xd800..=0xdbff).contains(&unit) { high_surrogate = Some(unit); continue; }
                            let character = if (0xdc00..=0xdfff).contains(&unit) {
                                let Some(high) = high_surrogate.take() else { continue; };
                                char::decode_utf16([high, unit]).next().and_then(|value| value.ok())
                            } else { high_surrogate = None; char::from_u32(u32::from(unit)) };
                            let Some(character) = character else { continue; };
                            let mut bytes = [0; 4]; let text = character.encode_utf8(&mut bytes).as_bytes();
                            let mut m = b"TEXT".to_vec(); m.extend_from_slice(&(text.len() as u16).to_be_bytes()); m.extend_from_slice(text);
                            (m, false)
                        },
                    };
                    match input_tx.try_send(message) {
                        Ok(()) => {},
                        Err(tokio::sync::mpsc::error::TrySendError::Full(_)) if droppable => {},
                        Err(_) => bail!("input queue unavailable"),
                    }
                }
                match rx.recv_timeout(Duration::from_millis(10)) {
                    Ok((epoch, frame)) if epoch == viewer_generation.load(Ordering::Acquire) => {
                        if epoch != decoder_generation {
                            viewer.resync()?;
                            decoder_generation = epoch;
                        }
                        match viewer.submit(&frame.data, frame.pts_us, frame.keyframe) {
                            Ok(true) => {},
                            Ok(false) | Err(_) => {
                                viewer.resync()?;
                                viewer_reset.store(true, Ordering::Release);
                            }
                        }
                    },
                    Ok(_) => {},
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {},
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
                if last_stats.elapsed() >= Duration::from_millis(100) {
                    let stats = viewer.stats()?;
                    viewer_decoded.store(stats.decoded, Ordering::Release);
                    if !ready && stats.presented != 0 {
                        println!("Remote session ready: {peer}");
                        ready = true;
                    }
                    if trace_fps && last_report.elapsed() >= Duration::from_secs(1) {
                        println!("Viewer counters: ms={} decoded={} drawn={} d3d11={}",
                            started.elapsed().as_millis(), stats.decoded, stats.presented, stats.d3d11);
                        last_report = Instant::now();
                    }
                    last_stats = Instant::now();
                }
            }
            Ok(())
        })();
        let _ = done_tx.send(result);
    })?;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut failed_video_sessions = 0;
    'session: loop {
        let mut readers = tokio::task::JoinSet::new();
        let (frames_tx, mut frames_rx) = tokio::sync::mpsc::channel(4);
        if session.reliable {
            readers.spawn(view_protocol::receive_video(session.conn.clone(), frames_tx));
        }
        if trace_fps { println!("Video transport: {}", if session.reliable { "reliable" } else { "datagram" }); }
        let mut assembler = Reassembler::default();
        let mut needs_keyframe = true;
        let mut last_id = None;
        let mut last_request = Instant::now() - Duration::from_secs(1);
        let mut last_status = Instant::now();
        let mut received = 0u64;
        let mut dropped_by_viewer = 0u64;
        let mut last_decoded = decoded.load(Ordering::Acquire);
        let mut last_progress = Instant::now();
        let mut stalled = false;
        loop {
        let mut recovery = reset_decoder.swap(false, Ordering::AcqRel);
        let frame = tokio::select! {
            result = &mut done_rx => { result.context("viewer thread stopped")??; break 'session; },
            _ = session.conn.closed() => break,
            packet = session.conn.read_datagram(), if !session.reliable => {
                let Ok(packet) = packet else { break; };
                let result = assembler.push(&packet, DATAGRAM_SIZE, Instant::now())?;
                recovery |= result.request_keyframe;
                result.frame
            },
            incoming = frames_rx.recv(), if session.reliable => match incoming {
                Some(Some(frame)) => Some(frame),
                Some(None) => { recovery = true; last_id = None; None },
                None => break,
            },
            Some(input) = input_rx.recv() => {
                let input = Zeroizing::new(input);
                if !write_control(&mut session.control, &input).await { break; }
                None
            },
            _ = tick.tick() => None,
        };
        let progress = decoded.load(Ordering::Acquire);
        if progress != last_decoded {
            last_decoded = progress;
            last_progress = Instant::now();
            failed_video_sessions = 0;
            if stalled && trace_fps { println!("Video recovered after stalled delivery."); }
            stalled = false;
        }
        if last_progress.elapsed() >= Duration::from_secs(10) {
            if trace_fps { println!("Video watchdog reconnecting."); }
            break;
        }
        if !stalled && last_progress.elapsed() >= Duration::from_secs(2) {
            stalled = true;
            recovery = true;
            if trace_fps { println!("Video stalled; requesting fresh keyframe."); }
        }
        if let Some(ref frame) = frame {
            received += 1;
            recovery |= last_id.is_some_and(|last: u64| last.checked_add(1) != Some(frame.id));
            last_id = Some(frame.id);
        }
        if recovery && !needs_keyframe {
            generation.fetch_add(1, Ordering::AcqRel);
            needs_keyframe = true;
        }
        if let Some(frame) = frame {
            let id = frame.id;
            if !needs_keyframe || frame.keyframe {
                match tx.try_send((generation.load(Ordering::Acquire), frame)) {
                    Ok(()) => needs_keyframe = false,
                    Err(std::sync::mpsc::TrySendError::Full(_)) => {
                        dropped_by_viewer += 1;
                        if !needs_keyframe { generation.fetch_add(1, Ordering::AcqRel); }
                        needs_keyframe = true;
                    }
                    Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break 'session,
                }
            }
            if session.reliable {
                let mut reply = [0; 12];
                reply[..4].copy_from_slice(b"VACK");
                reply[4..].copy_from_slice(&id.to_be_bytes());
                if !write_control(&mut session.control, &reply).await { break; }
            }
        }
        if needs_keyframe && last_request.elapsed() >= Duration::from_millis(250) {
            if !write_control(&mut session.control, b"IDR!").await { break; }
            last_request = Instant::now();
        }
        if last_status.elapsed() >= Duration::from_secs(1) {
            let paths = session.conn.paths();
            let label = match paths.iter().find(|path| path.is_selected()) {
                Some(path) => format!("{} RTT {:.0} ms", if path.is_relay() { "Relay" } else if path.is_ip() { "P2P" } else { "Other" }, path.rtt().as_secs_f64() * 1000.0),
                None => "Selecting path".into(),
            };
            let rx_fps = received as f64 / last_status.elapsed().as_secs_f64();
            let video_status = if stalled { "Refreshing video | " } else { "" };
            let _ = status_tx.send(format!("{video_status}RX {rx_fps:.1} fps | {label}"));
            if trace_fps { println!("Network counters: rx={rx_fps:.1} viewer_drops={dropped_by_viewer} {label}"); }
            received = 0;
            dropped_by_viewer = 0;
            last_status = Instant::now();
        }
        }
        drop(readers);
        connected.store(false, Ordering::Release);
        if matches!(session.conn.close_reason(), Some(iroh::endpoint::ConnectionError::ApplicationClosed(close))
            if close.error_code.into_inner() == u64::from(view_protocol::VIEW_REPLACED))
        {
            break 'session;
        }
        session.conn.close(0u32.into(), b"reconnecting");
        generation.fetch_add(1, Ordering::AcqRel);
        failed_video_sessions += 1;
        anyhow::ensure!(failed_video_sessions <= 3, "video did not recover after reconnecting");
        let mut restored = None;
        for (attempt, delay) in [1, 2, 4].into_iter().enumerate() {
            let _ = status_tx.send(format!("Disconnected; reconnecting ({}/3)", attempt + 1));
            tokio::select! {
                result = &mut done_rx => { result.context("viewer thread stopped")??; break 'session; },
                _ = tokio::time::sleep(Duration::from_secs(delay)) => {},
            }
            let next = tokio::select! {
                result = &mut done_rx => { result.context("viewer thread stopped")??; break 'session; },
                result = connect_remote(&endpoint, &ticket, &code, long, Duration::from_secs(10)) => result,
            };
            if let Ok(next) = next {
                anyhow::ensure!((next.width, next.height, next.allow_input) == (width, height, allow_input), "remote display or control permission changed; reopen the session");
                restored = Some(next); break;
            }
        }
        session = restored.context("connection lost; reconnect attempts failed")?;
        while let Ok(mut input) = input_rx.try_recv() { use zeroize::Zeroize; input.zeroize(); }
        connected.store(true, Ordering::Release);
    }
    drop(tx);
    let _ = session.control.finish();
    endpoint.close().await;
    Ok(())
}

#[cfg(windows)]
async fn write_control(stream: &mut iroh::endpoint::SendStream, message: &[u8]) -> bool {
    matches!(tokio::time::timeout(view_protocol::CONTROL_TIMEOUT, stream.write_all(message)).await, Ok(Ok(())))
}

async fn view(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, long: bool) -> Result<()> {
    use nm_core_net_probe::video::{Reassembler, DATAGRAM_SIZE};
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let conn = tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??;
    auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await?;
    let (mut control, mut reply) = conn.open_bi().await?;
    control.write_all(b"VIEW").await?;
    let mut header = [0u8; 13];
    tokio::time::timeout(Duration::from_secs(10), reply.read_exact(&mut header)).await??;
    anyhow::ensure!(&header[..4] == b"NMV1", "peer is not sharing a supported screen");
    let width = u32::from_be_bytes(header[4..8].try_into()?);
    let height = u32::from_be_bytes(header[8..12].try_into()?);
    let mut assembler = Reassembler::default();
    let mut frames = 0u64;
    let mut keys = 0u64;
    let mut last_request = Instant::now() - Duration::from_secs(1);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        match tokio::time::timeout(Duration::from_millis(100), conn.read_datagram()).await {
            Ok(data) => {
                let result = assembler.push(&data?, DATAGRAM_SIZE, Instant::now())?;
                if result.request_keyframe && last_request.elapsed() >= Duration::from_millis(500) {
                    control.write_all(b"IDR!").await?; last_request = Instant::now();
                }
                if let Some(frame) = result.frame { frames += 1; if frame.keyframe { keys += 1; } }
            }
            Err(_) if keys == 0 && last_request.elapsed() >= Duration::from_millis(500) => {
                control.write_all(b"IDR!").await?; last_request = Instant::now();
            },
            Err(_) => {},
        }
    }
    control.finish()?;
    anyhow::ensure!(keys > 0, "no complete keyframe received");
    println!("Received {frames} complete H.264 frames, including {keys} keyframes, at {width}x{height} in five seconds.");
    endpoint.close().await;
    Ok(())
}

async fn listen(secret: iroh::SecretKey, code: Zeroizing<String>, source: Option<Source>, allow_input: bool, receive_folder: Option<PathBuf>, long: Option<auth::LongCredential>, audit_dir: PathBuf) -> Result<()> {
    let receive_folder = if let Some(folder) = receive_folder {
        let folder = tokio::fs::canonicalize(folder).await?;
        anyhow::ensure!(tokio::fs::metadata(&folder).await?.is_dir(), "receive directory unavailable");
        Some(Arc::new(folder))
    } else { None };
    let transfers = Arc::new(tokio::sync::Semaphore::new(1));
    let local_benchmark = matches!(source, Some(Source::Motion(_)));
    let proxy_port = if local_benchmark {
        std::env::var("NMDESK_BENCH_PROXY_PORT").ok().map(|value| value.parse::<u16>()).transpose()?
    } else { None };
    let stream: Option<MediaStream> = source.map(|source| start_media(allow_input, source)).transpose()?;
    let mut builder = endpoint_builder(&secret)?.alpns(vec![ALPN.to_vec()]);
    #[cfg(not(feature = "bench-proxy"))]
    anyhow::ensure!(proxy_port.is_none(), "rebuild with --features bench-proxy for the UDP loss test");
    #[cfg(feature = "bench-proxy")]
    let custom = if let Some(port) = proxy_port {
        let transport = bench_proxy::ProxyTransport::new(port, true).await?;
        println!("Benchmark socket: {}", transport.local_socket()?);
        builder = builder.relay_mode(RelayMode::Disabled).clear_address_lookup().clear_ip_transports()
            .add_custom_transport(Arc::new(transport));
        Some(TransportAddr::Custom(bench_proxy::address(true)))
    } else { None };
    if local_benchmark && proxy_port.is_none() {
        builder = builder.relay_mode(RelayMode::Disabled).clear_address_lookup().clear_ip_transports().bind_addr("127.0.0.1:0")?;
    }
    let local_only = std::env::var("NMDESK_LOCAL").as_deref() == Ok("1");
    let endpoint = builder.bind().await?;
    if !local_benchmark && !local_only && tokio::time::timeout(Duration::from_secs(10), endpoint.online()).await.is_err() {
        eprintln!("Relay is not yet online; this ticket may work only on reachable direct addresses.");
    }
    let addr = if local_benchmark || local_only {
        #[cfg(feature = "bench-proxy")]
        let transport = match custom {
            Some(transport) => transport,
            None => TransportAddr::Ip(*endpoint.bound_sockets().first().context("missing local benchmark socket")?),
        };
        #[cfg(not(feature = "bench-proxy"))]
        let transport = TransportAddr::Ip(*endpoint.bound_sockets().first().context("missing local benchmark socket")?);
        EndpointAddr::from_parts(endpoint.id(), [transport])
    } else { endpoint.addr() };
    let ticket = EndpointTicket::new(addr);
    if std::env::var("NMDESK_DISCOVERY").as_deref() != Ok("0") {
        let (_stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let node = endpoint.id().to_string();
        tokio::spawn(async move {
            let bind = std::net::SocketAddrV4::new(std::net::Ipv4Addr::UNSPECIFIED, nm_core_net_probe::discovery::DEFAULT_PORT);
            if let Err(err) = nm_core_net_probe::discovery::announce(bind, &node, stop_rx).await {
                eprintln!("LAN discovery responder unavailable: {err:#}");
            }
        });
    }
    println!("Node: {}\nTicket: {}", endpoint.id(), ticket.encode_string());
    if let Some(ref media) = stream { println!("Screen sharing enabled: {}x{} H.264; input control {}.", media.width, media.height, if allow_input { "enabled" } else { "disabled" }); }
    else { println!("Listening for authenticated diagnostic pings; no desktop access is enabled."); }
    let limiter = Limiter::default();
    let slots = Arc::new(tokio::sync::Semaphore::new(16));
    let code = Arc::new(code);
    let long = long.map(Arc::new);
    while let Some(incoming) = endpoint.accept().await {
        let permit = match slots.clone().try_acquire_owned() { Ok(p) => p, Err(_) => continue };
        let local = endpoint.id();
        let limiter = limiter.clone();
        let code = code.clone();
        let long = long.clone();
        let stream = stream.clone();
        let receive_folder = receive_folder.clone();
        let transfers = transfers.clone();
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
                            return Ok(None);
                        }
                    }
                }
                let (mut send, mut recv) = conn.accept_bi().await?;
                let mut input = [0; 4];
                recv.read_exact(&mut input).await?;
                if &input == b"PING" {
                    send.write_all(b"PONG").await?;
                    send.finish()?;
                    // Keep the connection alive briefly so the reply is not raced
                    // by a CONNECTION_CLOSE when the handler returns.
                    let _ = tokio::time::timeout(Duration::from_secs(5), conn.closed()).await;
                    Ok::<_, anyhow::Error>(None)
                } else if &input == b"VIEW" {
                    Ok(Some((conn, send, recv, 1u8)))
                } else if &input == b"FILE" {
                    Ok(Some((conn, send, recv, 2u8)))
                } else if &input == b"CLIP" {
                    Ok(Some((conn, send, recv, 3u8)))
                } else if &input == b"FIL2" {
                    Ok(Some((conn, send, recv, 4u8)))
                } else if &input == b"TTY!" {
                    Ok(Some((conn, send, recv, 5u8)))
                } else if &input == b"PMAP" {
                    Ok(Some((conn, send, recv, 6u8)))
                } else if &input == b"SYS!" {
                    Ok(Some((conn, send, recv, 7u8)))
                } else if &input == b"AUD!" {
                    Ok(Some((conn, send, recv, 8u8)))
                } else { bail!("invalid request") }
            }).await;
            match result {
                Ok(Ok(None)) => eprintln!("Authenticated diagnostic ping served."),
                Ok(Ok(Some((_conn, send, recv, 2)))) => {
                    if let (Some(folder), Ok(_transfer)) = (receive_folder, transfers.try_acquire_owned()) {
                        match file_transfer::receive_named(recv, send, &folder).await {
                            Ok((name, size)) => println!("Received file: {name} ({size} bytes)"),
                            Err(_) => eprintln!("File transfer interrupted."),
                        }
                    }
                }
                Ok(Ok(Some((conn, send, recv, 3)))) => {
                    if clipboard_enabled() && allow_input {
                        let _ = audit::append(&audit_dir, "clipboard_open", &conn.remote_id().to_string());
                        if let Err(err) = clipboard::sync_text_loop(send, recv, Duration::from_millis(400)).await {
                            eprintln!("Clipboard sync ended: {err:#}");
                        }
                    } else {
                        let _ = conn.close(3u32.into(), b"remote control not permitted");
                    }
                }
                Ok(Ok(Some((_conn, send, recv, 4)))) => {
                    if let (Some(folder), Ok(_transfer)) = (receive_folder, transfers.try_acquire_owned()) {
                        match file_transfer::receive_batch(recv, send, &folder, ConflictPolicy::Rename, None::<fn(u64, u64)>).await {
                            Ok(names) => for name in names { println!("Received file: {name}"); },
                            Err(_) => eprintln!("Batch transfer interrupted."),
                        }
                    }
                }
                Ok(Ok(Some((conn, send, recv, 5)))) => {
                    if !allow_input {
                        let _ = conn.close(3u32.into(), b"remote control not permitted");
                        return;
                    }
                    let _ = audit::append(&audit_dir, "terminal_open", &conn.remote_id().to_string());
                    #[cfg(windows)]
                    let shell = "cmd.exe";
                    #[cfg(not(windows))]
                    let shell = "/bin/sh";
                    match terminal::serve_accepted(send, recv, shell).await {
                        Ok((send, recv, cols, rows)) => {
                            if let Err(err) = terminal::serve_shell(send, recv, cols, rows).await {
                                eprintln!("Terminal session ended: {err:#}");
                            }
                        }
                        Err(err) => eprintln!("Terminal handshake failed: {err:#}"),
                    }
                    let _ = audit::append(&audit_dir, "terminal_close", "");
                }
                Ok(Ok(Some((conn, _send, mut recv, 7)))) => {
                    if !allow_input {
                        let _ = conn.close(3u32.into(), b"remote control not permitted");
                        return;
                    }
                    let mut head = [0u8; 3];
                    if tokio::time::timeout(Duration::from_secs(10), recv.read_exact(&mut head)).await.is_ok() {
                        let length = u16::from_be_bytes([head[1], head[2]]) as usize;
                        if length <= 256 {
                            let mut payload = vec![0u8; length];
                            if tokio::time::timeout(Duration::from_secs(10), recv.read_exact(&mut payload)).await.is_ok() {
                                match sysctl::execute(head[0], &payload) {
                                    Ok(message) => {
                                        let _ = audit::append(&audit_dir, "sysctl", message);
                                        eprintln!("System action: {message}");
                                    }
                                    Err(err) => eprintln!("System action rejected: {err:#}"),
                                }
                            }
                        }
                    }
                    let _ = conn.close(0u32.into(), b"system action served");
                }
                Ok(Ok(Some((conn, send, recv, 6)))) => {
                    if !allow_input {
                        let _ = conn.close(3u32.into(), b"remote control not permitted");
                        return;
                    }
                    if let Err(err) = portmap::serve_stream(send, recv).await {
                        eprintln!("Port map ended: {err:#}");
                    }
                }
                Ok(Ok(Some((conn, send, recv, 8)))) => {
                    if !allow_input {
                        let _ = conn.close(3u32.into(), b"remote control not permitted");
                        return;
                    }
                    let _ = audit::append(&audit_dir, "audio_open", &conn.remote_id().to_string());
                    let use_device = std::env::var("NMDESK_AUDIO").as_deref() != Ok("0");
                    let format = audio::AudioFormat::default();
                    if let Ok((ws, wr, negotiated)) = audio::server_accept_stream(send, recv, &format).await {
                        if let Err(err) = audio::bridge(ws, wr, negotiated, use_device).await {
                            eprintln!("Audio session ended: {err:#}");
                        }
                    }
                }
                Ok(Ok(Some((conn, send, recv, 1)))) => {
                    if let Some(media) = stream {
                        eprintln!("Authenticated viewer connected.");
                        let sub_conn = conn.clone();
                        let clip_on = clipboard_enabled() && allow_input;
                        let audio_on = allow_input && std::env::var("NMDESK_AUDIO").as_deref() == Ok("1");
                        let sub_task = tokio::spawn(async move {
                            let mut clip_handle: Option<tokio::task::JoinHandle<()>> = None;
                            while let Ok((mut s, mut r)) = sub_conn.accept_bi().await {
                                let mut tag = [0u8; 4];
                                if r.read_exact(&mut tag).await.is_err() { continue; }
                                match &tag {
                                    b"CLIP" if clip_on => {
                                        if let Some(previous) = clip_handle.take() { previous.abort(); }
                                        clip_handle = Some(tokio::spawn(async move {
                                            if let Err(err) = clipboard::sync_text_loop(s, r, Duration::from_millis(400)).await {
                                                eprintln!("Clipboard sync ended: {err:#}");
                                            }
                                        }));
                                    }
                                    b"TTY!" if allow_input => {
                                        let shell = if cfg!(windows) { "cmd.exe" } else { "/bin/sh" };
                                        let audit_path = audit_dir.clone();
                                        let peer_id = sub_conn.remote_id().to_string();
                                        tokio::spawn(async move {
                                            let _ = audit::append(&audit_path, "terminal_open", &peer_id);
                                            if let Ok((ws, wr, cols, rows)) = terminal::serve_accepted(s, r, shell).await {
                                                let _ = terminal::serve_shell(ws, wr, cols, rows).await;
                                            }
                                            let _ = audit::append(&audit_path, "terminal_close", &peer_id);
                                        });
                                    }
                                    b"PMAP" if allow_input => {
                                        let audit_path = audit_dir.clone();
                                        let peer_id = sub_conn.remote_id().to_string();
                                        tokio::spawn(async move {
                                            let _ = audit::append(&audit_path, "portmap_open", &peer_id);
                                            let _ = portmap::serve_stream(s, r).await;
                                        });
                                    }
                                    b"AUD!" if audio_on => {
                                        tokio::spawn(async move {
                                            let format = audio::AudioFormat::default();
                                            if let Ok((ws, wr, negotiated)) = audio::server_accept_stream(s, r, &format).await {
                                                let _ = audio::bridge(ws, wr, negotiated, true).await;
                                            }
                                        });
                                    }
                                    _ => { let _ = s.finish(); }
                                }
                            }
                            if let Some(handle) = clip_handle { handle.abort(); }
                        });
                        let served = media.serve(conn.clone(), recv, send).await;
                        sub_task.abort();
                        if let Err(err) = served { eprintln!("Viewer ended: {err:#}"); }
                        else { eprintln!("Viewer disconnected."); }
                    } else { eprintln!("Screen sharing is disabled."); }
                    conn.close(0u32.into(), b"video session ended");
                }
                _ => eprintln!("Connection rejected or failed."),
            }
        });
    }
    Ok(())
}

async fn send_file(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, file: &str, long: bool) -> Result<()> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let (send, recv) = tokio::time::timeout(Duration::from_secs(30), async {
        let conn = endpoint.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await?;
        Ok::<_, anyhow::Error>(conn.open_bi().await?)
    }).await??;
    let size = file_transfer::send(send, recv, std::path::Path::new(file)).await?;
    println!("Sent file: {size} bytes");
    endpoint.close().await;
    Ok(())
}

async fn send_batch(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, files: &[String], long: bool) -> Result<()> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let (mut send, recv) = tokio::time::timeout(Duration::from_secs(30), async {
        let conn = endpoint.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await?;
        let (send, recv) = conn.open_bi().await?;
        Ok::<_, anyhow::Error>((send, recv))
    }).await??;
    send.write_all(b"FIL2").await?;
    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    let total = file_transfer::send_batch(send, recv, &paths, None::<fn(u64, u64)>).await?;
    println!("Sent batch: {} files, {total} bytes", paths.len());
    endpoint.close().await;
    Ok(())
}

async fn clip(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, long: bool) -> Result<()> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let (send, recv) = tokio::time::timeout(Duration::from_secs(30), async {
        let conn = endpoint.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await?;
        clipboard::offer(&conn).await
    }).await??;
    println!("Clipboard synchronization active.");
    clipboard::sync_text_loop(send, recv, Duration::from_millis(400)).await
}

async fn term(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, long: bool) -> Result<()> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let conn = tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??;
    auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await?;
    let (mut send, mut recv, shell) = terminal::client_open(&conn, 120, 30).await?;
    println!("Remote terminal ready ({shell}). Ctrl+D or closing stdin exits.");
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
    std::thread::spawn(move || {
        use std::io::Read;
        let mut buffer = [0u8; 4096];
        let mut input = std::io::stdin();
        while let Ok(count) = input.read(&mut buffer) {
            if count == 0 { break; }
            if tx.blocking_send(buffer[..count].to_vec()).is_err() { break; }
        }
    });
    let result = loop {
        tokio::select! {
            Some(bytes) = rx.recv() => {
                if terminal::send_packet(&mut send, terminal::KIND_DATA, &bytes).await.is_err() { break Ok(()); }
            }
            incoming = terminal::recv_packet(&mut recv) => {
                match incoming {
                    Ok(Some((terminal::KIND_DATA, data))) => {
                        use tokio::io::AsyncWriteExt;
                        let mut out = tokio::io::stdout();
                        if out.write_all(&data).await.is_err() { break Ok(()); }
                        let _ = out.flush().await;
                    }
                    Ok(Some((terminal::KIND_EXIT, _))) => break Ok(()),
                    Ok(Some(_)) => {},
                    Ok(None) => break Ok(()),
                    Err(err) => break Err(err),
                }
            }
        }
    };
    endpoint.close().await;
    result
}

async fn forward(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, remote_host: &str, remote_port: u16, long: bool) -> Result<()> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let conn = Arc::new(tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??);
    tokio::time::timeout(Duration::from_secs(30), auth::client_for(&conn, endpoint.id(), code.as_bytes(), long)).await??;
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

async fn proxy(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, port: u16, long: bool) -> Result<()> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let conn = Arc::new(tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??);
    tokio::time::timeout(Duration::from_secs(30), auth::client_for(&conn, endpoint.id(), code.as_bytes(), long)).await??;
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

async fn sys_command(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, action: &str, value: Option<&str>, long: bool) -> Result<()> {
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
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let conn = tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??;
    auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await?;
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

/// Lightweight presence probe for recently connected partners.
/// Performs only the QUIC/ALPN handshake (no SPAKE2 authentication and no
/// control privileges), so it works even when no long-term code is remembered.
async fn probe_peers(identity_file: &str, list_file: &str) -> Result<()> {
    let text = std::fs::read_to_string(list_file).context("read probe list")?;
    let tickets: Vec<String> = text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && line.len() <= 8192)
        .map(str::to_owned)
        .collect();
    anyhow::ensure!(tickets.len() <= 64, "too many probe targets");
    if tickets.is_empty() { return Ok(()); }
    let secret = identity::load_or_create(&PathBuf::from(identity_file))?;
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let mut tasks = Vec::with_capacity(tickets.len());
    for (index, raw) in tickets.into_iter().enumerate() {
        let endpoint = endpoint.clone();
        tasks.push(tokio::spawn(async move {
            let online = match raw.parse::<EndpointTicket>() {
                Ok(ticket) => tokio::time::timeout(Duration::from_secs(4),
                    endpoint.connect(ticket.endpoint_addr().clone(), ALPN))
                    .await.ok().and_then(|result| result.ok()).is_some(),
                Err(_) => false,
            };
            (index, online)
        }));
    }
    let mut results = Vec::with_capacity(tasks.len());
    for task in tasks {
        if let Ok(result) = task.await { results.push(result); }
    }
    results.sort_by_key(|item| item.0);
    for (index, online) in results {
        println!("PROBE|{}|{}", index, if online { "ONLINE" } else { "OFFLINE" });
    }
    endpoint.close().await;
    Ok(())
}

async fn ping(secret: iroh::SecretKey, code: Zeroizing<String>, raw: &str, long: bool) -> Result<()> {
    anyhow::ensure!(raw.len() <= 8192, "ticket too long");
    let ticket: EndpointTicket = raw.parse().context("invalid endpoint ticket")?;
    let endpoint = endpoint_builder(&secret)?.bind().await?;
    let start = Instant::now();
    let conn = tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??;
    let connected = start.elapsed();
    auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    let started = Instant::now();
    send.write_all(b"PING").await?;
    let mut reply = [0; 4];
    tokio::time::timeout(Duration::from_secs(10), recv.read_exact(&mut reply)).await??;
    anyhow::ensure!(&reply == b"PONG", "invalid diagnostic response");
    send.finish()?;
    println!("Authenticated. Connect time: {:.1} ms; application ping: {:.1} ms", connected.as_secs_f64() * 1000.0, started.elapsed().as_secs_f64() * 1000.0);
    endpoint.close().await;
    Ok(())
}
