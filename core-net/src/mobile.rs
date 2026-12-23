//! Platform-neutral endpoint state shared by the mobile bindings. The Android
//! JNI bridge (`android`) and the iOS C bridge (`ios`) only marshal arguments;
//! every protocol decision lives here so both platforms behave identically.
use anyhow::{anyhow, bail, ensure, Context, Result};
use iroh::{endpoint::presets, Endpoint, SecretKey};
use iroh_tickets::{endpoint::EndpointTicket, Ticket};
use std::{path::PathBuf, sync::{Arc, Mutex, OnceLock}, time::{Duration, Instant}};
use tokio::runtime::Runtime;
use zeroize::{Zeroize, Zeroizing};
use crate::{
    auth,
    capture_hub::Hub,
    file_transfer,
    rate_limit::Limiter,
    video::{Frame, Reassembler, DATAGRAM_SIZE},
    view_protocol::{self, DeviceInfo},
};

pub const ALPN: &[u8] = b"nm-desktop/session-diagnostic/1";
static STATE: Mutex<Option<State>> = Mutex::new(None);
static VIEWER: Mutex<Option<Viewer>> = Mutex::new(None);
static INPUT: Mutex<Option<InputTarget>> = Mutex::new(None);

struct State {
    runtime: Arc<Runtime>,
    endpoint: Endpoint,
    hub: Arc<Hub>,
    receive_folder: Arc<Mutex<Option<PathBuf>>>,
}

struct InputTarget {
    connection: iroh::endpoint::Connection,
    control: tokio::sync::mpsc::Sender<Vec<u8>>,
    allowed: bool,
    caps: u8,
}

struct ConnectedView {
    connection: iroh::endpoint::Connection,
    control_stream: iroh::endpoint::SendStream,
    width: u32,
    height: u32,
    allow_input: bool,
    reliable: bool,
    caps: u8,
    device: DeviceInfo,
}

struct Viewer {
    connection: iroh::endpoint::Connection,
    control: tokio::sync::mpsc::Sender<Vec<u8>>,
    allow_input: bool,
    reliable: bool,
    caps: u8,
    frames_rx: Option<tokio::sync::mpsc::Receiver<Option<Frame>>>,
    reader_task: Option<tokio::task::JoinHandle<()>>,
    assembler: Reassembler,
    waiting_for_keyframe: bool,
    last_id: Option<u64>,
    last_request: Instant,
    last_frame_at: Instant,
    stalled: bool,
    ticket: EndpointTicket,
    code: Zeroizing<String>,
    long_code: bool,
    width: u32,
    height: u32,
}

impl Drop for Viewer {
    fn drop(&mut self) {
        if let Some(handle) = self.reader_task.take() {
            handle.abort();
        }
    }
}

pub fn is_auth_rejected(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| cause.downcast_ref::<auth::Rejected>().is_some())
}

pub fn map_client_err(err: anyhow::Error) -> anyhow::Error {
    if is_auth_rejected(&err) {
        anyhow!("AUTH_REJECTED")
    } else {
        err
    }
}

/// Codes are ASCII letters or digits; long codes need at least eight.
fn valid_code(code: &str, min_len: usize) -> bool {
    (min_len..=32).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric())
}

async fn connect_view(endpoint: &Endpoint, ticket: &EndpointTicket, code: &str, long: bool, timeout: Duration) -> Result<ConnectedView> {
    tokio::time::timeout(timeout, async {
        let conn = endpoint.connect(ticket.endpoint_addr().clone(), ALPN).await?;
        auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await.map_err(map_client_err)?;
        let _ = tokio::time::timeout(Duration::from_millis(300), view_protocol::offer(&conn)).await;
        let (mut send, mut recv) = conn.open_bi().await?;
        send.write_all(b"VIEW").await?;
        let mut header = [0u8; 13];
        tokio::time::timeout(Duration::from_secs(10), recv.read_exact(&mut header)).await??;
        let reliable = &header[..4] == view_protocol::RELIABLE;
        ensure!(reliable || &header[..4] == view_protocol::LEGACY, "peer is not sharing a supported screen");
        let width = u32::from_be_bytes(header[4..8].try_into()?);
        let height = u32::from_be_bytes(header[8..12].try_into()?);
        ensure!((1..=4096).contains(&width) && (1..=4096).contains(&height) && u64::from(width) * u64::from(height) <= 3840 * 2160, "invalid video size");
        ensure!(header[12] <= 1, "invalid control capability");
        let allow_input = header[12] != 0;
        let device = if reliable { DeviceInfo::read(&mut recv).await? } else { DeviceInfo::default() };
        let caps = view_protocol::read_caps(&mut recv).await;
        Ok(ConnectedView {
            connection: conn,
            control_stream: send,
            width,
            height,
            allow_input,
            reliable,
            caps,
            device,
        })
    }).await.context("connection timed out")?
}

fn start_control_writer(runtime: &Runtime, mut stream: iroh::endpoint::SendStream, connection: &iroh::endpoint::Connection) -> tokio::sync::mpsc::Sender<Vec<u8>> {
    let _ = stream.set_priority(100);
    let (control, mut queue) = tokio::sync::mpsc::channel::<Vec<u8>>(256);
    let writer_connection = connection.clone();
    runtime.spawn(async move {
        while let Some(mut message) = queue.recv().await {
            let result = tokio::time::timeout(view_protocol::CONTROL_TIMEOUT, stream.write_all(&message)).await;
            message.zeroize();
            if !matches!(result, Ok(Ok(()))) {
                writer_connection.close(1u32.into(), b"control write failed");
                return;
            }
        }
        let _ = stream.finish();
    });
    control
}

fn start_reliable_reader(
    runtime: &Runtime,
    reliable: bool,
    connection: &iroh::endpoint::Connection,
) -> (Option<tokio::sync::mpsc::Receiver<Option<Frame>>>, Option<tokio::task::JoinHandle<()>>) {
    if !reliable {
        return (None, None);
    }
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    let conn = connection.clone();
    let handle = runtime.spawn(async move {
        view_protocol::receive_video(conn, tx).await;
    });
    (Some(rx), Some(handle))
}

fn network_handle() -> Result<(Arc<Runtime>, Endpoint)> {
    let guard = STATE.lock().map_err(|_| anyhow!("network state unavailable"))?;
    let state = guard.as_ref().context("start the network first")?;
    Ok((state.runtime.clone(), state.endpoint.clone()))
}

pub fn parse_ticket(raw: &str) -> Result<EndpointTicket> {
    ensure!(raw.len() <= 8192, "ticket too long");
    raw.parse().context("invalid ticket")
}

/// Device ID of the node a ticket points at, without connecting to it.
pub fn ticket_peer(raw: &str) -> Result<String> {
    Ok(parse_ticket(raw)?.endpoint_addr().id.to_string())
}

/// Checks which recently connected partners are currently online.
/// Uses only the QUIC/ALPN handshake on the existing endpoint (no authentication),
/// returning presence in the same order as `raw_tickets`.
static PROBE: OnceLock<(Arc<Runtime>, Endpoint)> = OnceLock::new();

/// Presence probing needs no app identity or credentials, so it can also run
/// while the host/viewer session is stopped. Reuses the live endpoint when one
/// exists, otherwise keeps one lightweight ephemeral endpoint for probes.
fn probe_handle() -> Result<(Arc<Runtime>, Endpoint)> {
    if let Ok(guard) = STATE.lock() {
        if let Some(state) = guard.as_ref() {
            return Ok((state.runtime.clone(), state.endpoint.clone()));
        }
    }
    if let Some(existing) = PROBE.get() {
        return Ok((existing.0.clone(), existing.1.clone()));
    }
    let runtime = Arc::new(tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build()?);
    let endpoint = runtime.block_on(async {
        Endpoint::builder(presets::N0).alpns(vec![ALPN.to_vec()]).bind().await
    })?;
    let _ = PROBE.set((runtime.clone(), endpoint.clone()));
    Ok((runtime, endpoint))
}

pub fn probe_tickets(raw_tickets: &[String]) -> Result<Vec<bool>> {
    ensure!(raw_tickets.len() <= 64, "too many probe targets");
    let (runtime, endpoint) = probe_handle()?;
    Ok(runtime.block_on(async move {
        let _ = tokio::time::timeout(Duration::from_secs(5), endpoint.online()).await;
        let mut tasks = Vec::with_capacity(raw_tickets.len());
        for (index, raw) in raw_tickets.iter().enumerate() {
            let endpoint = endpoint.clone();
            let raw = raw.clone();
            tasks.push(tokio::spawn(async move {
                let online = match parse_ticket(&raw) {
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
            if let Ok(item) = task.await { results.push(item); }
        }
        results.sort_by_key(|item| item.0);
        results.into_iter().map(|(_, online)| online).collect()
    }))
}

/// Argon2id credential for a long code: 16 salt bytes followed by 32 key bytes.
pub fn derive_long(code: &str) -> Result<Zeroizing<Vec<u8>>> {
    let random = Zeroizing::new(SecretKey::generate().to_bytes());
    let long = auth::LongCredential::derive(code.as_bytes(), random[..16].try_into()?)?;
    let mut bytes = Zeroizing::new(Vec::with_capacity(48));
    bytes.extend_from_slice(&long.salt);
    bytes.extend_from_slice(long.key.as_slice());
    Ok(bytes)
}

pub fn identity_from_bytes(key_bytes: &[u8]) -> Result<SecretKey> {
    ensure!(key_bytes.len() == 32, "invalid identity key");
    let mut raw = [0u8; 32]; raw.copy_from_slice(key_bytes);
    let secret = SecretKey::from_bytes(&raw); raw.zeroize();
    Ok(secret)
}

/// Empty bytes mean "no long code configured".
pub fn long_credential_from_bytes(long_bytes: &[u8]) -> Result<Option<Arc<auth::LongCredential>>> {
    match long_bytes.len() {
        0 => Ok(None),
        48 => {
            let mut key = Zeroizing::new([0; 32]);
            key.copy_from_slice(&long_bytes[16..]);
            Ok(Some(Arc::new(auth::LongCredential { salt: long_bytes[..16].try_into()?, key })))
        },
        _ => bail!("invalid long credential"),
    }
}

/// An absolute, existing directory. Blank input disables file reception.
pub fn resolve_receive_folder(raw_dir: &str) -> Result<Option<PathBuf>> {
    if raw_dir.trim().is_empty() {
        return Ok(None);
    }
    let folder = std::fs::canonicalize(raw_dir.trim())?;
    ensure!(std::fs::metadata(&folder)?.is_dir(), "receive directory unavailable");
    Ok(Some(folder))
}

/// Starts the endpoint and its accept loop. Returns the connection ticket.
pub fn start(
    secret: SecretKey,
    code: Zeroizing<String>,
    long: Option<Arc<auth::LongCredential>>,
    local_id: u64,
    local_name: String,
    initial_folder: Option<PathBuf>,
) -> Result<String> {
    let mut state = STATE.lock().map_err(|_| anyhow!("network state unavailable"))?;
    ensure!(state.is_none(), "network is already running");
    let runtime = Arc::new(tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build()?);
    let endpoint = runtime.block_on(async {
        Endpoint::builder(presets::N0).secret_key(secret).alpns(vec![ALPN.to_vec()]).bind().await
    })?;
    runtime.block_on(async { let _ = tokio::time::timeout(Duration::from_secs(8), endpoint.online()).await; });
    let ticket = EndpointTicket::new(endpoint.addr()).encode_string();
    let server = endpoint.clone();
    let hub = Hub::new();
    hub.set_device(local_id, &local_name);
    let receive_folder = Arc::new(Mutex::new(initial_folder));
    let server_folder = receive_folder.clone();
    let server_hub = hub.clone();
    let code = Arc::new(code);
    let transfers = Arc::new(tokio::sync::Semaphore::new(1));
    runtime.spawn(async move {
        let limiter = Limiter::default();
        let slots = Arc::new(tokio::sync::Semaphore::new(16));
        while let Some(incoming) = server.accept().await {
            let permit = match slots.clone().try_acquire_owned() { Ok(p) => p, Err(_) => continue };
            let limiter = limiter.clone();
            let code = code.clone();
            let long = long.clone();
            let local = server.id();
            let hub = server_hub.clone();
            let receive_folder = server_folder.clone();
            let transfers = transfers.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let result = tokio::time::timeout(Duration::from_secs(30), async {
                    let conn = incoming.await?;
                    auth::server_with_long(&conn, local, code.as_bytes(), long.as_deref(), &limiter).await?;
                    let (mut send, mut recv) = conn.accept_bi().await?;
                    let mut request = [0; 4]; recv.read_exact(&mut request).await?;
                    if &request == b"PING" {
                        send.write_all(b"PONG").await?; send.finish()?; send.stopped().await?;
                        Ok::<_, anyhow::Error>(None)
                    } else if &request == b"VIEW" {
                        Ok(Some((conn, recv, send, false)))
                    } else if &request == b"FILE" {
                        Ok(Some((conn, recv, send, true)))
                    } else {
                        bail!("invalid request")
                    }
                }).await;
                match result {
                    Ok(Ok(Some((_conn, recv, send, true)))) => {
                        let target_folder = receive_folder.lock().ok().and_then(|g| g.clone());
                        if let (Some(folder), Ok(_transfer)) = (target_folder, transfers.try_acquire_owned()) {
                            match file_transfer::receive_named(recv, send, &folder).await {
                                Ok((name, size)) => hub.push_event(format!("file_received:{size}:{name}")),
                                Err(_) => hub.push_event("file_failed"),
                            }
                        }
                    }
                    Ok(Ok(Some((conn, recv, send, false)))) => {
                        let _ = hub.serve(conn.clone(), recv, send).await;
                        conn.close(0u32.into(), b"video session ended");
                    }
                    _ => {}
                }
            });
        }
    });
    *state = Some(State { runtime, endpoint, hub, receive_folder });
    Ok(ticket)
}

/// Swaps the receive folder of a running endpoint. Blank input disables reception.
pub fn set_receive_folder(raw_dir: &str) -> Result<bool> {
    let folder = resolve_receive_folder(raw_dir)?;
    let guard = STATE.lock().map_err(|_| anyhow!("network state unavailable"))?;
    if let Some(state) = guard.as_ref() {
        let mut target = state.receive_folder.lock().map_err(|_| anyhow!("receive folder unavailable"))?;
        *target = folder;
    }
    Ok(true)
}

pub fn capture_hub() -> Result<Arc<Hub>> {
    let state = STATE.lock().map_err(|_| anyhow!("network state unavailable"))?;
    Ok(state.as_ref().context("network stopped")?.hub.clone())
}

pub fn poll_host_event() -> Option<String> {
    capture_hub().ok()?.poll_event()
}

/// Round trip of an authenticated PING/PONG exchange.
pub fn ping(raw_ticket: &str, code: &str, long: bool) -> Result<String> {
    let ticket = parse_ticket(raw_ticket)?;
    ensure!(valid_code(code, 6), "access code must be 6-32 ASCII letters or digits");
    let code = Zeroizing::new(code.to_owned());
    let (runtime, endpoint) = network_handle()?;
    runtime.block_on(async {
        let connection = tokio::time::timeout(Duration::from_secs(30), endpoint.connect(ticket.endpoint_addr().clone(), ALPN)).await??;
        auth::client_for(&connection, endpoint.id(), code.as_bytes(), long).await.map_err(map_client_err)?;
        let (mut send, mut recv) = connection.open_bi().await?;
        let now = Instant::now(); send.write_all(b"PING").await?;
        let mut reply = [0; 4]; recv.read_exact(&mut reply).await?;
        ensure!(&reply == b"PONG", "invalid response"); send.finish()?;
        Ok(format!("{:.1} ms", now.elapsed().as_secs_f64() * 1000.0))
    })
}

/// Sends one already opened file. The core takes ownership of the descriptor
/// and closes it, whether the transfer succeeds or not.
pub fn send_file(raw_ticket: &str, code: &str, long: bool, std_file: std::fs::File, name: &str, size: u64) -> Result<String> {
    ensure!(size <= i64::MAX as u64, "invalid file size");
    file_transfer::validate_name(name)?;
    let ticket = parse_ticket(raw_ticket)?;
    ensure!(valid_code(code, if long { 8 } else { 6 }), "invalid access code");
    let code = Zeroizing::new(code.to_owned());
    let (runtime, endpoint) = network_handle()?;
    runtime.block_on(async move {
        let (conn, send, recv) = tokio::time::timeout(Duration::from_secs(30), async {
            let conn = endpoint.connect(ticket.endpoint_addr().clone(), ALPN).await?;
            auth::client_for(&conn, endpoint.id(), code.as_bytes(), long).await.map_err(map_client_err)?;
            let (send, recv) = conn.open_bi().await?;
            Ok::<_, anyhow::Error>((conn, send, recv))
        }).await??;
        let async_file = tokio::fs::File::from_std(std_file);
        let sent = file_transfer::send_stream(send, recv, async_file, name, size).await;
        conn.close(0u32.into(), b"transfer finished");
        let bytes = sent?;
        Ok(bytes.to_string())
    })
}

/// Stops the endpoint and closes any open viewer session.
pub fn stop() -> Result<String> {
    if let Ok(mut input) = INPUT.lock() { input.take(); }
    if let Ok(mut viewer) = VIEWER.lock() {
        if let Some(mut viewer) = viewer.take() {
            if let Some(task) = viewer.reader_task.take() { task.abort(); }
            viewer.connection.close(0u32.into(), b"stopped");
        }
    }
    if let Ok(mut input) = INPUT.lock() { input.take(); }
    let mut state = STATE.lock().map_err(|_| anyhow!("network state unavailable"))?;
    if let Some(state) = state.take() { state.hub.end(); state.runtime.block_on(state.endpoint.close()); }
    Ok("stopped".into())
}

/// Opens a view session. Returns `width:height:allowsInput:peer:number:name`.
pub fn open_view(raw_ticket: &str, code: &str, long: bool) -> Result<String> {
    let ticket = parse_ticket(raw_ticket)?;
    ensure!(valid_code(code, 6), "invalid access code");
    let code = Zeroizing::new(code.to_owned());
    let (runtime, endpoint) = network_handle()?;
    let mut viewer = VIEWER.lock().map_err(|_| anyhow!("viewer unavailable"))?;
    ensure!(viewer.is_none(), "a viewer is already open");
    let connected = runtime.block_on(connect_view(&endpoint, &ticket, &code, long, Duration::from_secs(30)))?;
    let peer = connected.connection.remote_id().to_string();
    let control = start_control_writer(&runtime, connected.control_stream, &connected.connection);
    let (frames_rx, reader_task) = start_reliable_reader(&runtime, connected.reliable, &connected.connection);
    *INPUT.lock().map_err(|_| anyhow!("input unavailable"))? = Some(InputTarget {
        connection: connected.connection.clone(),
        control: control.clone(),
        allowed: connected.allow_input,
        caps: connected.caps,
    });
    let width = connected.width;
    let height = connected.height;
    let allow_input = connected.allow_input;
    let device = connected.device;
    let now = Instant::now();
    *viewer = Some(Viewer {
        connection: connected.connection,
        control,
        allow_input,
        reliable: connected.reliable,
        caps: connected.caps,
        frames_rx,
        reader_task,
        assembler: Reassembler::default(),
        waiting_for_keyframe: true,
        last_id: None,
        last_request: now - Duration::from_secs(1),
        last_frame_at: now,
        stalled: false,
        ticket,
        code,
        long_code: long,
        width,
        height,
    });
    Ok(format!("{width}:{height}:{}:{peer}:{}:{}", u8::from(allow_input), device.number, device.name))
}

/// Re-establishes the view session after the connection dropped.
pub fn reconnect_view() -> Result<String> {
    let (runtime, endpoint) = {
        let guard = STATE.lock().map_err(|_| anyhow!("network state unavailable"))?;
        let state = guard.as_ref().context("network stopped")?;
        (state.runtime.clone(), state.endpoint.clone())
    };
    let mut guard = VIEWER.lock().map_err(|_| anyhow!("viewer unavailable"))?;
    let viewer = guard.as_mut().context("viewer closed")?;
    if let Ok(mut input) = INPUT.lock() { input.take(); }
    if let Some(task) = viewer.reader_task.take() { task.abort(); }
    viewer.frames_rx = None;
    viewer.connection.close(0u32.into(), b"reconnecting");
    let connected = runtime.block_on(connect_view(&endpoint, &viewer.ticket, &viewer.code, viewer.long_code, Duration::from_secs(10)))?;
    ensure!((connected.width, connected.height, connected.allow_input) == (viewer.width, viewer.height, viewer.allow_input), "remote display or control permission changed; reopen the session");
    viewer.control = start_control_writer(&runtime, connected.control_stream, &connected.connection);
    let (frames_rx, reader_task) = start_reliable_reader(&runtime, connected.reliable, &connected.connection);
    *INPUT.lock().map_err(|_| anyhow!("input unavailable"))? = Some(InputTarget {
        connection: connected.connection.clone(),
        control: viewer.control.clone(),
        allowed: connected.allow_input,
        caps: connected.caps,
    });
    viewer.connection = connected.connection;
    viewer.reliable = connected.reliable;
    viewer.caps = connected.caps;
    viewer.frames_rx = frames_rx;
    viewer.reader_task = reader_task;
    viewer.assembler = Reassembler::default();
    viewer.waiting_for_keyframe = true;
    viewer.last_id = None;
    let now = Instant::now();
    viewer.last_request = now - Duration::from_secs(1);
    viewer.last_frame_at = now;
    viewer.stalled = false;
    Ok("reconnected".into())
}

fn queue_vack(viewer: &Viewer, id: u64) {
    let mut reply = Vec::with_capacity(12);
    reply.extend_from_slice(b"VACK");
    reply.extend_from_slice(&id.to_be_bytes());
    let _ = viewer.control.try_send(reply);
}

/// Waits briefly for the next decodable frame: `pts_us (8, big endian) |
/// keyframe (1) | encoded bytes`. Err ends the session, Ok(None) means "nothing
/// decodable yet".
pub fn next_frame() -> Result<Option<Vec<u8>>> {
    let runtime = { let state = STATE.lock().map_err(|_| anyhow!("network state unavailable"))?; state.as_ref().context("network stopped")?.runtime.clone() };
    let mut viewer = VIEWER.lock().map_err(|_| anyhow!("viewer unavailable"))?;
    let viewer = viewer.as_mut().context("viewer closed")?;

    if viewer.connection.close_reason().is_some() { bail!("video session disconnected"); }
    // A healthy host keeps sending frames, so a long silence means the path or
    // the encoder is gone. A short silence only needs a fresh keyframe, which
    // keeps an idle or momentarily busy session alive.
    if viewer.last_frame_at.elapsed() >= Duration::from_secs(15) { bail!("video stream stalled"); }
    if !viewer.stalled && viewer.last_frame_at.elapsed() >= Duration::from_secs(2) {
        viewer.stalled = true;
        viewer.waiting_for_keyframe = true;
        queue_keyframe(viewer)?;
    }

    if viewer.reliable {
        let received = runtime.block_on(async {
            let Some(rx) = viewer.frames_rx.as_mut() else {
                return Err(anyhow!("reliable stream unavailable"));
            };
            match tokio::time::timeout(Duration::from_millis(8), rx.recv()).await {
                Ok(Some(item)) => Ok(Some(item)),
                Ok(None) => Err(anyhow!("reliable video stream closed")),
                Err(_) => Ok(None),
            }
        })?;
        match received {
            Some(Some(frame)) => {
                queue_vack(viewer, frame.id);
                if viewer.last_id.is_some_and(|last| last.checked_add(1) != Some(frame.id)) {
                    viewer.waiting_for_keyframe = true;
                }
                viewer.last_id = Some(frame.id);
                if viewer.waiting_for_keyframe && !frame.keyframe {
                    if viewer.last_request.elapsed() >= Duration::from_millis(250) {
                        queue_keyframe(viewer)?;
                    }
                    return Ok(None);
                }
                viewer.waiting_for_keyframe = false;
                viewer.last_frame_at = Instant::now();
                viewer.stalled = false;
                let mut output = Vec::with_capacity(9 + frame.data.len());
                output.extend_from_slice(&frame.pts_us.to_be_bytes());
                output.push(u8::from(frame.keyframe));
                output.extend_from_slice(&frame.data);
                return Ok(Some(output));
            }
            Some(None) => {
                viewer.waiting_for_keyframe = true;
                viewer.last_id = None;
                if viewer.last_request.elapsed() >= Duration::from_millis(250) {
                    queue_keyframe(viewer)?;
                }
                return Ok(None);
            }
            None => {
                if viewer.waiting_for_keyframe && viewer.last_request.elapsed() >= Duration::from_millis(250) {
                    queue_keyframe(viewer)?;
                }
                return Ok(None);
            }
        }
    }

    let result = runtime.block_on(async {
        tokio::time::timeout(Duration::from_millis(5), async {
            loop {
                let bytes = viewer.connection.read_datagram().await?;
                let result = viewer.assembler.push(&bytes, DATAGRAM_SIZE, Instant::now())?;
                if result.request_keyframe { viewer.waiting_for_keyframe = true; }
                if let Some(frame) = result.frame {
                    if viewer.last_id.is_some_and(|last| last.checked_add(1) != Some(frame.id)) { viewer.waiting_for_keyframe = true; }
                    viewer.last_id = Some(frame.id);
                    if viewer.waiting_for_keyframe && !frame.keyframe {
                        if viewer.last_request.elapsed() >= Duration::from_millis(500) {
                            queue_keyframe(viewer)?;
                        }
                        continue;
                    }
                    viewer.waiting_for_keyframe = false;
                    viewer.last_frame_at = Instant::now();
                    viewer.stalled = false;
                    let mut output = Vec::with_capacity(9 + frame.data.len());
                    output.extend_from_slice(&frame.pts_us.to_be_bytes());
                    output.push(u8::from(frame.keyframe));
                    output.extend_from_slice(&frame.data);
                    return Ok::<_, anyhow::Error>(output);
                }
                if viewer.waiting_for_keyframe && viewer.last_request.elapsed() >= Duration::from_millis(500) {
                    queue_keyframe(viewer)?;
                }
            }
        }).await
    });
    match result {
        Ok(data) => Ok(Some(data?)),
        Err(_) => {
            if viewer.waiting_for_keyframe && viewer.last_request.elapsed() >= Duration::from_millis(500) {
                queue_keyframe(viewer)?;
            }
            Ok(None)
        }
    }
}

pub fn close_view() -> Result<String> {
    if let Ok(mut input) = INPUT.lock() { input.take(); }
    let mut viewer = VIEWER.lock().map_err(|_| anyhow!("viewer unavailable"))?;
    if let Some(mut v) = viewer.take() {
        if let Some(task) = v.reader_task.take() { task.abort(); }
        v.connection.close(0u32.into(), b"viewer closed");
    }
    drop(viewer);
    if let Ok(mut input) = INPUT.lock() { input.take(); }
    Ok("closed".into())
}

pub fn request_keyframe() -> Result<String> {
    let mut guard = VIEWER.lock().map_err(|_| anyhow!("viewer unavailable"))?;
    let viewer = guard.as_mut().context("viewer closed")?;
    viewer.waiting_for_keyframe = true;
    let cooldown = if viewer.reliable { Duration::from_millis(250) } else { Duration::from_millis(500) };
    if viewer.last_request.elapsed() >= cooldown {
        queue_keyframe(viewer)?;
    }
    Ok("requested".into())
}

fn queue_keyframe(viewer: &mut Viewer) -> Result<()> {
    match viewer.control.try_send(b"IDR!".to_vec()) {
        Ok(()) => { viewer.last_request = Instant::now(); Ok(()) },
        Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => Ok(()),
        Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => bail!("control channel closed"),
    }
}

fn queue_input(message: Vec<u8>, droppable: bool) -> bool {
    let Ok(guard) = INPUT.lock() else { return false; };
    let Some(target) = guard.as_ref() else { return false; };
    if !target.allowed { return false; }
    match target.control.try_send(message) {
        Ok(()) => true,
        Err(tokio::sync::mpsc::error::TrySendError::Full(_)) if droppable => true,
        Err(_) => { target.connection.close(1u32.into(), b"control queue overflow"); false },
    }
}

/// action: 0 move, 1 left down, 2 left up, 3 right down, 4 right up, 5 middle down, 6 middle up.
pub fn mouse(x: i32, y: i32, action: i32) -> bool {
    if !(0..=65535).contains(&x) || !(0..=65535).contains(&y) || !(0..=6).contains(&action) { return false; }
    let mut message = b"MABS".to_vec(); message.extend_from_slice(&(x as u16).to_be_bytes());
    message.extend_from_slice(&(y as u16).to_be_bytes()); message.push(action as u8);
    queue_input(message, action == 0)
}

pub fn wheel(x: i32, y: i32, delta: i32) -> bool {
    if !(0..=65535).contains(&x) || !(0..=65535).contains(&y) || !(-32768..=32767).contains(&delta) { return false; }
    // Only hosts that announced the capability accept the tag. An older host
    // would treat it as a protocol error and drop the whole session, so a
    // missing capability silently disables wheel scrolling instead.
    let caps = INPUT.lock().ok().and_then(|input| input.as_ref().map(|target| target.caps)).unwrap_or(0);
    if caps & view_protocol::CAP_WHEEL == 0 { return false; }
    let Some(message) = view_protocol::wheel_message(x as u16, y as u16, delta as i16) else { return false; };
    queue_input(message, true)
}

pub fn key(scan: i32, extended: bool, down: bool) -> bool {
    if !(1..=255).contains(&scan) { return false; }
    let mut message = b"KEYS".to_vec(); message.extend_from_slice(&(scan as u16).to_be_bytes());
    message.push(u8::from(extended) | (u8::from(down) << 1));
    queue_input(message, false)
}

/// UTF-8 text for the remote IME, at most 4096 bytes and 1024 UTF-16 units.
pub fn text(value: &str) -> bool {
    if value.is_empty() || value.len() > 4096 || value.encode_utf16().count() > 1024 { return false; }
    let mut message = b"TEXT".to_vec(); message.extend_from_slice(&(value.len() as u16).to_be_bytes());
    message.extend_from_slice(value.as_bytes());
    queue_input(message, false)
}

pub fn begin_capture(width: i32, height: i32) -> bool {
    if width <= 0 || height <= 0 { return false; }
    capture_hub().and_then(|hub| hub.begin(width as u32, height as u32)).is_ok()
}

pub fn end_capture() {
    let _ = std::panic::catch_unwind(|| { if let Ok(hub) = capture_hub() { hub.end(); } });
}

pub fn has_viewer() -> bool {
    capture_hub().is_ok_and(|hub| hub.has_viewer())
}

pub fn take_keyframe_request() -> bool {
    capture_hub().is_ok_and(|hub| hub.take_keyframe_request())
}

pub fn target_bitrate() -> i32 {
    capture_hub().map_or(0, |hub| hub.target_bitrate() as i32)
}

/// None: the network is stopped and a frame would be rejected. Some(false):
/// nobody is watching, so the frame is accepted but must not be copied.
pub fn capture_wanted() -> Option<bool> {
    let hub = capture_hub().ok()?;
    Some(hub.has_viewer())
}

/// Offers one Annex B encoded frame to the connected viewer. False means the
/// frame was rejected and a keyframe will be needed.
pub fn publish_video(bytes: &[u8], pts: u64, keyframe: bool) -> bool {
    capture_hub().and_then(|hub| hub.publish(bytes.to_vec(), pts, keyframe)).is_ok()
}

/// Allows or revokes remote input for the current and future viewers.
pub fn allow_control(allowed: bool) -> bool {
    let Ok(hub) = capture_hub() else { return false; };
    hub.allow_control(allowed);
    true
}

pub fn poll_control() -> Option<Zeroizing<Vec<u8>>> {
    capture_hub().ok()?.poll_input().map(Zeroizing::new)
}

/// Selected path of the open session, e.g. `NMV2 P2P RTT 12 ms`.
pub fn path_info() -> Result<String> {
    let guard = VIEWER.lock().map_err(|_| anyhow!("viewer unavailable"))?;
    let viewer = guard.as_ref().context("viewer closed")?;
    let paths = viewer.connection.paths();
    if let Some(path) = paths.iter().find(|path| path.is_selected()) {
        let mode = if path.is_relay() { "Relay" } else if path.is_ip() { "P2P" } else { "Other" };
        let proto = if viewer.reliable { "NMV2" } else { "NMV1" };
        Ok(format!("{proto} {mode} RTT {:.0} ms", path.rtt().as_secs_f64() * 1000.0))
    } else { Ok("正在选择线路".into()) }
}
