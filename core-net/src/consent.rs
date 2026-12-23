//! Host-side manual connection consent and trusted-peer list.
//!
//! When `NMDESK_MANUAL_CONFIRM=1`, a peer that passed SPAKE2 authentication
//! must still be approved locally before any stream is served. Coordination
//! uses small signal files beside the identity file so the native UI and
//! headless agents share one simple, auditable mechanism:
//!
//!   pending/<peer>       created while waiting for the local user
//!   allow/<peer>         written by the UI to approve
//!   deny/<peer>          written by the UI to reject
//!   trusted-peers.txt    newline-separated trusted peer EndpointIds

use anyhow::{ensure, Result};
use std::{fs, path::{Path, PathBuf}, time::{Duration, Instant}};
use tokio::time::sleep;

pub const CONSENT_TIMEOUT: Duration = Duration::from_secs(60);

fn valid_peer(peer: &str) -> bool {
    peer.len() == 64 && peer.bytes().all(|b| b.is_ascii_hexdigit())
}

fn pending_dir(dir: &Path) -> PathBuf { dir.join("pending") }
fn allow_dir(dir: &Path) -> PathBuf { dir.join("allow") }
fn deny_dir(dir: &Path) -> PathBuf { dir.join("deny") }

pub fn trusted_path(dir: &Path) -> PathBuf { dir.join("trusted-peers.txt") }

const MAX_TRUSTED_BYTES: u64 = 64 * 1024;
const MAX_TRUSTED_ENTRIES: usize = 256;

pub fn is_trusted(dir: &Path, peer: &str) -> bool {
    if !valid_peer(peer) { return false; }
    let path = trusted_path(dir);
    if fs::metadata(&path).map(|m| m.len() > MAX_TRUSTED_BYTES).unwrap_or(true) { return false; }
    fs::read_to_string(path)
        .map(|text| text.lines().any(|line| line.trim().eq_ignore_ascii_case(peer)))
        .unwrap_or(false)
}

pub fn add_trusted(dir: &Path, peer: &str) -> Result<()> {
    ensure!(valid_peer(peer), "invalid peer id");
    if is_trusted(dir, peer) { return Ok(()); }
    fs::create_dir_all(dir)?;
    let count = fs::read_to_string(trusted_path(dir)).map(|text| text.lines().filter(|l| !l.trim().is_empty()).count()).unwrap_or(0);
    ensure!(count < MAX_TRUSTED_ENTRIES, "trusted peer list is full");
    use std::io::Write;
    let mut file = fs::OpenOptions::new().create(true).append(true).open(trusted_path(dir))?;
    writeln!(file, "{peer}")?;
    Ok(())
}

pub fn remove_trusted(dir: &Path, peer: &str) -> Result<()> {
    ensure!(valid_peer(peer), "invalid peer id");
    let path = trusted_path(dir);
    if !path.exists() { return Ok(()); }
    let kept: Vec<String> = fs::read_to_string(&path)?
        .lines().map(str::trim).filter(|line| !line.eq_ignore_ascii_case(peer)).map(str::to_string).collect();
    fs::write(&path, kept.join("\n"))?;
    Ok(())
}

/// Wait for a local allow/deny decision. Returns `false` on denial or timeout.
pub async fn request(dir: &Path, peer: &str, timeout: Duration) -> Result<bool> {
    ensure!(valid_peer(peer), "invalid peer id");
    let allow = allow_dir(dir).join(peer);
    let deny = deny_dir(dir).join(peer);
    let pending = pending_dir(dir).join(peer);
    let _ = fs::create_dir_all(pending_dir(dir));
    let _ = fs::create_dir_all(allow_dir(dir));
    let _ = fs::create_dir_all(deny_dir(dir));
    let _ = fs::remove_file(&allow);
    let _ = fs::remove_file(&deny);
    fs::write(&pending, peer)?;
    let start = Instant::now();
    let decision = loop {
        if allow.exists() { break true; }
        if deny.exists() { break false; }
        if start.elapsed() >= timeout { break false; }
        sleep(Duration::from_millis(100)).await;
    };
    let _ = fs::remove_file(&pending);
    let _ = fs::remove_file(&allow);
    let _ = fs::remove_file(&deny);
    Ok(decision)
}

/// Programmatic approval from the UI (equivalent to writing `allow/<peer>`).
pub fn approve(dir: &Path, peer: &str) -> Result<()> {
    ensure!(valid_peer(peer), "invalid peer id");
    fs::create_dir_all(allow_dir(dir))?;
    fs::write(allow_dir(dir).join(peer), peer)?;
    Ok(())
}

pub fn reject(dir: &Path, peer: &str) -> Result<()> {
    ensure!(valid_peer(peer), "invalid peer id");
    fs::create_dir_all(deny_dir(dir))?;
    fs::write(deny_dir(dir).join(peer), peer)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn consent_and_trust_work() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("nm-consent-{}", iroh::SecretKey::generate().public()));
        let peer = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(!is_trusted(&dir, peer));
        add_trusted(&dir, peer)?;
        assert!(is_trusted(&dir, peer));
        remove_trusted(&dir, peer)?;
        assert!(!is_trusted(&dir, peer));
        approve(&dir, peer)?;
        // A stale approval is cleared at request start, so pre-approval must not bypass consent.
        assert!(!request(&dir, peer, Duration::from_millis(200)).await?);
        let dir_for_approve = dir.clone();
        let approve_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let _ = approve(&dir_for_approve, peer);
        });
        assert!(request(&dir, peer, Duration::from_millis(600)).await?);
        approve_task.await?;
        let dir_for_reject = dir.clone();
        let reject_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let _ = reject(&dir_for_reject, peer);
        });
        assert!(!request(&dir, peer, Duration::from_millis(600)).await?);
        reject_task.await?;
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
