//! Capture H.264 and serve one authenticated viewer.
use anyhow::{anyhow, bail, ensure, Context, Result};
use iroh::endpoint::Connection;
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering}, mpsc}, thread, time::{Duration, Instant}};
use tokio::sync::{broadcast, Semaphore};
use zeroize::Zeroizing;
use crate::{adaptation::Controller, video::{self, Frame}, windows_capture, windows_input::RemoteInput, windows_media::Source};
use crate::view_protocol::{self, DeviceInfo, VideoSender};

pub struct DesktopStream {
    frames: broadcast::Sender<Option<Arc<Frame>>>,
    pub width: u32,
    pub height: u32,
    running: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    keyframe: Arc<AtomicBool>,
    slots: Semaphore,
    viewer: Mutex<Option<Connection>>,
    allow_input: bool,
    bitrate: Arc<AtomicU32>,
    fps: Arc<AtomicU32>,
    max_fps: u32,
    nominal_bitrate: u32,
    bench_stall_ms: AtomicU64,
    display: Arc<Mutex<(u32, u32)>>,
}

impl DesktopStream {
    /// Creates a capture/encode thread. Capture begins only when a viewer joins.
    pub fn start(allow_input: bool, source: Source) -> Result<Arc<Self>> {
        let bench_stall_ms = if matches!(source, Source::Motion(_)) {
            std::env::var("NMDESK_BENCH_STALL_MS").ok().and_then(|ms| ms.parse::<u64>().ok()).unwrap_or(0).min(15_000)
        } else { 0 };
        let (frames, _) = broadcast::channel(4);
        let running = Arc::new(AtomicBool::new(true));
        let active = Arc::new(AtomicBool::new(false));
        let keyframe = Arc::new(AtomicBool::new(false));
        let bitrate = Arc::new(AtomicU32::new(8_000_000));
        let fps = Arc::new(AtomicU32::new(60));
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let display = Arc::new(Mutex::new(crate::windows_display::selection_from_env().unwrap_or((0, 0))));
        let shared = windows_capture::CaptureShared {
            frames: frames.clone(),
            running: running.clone(),
            active: active.clone(),
            keyframe: keyframe.clone(),
            bitrate: bitrate.clone(),
            fps: fps.clone(),
            frame_id: Arc::new(AtomicU64::new(0)),
            last_pts: Arc::new(AtomicU64::new(0)),
            dimensions: Arc::new(Mutex::new(None)),
            source: Arc::new(Mutex::new(source)),
            display: display.clone(),
            bench_stall_ms,
            trace: std::env::var_os("NMDESK_PERF_LOG").is_some(),
        };
        thread::Builder::new().name("nm-windows-supervisor".into()).spawn(move || windows_capture::supervise(shared, ready_tx))?;
        let ready = ready_rx.recv_timeout(Duration::from_secs(15)).context("media initialization timed out");
        if ready.is_err() { running.store(false, Ordering::Release); }
        let (width, height, max_fps, nominal_bitrate) = ready??;
        Ok(Arc::new(Self { frames, width, height, running, active, keyframe, slots: Semaphore::new(1),
            viewer: Mutex::new(None), allow_input, bitrate, fps, max_fps, nominal_bitrate,
            bench_stall_ms: AtomicU64::new(bench_stall_ms), display }))
    }

    /// Switch the captured DXGI adapter/output at runtime; the supervisor
    /// rebuilds the capture pipeline on the next tick.
    pub fn set_display(&self, adapter: u32, output: u32) -> Result<()> {
        ensure!(adapter < 64 && output < 64, "invalid display index");
        if let Ok(mut slot) = self.display.lock() { *slot = (adapter, output); }
        Ok(())
    }

    pub fn display(&self) -> (u32, u32) {
        self.display.lock().map(|value| *value).unwrap_or((0, 0))
    }

    /// The caller must complete authentication before invoking this method.
    pub async fn serve(self: Arc<Self>, connection: Connection, mut control: iroh::endpoint::RecvStream, mut reply: iroh::endpoint::SendStream) -> Result<()> {
        ensure!(self.running.load(Ordering::Acquire), "media pipeline stopped");
        {
            let viewer = self.viewer.lock().map_err(|_| anyhow!("viewer state unavailable"))?;
            if let Some(previous) = viewer.as_ref() {
                ensure!(previous.remote_id() == connection.remote_id(), "another viewer is active");
                previous.close(view_protocol::VIEW_REPLACED.into(), b"replaced by authenticated reconnect");
            }
        }
        let _permit = tokio::time::timeout(Duration::from_secs(1), self.slots.acquire()).await.context("previous viewer did not stop")??;
        *self.viewer.lock().map_err(|_| anyhow!("viewer state unavailable"))? = Some(connection.clone());
        struct ActiveGuard<'a>(&'a DesktopStream);
        impl Drop for ActiveGuard<'_> {
            fn drop(&mut self) {
                self.0.active.store(false, Ordering::Release);
                if let Ok(mut viewer) = self.0.viewer.lock() { *viewer = None; }
            }
        }
        let _active = ActiveGuard(&self);
        let reliable = view_protocol::offered(&connection).await;
        let initial_display = self.display();
        let mut input = if self.allow_input { Some(RemoteInput::new(initial_display.0, initial_display.1)?) } else { None };
        let mut receiver = self.frames.subscribe();
        let preset = crate::adaptation::QualityPreset::from_env();
        let nominal = ((self.nominal_bitrate as f32 * preset.factor()).round() as u32)
            .max(1_200_000.min(self.nominal_bitrate));
        self.bitrate.store(nominal, Ordering::Release);
        self.fps.store(self.max_fps, Ordering::Release);
        self.keyframe.store(true, Ordering::Release);
        self.active.store(true, Ordering::Release);
        let mut header = Vec::with_capacity(14);
        header.extend_from_slice(if reliable { view_protocol::RELIABLE } else { view_protocol::LEGACY });
        header.extend_from_slice(&self.width.to_be_bytes());
        header.extend_from_slice(&self.height.to_be_bytes());
        header.push(u8::from(self.allow_input));
        if reliable { DeviceInfo::local().append(&mut header); }
        // Optional input features; viewers that predate this byte stop reading here.
        header.push(view_protocol::CAP_WHEEL | view_protocol::CAP_CLIPBOARD | view_protocol::CAP_BATCH_FILES
            | view_protocol::CAP_TERMINAL | view_protocol::CAP_PORTMAP | view_protocol::CAP_SYSCTL
            | view_protocol::CAP_MULTI_DISPLAY | view_protocol::CAP_AUDIO);
        reply.write_all(&header).await?;
        reply.finish()?;
        let request = self.keyframe.clone();
        let ack = Arc::new(AtomicU64::new(0));
        let received_ack = ack.clone();
        let control_connection = connection.clone();
        let media = self.clone();
        let allow_input = self.allow_input;
        let control_task = tokio::spawn(async move {
            let mut last = Instant::now() - Duration::from_secs(2);
            let mut last_input_error = last;
            loop {
                let mut msg = [0u8; 4];
                if control.read_exact(&mut msg).await.is_err() { break; }
                let result = tokio::time::timeout(Duration::from_secs(2), async {
                    let input_result = match &msg {
                        b"IDR!" => {
                            if last.elapsed() >= Duration::from_millis(200) {
                                request.store(true, Ordering::Release);
                                last = Instant::now();
                            }
                            Ok(())
                        },
                        b"DSW!" => {
                            let mut data = [0u8; 4]; control.read_exact(&mut data).await?;
                            let (adapter, output) = view_protocol::parse_display(data)?;
                            media.set_display(u32::from(adapter), u32::from(output))?;
                            if allow_input {
                                input = Some(RemoteInput::new(u32::from(adapter), u32::from(output))?);
                            }
                            media.keyframe.store(true, Ordering::Release);
                            Ok(())
                        },
                        b"VACK" if reliable => {
                            let mut id = [0; 8];
                            control.read_exact(&mut id).await?;
                            received_ack.fetch_max(u64::from_be_bytes(id), Ordering::Relaxed);
                            Ok(())
                        },
                        b"MABS" => {
                            let mut data = [0u8; 5]; control.read_exact(&mut data).await?;
                            ensure!(data[4] <= 6, "invalid mouse action");
                            let handler = input.as_mut().context("remote input not approved")?;
                            handler.mouse(u16::from_be_bytes([data[0], data[1]]), u16::from_be_bytes([data[2], data[3]]), data[4])
                        },
                        b"MWHL" => {
                            let mut data = [0u8; 6]; control.read_exact(&mut data).await?;
                            let delta = view_protocol::wheel_delta([data[4], data[5]])?;
                            let handler = input.as_mut().context("remote input not approved")?;
                            handler.wheel(u16::from_be_bytes([data[0], data[1]]), u16::from_be_bytes([data[2], data[3]]), delta)
                        },
                        b"KEYS" => {
                            let mut data = [0u8; 3]; control.read_exact(&mut data).await?;
                            ensure!(data[2] & !3 == 0, "invalid key flags");
                            let handler = input.as_mut().context("remote input not approved")?;
                            handler.scan(u16::from_be_bytes([data[0], data[1]]), data[2] & 1 != 0, data[2] & 2 != 0)
                        },
                        b"TEXT" => {
                            let mut length = [0u8; 2]; control.read_exact(&mut length).await?;
                            let length = u16::from_be_bytes(length) as usize;
                            ensure!((1..=4096).contains(&length), "invalid text size");
                            let mut bytes = Zeroizing::new(vec![0; length]); control.read_exact(&mut bytes).await?;
                            let handler = input.as_mut().context("remote input not approved")?;
                            handler.text(std::str::from_utf8(&bytes)?)
                        },
                        _ => bail!("invalid control message"),
                    };
                    if let Err(error) = input_result {
                        if last_input_error.elapsed() >= Duration::from_secs(2) {
                            eprintln!("Remote input unavailable: {error}");
                            last_input_error = Instant::now();
                        }
                    }
                    Ok::<_, anyhow::Error>(())
                }).await;
                if !matches!(result, Ok(Ok(()))) { break; }
            }
            control_connection.close(0u32.into(), b"control ended");
        });
        struct Abort(tokio::task::JoinHandle<()>);
        impl Drop for Abort { fn drop(&mut self) { self.0.abort(); } }
        let _control_task = Abort(control_task);
        let mut need_keyframe = true;
        let mut previous = None;
        let mut video = VideoSender::default();
        let started = Instant::now();
        let mut stall_until = None;
        let mut controller = Controller::with_encoder_quality(Instant::now(), self.max_fps, nominal, preset);
        let mut backed_up = false;
        let trace = std::env::var_os("NMDESK_PERF_LOG").is_some();
        let mut sent = 0u64;
        let mut transport_drops = 0u64;
        let mut source_drops = 0u64;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = connection.closed() => break,
                _ = tick.tick() => {
                    if let Some(profile) = controller.observe_connection(Instant::now(), &connection, backed_up) {
                        self.bitrate.store(profile.bitrate, Ordering::Release); self.fps.store(profile.fps, Ordering::Release);
                        eprintln!("Adaptive video: {} kbps, maximum {} fps", profile.bitrate / 1000, profile.fps);
                    }
                    backed_up = false;
                    if trace { eprintln!("Sender counters: sent={sent} queue_drop={transport_drops} source_drop={source_drops}"); }
                    sent = 0;
                    transport_drops = 0;
                    source_drops = 0;
                },
                incoming = receiver.recv() => {
                    let frame = match incoming {
                        Ok(Some(frame)) => frame,
                        Ok(None) | Err(broadcast::error::RecvError::Closed) => break,
                        Err(broadcast::error::RecvError::Lagged(skipped)) => {
                            source_drops += skipped;
                            need_keyframe = true;
                            previous = None;
                            video.restart();
                            self.keyframe.store(true, Ordering::Release);
                            continue;
                        }
                    };
                    if !self.running.load(Ordering::Acquire) { bail!("media pipeline stopped"); }
                    if let Some(until) = stall_until {
                        if Instant::now() < until { continue; }
                        stall_until = None;
                        eprintln!("Benchmark video silence ended.");
                    }
                    if started.elapsed() >= Duration::from_secs(3) {
                        let ms = self.bench_stall_ms.swap(0, Ordering::Relaxed);
                        if ms != 0 {
                            stall_until = Some(Instant::now() + Duration::from_millis(ms));
                            eprintln!("Benchmark video silence started.");
                            continue;
                        }
                    }
                    if previous.is_some_and(|last: u64| last.checked_add(1) != Some(frame.id)) {
                        need_keyframe = true;
                        video.restart();
                        self.keyframe.store(true, Ordering::Release);
                    }
                    previous = Some(frame.id);
                    if need_keyframe && !frame.keyframe { continue; }
                    let delivered = if reliable { video.send(&connection, &frame, ack.load(Ordering::Relaxed)).await }
                        else { video::try_send_frame(&connection, &frame)? };
                    if delivered {
                        need_keyframe = false;
                        sent += 1;
                    } else {
                        if trace { eprintln!("Video sender restarted: {} (in flight {})", video.restart_reason(), ack.load(Ordering::Relaxed)); }
                        need_keyframe = true;
                        self.keyframe.store(true, Ordering::Release);
                        backed_up = true;
                        transport_drops += 1;
                    }
                }
            }
        }
        Ok(())
    }
}

impl Drop for DesktopStream { fn drop(&mut self) { self.running.store(false, Ordering::Release); } }
