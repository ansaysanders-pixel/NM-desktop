//! Android JNI bindings for the authenticated remote control & file transfer endpoint.
//! Argument marshalling only; see `mobile` for the protocol state.
use anyhow::{anyhow, ensure, Context, Result};
use jni::{objects::{GlobalRef, JByteArray, JClass, JObject, JString}, sys::{jboolean, jbyteArray, jint, jlong, jstring}, JNIEnv};
use std::{os::unix::io::FromRawFd, sync::{Mutex, OnceLock}};
use zeroize::Zeroizing;
use crate::mobile;

static CONTEXT: OnceLock<GlobalRef> = OnceLock::new();
static CONTEXT_INIT: Mutex<()> = Mutex::new(());

fn install_context(env: &mut JNIEnv, context: JObject) -> Result<()> {
    let _guard = CONTEXT_INIT.lock().map_err(|_| anyhow!("Android context unavailable"))?;
    if CONTEXT.get().is_some() { return Ok(()); }
    let mut unowned = unsafe { jni22::EnvUnowned::from_raw(env.get_raw().cast()) };
    let context_ptr = context.as_raw();
    match unowned.with_env(|env22| {
        let context_for_verifier = unsafe { jni22::objects::JObject::from_raw(env22, context_ptr.cast()) };
        rustls_platform_verifier::android::init_with_env(env22, context_for_verifier)
    }).into_outcome() {
        jni22::Outcome::Ok(()) => {},
        jni22::Outcome::Err(e) => return Err(anyhow!("Android TLS verifier initialization failed: {e}")),
        jni22::Outcome::Panic(_) => return Err(anyhow!("Android TLS verifier initialization panicked")),
    }
    let vm = env.get_java_vm()?;
    let global = env.new_global_ref(context)?;
    if CONTEXT.set(global).is_ok() {
        let context = CONTEXT.get().context("missing global Android context")?;
        unsafe { iroh::dns::install_android_jni_context(vm.get_java_vm_pointer().cast(), context.as_obj().as_raw().cast()); }
    }
    Ok(())
}

fn response(env: &mut JNIEnv, result: Result<String>) -> jstring {
    let text = match result { Ok(value) => format!("ok:{value}"), Err(err) => format!("err:{err:#}") };
    match env.new_string(text) { Ok(s) => s.into_raw(), Err(_) => std::ptr::null_mut() }
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_ticketPeer(
    mut env: JNIEnv, _class: JClass, ticket: JString,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String> {
        let raw = String::from(env.get_string(&ticket)?);
        mobile::ticket_peer(&raw)
    })).unwrap_or_else(|_| Err(anyhow!("ticket parser error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_deriveLong(
    mut env: JNIEnv, _class: JClass, code: JString,
) -> jbyteArray {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Zeroizing<Vec<u8>>> {
        let code = Zeroizing::new(String::from(env.get_string(&code)?));
        mobile::derive_long(&code)
    }));
    if let Ok(Ok(bytes)) = result {
        if let Ok(value) = env.byte_array_from_slice(&bytes) { return value.into_raw(); }
    }
    std::ptr::null_mut()
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_start(
    mut env: JNIEnv,
    _class: JClass,
    context: JObject,
    key: JByteArray,
    code: JString,
    long: JByteArray,
    device_id: JString,
    device_name: JString,
    receive_dir: JString,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String> {
        install_context(&mut env, context)?;
        let key_bytes = Zeroizing::new(env.convert_byte_array(key)?);
        let secret = mobile::identity_from_bytes(&key_bytes)?;
        let code = Zeroizing::new(String::from(env.get_string(&code)?));
        ensure!((6..=32).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric()), "access code must be 6-32 ASCII letters or digits");
        let long_bytes = Zeroizing::new(env.convert_byte_array(long)?);
        let long = mobile::long_credential_from_bytes(&long_bytes)?;
        let local_id: u64 = String::from(env.get_string(&device_id)?).trim().parse().unwrap_or(0);
        let local_name = String::from(env.get_string(&device_name)?);
        let raw_dir = String::from(env.get_string(&receive_dir)?);
        let initial_folder = mobile::resolve_receive_folder(&raw_dir)?;
        mobile::start(secret, code, long, local_id, local_name, initial_folder)
    })).unwrap_or_else(|_| Err(anyhow!("network core encountered an internal error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_setReceiveDir(
    mut env: JNIEnv, _class: JClass, receive_dir: JString,
) -> jboolean {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> u8 {
        let Ok(raw) = env.get_string(&receive_dir) else { return 0; };
        u8::from(mobile::set_receive_folder(&String::from(raw)).is_ok())
    })).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_pollHostEvent(
    env: JNIEnv, _class: JClass,
) -> jstring {
    let event = std::panic::catch_unwind(|| mobile::poll_host_event()).unwrap_or(None);
    match event {
        Some(text) => env.new_string(text).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut()),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_ping(
    mut env: JNIEnv, _class: JClass, ticket: JString, code: JString, long: jboolean,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String> {
        let ticket = String::from(env.get_string(&ticket)?);
        let code = Zeroizing::new(String::from(env.get_string(&code)?));
        mobile::ping(&ticket, &code, long != 0)
    })).unwrap_or_else(|_| Err(anyhow!("network core encountered an internal error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_probeTickets(
    mut env: JNIEnv, _class: JClass, tickets: JString,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String> {
        let raw = String::from(env.get_string(&tickets)?);
        let list: Vec<String> = raw.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect();
        let flags = mobile::probe_tickets(&list)?;
        Ok(flags.iter().map(|online| if *online { "1" } else { "0" }).collect::<Vec<_>>().join("|"))
    })).unwrap_or_else(|_| Err(anyhow!("network core encountered an internal error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_sendFileFd(
    mut env: JNIEnv,
    _class: JClass,
    ticket: JString,
    code: JString,
    long: jboolean,
    fd: jint,
    file_name: JString,
    file_size: jlong,
) -> jstring {
    let owned_file = if fd >= 0 {
        Some(unsafe { std::fs::File::from_raw_fd(fd) })
    } else {
        None
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String> {
        let std_file = owned_file.context("invalid file descriptor")?;
        ensure!(file_size >= 0, "invalid file size");
        let name = String::from(env.get_string(&file_name)?);
        let ticket = String::from(env.get_string(&ticket)?);
        let code = Zeroizing::new(String::from(env.get_string(&code)?));
        mobile::send_file(&ticket, &code, long != 0, std_file, &name, file_size as u64)
    })).unwrap_or_else(|_| Err(anyhow!("file transfer encountered an internal error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_stop(mut env: JNIEnv, _class: JClass) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mobile::stop()))
        .unwrap_or_else(|_| Err(anyhow!("network core encountered an internal error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_openView(
    mut env: JNIEnv, _class: JClass, ticket: JString, code: JString, long: jboolean,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String> {
        let ticket = String::from(env.get_string(&ticket)?);
        let code = Zeroizing::new(String::from(env.get_string(&code)?));
        mobile::open_view(&ticket, &code, long != 0)
    })).unwrap_or_else(|_| Err(anyhow!("viewer encountered an internal error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_reconnectView(mut env: JNIEnv, _class: JClass) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mobile::reconnect_view()))
        .unwrap_or_else(|_| Err(anyhow!("viewer encountered an internal error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_nextFrame(mut env: JNIEnv, _class: JClass) -> jbyteArray {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mobile::next_frame()))
        .unwrap_or_else(|_| Err(anyhow!("viewer encountered an internal error")));
    match result {
        Ok(Some(data)) => env.byte_array_from_slice(&data).map(|v| v.into_raw()).unwrap_or(std::ptr::null_mut()),
        Ok(None) => std::ptr::null_mut(),
        Err(err) => { let _ = env.throw_new("java/lang/IllegalStateException", err.to_string()); std::ptr::null_mut() }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_closeView(mut env: JNIEnv, _class: JClass) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mobile::close_view()))
        .unwrap_or_else(|_| Err(anyhow!("viewer encountered an internal error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_requestKeyframe(mut env: JNIEnv, _class: JClass) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mobile::request_keyframe()))
        .unwrap_or_else(|_| Err(anyhow!("viewer encountered an internal error")));
    response(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_mouse(_env: JNIEnv, _class: JClass, x: jint, y: jint, action: jint) -> jboolean {
    std::panic::catch_unwind(|| u8::from(mobile::mouse(x, y, action))).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_wheel(_env: JNIEnv, _class: JClass, x: jint, y: jint, delta: jint) -> jboolean {
    std::panic::catch_unwind(|| u8::from(mobile::wheel(x, y, delta))).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_key(_env: JNIEnv, _class: JClass, scan: jint, extended: jboolean, down: jboolean) -> jboolean {
    std::panic::catch_unwind(|| u8::from(mobile::key(scan, extended != 0, down != 0))).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_text(mut env: JNIEnv, _class: JClass, text: JString) -> jboolean {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(value) = env.get_string(&text) else { return 0; };
        let value = Zeroizing::new(String::from(value));
        u8::from(mobile::text(&value))
    })).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_beginCapture(_env: JNIEnv, _class: JClass, width: jint, height: jint) -> jboolean {
    std::panic::catch_unwind(|| u8::from(mobile::begin_capture(width, height))).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_endCapture(_env: JNIEnv, _class: JClass) {
    mobile::end_capture();
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_hasViewer(_env: JNIEnv, _class: JClass) -> jboolean {
    std::panic::catch_unwind(|| u8::from(mobile::has_viewer())).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_takeKeyframeRequest(_env: JNIEnv, _class: JClass) -> jboolean {
    std::panic::catch_unwind(|| u8::from(mobile::take_keyframe_request())).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_targetBitrate(_env: JNIEnv, _class: JClass) -> jint {
    std::panic::catch_unwind(|| mobile::target_bitrate()).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_publishVideo(env: JNIEnv, _class: JClass, data: JByteArray, pts: jlong, keyframe: jboolean) -> jboolean {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if pts < 0 { return 0; }
        match mobile::capture_wanted() {
            None => return 0,
            Some(false) => return 1,
            Some(true) => {}
        }
        let Ok(bytes) = env.convert_byte_array(data) else { return 0; };
        u8::from(mobile::publish_video(&bytes, pts as u64, keyframe != 0))
    })).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_allowControl(_env: JNIEnv, _class: JClass, allowed: jboolean) -> jboolean {
    std::panic::catch_unwind(|| u8::from(mobile::allow_control(allowed != 0))).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_pollControl(env: JNIEnv, _class: JClass) -> jbyteArray {
    let result = std::panic::catch_unwind(|| mobile::poll_control()).unwrap_or(None);
    match result {
        Some(data) => { let array = env.byte_array_from_slice(&data).map(|v| v.into_raw()).unwrap_or(std::ptr::null_mut()); array },
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_nmdesktop_app_NativeCore_pathInfo(mut env: JNIEnv, _class: JClass) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mobile::path_info()))
        .unwrap_or_else(|_| Err(anyhow!("network core encountered an internal error")));
    response(&mut env, result)
}
