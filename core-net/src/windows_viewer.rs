//! Windows native viewing window; must remain on its creating thread.
use anyhow::{bail, Result};
use std::{ffi::c_void, marker::PhantomData, ptr, rc::Rc};

type Handle = *mut c_void;
unsafe extern "C" {
    fn nm_viewer_create(width: u32, height: u32, allow_input: i32, viewer: *mut Handle) -> i32;
    fn nm_viewer_submit(viewer: Handle, data: *const u8, length: u32, pts: i64, keyframe: i32) -> i32;
    fn nm_viewer_resync(viewer: Handle) -> i32;
    fn nm_viewer_pump(viewer: Handle) -> i32;
    fn nm_viewer_destroy(viewer: Handle);
    fn nm_viewer_next_event(viewer: Handle, event: *mut RawEvent) -> i32;
    fn nm_viewer_set_path(viewer: Handle, text: *const std::ffi::c_char) -> i32;
    fn nm_viewer_stats(viewer: Handle, stats: *mut ViewerStats) -> i32;
}
#[repr(C)]
struct RawEvent { kind: u32, a: u32, b: u32, c: u32 }
#[repr(C)]
#[derive(Default)]
pub struct ViewerStats {
    pub decoded: u64,
    pub presented: u64,
    pub d3d11: i32,
}
pub enum InputEvent { Mouse(u16, u16, u8), Wheel(u16, u16, i16), Key(u16, bool, bool), TextUnit(u16) }
#[link(name = "ole32")]
unsafe extern "system" { fn CoInitializeEx(reserved: *mut c_void, mode: u32) -> i32; fn CoUninitialize(); }
#[link(name = "mfplat")]
unsafe extern "system" { fn MFStartup(version: u32, flags: u32) -> i32; fn MFShutdown() -> i32; }

fn check(hr: i32, stage: &str) -> Result<()> { if hr < 0 { bail!("{stage}: HRESULT 0x{:08X}", hr as u32); } Ok(()) }
pub struct Viewer { handle: Handle, com: bool, mf: bool, _same_thread: PhantomData<Rc<()>> }

impl Viewer {
    pub fn new(width: u32, height: u32, allow_input: bool) -> Result<Self> {
        let mut v = Self { handle: ptr::null_mut(), com: false, mf: false, _same_thread: PhantomData };
        check(unsafe { CoInitializeEx(ptr::null_mut(), 0) }, "COM initialization")?; v.com = true;
        check(unsafe { MFStartup(0x0002_0070, 0) }, "Media Foundation startup")?; v.mf = true;
        check(unsafe { nm_viewer_create(width, height, allow_input as i32, &mut v.handle) }, "create viewer")?;
        Ok(v)
    }
    pub fn submit(&mut self, data: &[u8], pts_us: u64, keyframe: bool) -> Result<bool> {
        if data.len() > 1024 * 1024 { bail!("encoded frame too large"); }
        let pts = pts_us.saturating_mul(10).min(i64::MAX as u64) as i64;
        let hr = unsafe { nm_viewer_submit(self.handle, data.as_ptr(), data.len() as u32, pts, keyframe as i32) };
        check(hr, "decode frame")?;
        Ok(hr != 1)
    }
    pub fn stats(&self) -> Result<ViewerStats> {
        let mut stats = ViewerStats::default();
        check(unsafe { nm_viewer_stats(self.handle, &mut stats) }, "read viewer stats")?;
        Ok(stats)
    }
    pub fn resync(&mut self) -> Result<()> {
        check(unsafe { nm_viewer_resync(self.handle) }, "reset video decoder")
    }
    pub fn pump(&mut self) -> Result<bool> {
        let hr = unsafe { nm_viewer_pump(self.handle) }; check(hr, "viewer messages")?; Ok(hr != 1)
    }
    pub fn next_event(&mut self) -> Result<Option<InputEvent>> {
        let mut event = RawEvent { kind: 0, a: 0, b: 0, c: 0 };
        let hr = unsafe { nm_viewer_next_event(self.handle, &mut event) };
        if hr == 1 { return Ok(None); }
        check(hr, "viewer input")?;
        let event = match event.kind {
            1 if event.a <= 65535 && event.b <= 65535 && event.c <= 6 => InputEvent::Mouse(event.a as u16, event.b as u16, event.c as u8),
            2 if event.a <= 255 && event.b <= 1 && event.c <= 1 => InputEvent::Key(event.a as u16, event.b != 0, event.c != 0),
            3 if event.a <= 65535 => InputEvent::TextUnit(event.a as u16),
            4 if event.a <= 65535 && event.b <= 65535 && event.c <= 65535 => InputEvent::Wheel(event.a as u16, event.b as u16, (event.c as u16) as i16),
            _ => bail!("invalid viewer input event"),
        };
        Ok(Some(event))
    }
    pub fn set_path(&mut self, text: &str) -> Result<()> {
        let text = std::ffi::CString::new(text)?;
        check(unsafe { nm_viewer_set_path(self.handle, text.as_ptr()) }, "viewer status")
    }
}

impl Drop for Viewer {
    fn drop(&mut self) { unsafe {
        if !self.handle.is_null() { nm_viewer_destroy(self.handle); }
        if self.mf { MFShutdown(); }
        if self.com { CoUninitialize(); }
    } }
}
