//! Desktop capture pipeline supervision.
//!
//! DXGI desktop duplication can block inside `AcquireNextFrame` for an
//! unbounded time on some drivers, and a blocked call cannot be interrupted.
//! The capture loop therefore runs in a replaceable worker thread: a supervisor
//! watches its progress and starts a fresh pipeline (new duplication object and
//! encoder) whenever the worker stops making progress while a viewer is
//! connected. The stuck thread is abandoned, so the session keeps streaming
//! instead of dropping to zero frames per second.
use crate::{video::Frame, windows_media::{Capture, Pipeline, Source}};
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering}, mpsc}, thread, time::{Duration, Instant}};
use tokio::sync::broadcast;

/// Progress older than this while a viewer is connected means the worker is
/// stuck inside a media call.
const STALL_TIMEOUT: Duration = Duration::from_millis(1500);
/// Consecutive restarts allowed before a stream gives up. The counter resets
/// once a worker has been healthy for a while.
const MAX_CONSECUTIVE_RESTARTS: u32 = 6;
const HEALTHY_RESET: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub(crate) struct CaptureShared {
    pub frames: broadcast::Sender<Option<Arc<Frame>>>,
    pub running: Arc<AtomicBool>,
    pub active: Arc<AtomicBool>,
    pub keyframe: Arc<AtomicBool>,
    pub bitrate: Arc<AtomicU32>,
    pub fps: Arc<AtomicU32>,
    pub frame_id: Arc<AtomicU64>,
    pub last_pts: Arc<AtomicU64>,
    pub dimensions: Arc<Mutex<Option<(u32, u32)>>>,
    pub source: Arc<Mutex<Source>>,
    pub display: Arc<Mutex<(u32, u32)>>,
    pub bench_stall_ms: u64,
    pub trace: bool,
}

pub(crate) type Ready = mpsc::SyncSender<anyhow::Result<(u32, u32, u32, u32)>>;

pub(crate) fn supervise(shared: CaptureShared, ready_tx: Ready) {
    let mut generation = 0u32;
    let mut ready = Some(ready_tx);
    let mut expected: Option<(u32, u32)> = None;
    let mut restarts = 0u32;
    while shared.running.load(Ordering::Acquire) {
        let progress = Arc::new(Mutex::new(Instant::now()));
        let worker_shared = shared.clone();
        let worker_progress = progress.clone();
        let worker_ready = ready.take();
        let worker_expected = expected;
        let spawned = thread::Builder::new()
            .name(format!("nm-windows-media-{generation}"))
            .spawn(move || capture_loop(&worker_shared, worker_ready, &worker_progress, worker_expected));
        let handle = match spawned {
            Ok(handle) => handle,
            Err(_) => break,
        };
        let mut stalled = false;
        let mut healthy_for = Duration::ZERO;
        let started_with = shared.source.lock().map(|source| *source).unwrap_or(Source::Screen);
        loop {
            thread::sleep(Duration::from_millis(200));
            if !shared.running.load(Ordering::Acquire) { break; }
            if handle.is_finished() { break; }
            let idle = progress.lock().map(|at| at.elapsed()).unwrap_or_default();
            if idle < STALL_TIMEOUT {
                healthy_for += Duration::from_millis(200);
            } else if shared.active.load(Ordering::Acquire) {
                eprintln!("Desktop capture stalled for {} ms; restarting the media pipeline.", idle.as_millis());
                stalled = true;
                break;
            }
        }
        if !shared.running.load(Ordering::Acquire) { break; }
        // A stalled worker may never return, so it is abandoned instead of joined.
        let retry = if stalled { true } else { match handle.join() { Ok(retry) => retry, Err(_) => true } };
        if !retry {
            eprintln!("Desktop capture stopped: the display changed or the pipeline cannot be rebuilt.");
            break;
        }
        if healthy_for >= HEALTHY_RESET { restarts = 0; }
        // DXGI duplication can stall for good once it has blocked, and the stuck
        // worker keeps the output duplicated, so later duplications fail. GDI
        // capture cannot block, so the stream continues on it.
        if let Ok(mut source) = shared.source.lock() {
            if *source == Source::Screen && !matches!(started_with, Source::Motion(_)) {
                *source = Source::ScreenGdi;
                eprintln!("Desktop capture switched to GDI after a duplication stall.");
            }
        }
        restarts += 1;
        if restarts > MAX_CONSECUTIVE_RESTARTS {
            eprintln!("Desktop capture kept stalling; stopping the stream.");
            break;
        }
        if expected.is_none() {
            expected = shared.dimensions.lock().ok().and_then(|value| *value);
        }
        generation += 1;
        thread::sleep(Duration::from_millis(250));
    }
    shared.running.store(false, Ordering::Release);
    let _ = shared.frames.send(None);
}
/// One capture/encode worker. Returns true when the supervisor may start
/// another worker, false when the stream has to stop.
fn capture_loop(shared: &CaptureShared, ready: Option<Ready>, progress: &Mutex<Instant>, expected: Option<(u32, u32)>) -> bool {
    let source = shared.source.lock().map(|source| *source).unwrap_or(Source::Screen);
    let display = shared.display.lock().map(|value| *value).unwrap_or((0, 0));
    let mut pipeline = match Pipeline::new(display.0, display.1, source) {
        Ok(pipeline) => pipeline,
        Err(error) => {
            if let Some(ready) = ready { let _ = ready.send(Err(error)); return false; }
            return true;
        }
    };
    if let Some(expected) = expected {
        if (pipeline.width, pipeline.height) != expected { return false; }
    }
    if let Ok(mut slot) = shared.dimensions.lock() { *slot = Some((pipeline.width, pipeline.height)); }
    if let Some(ready) = ready {
        if ready.send(Ok((pipeline.width, pipeline.height, pipeline.max_fps, pipeline.nominal_bitrate))).is_err() { return false; }
    }
    let trace = shared.trace;
    let mut was_active = false;
    let mut applied_bitrate = pipeline.nominal_bitrate;
    let mut next_capture = Instant::now();
    // Deadline for the next encoder input on an idle desktop.
    let mut next_repeat = Instant::now();
    let mut pts_base = shared.last_pts.load(Ordering::Relaxed).saturating_add(1);
    let mut stats_at = Instant::now();
    let (mut submitted, mut repeated, mut encoded, mut encoder_busy) = (0u64, 0u64, 0u64, 0u64);
    let mut keyframe_deadline: Option<Instant> = None;
    let mut stall_until: Option<Instant> = None;
    let started = Instant::now();
    while shared.running.load(Ordering::Acquire) {
        if let Ok(mut at) = progress.lock() { *at = Instant::now(); }
        let current_display = shared.display.lock().map(|value| *value).unwrap_or((0, 0));
        if current_display != display {
            if let Ok(mut slot) = shared.dimensions.lock() { *slot = None; }
            eprintln!("Display switched to {}:{}; rebuilding capture pipeline.", current_display.0, current_display.1);
            return true;
        }
        if !shared.active.load(Ordering::Acquire) {
            if !was_active {
                thread::sleep(Duration::from_millis(30));
                continue;
            }
            // Recreate after a viewer leaves so the next viewer gets an initial frame.
            drop(pipeline);
            while shared.running.load(Ordering::Acquire) && !shared.active.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(30));
                if let Ok(mut at) = progress.lock() { *at = Instant::now(); }
            }
            if !shared.running.load(Ordering::Acquire) { return true; }
            let source = shared.source.lock().map(|source| *source).unwrap_or(Source::Screen);
            pipeline = match Pipeline::new(0, 0, source) { Ok(pipeline) => pipeline, Err(_) => return true };
            if let Some(expected) = expected {
                if (pipeline.width, pipeline.height) != expected { return false; }
            }
            applied_bitrate = pipeline.nominal_bitrate;
            pts_base = shared.last_pts.load(Ordering::Relaxed).saturating_add(1);
            next_capture = Instant::now();
            next_repeat = Instant::now();
            keyframe_deadline = None;
        }
        was_active = true;
        let desired = shared.bitrate.load(Ordering::Acquire);
        if desired != applied_bitrate {
            if pipeline.set_bitrate(desired).is_err() { eprintln!("Encoder did not accept dynamic bitrate {desired}; frame rate will still adapt."); }
            applied_bitrate = desired;
        }
        let mut error = false;
        let force = shared.keyframe.swap(false, Ordering::AcqRel) && keyframe_deadline.is_none();
        let expired = keyframe_deadline.is_some_and(|deadline| Instant::now() >= deadline);
        if expired || force && pipeline.request_keyframe().is_err() {
            error = pipeline.restart_encoder(applied_bitrate).is_err();
            if trace { eprintln!("Encoder restarted for keyframe."); }
        }
        if force || expired { keyframe_deadline = Some(Instant::now() + Duration::from_millis(600)); }
        for _ in 0..8 {
            if error { break; }
            match pipeline.poll() {
                Ok(Some(mut frame)) => {
                    if frame.keyframe { keyframe_deadline = None; }
                    frame.id = shared.frame_id.fetch_add(1, Ordering::AcqRel).saturating_add(1);
                    frame.pts_us = frame.pts_us.saturating_add(pts_base);
                    shared.last_pts.store(frame.pts_us, Ordering::Relaxed);
                    encoded += 1;
                    let _ = shared.frames.send(Some(Arc::new(frame)));
                },
                Ok(None) => break,
                Err(_) => { error = true; break; },
            }
        }
        let now = Instant::now();
        if !error && (force || now >= next_capture) {
            let rate = shared.fps.load(Ordering::Acquire).clamp(1, pipeline.max_fps);
            let period = Duration::from_nanos(1_000_000_000 / u64::from(rate));
            // Probe the desktop without blocking: a duplication acquire can stall
            // for seconds on some drivers, and the supervisor restarts a worker
            // that stops making progress.
            match pipeline.capture_once(0, force || now >= next_repeat) {
                Ok(Capture::Submitted) => {
                    submitted += 1;
                    let now = Instant::now();
                    next_capture = if now.saturating_duration_since(next_capture) > period || force { now + period } else { next_capture + period };
                    next_repeat = if now.saturating_duration_since(next_repeat) > period { now + period } else { next_repeat + period };
                },
                Ok(Capture::Repeated) => {
                    repeated += 1;
                    let now = Instant::now();
                    next_repeat = if now.saturating_duration_since(next_repeat) > period { now + period } else { next_repeat + period };
                },
                Ok(Capture::Unchanged) => { thread::sleep(Duration::from_millis(2)); },
                Ok(Capture::EncoderBusy) => {
                    encoder_busy += 1;
                    thread::sleep(Duration::from_millis(1));
                },
                Err(_) => error = true,
            }
        } else if !error { thread::sleep(Duration::from_millis(1)); }
        if let Some(until) = stall_until {
            if Instant::now() < until { continue; }
            stall_until = None;
            eprintln!("Benchmark video silence ended.");
        }
        if started.elapsed() >= Duration::from_secs(3) && shared.bench_stall_ms != 0 {
            stall_until = Some(Instant::now() + Duration::from_millis(shared.bench_stall_ms));
            eprintln!("Benchmark video silence started.");
            continue;
        }
        if trace && stats_at.elapsed() >= Duration::from_secs(1) {
            let secs = stats_at.elapsed().as_secs_f64();
            eprintln!("Capture counters: submit={:.1} repeat={:.1} encode={:.1} busy={encoder_busy} target={}",
                submitted as f64 / secs, repeated as f64 / secs, encoded as f64 / secs, shared.fps.load(Ordering::Relaxed));
            stats_at = Instant::now();
            submitted = 0;
            repeated = 0;
            encoded = 0;
            encoder_busy = 0;
        }
        if error {
            eprintln!("Desktop capture was interrupted; attempting recovery.");
            drop(pipeline);
            let mut recovered = None;
            for _ in 0..20 {
                if !shared.running.load(Ordering::Acquire) { break; }
                thread::sleep(Duration::from_millis(250));
                if let Ok(mut at) = progress.lock() { *at = Instant::now(); }
                let source = shared.source.lock().map(|source| *source).unwrap_or(Source::Screen);
                if let Ok(candidate) = Pipeline::new(0, 0, source) {
                    if expected.map_or(true, |expected| (candidate.width, candidate.height) == expected) { recovered = Some(candidate); }
                    break;
                }
            }
            pipeline = match recovered { Some(pipeline) => pipeline, None => return true };
            applied_bitrate = pipeline.nominal_bitrate;
            pts_base = shared.last_pts.load(Ordering::Relaxed).saturating_add(1);
            next_capture = Instant::now();
            next_repeat = Instant::now();
            keyframe_deadline = None;
            shared.keyframe.store(true, Ordering::Release);
            eprintln!("Desktop capture recovered.");
        }
    }
    true
}
