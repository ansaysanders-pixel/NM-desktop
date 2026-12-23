#[cfg(windows)]
pub mod identity;
#[cfg(target_os = "macos")]
#[path = "identity_macos.rs"]
pub mod identity;
pub mod auth;
pub mod rate_limit;
pub mod video;
pub mod adaptation;
#[cfg(any(target_os = "android", target_os = "ios", target_os = "macos"))]
pub(crate) mod mobile;
#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "ios", target_os = "macos"))]
mod ios;
#[cfg(windows)]
pub mod windows_media;
#[cfg(windows)]
pub mod windows_stream;
#[cfg(windows)]
pub(crate) mod windows_capture;
#[cfg(windows)]
pub mod windows_input;
#[cfg(windows)]
pub mod windows_viewer;
#[cfg(any(windows, target_os = "android", target_os = "ios", target_os = "macos"))]
pub mod view_protocol;
#[cfg(any(target_os = "android", target_os = "ios", target_os = "macos"))]
pub mod capture_hub;
pub mod file_transfer;
pub mod clipboard;
pub mod terminal;
pub mod portmap;
pub mod totp;
pub mod audit;
pub mod sysctl;
pub mod mcp;
pub mod sync;
pub mod ota;
pub mod second_screen;
pub mod windows_display;
pub mod audio;
pub mod consent;
pub mod discovery;
pub mod keymap;
pub mod apk;
