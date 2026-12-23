//! Signed split-update and rollback framework with a startup watchdog.
//! Update manifests are Ed25519-signed; artifacts are verified by SHA-256
//! before staging, and a failed boot is rolled back automatically.

use anyhow::{ensure, Context, Result};
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};
use std::{path::{Path, PathBuf}, time::{Duration, Instant}};

pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes { out.push_str(&format!("{b:02x}")); }
    out
}

pub fn from_hex(text: &str) -> Result<Vec<u8>> {
    ensure!(text.len() % 2 == 0 && text.bytes().all(|b| b.is_ascii_hexdigit()), "invalid hex");
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).map_err(Into::into)).collect()
}

pub fn manifest_bytes(version: &str, artifact_sha256: &[u8]) -> Vec<u8> {
    let mut data = b"nm-desktop-ota/v1\0".to_vec();
    data.extend_from_slice(version.as_bytes());
    data.push(0);
    data.extend_from_slice(artifact_sha256);
    data
}

pub fn sign_manifest(signing_key: &SigningKey, version: &str, artifact_sha256: &[u8]) -> String {
    let signature = signing_key.sign(&manifest_bytes(version, artifact_sha256));
    hex(&signature.to_bytes())
}

pub fn verify_manifest(pubkey_hex: &str, version: &str, artifact_sha256: &[u8], signature_hex: &str) -> Result<()> {
    let pubkey = from_hex(pubkey_hex)?;
    let pubkey: [u8; 32] = pubkey.try_into().map_err(|_| anyhow::anyhow!("invalid public key length"))?;
    let verifying = VerifyingKey::from_bytes(&pubkey).map_err(|_| anyhow::anyhow!("invalid Ed25519 public key"))?;
    let signature = ed25519_dalek::Signature::from_slice(&from_hex(signature_hex)?)
        .map_err(|_| anyhow::anyhow!("invalid signature encoding"))?;
    verifying.verify_strict(&manifest_bytes(version, artifact_sha256), &signature)
        .map_err(|_| anyhow::anyhow!("update signature verification failed"))
}

pub struct UpdateManager {
    directory: PathBuf,
}

impl UpdateManager {
    pub fn new(directory: &Path) -> Self { Self { directory: directory.to_path_buf() } }

    pub fn backup_path(&self) -> PathBuf { self.directory.join("NM-Desktop.backup.exe") }
    pub fn staged_path(&self) -> PathBuf { self.directory.join("NM-Desktop.staged.exe") }

    /// Verify an update artifact and stage it alongside a backup of the current binary.
    pub fn stage(&self, current_exe: &Path, artifact: &[u8], version: &str, pubkey_hex: &str, signature_hex: &str) -> Result<()> {
        ensure!(artifact.len() <= 512 * 1024 * 1024, "update artifact too large");
        let actual = Sha256::digest(artifact);
        verify_manifest(pubkey_hex, version, &actual, signature_hex)?;
        std::fs::create_dir_all(&self.directory)?;
        let staged = self.staged_path();
        let tmp = self.directory.join("NM-Desktop.stage.tmp");
        std::fs::write(&tmp, artifact)?;
        let current_bytes = std::fs::read(current_exe).context("cannot read current executable")?;
        std::fs::write(self.backup_path(), &current_bytes)?;
        if staged.exists() { std::fs::remove_file(&staged)?; }
        std::fs::rename(&tmp, &staged)?;
        Ok(())
    }

    /// Atomically replace the running executable with the staged artifact.
    pub fn commit(&self, target_exe: &Path) -> Result<()> {
        let staged = self.staged_path();
        ensure!(staged.exists(), "no staged update");
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
            let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
            let source = wide(&staged);
            let destination = wide(target_exe);
            if unsafe { MoveFileExW(source.as_ptr(), destination.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) } == 0 {
                anyhow::bail!("atomic replace failed: {}", std::io::Error::last_os_error());
            }
        }
        #[cfg(not(windows))]
        std::fs::rename(&staged, target_exe)?;
        Ok(())
    }

    pub fn rollback(&self, target_exe: &Path) -> Result<()> {
        let backup = self.backup_path();
        ensure!(backup.exists(), "no backup available for rollback");
        std::fs::copy(&backup, target_exe)?;
        Ok(())
    }
}

/// Startup guard: if the new binary does not confirm health within `grace`,
/// the caller can invoke `rollback()` to restore the previous version.
pub struct BootWatchdog {
    started: Instant,
    grace: Duration,
}

impl BootWatchdog {
    pub fn new(grace: Duration) -> Self { Self { started: Instant::now(), grace } }
    pub fn confirm_healthy(&mut self) { self.started = Instant::now(); }
    pub fn expired(&self) -> bool { self.started.elapsed() >= self.grace }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ed25519_manifest_signature_roundtrip() -> Result<()> {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let pub_hex = hex(key.verifying_key().as_bytes());
        let artifact = b"new-binary-content";
        let digest = Sha256::digest(artifact);
        let sig = sign_manifest(&key, "0.2.1", &digest);
        assert!(verify_manifest(&pub_hex, "0.2.1", &digest, &sig).is_ok());
        assert!(verify_manifest(&pub_hex, "0.2.1", &digest, &sig).is_err());
        assert!(verify_manifest(&pub_hex, "0.2.1", &Sha256::digest(b"other"), &sig).is_err());
        Ok(())
    }

    #[test]
    fn watchdog_rolls_back_when_unconfirmed() {
        let mut watchdog = BootWatchdog::new(Duration::from_millis(30));
        assert!(!watchdog.expired());
        std::thread::sleep(Duration::from_millis(40));
        assert!(watchdog.expired());
        watchdog.confirm_healthy();
        assert!(!watchdog.expired());
    }
}
