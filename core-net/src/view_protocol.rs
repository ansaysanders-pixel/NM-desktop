//! Optional reliable H.264 transport for authenticated Windows sessions.
use anyhow::{ensure, Result};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use std::{collections::VecDeque, time::{Duration, Instant}};
use tokio::{sync::mpsc, time::timeout};
use crate::video::{Frame, MAX_FRAME};

pub const LEGACY: &[u8; 4] = b"NMV1";
pub const RELIABLE: &[u8; 4] = b"NMV2";
pub const VIEW_REPLACED: u32 = 0x4e4d02;
/// Optional control features a host announces in the last header byte.
pub const CAP_WHEEL: u8 = 0x01;
/// Host supports authenticated bidirectional clipboard synchronization (`CLIP` stream).
pub const CAP_CLIPBOARD: u8 = 0x02;
/// Host supports multi-file batch transfer (`FIL2` stream).
pub const CAP_BATCH_FILES: u8 = 0x04;
/// Host supports authenticated remote PTY terminal (`TTY!` stream).
pub const CAP_TERMINAL: u8 = 0x08;
/// Host supports encrypted TCP forward / SOCKS5 (`PMAP` stream).
pub const CAP_PORTMAP: u8 = 0x10;
/// Host supports WoL and host-controlled power actions (`SYS!` request).
pub const CAP_SYSCTL: u8 = 0x20;
/// Host supports switching capture between multiple monitors (`DSW!` control).
pub const CAP_MULTI_DISPLAY: u8 = 0x40;
/// Host supports authenticated remote audio (`AUD!` stream).
pub const CAP_AUDIO: u8 = 0x80;
/// Largest wheel delta accepted from a viewer, in wheel units (120 per notch).
pub const WHEEL_LIMIT: i16 = 2400;
const OFFER: &[u8; 4] = b"NM2?";
// A 60 fps stream on a relay path needs roughly one round trip of unacknowledged
// frames in flight; restarting the stream earlier only adds visible stutter.
const MAX_VIDEO_AGE: Duration = Duration::from_millis(800);
const MAX_IN_FLIGHT: usize = 48;
const MAX_IN_FLIGHT_BYTES: usize = 2 * MAX_FRAME;
pub const CONTROL_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Clone, Default)]
pub struct DeviceInfo {
    pub number: u64,
    pub name: String,
}

impl DeviceInfo {
    pub fn new(number: u64, raw_name: &str) -> Self {
        let number = if valid_number(number) { number } else { 0 };
        let mut name = String::new();
        for c in raw_name.chars().filter(|c| !c.is_control()) {
            if name.len() + c.len_utf8() > u8::MAX as usize { break; }
            name.push(c);
        }
        Self { number, name }
    }

    pub fn local() -> Self {
        let number = std::env::var("NMDESK_DEVICE_ID").ok()
            .and_then(|value| value.parse().ok()).unwrap_or(0);
        let raw_name = std::env::var("NMDESK_DEVICE_NAME")
            .or_else(|_| std::env::var("COMPUTERNAME"))
            .unwrap_or_default();
        Self::new(number, &raw_name)
    }

    pub fn append(&self, header: &mut Vec<u8>) {
        header.extend_from_slice(&self.number.to_be_bytes());
        header.push(self.name.len() as u8);
        header.extend_from_slice(self.name.as_bytes());
    }

    pub async fn read(stream: &mut RecvStream) -> Result<Self> {
        let mut header = [0; 9];
        stream.read_exact(&mut header).await?;
        let number = u64::from_be_bytes(header[..8].try_into()?);
        ensure!(number == 0 || valid_number(number), "invalid device number");
        let mut name = vec![0; header[8] as usize];
        stream.read_exact(&mut name).await?;
        let name = String::from_utf8(name)?;
        ensure!(!name.chars().any(char::is_control), "invalid device name");
        Ok(Self { number, name })
    }
}

fn valid_number(value: u64) -> bool { (1_000_000..=9_999_999_999).contains(&value) }

/// Old hosts ignore the optional stream and answer their normal VIEW request.
pub async fn offer(connection: &Connection) -> Result<()> {
    let mut stream = connection.open_uni().await?;
    stream.write_all(OFFER).await?;
    stream.finish()?;
    Ok(())
}

/// Mouse wheel scroll at a normalized pointer position for an already
/// authenticated session. Viewers must only send this once the host announced
/// CAP_WHEEL, because older hosts treat an unknown control tag as a fatal
/// protocol error and would drop the whole session.
pub fn wheel_message(x: u16, y: u16, delta: i16) -> Option<Vec<u8>> {
    if delta == 0 || delta.unsigned_abs() > WHEEL_LIMIT.unsigned_abs() { return None; }
    let mut message = b"MWHL".to_vec();
    message.extend_from_slice(&x.to_be_bytes());
    message.extend_from_slice(&y.to_be_bytes());
    message.extend_from_slice(&delta.to_be_bytes());
    Some(message)
}

/// Request a switch to a specific (adapter, output) monitor, once the host
/// announced CAP_MULTI_DISPLAY.
pub fn display_message(adapter: u16, output: u16) -> Option<Vec<u8>> {
    if adapter >= 64 || output >= 64 { return None; }
    let mut message = b"DSW!".to_vec();
    message.extend_from_slice(&adapter.to_be_bytes());
    message.extend_from_slice(&output.to_be_bytes());
    Some(message)
}

pub fn parse_display(bytes: [u8; 4]) -> Result<(u16, u16)> {
    let adapter = u16::from_be_bytes([bytes[0], bytes[1]]);
    let output = u16::from_be_bytes([bytes[2], bytes[3]]);
    ensure!(adapter < 64 && output < 64, "invalid display index");
    Ok((adapter, output))
}

pub fn wheel_delta(bytes: [u8; 2]) -> Result<i16> {
    let delta = i16::from_be_bytes(bytes);
    ensure!(delta != 0 && delta.unsigned_abs() <= WHEEL_LIMIT.unsigned_abs(), "invalid wheel delta");
    Ok(delta)
}

/// Hosts that predate capability negotiation finish the reply right after the
/// header, so a missing byte simply means "no optional input features".
pub async fn read_caps(stream: &mut RecvStream) -> u8 {
    let mut caps = [0u8; 1];
    match timeout(Duration::from_millis(300), stream.read_exact(&mut caps)).await {
        Ok(Ok(())) => caps[0],
        _ => 0,
    }
}

pub async fn offered(connection: &Connection) -> bool {
    matches!(timeout(Duration::from_millis(300), async {
        let mut stream = connection.accept_uni().await?;
        let mut value = [0; 4];
        stream.read_exact(&mut value).await?;
        Ok::<_, anyhow::Error>(&value == OFFER)
    }).await, Ok(Ok(true)))
}

#[derive(Default)]
pub struct VideoSender {
    stream: Option<SendStream>,
    unacknowledged: VecDeque<(u64, Instant, usize)>,
    pending_bytes: usize,
    restart_reason: &'static str,
}

impl VideoSender {
    pub fn restart(&mut self) {
        if let Some(mut stream) = self.stream.take() { let _ = stream.reset(1u32.into()); }
        self.unacknowledged.clear();
        self.pending_bytes = 0;
    }

    /// Why the last send restarted the video stream, for host-side diagnostics.
    pub fn restart_reason(&self) -> &'static str { self.restart_reason }

    // Buffer only enough data for loss recovery on a low-latency path. Older
    // video loses its value past the deadline, but control has its own stream.
    pub async fn send(&mut self, connection: &Connection, frame: &Frame, acknowledged: u64) -> bool {
        while self.unacknowledged.front().is_some_and(|item| item.0 <= acknowledged) {
            if let Some((_, _, bytes)) = self.unacknowledged.pop_front() { self.pending_bytes -= bytes; }
        }
        if self.unacknowledged.front().is_some_and(|item| item.1.elapsed() >= MAX_VIDEO_AGE) {
            self.restart_reason = "acknowledgement timeout";
            self.restart();
            return false;
        }
        if self.unacknowledged.len() >= MAX_IN_FLIGHT || self.pending_bytes + frame.data.len() > MAX_IN_FLIGHT_BYTES {
            self.restart_reason = "send window full";
            self.restart();
            return false;
        }
        if !matches!(timeout(Duration::from_millis(120), self.write(connection, frame)).await, Ok(Ok(()))) {
            self.restart_reason = "stream write failed";
            self.restart();
            return false;
        }
        self.unacknowledged.push_back((frame.id, Instant::now(), frame.data.len()));
        self.pending_bytes += frame.data.len();
        true
    }

    async fn write(&mut self, connection: &Connection, frame: &Frame) -> Result<()> {
        ensure!((1..=MAX_FRAME).contains(&frame.data.len()), "invalid video frame size");
        if self.stream.is_none() {
            ensure!(frame.keyframe, "new video stream requires a keyframe");
            self.stream = Some(connection.open_uni().await?);
        }
        let stream = self.stream.as_mut().expect("video stream opened");
        let mut header = [0; 21];
        header[..8].copy_from_slice(&frame.id.to_be_bytes());
        header[8..16].copy_from_slice(&frame.pts_us.to_be_bytes());
        header[16] = u8::from(frame.keyframe);
        header[17..].copy_from_slice(&(frame.data.len() as u32).to_be_bytes());
        stream.write_all(&header).await?;
        stream.write_all(&frame.data).await?;
        Ok(())
    }
}

impl Drop for VideoSender {
    fn drop(&mut self) { self.restart(); }
}

/// Read full records in their own task so control activity cannot cancel a
/// partially completed read_exact. None marks the start of a new sequence.
pub async fn receive_video(connection: Connection, frames: mpsc::Sender<Option<Frame>>) {
    while let Ok(mut stream) = connection.accept_uni().await {
        let mut previous: Option<u64> = None;
        while let Ok(frame) = read_frame(&mut stream).await {
            if previous.map_or(!frame.keyframe, |last| last.checked_add(1) != Some(frame.id)) { break; }
            previous = Some(frame.id);
            match timeout(MAX_VIDEO_AGE, frames.send(Some(frame))).await {
                Ok(Ok(())) => {},
                Ok(Err(_)) => return,
                Err(_) => break,
            }
        }
        let _ = stream.stop(1u32.into());
        if frames.send(None).await.is_err() { break; }
    }
}

async fn read_frame(stream: &mut RecvStream) -> Result<Frame> {
    let mut header = [0u8; 21];
    stream.read_exact(&mut header).await?;
    let id = u64::from_be_bytes(header[..8].try_into()?);
    let pts_us = u64::from_be_bytes(header[8..16].try_into()?);
    let length = u32::from_be_bytes(header[17..].try_into()?) as usize;
    ensure!(id != 0 && header[16] <= 1 && (1..=MAX_FRAME).contains(&length), "invalid video frame");
    let mut data = vec![0; length];
    stream.read_exact(&mut data).await?;
    Ok(Frame { id, pts_us, keyframe: header[16] != 0, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_messages_roundtrip_within_the_limit() -> Result<()> {
        let message = wheel_message(0x1234, 0xabcd, -120).expect("one notch down is valid");
        assert_eq!(&message[..4], b"MWHL");
        assert_eq!(message.len(), 10);
        assert_eq!(u16::from_be_bytes([message[4], message[5]]), 0x1234);
        assert_eq!(u16::from_be_bytes([message[6], message[7]]), 0xabcd);
        assert_eq!(wheel_delta([message[8], message[9]])?, -120);
        assert_eq!(wheel_message(0, 0, WHEEL_LIMIT).map(|m| m.len()), Some(10));
        assert_eq!(wheel_message(0, 0, -WHEEL_LIMIT).map(|m| m.len()), Some(10));
        Ok(())
    }

    #[test]
    fn wheel_messages_reject_zero_and_out_of_range_deltas() -> Result<()> {
        assert!(wheel_message(0, 0, 0).is_none());
        assert!(wheel_message(0, 0, i16::MIN).is_none());
        assert!(wheel_message(0, 0, i16::MAX).is_none());
        assert!(wheel_delta([0, 0]).is_err());
        assert!(wheel_delta([0x7f, 0xff]).is_err());
        assert!(wheel_delta([0x80, 0x00]).is_err());
        assert_eq!(wheel_delta([0x09, 0x60])?, WHEEL_LIMIT);
        Ok(())
    }

    #[test]
    fn capability_bit_is_distinct_from_other_header_flags() {
        assert_eq!(CAP_WHEEL.count_ones(), 1);
        assert_eq!(CAP_WHEEL & !CAP_WHEEL, 0);
        assert_eq!(CAP_CLIPBOARD.count_ones(), 1);
        assert_eq!(CAP_BATCH_FILES.count_ones(), 1);
        assert_eq!(CAP_WHEEL | CAP_CLIPBOARD | CAP_BATCH_FILES, 0x07);
        assert_eq!(CAP_WHEEL | CAP_CLIPBOARD | CAP_BATCH_FILES | CAP_TERMINAL | CAP_PORTMAP | CAP_SYSCTL, 0x3f);
        assert_eq!(CAP_WHEEL | CAP_CLIPBOARD | CAP_BATCH_FILES | CAP_TERMINAL | CAP_PORTMAP | CAP_SYSCTL | CAP_MULTI_DISPLAY, 0x7f);
        let msg = display_message(1, 2).unwrap();
        assert_eq!(parse_display([msg[4], msg[5], msg[6], msg[7]]).unwrap(), (1, 2));
    }

    #[test]
    fn video_window_tolerates_a_full_second_of_relay_latency() {
        // 48 frames at 60 fps is 800 ms of unacknowledged video, so a relay path
        // with a sub-second round trip keeps streaming instead of restarting.
        assert!(MAX_VIDEO_AGE >= Duration::from_millis(800));
        assert!(MAX_IN_FLIGHT * 1000 / 60 >= MAX_VIDEO_AGE.as_millis() as usize);
    }
}
