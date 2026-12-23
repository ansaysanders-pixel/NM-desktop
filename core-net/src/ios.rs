//! C ABI for the iOS app (Swift). Each function mirrors one JNI binding in
//! `android`; see `mobile` for the protocol state. Text results are
//! NUL-terminated UTF-8 `ok:...` or `err:...`, released with `nm_core_string_free`.
use anyhow::{ensure, Context, Result};
use std::{ffi::{c_char, c_int, c_longlong, CStr, CString}, os::unix::io::FromRawFd,
    panic::{catch_unwind, AssertUnwindSafe}, ptr};
use zeroize::{Zeroize, Zeroizing};
use crate::mobile;

/// Bytes handed to the caller until `nm_core_buffer_free`.
#[repr(C)]
pub struct nm_buffer {
    pub ptr: *mut u8,
    pub len: usize,
    capacity: usize,
}

const INTERNAL_NETWORK: &str = "network core encountered an internal error";
const INTERNAL_VIEWER: &str = "viewer encountered an internal error";
const INTERNAL_TRANSFER: &str = "file transfer encountered an internal error";

fn c_text(value: &str) -> *mut c_char {
    match CString::new(value) {
        Ok(text) => text.into_raw(),
        Err(_) => CString::new("err:result contains a NUL byte").expect("static C string").into_raw(),
    }
}

fn text(result: Result<String>) -> *mut c_char {
    c_text(&match result {
        Ok(value) => format!("ok:{value}"),
        Err(err) => format!("err:{err:#}"),
    })
}

/// # Safety
/// `value` must point to a valid NUL-terminated string for the duration of the call.
unsafe fn read_str<'a>(value: *const c_char) -> Result<&'a str> {
    ensure!(!value.is_null(), "missing string argument");
    Ok(unsafe { CStr::from_ptr(value) }.to_str()?)
}

/// Moves a buffer into memory owned by the caller until `nm_core_buffer_free`.
fn new_buffer(bytes: Vec<u8>) -> *mut nm_buffer {
    let mut bytes = bytes;
    let buffer = nm_buffer { ptr: bytes.as_mut_ptr(), len: bytes.len(), capacity: bytes.capacity() };
    std::mem::forget(bytes);
    Box::into_raw(Box::new(buffer))
}

/// Hands a wiped-on-drop buffer to the caller, who wipes it on release instead.
fn take(mut bytes: Zeroizing<Vec<u8>>) -> Vec<u8> {
    std::mem::take(&mut *bytes)
}

/// Releases a string returned by this module.
///
/// # Safety
/// `text` must be NULL or a pointer from this module that has not been freed yet.
#[no_mangle]
pub unsafe extern "C" fn nm_core_string_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}

/// Releases bytes returned by this module, wiping them first.
///
/// # Safety
/// `buffer` must be NULL or a pointer from this module that has not been freed yet.
#[no_mangle]
pub unsafe extern "C" fn nm_core_buffer_free(buffer: *mut nm_buffer) {
    if buffer.is_null() { return; }
    let boxed = unsafe { Box::from_raw(buffer) };
    let mut bytes = unsafe { Vec::from_raw_parts(boxed.ptr, boxed.len, boxed.capacity) };
    bytes.zeroize();
}

/// Device ID of the node a ticket points at, without connecting to it.
///
/// # Safety
/// `ticket` must point to a valid NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nm_core_ticket_peer(ticket: *const c_char) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String> {
        mobile::ticket_peer(unsafe { read_str(ticket)? })
    })).unwrap_or_else(|_| Err(anyhow::anyhow!("ticket parser error")));
    text(result)
}

/// Argon2id credential of a long code: 16 salt bytes followed by 32 key bytes,
/// or NULL for an invalid code.
///
/// # Safety
/// `code` must point to a valid NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nm_core_derive_long(code: *const c_char) -> *mut nm_buffer {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<Zeroizing<Vec<u8>>> {
        let code = Zeroizing::new(unsafe { read_str(code)? }.to_owned());
        mobile::derive_long(&code)
    }));
    match result {
        Ok(Ok(bytes)) => new_buffer(take(bytes)),
        _ => ptr::null_mut(),
    }
}

/// Starts the endpoint. `identity` is 32 bytes, `long_code` 48 bytes or empty.
///
/// # Safety
/// `identity` must point to `identity_len` readable bytes, `long_code` to
/// `long_code_len` readable bytes, and every string to a valid NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nm_core_start(
    identity: *const u8,
    identity_len: usize,
    code: *const c_char,
    long_code: *const u8,
    long_code_len: usize,
    device_id: *const c_char,
    device_name: *const c_char,
    receive_dir: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String> {
        ensure!(!identity.is_null() && identity_len == 32, "invalid identity key");
        ensure!(long_code_len <= 1024 && (long_code_len == 0 || !long_code.is_null()), "invalid long credential");
        let secret = mobile::identity_from_bytes(unsafe { std::slice::from_raw_parts(identity, identity_len) })?;
        let code = Zeroizing::new(unsafe { read_str(code)? }.to_owned());
        ensure!((6..=32).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric()),
            "access code must be 6-32 ASCII letters or digits");
        let long_bytes = Zeroizing::new(if long_code_len == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(long_code, long_code_len) }.to_vec()
        });
        let long = mobile::long_credential_from_bytes(&long_bytes)?;
        let local_id: u64 = unsafe { read_str(device_id)? }.trim().parse().unwrap_or(0);
        let local_name = unsafe { read_str(device_name)? }.to_owned();
        let raw_dir = unsafe { read_str(receive_dir)? };
        let initial_folder = mobile::resolve_receive_folder(raw_dir)?;
        mobile::start(secret, code, long, local_id, local_name, initial_folder)
    })).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_NETWORK)));
    text(result)
}

/// Swaps the receive folder of a running endpoint; blank disables reception.
///
/// # Safety
/// `receive_dir` must point to a valid NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nm_core_set_receive_dir(receive_dir: *const c_char) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        match unsafe { read_str(receive_dir) } {
            Ok(raw) => mobile::set_receive_folder(raw).is_ok(),
            Err(_) => false,
        }
    })).unwrap_or(false)
}

/// Next host event (`viewer_connected`, `viewer_disconnected`,
/// `file_received:<size>:<name>`, `file_failed`), or NULL when none is queued.
#[no_mangle]
pub extern "C" fn nm_core_poll_host_event() -> *mut c_char {
    let event = catch_unwind(mobile::poll_host_event).unwrap_or(None);
    match event {
        Some(text) => c_text(&text),
        None => ptr::null_mut(),
    }
}

/// Round trip of an authenticated PING/PONG exchange.
///
/// # Safety
/// `ticket` and `code` must point to valid NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nm_core_ping(ticket: *const c_char, code: *const c_char, long_code: bool) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String> {
        let ticket = unsafe { read_str(ticket)? };
        let code = Zeroizing::new(unsafe { read_str(code)? }.to_owned());
        mobile::ping(ticket, &code, long_code)
    })).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_NETWORK)));
    text(result)
}

/// Sends one already opened file. The core takes ownership of `fd` and closes
/// it, whether the transfer succeeds or not.
///
/// # Safety
/// `fd` must be an open descriptor owned solely by the caller, and `ticket`,
/// `code` and `file_name` valid NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nm_core_send_file_fd(
    ticket: *const c_char,
    code: *const c_char,
    long_code: bool,
    fd: c_int,
    file_name: *const c_char,
    file_size: c_longlong,
) -> *mut c_char {
    let owned_file = if fd >= 0 { Some(unsafe { std::fs::File::from_raw_fd(fd) }) } else { None };
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String> {
        let std_file = owned_file.context("invalid file descriptor")?;
        ensure!(file_size >= 0, "invalid file size");
        let name = unsafe { read_str(file_name)? };
        let ticket = unsafe { read_str(ticket)? };
        let code = Zeroizing::new(unsafe { read_str(code)? }.to_owned());
        mobile::send_file(ticket, &code, long_code, std_file, name, file_size as u64)
    })).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_TRANSFER)));
    text(result)
}

/// Stops the endpoint and closes any open viewer session.
#[no_mangle]
pub extern "C" fn nm_core_stop() -> *mut c_char {
    text(catch_unwind(mobile::stop).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_NETWORK))))
}

/// Opens a view session; returns `width:height:allowsInput:peer:number:name`.
///
/// # Safety
/// `ticket` and `code` must point to valid NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nm_core_open_view(ticket: *const c_char, code: *const c_char, long_code: bool) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String> {
        let ticket = unsafe { read_str(ticket)? };
        let code = Zeroizing::new(unsafe { read_str(code)? }.to_owned());
        mobile::open_view(ticket, &code, long_code)
    })).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_VIEWER)));
    text(result)
}

/// Re-establishes the view session after the connection dropped.
#[no_mangle]
pub extern "C" fn nm_core_reconnect_view() -> *mut c_char {
    text(catch_unwind(mobile::reconnect_view).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_VIEWER))))
}

/// Waits briefly for the next decodable frame: `pts_us (8, big endian) |
/// keyframe (1) | encoded bytes`. NULL without an error means "nothing yet";
/// NULL with `*error` set ends the session. `error` is released with
/// `nm_core_string_free`.
///
/// # Safety
/// `error` must be NULL or point to writable memory.
#[no_mangle]
pub unsafe extern "C" fn nm_core_next_frame(error: *mut *mut c_char) -> *mut nm_buffer {
    let result = catch_unwind(mobile::next_frame).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_VIEWER)));
    match result {
        Ok(Some(data)) => new_buffer(data),
        Ok(None) => ptr::null_mut(),
        Err(err) => {
            if !error.is_null() { unsafe { *error = c_text(&err.to_string()) }; }
            ptr::null_mut()
        }
    }
}

/// Closes the view session.
#[no_mangle]
pub extern "C" fn nm_core_close_view() -> *mut c_char {
    text(catch_unwind(mobile::close_view).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_VIEWER))))
}

/// Asks the host for a fresh keyframe.
#[no_mangle]
pub extern "C" fn nm_core_request_keyframe() -> *mut c_char {
    text(catch_unwind(mobile::request_keyframe).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_VIEWER))))
}

/// action: 0 move, 1 left down, 2 left up, 3 right down, 4 right up,
/// 5 middle down, 6 middle up. Positions are normalized to 0...65535.
#[no_mangle]
pub extern "C" fn nm_core_mouse(x: c_int, y: c_int, action: c_int) -> bool {
    catch_unwind(|| mobile::mouse(x, y, action)).unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn nm_core_wheel(x: c_int, y: c_int, delta: c_int) -> bool {
    catch_unwind(|| mobile::wheel(x, y, delta)).unwrap_or(false)
}

/// `scan` is a PS/2 set 1 scan code (1...255).
#[no_mangle]
pub extern "C" fn nm_core_key(scan: c_int, extended: bool, down: bool) -> bool {
    catch_unwind(|| mobile::key(scan, extended, down)).unwrap_or(false)
}

/// UTF-8 text for the remote IME, at most 4096 bytes and 1024 UTF-16 units.
///
/// # Safety
/// `text` must point to a valid NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nm_core_text(text: *const c_char) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        match unsafe { read_str(text) } {
            Ok(value) => mobile::text(value),
            Err(_) => false,
        }
    })).unwrap_or(false)
}

/// Registers the capture size before the first frame is published.
#[no_mangle]
pub extern "C" fn nm_core_begin_capture(width: c_int, height: c_int) -> bool {
    catch_unwind(|| mobile::begin_capture(width, height)).unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn nm_core_end_capture() {
    mobile::end_capture();
}

#[no_mangle]
pub extern "C" fn nm_core_has_viewer() -> bool {
    catch_unwind(mobile::has_viewer).unwrap_or(false)
}

/// True once per keyframe the sender should produce next.
#[no_mangle]
pub extern "C" fn nm_core_take_keyframe_request() -> bool {
    catch_unwind(mobile::take_keyframe_request).unwrap_or(false)
}

/// Bit rate the encoder should target right now, in bits per second.
#[no_mangle]
pub extern "C" fn nm_core_target_bitrate() -> c_int {
    catch_unwind(mobile::target_bitrate).unwrap_or(0)
}

/// Offers one Annex B encoded frame to the connected viewer. True also when
/// nobody is watching: the frame is then accepted without being read.
///
/// # Safety
/// `data` must point to `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn nm_core_publish_video(data: *const u8, len: usize, pts: u64, keyframe: bool) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        match mobile::capture_wanted() {
            None => return false,
            Some(false) => return true,
            Some(true) => {}
        }
        let bytes: &[u8] = if len == 0 {
            &[]
        } else {
            if data.is_null() || len > 1024 * 1024 { return false; }
            unsafe { std::slice::from_raw_parts(data, len) }
        };
        mobile::publish_video(bytes, pts, keyframe)
    })).unwrap_or(false)
}

/// Allows or revokes remote input for the current and future viewers.
#[no_mangle]
pub extern "C" fn nm_core_allow_control(allowed: bool) -> bool {
    catch_unwind(|| mobile::allow_control(allowed)).unwrap_or(false)
}

/// Next remote input message, or NULL when the queue is empty.
#[no_mangle]
pub extern "C" fn nm_core_poll_control() -> *mut nm_buffer {
    match catch_unwind(mobile::poll_control).unwrap_or(None) {
        Some(bytes) => new_buffer(take(bytes)),
        None => ptr::null_mut(),
    }
}

/// Selected path of the open session, e.g. `NMV2 P2P RTT 12 ms`.
#[no_mangle]
pub extern "C" fn nm_core_path_info() -> *mut c_char {
    text(catch_unwind(mobile::path_info).unwrap_or_else(|_| Err(anyhow::anyhow!(INTERNAL_NETWORK))))
}

/// Checks presence of recently connected partners. `tickets` holds one endpoint
/// ticket per line; returns `ok:1|0|...` in the same order.
///
/// # Safety
/// `tickets` must point to a valid NUL-terminated string for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn nm_core_probe_tickets(tickets: *const c_char) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String> {
        let raw = unsafe { read_str(tickets)? };
        let list: Vec<String> = raw.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect();
        let flags = mobile::probe_tickets(&list)?;
        Ok(flags.iter().map(|online| if *online { "1" } else { "0" }).collect::<Vec<_>>().join("|"))
    })).unwrap_or_else(|_| Err(anyhow::anyhow!("{INTERNAL_NETWORK}")));
    text(result)
}
