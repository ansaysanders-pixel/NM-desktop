//! Windows user-bound Iroh identity storage.
use anyhow::{bail, ensure, Context, Result};
use iroh::SecretKey;
use std::{fs::{self, OpenOptions}, io::{Read, Write}, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
}, Storage::FileSystem::{MoveFileExW, MoveFileW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH}};
use zeroize::{Zeroize, Zeroizing};
use crate::auth::LongCredential;

const MAX_ENCRYPTED_LEN: u64 = 64 * 1024;
const LONG_FORMAT: &[u8; 4] = b"NML1";

pub fn long_path(identity: &Path) -> std::path::PathBuf {
    identity.with_file_name("long-code.bin")
}

pub fn load_long(identity: &Path) -> Result<Option<LongCredential>> {
    let file = match fs::File::open(long_path(identity)) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).context("read long credential"),
    };
    let mut encrypted = Vec::new();
    file.take(MAX_ENCRYPTED_LEN + 1).read_to_end(&mut encrypted)?;
    ensure!(encrypted.len() as u64 <= MAX_ENCRYPTED_LEN, "long credential too large");
    let plain = Zeroizing::new(unprotect(&encrypted)?);
    ensure!(plain.len() == 52 && &plain[..4] == LONG_FORMAT, "invalid long credential");
    let salt = plain[4..20].try_into()?;
    let mut key = Zeroizing::new([0; 32]);
    key.copy_from_slice(&plain[20..]);
    Ok(Some(LongCredential { salt, key }))
}

pub fn store_long(identity: &Path, code: &[u8]) -> Result<()> {
    let secret = SecretKey::generate();
    let random = Zeroizing::new(secret.to_bytes());
    let credential = LongCredential::derive(code, random[..16].try_into()?)?;
    let mut plain = Zeroizing::new(Vec::with_capacity(52));
    plain.extend_from_slice(LONG_FORMAT);
    plain.extend_from_slice(&credential.salt);
    plain.extend_from_slice(credential.key.as_slice());
    let encrypted = protect(&plain)?;
    let path = long_path(identity);
    let parent = path.parent().context("credential directory unavailable")?;
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".nm-long-{}.tmp", secret.public()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let result = file.write_all(&encrypted).and_then(|()| file.sync_all());
    drop(file);
    let publish = result.and_then(|()| {
        let wide = |value: &Path| value.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let source = wide(&temp);
        let target = wide(&path);
        if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    });
    if publish.is_err() { let _ = fs::remove_file(&temp); }
    publish.context("save long credential")
}

pub fn clear_long(identity: &Path) -> Result<()> {
    match fs::remove_file(long_path(identity)) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err).context("clear long credential"),
    }
}

/// Creates a new identity only if the file doesn't exist. Corruption or inability
/// to decrypt fails closed: a new identity is never silently substituted.
pub fn load_or_create(path: &Path) -> Result<SecretKey> {
    match read_key(path) {
        Ok(key) => return Ok(key),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {},
        Err(err) => return Err(err).context("read existing identity"),
    }
    let parent = path.parent().context("identity path has no parent")?;
    fs::create_dir_all(parent).context("create identity directory")?;
    let key = SecretKey::generate();
    let mut secret = key.to_bytes();
    let encrypted = protect(&secret);
    secret.zeroize();
    let encrypted = encrypted?;

    // Write and flush a unique sibling first. MoveFileW is a same-volume,
    // no-replace rename, so a crash cannot publish a partially written identity.
    let temp = parent.join(format!(".nm-identity-{}.tmp", key.public()));
    let write_result = (|| -> Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
        file.write_all(&encrypted).context("write encrypted identity")?;
        file.sync_all().context("flush encrypted identity")?;
        Ok(())
    })();
    if let Err(err) = write_result { let _ = fs::remove_file(&temp); return Err(err); }
    let source: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { MoveFileW(source.as_ptr(), destination.as_ptr()) } != 0 {
        Ok(key)
    } else {
        let error = std::io::Error::last_os_error();
        let _ = fs::remove_file(&temp);
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            read_key(path).context("read concurrently created identity")
        } else { Err(error).context("publish encrypted identity") }
    }
}

fn read_key(path: &Path) -> std::io::Result<SecretKey> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > MAX_ENCRYPTED_LEN {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "identity file is too large"));
    }
    let mut encrypted = Vec::new();
    file.take(MAX_ENCRYPTED_LEN + 1).read_to_end(&mut encrypted)?;
    if encrypted.len() as u64 > MAX_ENCRYPTED_LEN {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "identity file is too large"));
    }
    let mut plain = unprotect(&encrypted).map_err(std::io::Error::other)?;
    if plain.len() != 32 {
        plain.zeroize();
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid identity key length"));
    }
    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&plain);
    plain.zeroize();
    let key = SecretKey::from_bytes(&bytes);
    bytes.zeroize();
    Ok(key)
}

fn protect(data: &[u8]) -> Result<Vec<u8>> { dpapi(data, true) }
fn unprotect(data: &[u8]) -> Result<Vec<u8>> { dpapi(data, false) }

fn dpapi(data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let len = u32::try_from(data.len()).context("DPAPI input too large")?;
    let input = CRYPT_INTEGER_BLOB { cbData: len, pbData: data.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: ptr::null_mut() };
    // DPAPI returns a LocalAlloc buffer, which is always released below.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(&input, ptr::null(), ptr::null(), ptr::null(), ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, ptr::null_mut(), ptr::null(), ptr::null(), ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        }
    };
    if ok == 0 { return Err(std::io::Error::last_os_error()).context("Windows DPAPI"); }
    if output.pbData.is_null() { bail!("DPAPI returned an empty buffer"); }
    let bytes = unsafe { std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize) };
    let result = bytes.to_vec();
    if !encrypt { bytes.zeroize(); }
    unsafe { LocalFree(output.pbData.cast()); }
    Ok(result)
}
