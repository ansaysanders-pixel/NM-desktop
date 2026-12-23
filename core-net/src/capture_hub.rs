//! Screen encoder output distributed to one authenticated viewer (Android MediaProjection or iOS ReplayKit).
use anyhow::{anyhow, bail, ensure, Context, Result};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use std::{collections::VecDeque, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering}}, time::{Duration, Instant}};
use tokio::sync::{broadcast, mpsc, Semaphore};
use zeroize::{Zeroize, Zeroizing};
use crate::{adaptation::Controller, video::{self, Frame}, view_protocol::{self, DeviceInfo, VideoSender}};

pub struct Hub {
    frames: broadcast::Sender<Option<Arc<Frame>>>,
    format: Mutex<Option<(u32, u32)>>,
    device: Mutex<DeviceInfo>,
    events: Mutex<VecDeque<String>>,
    generation: AtomicU64,
    next_frame: AtomicU64,
    viewer: Arc<AtomicBool>,
    active_viewer: Mutex<Option<Connection>>,
    request_keyframe: Arc<AtomicBool>,
    slots: Arc<Semaphore>,
    allow_input: AtomicBool,
    input_tx: mpsc::Sender<Vec<u8>>,
    input_rx: Mutex<mpsc::Receiver<Vec<u8>>>,
    controlled_connection: Mutex<Option<Connection>>,
    bitrate: AtomicU32,
}

impl Hub {
    pub fn new() -> Arc<Self> {
        let (frames, _) = broadcast::channel(4);
        let (input_tx, input_rx) = mpsc::channel(256);
        Arc::new(Self {
            frames,
            format: Mutex::new(None),
            device: Mutex::new(DeviceInfo::default()),
            events: Mutex::new(VecDeque::new()),
            generation: AtomicU64::new(0),
            next_frame: AtomicU64::new(0),
            viewer: Arc::new(AtomicBool::new(false)),
            active_viewer: Mutex::new(None),
            request_keyframe: Arc::new(AtomicBool::new(false)),
            slots: Arc::new(Semaphore::new(1)),
            allow_input: AtomicBool::new(false),
            input_tx,
            input_rx: Mutex::new(input_rx),
            controlled_connection: Mutex::new(None),
            bitrate: AtomicU32::new(8_000_000),
        })
    }

    pub fn set_device(&self, number: u64, name: &str) {
        if let Ok(mut guard) = self.device.lock() {
            *guard = DeviceInfo::new(number, name);
        }
    }

    pub fn push_event(&self, event: impl Into<String>) {
        if let Ok(mut guard) = self.events.lock() {
            if guard.len() >= 64 {
                guard.pop_front();
            }
            guard.push_back(event.into());
        }
    }

    pub fn poll_event(&self) -> Option<String> {
        self.events.lock().ok()?.pop_front()
    }

    pub fn begin(&self, width: u32, height: u32) -> Result<()> {
        ensure!((1..=4096).contains(&width) && (1..=4096).contains(&height) && u64::from(width) * u64::from(height) <= 3840 * 2160, "invalid capture dimensions");
        {
            let mut format = self.format.lock().map_err(|_| anyhow!("capture state unavailable"))?;
            *format = Some((width, height));
            self.next_frame.store(0, Ordering::Release);
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
        let _ = self.frames.send(None);
        Ok(())
    }

    pub fn end(&self) {
        if let Ok(mut format) = self.format.lock() { *format = None; self.generation.fetch_add(1, Ordering::AcqRel); }
        let _ = self.frames.send(None);
        self.clear_input();
    }

    fn clear_input(&self) {
        if let Ok(mut rx) = self.input_rx.lock() { while let Ok(mut item) = rx.try_recv() { item.zeroize(); } }
        let _ = self.input_tx.try_send(b"RSET".to_vec());
    }

    pub fn allow_control(&self, allowed: bool) {
        self.allow_input.store(allowed, Ordering::Release);
        if !allowed {
            self.clear_input();
            if let Ok(mut connection) = self.controlled_connection.lock() {
                if let Some(connection) = connection.take() { connection.close(1u32.into(), b"control disabled locally"); }
            }
        }
    }

    pub fn poll_input(&self) -> Option<Vec<u8>> { self.input_rx.lock().ok()?.try_recv().ok() }
    pub fn has_viewer(&self) -> bool { self.viewer.load(Ordering::Acquire) }
    pub fn take_keyframe_request(&self) -> bool { self.request_keyframe.swap(false, Ordering::AcqRel) }
    pub fn target_bitrate(&self) -> u32 { self.bitrate.load(Ordering::Acquire) }

    pub fn publish(&self, bytes: Vec<u8>, pts_us: u64, keyframe: bool) -> Result<()> {
        if !self.has_viewer() { return Ok(()); }
        ensure!(!bytes.is_empty() && bytes.len() <= 1024 * 1024, "invalid encoded frame");
        let id = self.next_frame.fetch_add(1, Ordering::AcqRel).checked_add(1).context("frame counter exhausted")?;
        let _ = self.frames.send(Some(Arc::new(Frame { id, pts_us, keyframe, data: bytes })));
        Ok(())
    }

    pub async fn serve(self: Arc<Self>, connection: Connection, mut control: RecvStream, mut reply: SendStream) -> Result<()> {
        {
            let active = self.active_viewer.lock().map_err(|_| anyhow!("viewer state unavailable"))?;
            if let Some(previous) = active.as_ref() {
                ensure!(previous.remote_id() == connection.remote_id(), "another viewer is active");
                previous.close(view_protocol::VIEW_REPLACED.into(), b"replaced by authenticated reconnect");
            }
        }
        let _permit = tokio::time::timeout(Duration::from_secs(1), self.slots.clone().acquire_owned())
            .await.context("previous viewer did not stop")??;
        let ((width, height), generation) = {
            let format = self.format.lock().map_err(|_| anyhow!("capture state unavailable"))?;
            ((*format).context("screen capture not authorized")?, self.generation.load(Ordering::Acquire))
        };
        *self.active_viewer.lock().map_err(|_| anyhow!("viewer state unavailable"))? = Some(connection.clone());
        let reliable = view_protocol::offered(&connection).await;
        let mut receiver = self.frames.subscribe();
        struct Active(Arc<AtomicBool>);
        impl Drop for Active { fn drop(&mut self) { self.0.store(false, Ordering::Release); } }
        let _active = Active(self.viewer.clone());
        self.viewer.store(true, Ordering::Release);
        self.bitrate.store(8_000_000, Ordering::Release);
        self.request_keyframe.store(true, Ordering::Release);
        self.push_event("viewer_connected");

        let allow = self.allow_input.load(Ordering::Acquire);
        if allow { *self.controlled_connection.lock().map_err(|_| anyhow!("control state unavailable"))? = Some(connection.clone()); }
        struct Cleanup { hub: Arc<Hub>, id: usize }
        impl Drop for Cleanup {
            fn drop(&mut self) {
                self.hub.clear_input();
                if let Ok(mut connection) = self.hub.controlled_connection.lock() {
                    if connection.as_ref().is_some_and(|c| c.stable_id() == self.id) { *connection = None; }
                }
                if let Ok(mut active) = self.hub.active_viewer.lock() {
                    if active.as_ref().is_some_and(|c| c.stable_id() == self.id) { *active = None; }
                }
                self.hub.push_event("viewer_disconnected");
            }
        }
        let _cleanup = Cleanup { hub: self.clone(), id: connection.stable_id() };

        let mut header = Vec::with_capacity(32);
        header.extend_from_slice(if reliable { view_protocol::RELIABLE } else { view_protocol::LEGACY });
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        header.push(u8::from(allow));
        if reliable {
            let info = self.device.lock().map(|d| d.clone()).unwrap_or_default();
            info.append(&mut header);
        }
        // Optional input features; viewers that predate this byte stop reading here.
        header.push(view_protocol::CAP_WHEEL);
        reply.write_all(&header).await?;
        reply.finish()?;

        let request = self.request_keyframe.clone();
        let ack = Arc::new(AtomicU64::new(0));
        let received_ack = ack.clone();
        let input_hub = self.clone();
        let control_connection = connection.clone();
        let ctrl = tokio::spawn(async move {
            let mut last = Instant::now() - Duration::from_secs(2);
            loop {
                let mut tag = [0u8; 4];
                if control.read_exact(&mut tag).await.is_err() { break; }
                if &tag == b"IDR!" {
                    if last.elapsed() >= Duration::from_millis(200) { request.store(true, Ordering::Release); last = Instant::now(); }
                    continue;
                }
                if &tag == b"VACK" && reliable {
                    let mut id = [0u8; 8];
                    if control.read_exact(&mut id).await.is_err() { break; }
                    received_ack.fetch_max(u64::from_be_bytes(id), Ordering::Relaxed);
                    continue;
                }
                let result = tokio::time::timeout(Duration::from_secs(2), async {
                    ensure!(allow && input_hub.allow_input.load(Ordering::Acquire), "remote input not approved");
                    let mut message = tag.to_vec();
                    match &tag {
                        b"MABS" => { let mut data = [0u8; 5]; control.read_exact(&mut data).await?; ensure!(data[4] <= 6, "invalid mouse event"); message.extend_from_slice(&data); },
                        b"MWHL" => { let mut data = [0u8; 6]; control.read_exact(&mut data).await?; view_protocol::wheel_delta([data[4], data[5]])?; message.extend_from_slice(&data); },
                        b"KEYS" => { let mut data = [0u8; 3]; control.read_exact(&mut data).await?; ensure!(data[2] & !3 == 0, "invalid key flags"); message.extend_from_slice(&data); },
                        b"TEXT" => {
                            let mut size = [0u8; 2]; control.read_exact(&mut size).await?;
                            let length = u16::from_be_bytes(size) as usize;
                            ensure!((1..=4096).contains(&length), "invalid text size");
                            let mut bytes = Zeroizing::new(vec![0u8; length]); control.read_exact(&mut bytes).await?;
                            ensure!(std::str::from_utf8(&bytes)?.encode_utf16().count() <= 1024, "text too long");
                            message.extend_from_slice(&size); message.extend_from_slice(&bytes);
                        },
                        _ => bail!("invalid control message"),
                    }
                    input_hub.input_tx.try_send(message).map_err(|_| anyhow!("input queue full"))?;
                    Ok::<_, anyhow::Error>(())
                }).await;
                if !matches!(result, Ok(Ok(()))) { control_connection.close(1u32.into(), b"control error"); break; }
            }
            control_connection.close(0u32.into(), b"control stream ended");
            input_hub.clear_input();
            if let Ok(mut connection) = input_hub.controlled_connection.lock() {
                if connection.as_ref().is_some_and(|c| c.stable_id() == control_connection.stable_id()) { *connection = None; }
            }
        });
        struct Abort(tokio::task::JoinHandle<()>);
        impl Drop for Abort { fn drop(&mut self) { self.0.abort(); } }
        let _ctrl = Abort(ctrl);

        let mut needs_key = true;
        let mut previous = None;
        let mut video = VideoSender::default();
        let mut controller = Controller::new(Instant::now());
        let mut backed_up = false;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = connection.closed() => break,
                _ = tick.tick() => {
                    if let Some(profile) = controller.observe_connection(Instant::now(), &connection, backed_up) {
                        self.bitrate.store(profile.bitrate, Ordering::Release);
                    }
                    backed_up = false;
                },
                incoming = receiver.recv() => {
                    if self.generation.load(Ordering::Acquire) != generation { bail!("screen capture stopped or changed"); }
                    let frame = match incoming {
                        Ok(Some(frame)) => frame,
                        Ok(None) | Err(broadcast::error::RecvError::Closed) => break,
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            needs_key = true;
                            previous = None;
                            video.restart();
                            self.request_keyframe.store(true, Ordering::Release);
                            continue;
                        }
                    };
                    if previous.is_some_and(|last: u64| last.checked_add(1) != Some(frame.id)) {
                        needs_key = true;
                        video.restart();
                        self.request_keyframe.store(true, Ordering::Release);
                    }
                    previous = Some(frame.id);
                    if needs_key && !frame.keyframe { continue; }
                    let delivered = if reliable {
                        video.send(&connection, &frame, ack.load(Ordering::Relaxed)).await
                    } else {
                        video::try_send_frame(&connection, &frame)?
                    };
                    if delivered {
                        needs_key = false;
                    } else {
                        needs_key = true;
                        self.request_keyframe.store(true, Ordering::Release);
                        backed_up = true;
                    }
                }
            }
        }
        Ok(())
    }
}
