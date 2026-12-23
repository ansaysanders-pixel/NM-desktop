//! macOS identity and long-code storage for the headless CLI agent.
//! The graphical macOS app uses the Keychain through Swift; the CLI stores
//! 32-byte Iroh secrets and Argon2id long-code credentials in files created
//! with 0600 permissions and published by atomic rename.
use anyhow::{ensure, Context, Result};
use iroh::SecretKey;
use std::{fs::{self, OpenOptions}, io::{Read, Write}, os::unix::fs::{OpenOptionsExt, PermissionsExt}, path::{Path, PathBuf}};
use zeroize::{Zeroize, Zeroizing};
use crate::auth::LongCredential;

const MAX_ENCRYPTED_LEN: u64 = 64 * 1024;
const LONG_FORMAT: &[u8; 4] = b"NML1";

pub fn long_path(identity: &Path) -> PathBuf {
    identity.with_file_name("long-code.bin")
}

pub fn load_long(identity: &Path) -> Result<Option<LongCredential>> {
    let file = match fs::File::open(long_path(identity)) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).context("read long credential"),
    };
    let mut plain = Zeroizing::new(Vec::new());
    file.take(MAX_ENCRYPTED_LEN + 1).read_to_end(&mut plain)?;
    ensure!(plain.len() == 52 && &plain[..4] == LONG_FORMAT, "invalid long credential");
    let salt = plain[4..20].try_into()?;
    let mut key = Zeroizing::new([0u8; 32]);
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
    let path = long_path(identity);
    write_private(&path, &plain)?;
    Ok(())
}

pub fn clear_long(identity: &Path) -> Result<()> {
    match fs::remove_file(long_path(identity)) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err).context("clear long credential"),
    }
}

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
    let result = write_private(path, &secret);
    secret.zeroize();
    result?;
    Ok(key)
}

fn read_key(path: &Path) -> std::io::Result<SecretKey> {
    let file = fs::File::open(path)?;
    let mode = file.metadata()?.permissions().mode();
    if mode & 0o077 != 0 {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "identity file must be private (0600)"));
    }
    if file.metadata()?.len() > MAX_ENCRYPTED_LEN {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "identity file is too large"));
    }
    let mut plain = Zeroizing::new(Vec::new());
    file.take(MAX_ENCRYPTED_LEN + 1).read_to_end(&mut plain)?;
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

fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().context("file has no parent directory")?;
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".nm-private-{}-{}.tmp", std::process::id(), iroh::SecretKey::generate().public()));
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
        file.write_all(data)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = result {
        let _ = fs::remove_file(&temp);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(err).context("publish private file");
    }
    Ok(())
}
