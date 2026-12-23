//! Windows DXGI capture and Media Foundation hardware H.264 encoder.
//! A media pipeline is bound to its creating thread (COM and D3D11 state).
use anyhow::{bail, Result};
use std::{ffi::c_void, marker::PhantomData, ptr, rc::Rc, time::{Duration, Instant}};

use crate::video::Frame;

const S_FALSE: i32 = 1;
const DXGI_ERROR_WAIT_TIMEOUT: i32 = 0x887a0027u32 as i32;
type Handle = *mut c_void;

unsafe extern "C" {
    fn nm_capture_create(adapter: u32, output: u32, result: *mut Handle) -> i32;
    fn nm_capture_create_gdi(adapter: u32, output: u32, result: *mut Handle) -> i32;
    fn nm_capture_create_gdi_on(device: Handle, adapter: u32, output: u32, result: *mut Handle) -> i32;
    fn nm_capture_create_motion(fps: u32, result: *mut Handle) -> i32;
    fn nm_capture_next(capture: Handle, timeout: u32, texture: *mut Handle) -> i32;
    fn nm_capture_release_frame(capture: Handle) -> i32;
    fn nm_capture_device(capture: Handle, device: *mut Handle) -> i32;
    fn nm_capture_dimensions(capture: Handle, width: *mut u32, height: *mut u32) -> i32;
    fn nm_capture_refresh_rate(capture: Handle) -> u32;
    fn nm_texture_copy(device: Handle, texture: Handle, cache: *mut Handle) -> i32;
    fn nm_texture_release(texture: Handle);
    fn nm_device_release(device: Handle);
    fn nm_capture_destroy(capture: Handle);
    fn nm_encoder_create_scaled(device: Handle, source_width: u32, source_height: u32, width: u32, height: u32,
        fps: u32, bitrate: u32, encoder: *mut Handle) -> i32;
    fn nm_encoder_submit(encoder: Handle, texture: Handle, pts: i64) -> i32;
    fn nm_encoder_request_keyframe(encoder: Handle) -> i32;
    fn nm_encoder_set_bitrate(encoder: Handle, bitrate: u32) -> i32;
    fn nm_encoder_poll(encoder: Handle, data: *mut *mut u8, size: *mut u32, pts: *mut i64, keyframe: *mut i32) -> i32;
    fn nm_encoder_destroy(encoder: Handle);
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, mode: u32) -> i32;
    fn CoUninitialize();
    fn CoTaskMemFree(ptr: *mut c_void);
}
#[link(name = "mfplat")]
unsafe extern "system" { fn MFStartup(version: u32, flags: u32) -> i32; fn MFShutdown() -> i32; }
#[link(name = "winmm")]
unsafe extern "system" { fn timeBeginPeriod(period: u32) -> u32; fn timeEndPeriod(period: u32) -> u32; }

fn checked(hr: i32, stage: &str) -> Result<()> {
    if hr < 0 { bail!("{stage}: HRESULT 0x{:08X}", hr as u32); }
    Ok(())
}

/// Encoder inputs that may be in flight. A hardware MFT grants input credits
/// optimistically, so without a local limit a saturated encoder builds an
/// internal backlog that shows up as growing latency and eventually stalls the
/// transform inside ProcessInput/ProcessOutput.
const MAX_OUTSTANDING: u32 = 2;
/// A GDI desktop readback is expensive, so the fallback captures at this interval
/// and repeats the cached frame in between to keep the stream cadence.
const GDI_INTERVAL: Duration = Duration::from_millis(80);

pub struct Pipeline {
    capture: Handle,
    encoder: Handle,
    device: Handle,
    cached_texture: Handle,
    pending_keyframe: bool,
    cached_changed: bool,
    outstanding: u32,
    /// True when the pipeline captures through GDI instead of desktop duplication.
    gdi: bool,
    last_acquire: Instant,
    /// Lazily created GDI capture used only to seed the very first frame.
    seed: Handle,
    com: bool,
    mf: bool,
    timer: bool,
    start: Instant,
    next_id: u64,
    pub width: u32,
    pub height: u32,
    source_width: u32,
    source_height: u32,
    pub max_fps: u32,
    pub nominal_bitrate: u32,
    _same_thread: PhantomData<Rc<()>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capture {
    Submitted,
    /// The desktop did not change, so the cached frame was re-submitted to keep
    /// the encoder (and therefore the viewer) on a constant frame cadence.
    Repeated,
    Unchanged,
    EncoderBusy,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Screen,
    /// GDI desktop capture, used when DXGI duplication stalls.
    ScreenGdi,
    Motion(u32),
}

fn encoded_size(width: u32, height: u32) -> (u32, u32) {
    let (limit_w, limit_h) = if width >= height { (1920, 1080) } else { (1080, 1920) };
    let width = u64::from(width);
    let height = u64::from(height);
    let (w, h) = if width <= limit_w && height <= limit_h {
        (width, height)
    } else if width * limit_h >= height * limit_w {
        (limit_w, height * limit_w / width)
    } else {
        (width * limit_h / height, limit_h)
    };
    ((w as u32) & !1, (h as u32) & !1)
}

impl Pipeline {
    pub fn new(adapter: u32, output: u32, source: Source) -> Result<Self> {
        let mut p = Self { capture: ptr::null_mut(), encoder: ptr::null_mut(), device: ptr::null_mut(), cached_texture: ptr::null_mut(), pending_keyframe: false,
            cached_changed: false, outstanding: 0, gdi: matches!(source, Source::ScreenGdi), last_acquire: Instant::now(), seed: ptr::null_mut(), com: false, mf: false, timer: false, start: Instant::now(), next_id: 0,
            width: 0, height: 0, source_width: 0, source_height: 0, max_fps: 60, nominal_bitrate: 8_000_000, _same_thread: PhantomData };
        // The media pipeline runs on a worker thread: use the multithreaded apartment so
        // neither Media Foundation nor DXGI waits on a message queue nobody pumps.
        checked(unsafe { CoInitializeEx(ptr::null_mut(), 0x2) }, "COM initialization")?;
        p.com = true;
        checked(unsafe { MFStartup(0x0002_0070, 0) }, "Media Foundation startup")?;
        p.mf = true;
        let opened = unsafe { match source {
            Source::Screen => nm_capture_create(adapter, output, &mut p.capture),
            Source::ScreenGdi => nm_capture_create_gdi(adapter, output, &mut p.capture),
            Source::Motion(fps) => nm_capture_create_motion(fps, &mut p.capture),
        }};
        checked(opened, "open capture source")?;
        checked(unsafe { nm_capture_dimensions(p.capture, &mut p.source_width, &mut p.source_height) }, "display dimensions")?;
        (p.width, p.height) = encoded_size(p.source_width, p.source_height);
        let refresh = unsafe { nm_capture_refresh_rate(p.capture) };
        // A 59.94 Hz mode is reported as either 59 or 60 by different drivers.
        p.max_fps = if refresh < 2 { 60 } else { (if refresh == 59 { 60 } else { refresh }).min(120) };
        checked(unsafe { nm_capture_device(p.capture, &mut p.device) }, "D3D11 device")?;
        loop {
            p.nominal_bitrate = (8_000_000 * p.max_fps / 60).clamp(3_000_000, 16_000_000);
            let hr = unsafe { nm_encoder_create_scaled(p.device, p.source_width, p.source_height, p.width, p.height,
                p.max_fps, p.nominal_bitrate, &mut p.encoder) };
            if hr >= 0 { break; }
            if p.max_fps <= 60 { checked(hr, "H.264 hardware encoder")?; }
            p.max_fps = 60;
        }
        p.timer = unsafe { timeBeginPeriod(1) } == 0;
        p.start = Instant::now();
        Ok(p)
    }

    /// Poll one encoded frame, if available. Caller should call often enough to
    /// drain the asynchronous encoder before acquiring additional capture frames.
    pub fn poll(&mut self) -> Result<Option<Frame>> {
        let mut data: *mut u8 = ptr::null_mut();
        let (mut size, mut pts, mut keyframe) = (0u32, 0i64, 0i32);
        let hr = unsafe { nm_encoder_poll(self.encoder, &mut data, &mut size, &mut pts, &mut keyframe) };
        if hr == S_FALSE { return Ok(None); }
        checked(hr, "H.264 output")?;
        if data.is_null() { bail!("encoder returned a null buffer"); }
        let payload = unsafe { std::slice::from_raw_parts(data, size as usize).to_vec() };
        unsafe { CoTaskMemFree(data.cast()); }
        self.outstanding = self.outstanding.saturating_sub(1);
        self.next_id = self.next_id.checked_add(1).ok_or_else(|| anyhow::anyhow!("frame counter exhausted"))?;
        Ok(Some(Frame { id: self.next_id, pts_us: (pts.max(0) as u64) / 10, keyframe: keyframe != 0, data: payload }))
    }

    pub fn request_keyframe(&mut self) -> Result<()> {
        checked(unsafe { nm_encoder_request_keyframe(self.encoder) }, "request H.264 keyframe")?;
        self.pending_keyframe = true;
        Ok(())
    }

    pub fn restart_encoder(&mut self, bitrate: u32) -> Result<()> {
        // Keep the most recent texture, including on an unchanged desktop.
        unsafe { nm_encoder_destroy(self.encoder); }
        self.encoder = ptr::null_mut();
        checked(unsafe { nm_encoder_create_scaled(self.device, self.source_width, self.source_height,
            self.width, self.height, self.max_fps, bitrate, &mut self.encoder) }, "restart H.264 encoder")?;
        self.pending_keyframe = true;
        self.outstanding = 0;
        Ok(())
    }
    pub fn set_bitrate(&mut self, bitrate: u32) -> Result<()> {
        checked(unsafe { nm_encoder_set_bitrate(self.encoder, bitrate) }, "change H.264 bitrate")
    }

    /// Copy one desktop image into the cache through GDI. Returns false when the
    /// fallback cannot be opened, so the caller can keep waiting for duplication.
    fn seed_from_gdi(&mut self) -> Result<bool> {
        if self.seed.is_null() {
            let opened = unsafe { nm_capture_create_gdi_on(self.device, 0, 0, &mut self.seed) };
            if opened < 0 { self.seed = ptr::null_mut(); return Ok(false); }
        }
        let mut texture = ptr::null_mut();
        let captured = unsafe { nm_capture_next(self.seed, 0, &mut texture) };
        if captured < 0 { return Ok(false); }
        let copy = unsafe { nm_texture_copy(self.device, texture, &mut self.cached_texture) };
        unsafe { nm_texture_release(texture); nm_capture_release_frame(self.seed); }
        checked(copy, "cache desktop frame")?;
        Ok(true)
    }

    /// Submit one encoder input per call. A desktop that did not change repeats
    /// the cached frame when `allow_repeat` is set, which the encoder turns into
    /// a tiny skip frame: an idle desktop keeps the viewer's decoder fed, the
    /// session watchdog happy and the reported frame rate at the target value,
    /// while real desktop changes are still picked up without extra delay.
    pub fn capture_once(&mut self, timeout_ms: u32, allow_repeat: bool) -> Result<Capture> {
        if self.outstanding >= MAX_OUTSTANDING { return Ok(Capture::EncoderBusy); }
        // A frame that was captured but not yet submitted, and a forced keyframe on
        // an idle desktop, only need the cached texture. Leaving the capture object
        // alone for those keeps it out of the encoder's critical path.
        let mut fresh = self.cached_changed;
        let keyframe_only = self.pending_keyframe && !self.cached_texture.is_null();
        if !fresh && !keyframe_only {
            let throttled = self.gdi && self.last_acquire.elapsed() < GDI_INTERVAL;
            if throttled && !allow_repeat { return Ok(Capture::Unchanged); }
            if !throttled {
                let mut texture = ptr::null_mut();
                // The very first frame has to come from the desktop itself: wait for
                // it instead of probing, otherwise a static screen never produces one.
                let wait = if self.cached_texture.is_null() { timeout_ms.max(250) } else { timeout_ms };
                let hr = unsafe { nm_capture_next(self.capture, wait, &mut texture) };
                self.last_acquire = Instant::now();
                if hr == DXGI_ERROR_WAIT_TIMEOUT {
                    if self.cached_texture.is_null() {
                        // Desktop duplication only hands out frames when the screen
                        // changes, so a static desktop would never produce a picture.
                        // Seed the cache once from GDI, which always returns an image.
                        if !self.seed_from_gdi()? { return Ok(Capture::Unchanged); }
                        fresh = true;
                    } else if !allow_repeat {
                        return Ok(Capture::Unchanged);
                    }
                } else {
                    checked(hr, "acquire desktop frame")?;
                    let copy = unsafe { nm_texture_copy(self.device, texture, &mut self.cached_texture) };
                    unsafe { nm_texture_release(texture); }
                    checked(copy, "cache desktop frame")?;
                    // Hand the duplication frame back immediately: holding it across
                    // encoder work is what makes the next acquire wait on a stale frame.
                    unsafe { nm_capture_release_frame(self.capture); }
                    fresh = true;
                }
            }
        }
        let pts = self.start.elapsed().as_micros().saturating_mul(10).min(i64::MAX as u128) as i64;
        let submitted = unsafe { nm_encoder_submit(self.encoder, self.cached_texture, pts) };
        if submitted == S_FALSE { return Ok(Capture::EncoderBusy); }
        checked(submitted, "submit H.264 frame")?;
        self.outstanding = self.outstanding.saturating_add(1);
        self.cached_changed = false;
        self.pending_keyframe = false;
        Ok(if fresh { Capture::Submitted } else { Capture::Repeated })
    }
}

#[cfg(test)]
mod tests {
    use super::encoded_size;

    #[test]
    fn limits_large_desktops_without_stretching_or_odd_h264_dimensions() {
        assert_eq!(encoded_size(3840, 2160), (1920, 1080));
        assert_eq!(encoded_size(2160, 3840), (1080, 1920));
        assert_eq!(encoded_size(3440, 1440), (1920, 802));
        assert_eq!(encoded_size(1279, 719), (1278, 718));
        assert_eq!(encoded_size(1920, 1080), (1920, 1080));
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        unsafe {
            if !self.encoder.is_null() { nm_encoder_destroy(self.encoder); }
            if !self.cached_texture.is_null() { nm_texture_release(self.cached_texture); }
            if !self.seed.is_null() { nm_capture_destroy(self.seed); }
            if !self.device.is_null() { nm_device_release(self.device); }
            if !self.capture.is_null() { nm_capture_destroy(self.capture); }
            if self.mf { MFShutdown(); }
            if self.timer { timeEndPeriod(1); }
            if self.com { CoUninitialize(); }
        }
    }
}
