//! Input events for an already-authenticated, locally approved session.
use anyhow::{bail, Result};
use std::{collections::HashSet, ffi::c_void, ptr};

type Handle = *mut c_void;
unsafe extern "C" {
    fn nm_input_create(adapter: u32, output: u32, input: *mut Handle) -> i32;
    fn nm_input_mouse(input: Handle, x: u16, y: u16, action: u32) -> i32;
    fn nm_input_wheel(input: Handle, x: u16, y: u16, delta: i16) -> i32;
    fn nm_input_destroy(input: Handle);
    fn nm_scancode(scan: u16, extended: i32, down: i32) -> i32;
    fn nm_text(text: *const u16, len: u32) -> i32;
}

fn checked(hr: i32, stage: &str) -> Result<()> {
    if hr < 0 { bail!("{stage}: HRESULT 0x{:08X}", hr as u32); }
    Ok(())
}

pub struct RemoteInput { handle: Handle, buttons: [bool; 3], keys: HashSet<(u16, bool)>, x: u16, y: u16 }
// NmInput only stores display coordinates; every event is serialized by one
// session task and Win32 SendInput itself does not have thread affinity.
unsafe impl Send for RemoteInput {}

impl RemoteInput {
    pub fn new(adapter: u32, output: u32) -> Result<Self> {
        let mut handle = ptr::null_mut();
        checked(unsafe { nm_input_create(adapter, output, &mut handle) }, "initialize input")?;
        Ok(Self { handle, buttons: [false; 3], keys: HashSet::new(), x: 0, y: 0 })
    }
    pub fn mouse(&mut self, x: u16, y: u16, action: u8) -> Result<()> {
        if action > 6 { bail!("invalid mouse action"); }
        checked(unsafe { nm_input_mouse(self.handle, x, y, action as u32) }, "mouse input")?;
        self.x = x; self.y = y;
        match action { 1 => self.buttons[0] = true, 2 => self.buttons[0] = false,
            3 => self.buttons[1] = true, 4 => self.buttons[1] = false,
            5 => self.buttons[2] = true, 6 => self.buttons[2] = false, _ => {} }
        Ok(())
    }
    pub fn wheel(&mut self, x: u16, y: u16, delta: i16) -> Result<()> {
        if delta == 0 || !(-2400..=2400).contains(&delta) { bail!("invalid wheel delta"); }
        checked(unsafe { nm_input_wheel(self.handle, x, y, delta) }, "mouse wheel")?;
        self.x = x; self.y = y;
        Ok(())
    }
    pub fn scan(&mut self, scan: u16, extended: bool, down: bool) -> Result<()> {
        checked(unsafe { nm_scancode(scan, extended as i32, down as i32) }, "keyboard input")?;
        if down { self.keys.insert((scan, extended)); } else { self.keys.remove(&(scan, extended)); }
        Ok(())
    }
    pub fn text(&mut self, text: &str) -> Result<()> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        if utf16.is_empty() || utf16.len() > 1024 { bail!("invalid text length"); }
        checked(unsafe { nm_text(utf16.as_ptr(), utf16.len() as u32) }, "text input")
    }
}

impl Drop for RemoteInput {
    fn drop(&mut self) {
        for (index, held) in self.buttons.iter().enumerate() {
            if *held { unsafe { nm_input_mouse(self.handle, self.x, self.y, (index as u32) * 2 + 2); } }
        }
        for &(scan, extended) in &self.keys { unsafe { nm_scancode(scan, extended as i32, 0); } }
        unsafe { nm_input_destroy(self.handle); }
    }
}
