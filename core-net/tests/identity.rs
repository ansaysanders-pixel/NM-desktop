#![cfg(windows)]
use anyhow::Result;
use nm_core_net_probe::identity::load_or_create;
use std::{fs, time::{SystemTime, UNIX_EPOCH}};

#[test]
fn identity_persists_and_corruption_fails_closed() -> Result<()> {
    let name = format!("nm-identity-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos());
    let dir = std::env::temp_dir().join(name);
    let path = dir.join("identity.bin");
    let first = load_or_create(&path)?;
    let second = load_or_create(&path)?;
    assert_eq!(first.public(), second.public());
    assert_ne!(fs::read(&path)?, first.to_bytes().to_vec());
    fs::write(&path, b"corrupted")?;
    assert!(load_or_create(&path).is_err());
    fs::remove_file(path)?;
    fs::remove_dir(dir)?;
    Ok(())
}
