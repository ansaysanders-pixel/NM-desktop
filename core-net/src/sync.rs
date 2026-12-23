//! End-to-end encrypted configuration synchronization (AES-256-GCM).
//!
//! Device notes, starred flags, groups, quality/theme preferences and relay
//! bookmarks are encrypted with a key derived by Argon2id from a user-chosen
//! passphrase before being exported to a file or clipboard. The relay or
//! transport never sees plaintext.

use anyhow::{ensure, Context, Result};
use aes_gcm::{aead::{Aead, KeyInit, Payload}, Aes256Gcm, Nonce};
use std::path::Path;

const MAGIC: &[u8; 4] = b"NMS1";
const NONCE_LEN: usize = 12;

pub struct SyncVault {
    key: [u8; 32],
}

impl SyncVault {
    /// Derive a 256-bit key from a passphrase and a fixed domain salt.
    pub fn from_passphrase(passphrase: &str) -> Result<Self> {
        ensure!(passphrase.len() >= 8, "sync passphrase must be at least 8 characters");
        let mut key = [0u8; 32];
        let params = argon2::Params::new(32 * 1024, 3, 1, Some(key.len()))
            .map_err(|err| anyhow::anyhow!("invalid derivation settings: {err}"))?;
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(passphrase.as_bytes(), b"nmdesktop-sync-v1", &mut key)
            .map_err(|err| anyhow::anyhow!("key derivation failed: {err}"))?;
        Ok(Self { key })
    }

    pub fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let cipher = Aes256Gcm::new_from_slice(&self.key)?;
        let key = iroh::SecretKey::generate().to_bytes();
        let mut nonce_bytes = [0u8; NONCE_LEN];
        nonce_bytes.copy_from_slice(&key[..NONCE_LEN]);
        let ciphertext = cipher.encrypt(Nonce::from_slice(&nonce_bytes), Payload { msg: plaintext, aad: MAGIC })
            .map_err(|_| anyhow::anyhow!("encryption failed"))?;
        let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + ciphertext.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    pub fn decrypt(&self, packet: &[u8]) -> Result<Vec<u8>> {
        ensure!(packet.len() > MAGIC.len() + NONCE_LEN && &packet[..4] == MAGIC, "invalid sync packet");
        let cipher = Aes256Gcm::new_from_slice(&self.key)?;
        cipher.decrypt(Nonce::from_slice(&packet[4..4 + NONCE_LEN]), Payload { msg: &packet[4 + NONCE_LEN..], aad: MAGIC })
            .map_err(|_| anyhow::anyhow!("sync passphrase incorrect or packet tampered"))
    }

    pub fn export_file(&self, path: &Path, plaintext: &[u8]) -> Result<usize> {
        let packet = self.encrypt(plaintext)?;
        std::fs::write(path, &packet)?;
        Ok(packet.len())
    }

    pub fn import_file(&self, path: &Path) -> Result<Vec<u8>> {
        let packet = std::fs::read(path).context("cannot read sync package")?;
        self.decrypt(&packet)
    }

    pub fn export_base64(&self, plaintext: &[u8]) -> Result<String> {
        Ok(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, self.encrypt(plaintext)?))
    }

    pub fn import_base64(&self, text: &str) -> Result<Vec<u8>> {
        let trimmed = text.trim();
        ensure!(trimmed.len() <= 16 * 1024 * 1024, "sync package too large");
        let packet = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, trimmed)
            .context("invalid base64 sync package")?;
        self.decrypt(&packet)
    }
}

impl Drop for SyncVault {
    fn drop(&mut self) { self.key.fill(0); }
}

/// Merge two newline-delimited preference snapshots, keeping local values for
/// keys that exist locally and adding remote-only keys.
pub fn merge_snapshots(local: &str, remote: &str) -> String {
    let mut keys: Vec<&str> = Vec::new();
    let mut merged = std::collections::BTreeMap::new();
    for line in local.lines().chain(remote.lines()) {
        if let Some((key, _)) = line.split_once('=') {
            if !keys.contains(&key) { keys.push(key); }
            merged.entry(key.to_string()).or_insert_with(|| line.to_string());
        }
    }
    keys.into_iter().filter_map(|k| merged.get(k).cloned()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_roundtrip_and_tamper_detection() -> Result<()> {
        let vault = SyncVault::from_passphrase("strong-passphrase")?;
        let payload = b"quality=ultra\ntheme=dark\nstar=4829153074";
        let packet = vault.encrypt(payload)?;
        assert!(!packet.windows(9).any(|w| w == b"quality=u"));
        assert_eq!(vault.decrypt(&packet)?, payload);
        let mut tampered = packet.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(vault.decrypt(&tampered).is_err());
        let wrong = SyncVault::from_passphrase("other-passphrase")?;
        assert!(wrong.decrypt(&packet).is_err());
        Ok(())
    }

    #[test]
    fn base64_and_merge_work() -> Result<()> {
        let vault = SyncVault::from_passphrase("strong-passphrase")?;
        let encoded = vault.export_base64(b"theme=light\nquality=auto")?;
        assert_eq!(vault.import_base64(&encoded)?, b"theme=light\nquality=auto");
        assert_eq!(merge_snapshots("a=1\nb=2", "b=9\nc=3"), "a=1\nb=2\nc=3");
        Ok(())
    }
}
