//! Windows display enumeration and adapter/output selection.
//! Maps DXGI adapter/output indices used by the capture and input engines to
//! human-readable monitor names and geometry.

use anyhow::{ensure, Result};
#[cfg(windows)]
use std::ffi::c_void;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayInfo {
    pub adapter: u32,
    pub output: u32,
    pub name: String,
    pub primary: bool,
    pub width: u32,
    pub height: u32,
}

impl DisplayInfo {
    pub fn key(&self) -> String { format!("{}:{}", self.adapter, self.output) }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.adapter.to_be_bytes());
        out.extend_from_slice(&self.output.to_be_bytes());
        out.push(u8::from(self.primary));
        out.extend_from_slice(&self.width.to_be_bytes());
        out.extend_from_slice(&self.height.to_be_bytes());
        let name = self.name.as_bytes();
        out.push(name.len().min(u8::MAX as usize) as u8);
        out.extend_from_slice(&name[..name.len().min(u8::MAX as usize)]);
        out
    }
}

pub fn parse_selection(value: &str) -> Result<(u32, u32)> {
    let mut parts = value.split(':');
    let adapter = parts.next().unwrap_or("").parse::<u32>()?;
    let output = parts.next().unwrap_or("").parse::<u32>()?;
    ensure!(parts.next().is_none() && adapter < 64 && output < 64, "invalid display selection");
    Ok((adapter, output))
}

pub fn selection_from_env() -> Option<(u32, u32)> {
    std::env::var("NMDESK_DISPLAY").ok().and_then(|v| parse_selection(&v).ok())
}

#[cfg(windows)]
pub fn enumerate() -> Result<Vec<DisplayInfo>> {
    use std::ptr;
    type WChar = u16;
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DisplayDeviceW {
        cb: u32,
        device_name: [WChar; 32],
        device_string: [WChar; 128],
        flags: u32,
        device_key: [WChar; 128],
    }
    unsafe extern "system" {
        fn EnumDisplayDevicesW(lp_device: *const WChar, i_dev_num: u32, lp_display_device: *mut DisplayDeviceW, dw_flags: u32) -> i32;
        fn EnumDisplaySettingsW(lp_device_name: *const WChar, i_mode_num: u32, lp_dev_mode: *mut c_void) -> i32;
    }
    const DISPLAY_DEVICE_ATTACHED_TO_DESKTOP: u32 = 0x1;
    const DISPLAY_DEVICE_PRIMARY_DEVICE: u32 = 0x4;
    const ENUM_CURRENT_SETTINGS: u32 = u32::MAX;
    #[repr(C, align(4))]
    struct DevModeW { fields: [u8; 220] }

    let mut result = Vec::new();
    unsafe {
        let mut adapter = 0u32;
        loop {
            let mut device = DisplayDeviceW { cb: std::mem::size_of::<DisplayDeviceW>() as u32,
                device_name: [0; 32], device_string: [0; 128], flags: 0, device_key: [0; 128] };
            if EnumDisplayDevicesW(ptr::null(), adapter, &mut device, 0) == 0 { break; }
            if device.flags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0 {
                let mut output = 0u32;
                loop {
                    let mut monitor = DisplayDeviceW { cb: std::mem::size_of::<DisplayDeviceW>() as u32,
                        device_name: [0; 32], device_string: [0; 128], flags: 0, device_key: [0; 128] };
                    if EnumDisplayDevicesW(device.device_name.as_ptr(), output, &mut monitor, 0) == 0 { break; }
                    let mut mode = DevModeW { fields: [0; 220] };
                    let ok = EnumDisplaySettingsW(device.device_name.as_ptr(), ENUM_CURRENT_SETTINGS,
                        &mut mode as *mut _ as *mut c_void) != 0;
                    let name: String = String::from_utf16_lossy(&monitor.device_string)
                        .trim_end_matches('\0').to_string();
                    let name = if name.is_empty() {
                        String::from_utf16_lossy(&device.device_string).trim_end_matches('\0').to_string()
                    } else { name };
                    // DEVMODEW: dmPelsWidth @ 174, dmPelsHeight @ 178
                    let (width, height) = if ok && mode.fields.len() >= 182 {
                        let f = &mode.fields;
                        (u32::from_ne_bytes([f[174], f[175], f[176], f[177]]),
                         u32::from_ne_bytes([f[178], f[179], f[180], f[181]]))
                    } else { (0, 0) };
                    result.push(DisplayInfo {
                        adapter, output, name,
                        primary: monitor.flags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0,
                        width, height,
                    });
                    output += 1;
                }
            }
            adapter += 1;
            if adapter >= 64 { break; }
        }
    }
    Ok(result)
}

#[cfg(not(windows))]
pub fn enumerate() -> Result<Vec<DisplayInfo>> { Ok(Vec::new()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_parses_and_rejects_invalid() {
        assert_eq!(parse_selection("0:1").unwrap(), (0, 1));
        assert!(parse_selection("64:0").is_err());
        assert!(parse_selection("0:0:0").is_err());
        assert!(parse_selection("a:b").is_err());
    }

    #[test]
    fn display_info_encodes_key() {
        let info = DisplayInfo { adapter: 1, output: 2, name: "Monitor".into(), primary: false, width: 1920, height: 1080 };
        assert_eq!(info.key(), "1:2");
        assert_eq!(DisplayInfo::encode(&info)[..8], [0, 0, 0, 1, 0, 0, 0, 2]);
    }
}
