//! Bounded fragmentation/reassembly for encoded frames on QUIC datagrams.
//! Decoder reference recovery and retransmission of codec configuration belong
//! to the session layer; `request_keyframe` reports discarded incomplete frames.
use anyhow::{ensure, Result};
use bytes::Bytes;
use iroh::endpoint::Connection;
use std::{collections::BTreeMap, time::{Duration, Instant}};

const HEADER: usize = 30;
const MAGIC: &[u8; 4] = b"NMV1";
pub(crate) const MAX_FRAME: usize = 1024 * 1024;
const MAX_PENDING: usize = 2;
const MAX_AGE: Duration = Duration::from_millis(100);
pub const DATAGRAM_SIZE: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct Frame { pub id: u64, pub pts_us: u64, pub keyframe: bool, pub data: Vec<u8> }

/// `max_datagram` must not exceed the current connection's negotiated limit.
pub fn fragment(frame: &Frame, max_datagram: usize) -> Result<Vec<Vec<u8>>> {
    ensure!(max_datagram > HEADER && max_datagram <= 65535, "invalid datagram size");
    ensure!(!frame.data.is_empty() && frame.data.len() <= MAX_FRAME, "invalid frame size");
    let chunk = max_datagram - HEADER;
    let count = frame.data.len().div_ceil(chunk);
    ensure!(count <= u16::MAX as usize, "too many fragments");
    Ok(frame.data.chunks(chunk).enumerate().map(|(index, bytes)| {
        let mut out = Vec::with_capacity(HEADER + bytes.len());
        out.extend_from_slice(MAGIC);
        out.push(u8::from(frame.keyframe));
        out.push(0);
        out.extend_from_slice(&(index as u16).to_be_bytes());
        out.extend_from_slice(&(count as u16).to_be_bytes());
        out.extend_from_slice(&(frame.data.len() as u32).to_be_bytes());
        out.extend_from_slice(&frame.id.to_be_bytes());
        out.extend_from_slice(&frame.pts_us.to_be_bytes());
        out.extend_from_slice(bytes);
        out
    }).collect())
}

/// Queue one complete frame without waiting behind old frames. Returns false
/// when the sender has insufficient space; the caller must request an IDR before
/// resuming dependent video. A single session task should own the video sender.
pub fn try_send_frame(connection: &Connection, frame: &Frame) -> Result<bool> {
    ensure!(connection.max_datagram_size().is_some_and(|n| n >= DATAGRAM_SIZE), "peer does not support the required datagram size");
    if frame.data.len() > MAX_FRAME { return Ok(false); }
    let packets = fragment(frame, DATAGRAM_SIZE)?;
    let bytes = packets.iter().map(Vec::len).sum::<usize>();
    if connection.datagram_send_buffer_space() < bytes { return Ok(false); }
    let packets: Vec<Bytes> = packets.into_iter().map(Bytes::from).collect();
    let count = connection.send_many_datagrams(&packets)?;
    Ok(count == packets.len())
}

struct Pending { created: Instant, pts_us: u64, keyframe: bool, size: usize, parts: Vec<Option<Vec<u8>>>, received: usize }
#[derive(Default)]
pub struct Reassembler { pending: BTreeMap<u64, Pending>, delivered: Option<u64> }
#[derive(Default)]
pub struct Outcome { pub frame: Option<Frame>, pub request_keyframe: bool }

impl Reassembler {
    /// Feed an authenticated datagram. Each packet must use the agreed payload size.
    pub fn push(&mut self, packet: &[u8], max_datagram: usize, now: Instant) -> Result<Outcome> {
        ensure!(max_datagram > HEADER && max_datagram <= 65535, "invalid datagram size");
        ensure!(packet.len() > HEADER && packet.len() <= max_datagram && &packet[..4] == MAGIC, "invalid datagram");
        ensure!(packet[4] <= 1 && packet[5] == 0, "invalid flags");
        let index = u16::from_be_bytes(packet[6..8].try_into()?) as usize;
        let count = u16::from_be_bytes(packet[8..10].try_into()?) as usize;
        let size = u32::from_be_bytes(packet[10..14].try_into()?) as usize;
        let id = u64::from_be_bytes(packet[14..22].try_into()?);
        let pts_us = u64::from_be_bytes(packet[22..30].try_into()?);
        let chunk = max_datagram - HEADER;
        ensure!(size > 0 && size <= MAX_FRAME && count == size.div_ceil(chunk) && index < count, "invalid fragment metadata");
        let expected_len = if index + 1 == count { size - index * chunk } else { chunk };
        ensure!(packet.len() - HEADER == expected_len, "invalid fragment length");
        let mut result = Outcome::default();
        self.pending.retain(|_, p| {
            let keep = now.saturating_duration_since(p.created) <= MAX_AGE;
            if !keep { result.request_keyframe = true; }
            keep
        });
        if self.delivered.is_some_and(|last| id <= last) { return Ok(result); }
        if !self.pending.contains_key(&id) {
            if self.pending.len() == MAX_PENDING {
                if let Some(oldest) = self.pending.keys().next().copied() {
                    if id < oldest { result.request_keyframe = true; return Ok(result); }
                    self.pending.remove(&oldest);
                    result.request_keyframe = true;
                }
            }
            self.pending.insert(id, Pending { created: now, pts_us, keyframe: packet[4] == 1, size, parts: vec![None; count], received: 0 });
        }
        let entry = self.pending.get_mut(&id).expect("inserted above");
        ensure!(entry.pts_us == pts_us && entry.keyframe == (packet[4] == 1) && entry.size == size && entry.parts.len() == count, "inconsistent frame metadata");
        if let Some(existing) = &entry.parts[index] { ensure!(existing == &packet[HEADER..], "conflicting duplicate"); }
        else { entry.parts[index] = Some(packet[HEADER..].to_vec()); entry.received += 1; }
        if entry.received == count {
            let complete = self.pending.remove(&id).expect("complete frame exists");
            let mut data = Vec::with_capacity(size);
            for part in complete.parts { data.extend_from_slice(&part.expect("all parts received")); }
            let before = self.pending.len();
            self.pending.retain(|pending_id, _| *pending_id > id);
            if self.pending.len() != before { result.request_keyframe = true; }
            self.delivered = Some(id);
            result.frame = Some(Frame { id, pts_us, keyframe: complete.keyframe, data });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reordered_fragments_roundtrip_and_old_frames_are_ignored() {
        let frame = Frame { id: 8, pts_us: 42, keyframe: true, data: vec![7; 5000] };
        let mut packets = fragment(&frame, 1200).unwrap();
        packets.reverse();
        let mut receiver = Reassembler::default();
        let now = Instant::now();
        let mut out = None;
        for p in &packets { if let Some(f) = receiver.push(p, 1200, now).unwrap().frame { out = Some(f); } }
        assert_eq!(out, Some(frame));
        assert!(receiver.push(&packets[0], 1200, now).unwrap().frame.is_none());
    }
    #[test]
    fn expired_incomplete_frame_requests_keyframe() {
        let frame = Frame { id: 1, pts_us: 1, keyframe: false, data: vec![4; 3000] };
        let next = Frame { id: 2, pts_us: 2, keyframe: true, data: vec![5; 10] };
        let now = Instant::now();
        let mut receiver = Reassembler::default();
        receiver.push(&fragment(&frame, 1200).unwrap()[0], 1200, now).unwrap();
        let result = receiver.push(&fragment(&next, 1200).unwrap()[0], 1200, now + Duration::from_millis(101)).unwrap();
        assert!(result.request_keyframe);
        assert_eq!(result.frame, Some(next));
    }
    #[test]
    fn malformed_and_conflicting_fragments_are_rejected() {
        let frame = Frame { id: 1, pts_us: 2, keyframe: true, data: vec![3; 3000] };
        let mut packets = fragment(&frame, 1200).unwrap();
        let mut receiver = Reassembler::default();
        let now = Instant::now();
        receiver.push(&packets[0], 1200, now).unwrap();
        let last = packets[0].len() - 1; packets[0][last] ^= 1;
        assert!(receiver.push(&packets[0], 1200, now).is_err());
        packets[1][8] = 0xff; packets[1][9] = 0xff;
        assert!(receiver.push(&packets[1], 1200, now).is_err());
        assert!(fragment(&Frame { id: 2, pts_us: 0, keyframe: false, data: vec![] }, 1200).is_err());
        assert!(fragment(&frame, HEADER).is_err());
    }
    #[test]
    fn incomplete_frames_are_bounded_and_eviction_requests_recovery() {
        let mut receiver = Reassembler::default(); let now = Instant::now();
        for id in 1..=3 {
            let frame = Frame { id, pts_us: id, keyframe: false, data: vec![1; 3000] };
            let result = receiver.push(&fragment(&frame, 1200).unwrap()[0], 1200, now).unwrap();
            assert_eq!(result.request_keyframe, id == 3);
        }
        assert_eq!(receiver.pending.len(), 2);
    }
}
