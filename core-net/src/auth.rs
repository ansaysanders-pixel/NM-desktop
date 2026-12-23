//! Password proof on an already-established Iroh connection.
use anyhow::{anyhow, ensure, Context, Result};
use hmac::{Hmac, Mac};
use iroh::{endpoint::{Connection, ConnectionError, ReadError, ReadExactError, RecvStream}, EndpointId};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};
use std::time::Duration;
use zeroize::Zeroizing;
use crate::rate_limit::Limiter;

const TIMEOUT: Duration = Duration::from_secs(15);
const SHARE_LEN: usize = 33;
const MAC_LEN: usize = 32;
const LABEL: &[u8] = b"EXPORTER-NM-Desktop-Auth-v1";
const LONG_MARKER: u8 = b'L';
const AUTH_REJECTED: u32 = 0x4e4d01;
type HmacSha256 = Hmac<Sha256>;

#[derive(Debug)]
pub struct Rejected;
impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("authentication rejected")
    }
}
impl std::error::Error for Rejected {}

async fn read_authentication(recv: &mut RecvStream, bytes: &mut [u8]) -> Result<()> {
    match recv.read_exact(bytes).await {
        Ok(()) => Ok(()),
        Err(ReadExactError::FinishedEarly(_)) => Err(Rejected.into()),
        Err(ReadExactError::ReadError(ReadError::ConnectionLost(ConnectionError::ApplicationClosed(close))))
            if close.error_code.into_inner() == u64::from(AUTH_REJECTED) => Err(Rejected.into()),
        Err(error) => Err(error.into()),
    }
}

pub struct LongCredential {
    pub salt: [u8; 16],
    pub key: Zeroizing<[u8; 32]>,
}

impl LongCredential {
    pub fn derive(code: &[u8], salt: [u8; 16]) -> Result<Self> {
        ensure!((8..=32).contains(&code.len()) && code.iter().all(u8::is_ascii_alphanumeric), "invalid long code");
        let mut key = Zeroizing::new([0; 32]);
        let params = argon2::Params::new(32 * 1024, 3, 1, Some(key.len()))
            .map_err(|err| anyhow!("invalid derivation settings: {err}"))?;
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(code, &salt, key.as_mut())
            .map_err(|err| anyhow!("code derivation failed: {err}"))?;
        Ok(Self { salt, key })
    }
}

fn confirmation(key: &[u8], binding: &[u8; 32], role: &[u8]) -> Result<[u8; MAC_LEN]> {
    let mut mac = HmacSha256::new_from_slice(key).map_err(|_| anyhow!("invalid MAC key"))?;
    mac.update(b"nm-desktop/auth/v1\0");
    mac.update(role);
    mac.update(binding);
    Ok(mac.finalize().into_bytes().into())
}

fn verify(key: &[u8], binding: &[u8; 32], role: &[u8], expected: &[u8]) -> Result<()> {
    let mut mac = HmacSha256::new_from_slice(key).map_err(|_| anyhow!("invalid MAC key"))?;
    mac.update(b"nm-desktop/auth/v1\0");
    mac.update(role);
    mac.update(binding);
    mac.verify_slice(expected).map_err(|_| anyhow!("authentication failed"))
}

fn channel_binding(connection: &Connection) -> Result<[u8; 32]> {
    let mut binding = [0; 32];
    connection.export_keying_material(&mut binding, LABEL, b"v1")
        .map_err(|_| anyhow!("failed to bind authentication to TLS connection"))?;
    Ok(binding)
}

/// Authenticate the initiator against the receiving peer. The returned stream
/// remains owned by this function; a subsequent stream can carry application data.
pub async fn client(connection: &Connection, local: EndpointId, code: &[u8]) -> Result<()> {
    ensure!(!code.is_empty(), "empty authentication code");
    client_for(connection, local, code, false).await
}

pub async fn client_for(connection: &Connection, local: EndpointId, code: &[u8], long: bool) -> Result<()> {
    ensure!(!code.is_empty(), "empty authentication code");
    tokio::time::timeout(TIMEOUT, client_inner(connection, local, code, long)).await
        .context("authentication timed out")?
}

async fn client_inner(connection: &Connection, local: EndpointId, code: &[u8], long: bool) -> Result<()> {
    let remote = connection.remote_id();
    let binding = channel_binding(connection)?;
    let (mut send, mut recv) = connection.open_bi().await?;
    let hardened = if long {
        send.write_all(&[LONG_MARKER]).await?;
        let mut salt = [0; 16];
        read_authentication(&mut recv, &mut salt).await?;
        let code = Zeroizing::new(code.to_vec());
        Some(tokio::task::spawn_blocking(move || LongCredential::derive(&code, salt)).await??)
    } else { None };
    let code = hardened.as_ref().map(|value| value.key.as_slice()).unwrap_or(code);
    let (state, share) = Spake2::<Ed25519Group>::start_a(
        &Password::new(code), &Identity::new(local.as_bytes()), &Identity::new(remote.as_bytes()));
    ensure!(share.len() == SHARE_LEN, "unexpected SPAKE2 share length");
    send.write_all(&share).await?;
    let mut peer_share = [0; SHARE_LEN];
    recv.read_exact(&mut peer_share).await?;
    let key = Zeroizing::new(state.finish(&peer_share).map_err(|_| anyhow!("invalid authentication share"))?);
    send.write_all(&confirmation(&key, &binding, b"client")?).await?;
    let mut proof = [0; MAC_LEN];
    read_authentication(&mut recv, &mut proof).await?;
    verify(&key, &binding, b"server", &proof).map_err(|_| Rejected)?;
    send.finish()?;
    Ok(())
}

/// Authenticate one incoming peer under shared per-peer and global limits.
pub async fn server(connection: &Connection, local: EndpointId, code: &[u8], limiter: &Limiter) -> Result<()> {
    server_with_long(connection, local, code, None, limiter).await
}

pub async fn server_with_long(connection: &Connection, local: EndpointId, code: &[u8], long: Option<&LongCredential>, limiter: &Limiter) -> Result<()> {
    ensure!(!code.is_empty(), "empty authentication code");
    let attempt = limiter.begin(connection.remote_id())
        .map_err(|_| anyhow!("authentication temporarily unavailable"))?;
    let result = tokio::time::timeout(TIMEOUT, server_inner(connection, local, code, long)).await
        .context("authentication timed out")?;
    if result.as_ref().err().is_some_and(|err| err.is::<Rejected>()) {
        connection.close(AUTH_REJECTED.into(), b"authentication rejected");
    }
    result?;
    attempt.success();
    Ok(())
}

async fn server_inner(connection: &Connection, local: EndpointId, code: &[u8], long: Option<&LongCredential>) -> Result<()> {
    let remote = connection.remote_id();
    let binding = channel_binding(connection)?;
    let (mut send, mut recv) = connection.accept_bi().await?;
    let mut peer_share = [0; SHARE_LEN];
    recv.read_exact(&mut peer_share[..1]).await?;
    let code = if peer_share[0] == LONG_MARKER {
        let long = long.ok_or(Rejected)?;
        send.write_all(&long.salt).await?;
        recv.read_exact(&mut peer_share).await?;
        long.key.as_slice()
    } else {
        recv.read_exact(&mut peer_share[1..]).await?;
        code
    };
    let (state, share) = Spake2::<Ed25519Group>::start_b(
        &Password::new(code), &Identity::new(remote.as_bytes()), &Identity::new(local.as_bytes()));
    ensure!(share.len() == SHARE_LEN, "unexpected SPAKE2 share length");
    send.write_all(&share).await?;
    let key = Zeroizing::new(state.finish(&peer_share).map_err(|_| anyhow!("invalid authentication share"))?);
    let mut proof = [0; MAC_LEN];
    recv.read_exact(&mut proof).await?;
    verify(&key, &binding, b"client", &proof).map_err(|_| Rejected)?;
    send.write_all(&confirmation(&key, &binding, b"server")?).await?;
    send.finish()?;
    send.stopped().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmation_is_bound_to_role_and_tls_session() {
        let key = [7u8; 32]; let binding = [3u8; 32];
        let proof = confirmation(&key, &binding, b"client").unwrap();
        assert!(verify(&key, &binding, b"client", &proof).is_ok());
        assert!(verify(&key, &binding, b"server", &proof).is_err());
        assert!(verify(&key, &[4u8; 32], b"client", &proof).is_err());
    }
}
