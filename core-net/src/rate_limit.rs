//! In-memory admission limits. State is reset at process restart.
use iroh::EndpointId;
use std::{collections::HashMap, sync::{Arc, Mutex}, time::{Duration, Instant}};

const MAX_PEERS: usize = 4096;
const MAX_ACTIVE: usize = 16;
const MAX_FAILURES: u8 = 5;
const LOCK_TIME: Duration = Duration::from_secs(15 * 60);
const PEER_IDLE: Duration = Duration::from_secs(30 * 60);
const GLOBAL_BURST: f64 = 20.0;
const GLOBAL_RATE: f64 = 1.0;

#[derive(Default)]
struct Peer { failures: u8, active: bool, locked_until: Option<Instant>, last_seen: Option<Instant> }
struct State { peers: HashMap<EndpointId, Peer>, active: usize, tokens: f64, last_refill: Instant }

#[derive(Clone)]
pub struct Limiter { state: Arc<Mutex<State>> }

/// A dropped permit counts as a failure. Call `success` only after full mutual
/// confirmation. One attempt per peer can run at a time.
pub struct Attempt { state: Arc<Mutex<State>>, peer: EndpointId, success: bool }

#[derive(Debug, PartialEq, Eq)]
pub enum Denied { Busy, Locked, RateLimited, Capacity }

impl Default for Limiter {
    fn default() -> Self {
        Self { state: Arc::new(Mutex::new(State { peers: HashMap::new(), active: 0, tokens: GLOBAL_BURST, last_refill: Instant::now() })) }
    }
}

impl Limiter {
    pub fn begin(&self, id: EndpointId) -> Result<Attempt, Denied> {
        self.begin_at(id, Instant::now())
    }
    fn begin_at(&self, id: EndpointId, now: Instant) -> Result<Attempt, Denied> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.peers.retain(|_, p| p.active || p.locked_until.is_some_and(|end| end > now) || p.last_seen.is_some_and(|last| now.duration_since(last) < PEER_IDLE));
        if s.active >= MAX_ACTIVE { return Err(Denied::Capacity); }
        if let Some(p) = s.peers.get(&id) {
            if p.active { return Err(Denied::Busy); }
            if p.locked_until.is_some_and(|end| end > now) { return Err(Denied::Locked); }
        } else if s.peers.len() >= MAX_PEERS { return Err(Denied::Capacity); }
        let elapsed = now.duration_since(s.last_refill).as_secs_f64();
        s.tokens = (s.tokens + elapsed * GLOBAL_RATE).min(GLOBAL_BURST);
        s.last_refill = now;
        if s.tokens < 1.0 { return Err(Denied::RateLimited); }
        s.tokens -= 1.0;
        s.active += 1;
        let p = s.peers.entry(id).or_default();
        if p.locked_until.is_some_and(|end| end <= now) { p.locked_until = None; p.failures = 0; }
        p.active = true;
        p.last_seen = Some(now);
        drop(s);
        Ok(Attempt { state: self.state.clone(), peer: id, success: false })
    }
}

impl Attempt { pub fn success(mut self) { self.success = true; } }

impl Drop for Attempt {
    fn drop(&mut self) {
        let now = Instant::now();
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.active = s.active.saturating_sub(1);
        if let Some(peer) = s.peers.get_mut(&self.peer) {
            peer.active = false;
            peer.last_seen = Some(now);
            if self.success { peer.failures = 0; peer.locked_until = None; }
            else {
                peer.failures = peer.failures.saturating_add(1);
                if peer.failures >= MAX_FAILURES { peer.locked_until = Some(now + LOCK_TIME); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locks_after_five_failures_and_clears_after_success() {
        let id = iroh::SecretKey::generate().public();
        let limiter = Limiter::default();
        drop(limiter.begin(id).unwrap());
        limiter.begin(id).unwrap().success();
        for _ in 0..5 { drop(limiter.begin(id).unwrap()); }
        assert!(matches!(limiter.begin(id), Err(Denied::Locked)));
    }
    #[test]
    fn concurrent_attempts_for_one_identity_are_rejected() {
        let id = iroh::SecretKey::generate().public();
        let limiter = Limiter::default();
        let _attempt = limiter.begin(id).unwrap();
        assert!(matches!(limiter.begin(id), Err(Denied::Busy)));
    }
    #[test]
    fn rotating_peer_ids_still_hit_the_global_burst_limit() {
        let limiter = Limiter::default();
        let now = Instant::now();
        for _ in 0..20 { drop(limiter.begin_at(iroh::SecretKey::generate().public(), now).unwrap()); }
        assert!(matches!(limiter.begin_at(iroh::SecretKey::generate().public(), now), Err(Denied::RateLimited)));
    }
}
