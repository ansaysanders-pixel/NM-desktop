//! RFC 6238 TOTP one-time codes for host verification.
//! Uses HMAC-SHA256 with a 30-second step and 6 digits by default.

use anyhow::{ensure, Result};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_STEP: u64 = 30;
pub const DEFAULT_DIGITS: u32 = 6;
const MAX_SKEW: u64 = 1;

type HmacSha256 = Hmac<Sha256>;

pub fn generate_secret() -> String {
    let bytes = iroh::SecretKey::generate().to_bytes();
    let mut hex = String::with_capacity(32);
    for byte in &bytes[..16] { hex.push_str(&format!("{byte:02x}")); }
    hex
}

pub fn parse_secret(hex: &str) -> Result<Vec<u8>> {
    ensure!(hex.len() >= 32 && hex.len() % 2 == 0 && hex.bytes().all(|b| b.is_ascii_hexdigit()), "invalid TOTP secret");
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(Into::into)).collect()
}

pub fn code_at(secret: &[u8], unix_seconds: u64, step: u64, digits: u32) -> Result<String> {
    ensure!(!secret.is_empty() && step > 0 && (4..=10).contains(&digits), "invalid TOTP parameters");
    let counter = unix_seconds / step;
    let mut mac = HmacSha256::new_from_slice(secret)?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[31] & 0x0f) as usize;
    let binary = u32::from_be_bytes([digest[offset] & 0x7f, digest[offset + 1], digest[offset + 2], digest[offset + 3]]);
    Ok(format!("{:0width$}", binary % 10u32.pow(digits), width = digits as usize))
}

pub fn current_code(secret: &[u8]) -> Result<String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    code_at(secret, now, DEFAULT_STEP, DEFAULT_DIGITS)
}

pub fn verify(secret: &[u8], candidate: &str) -> Result<bool> {
    if candidate.len() != DEFAULT_DIGITS as usize || !candidate.bytes().all(|b| b.is_ascii_digit()) { return Ok(false); }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let step = now / DEFAULT_STEP;
    for delta in 0..=MAX_SKEW {
        for offset in [None, Some(step.saturating_sub(delta)), Some(step + delta)] {
            if let Some(tick) = offset {
                if code_at(secret, tick * DEFAULT_STEP, DEFAULT_STEP, DEFAULT_DIGITS)? == candidate {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_sha256_totp_is_stable_and_step_aligned() -> Result<()> {
        let secret = b"12345678901234567890";
        let first = code_at(secret, 0, 30, 6)?;
        assert_eq!(first.len(), 6);
        assert_eq!(first, code_at(secret, 29, 30, 6)?);
        assert_ne!(first, code_at(secret, 30, 30, 6)?);
        let eight = code_at(secret, 1_111_111_109, 30, 8)?;
        assert_eq!(eight.len(), 8);
        Ok(())
    }

    #[test]
    fn secret_generation_and_verification() -> Result<()> {
        let secret = parse_secret(&generate_secret())?;
        let code = current_code(&secret)?;
        assert_eq!(code.len(), 6);
        assert!(verify(&secret, &code)?);
        if code != "000000" { assert!(!verify(&secret, "000000")?); }
        Ok(())
    }
}
