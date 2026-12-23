use anyhow::{Context, Result};
use std::path::PathBuf;

fn main() -> Result<()> {
    let path = std::env::args_os().nth(1).map(PathBuf::from)
        .context("usage: identity <encrypted-identity-file>")?;
    let key = nm_core_net_probe::identity::load_or_create(&path)?;
    println!("{}", key.public());
    Ok(())
}
