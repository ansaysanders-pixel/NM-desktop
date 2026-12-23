//! Encrypted remote audio channel over an authenticated Iroh bidirectional stream.
//!
//! Handshake: b"AUD!" | rate[u32 BE] | channels[u8] | bits[u8]
//! Frames: kind[u8] | len[u16 BE] | payload[len]
//!   kind 1 = PCM audio samples, 2 = gain/mute control, 3 = end of stream
//!
//! Defaults to 16 kHz, 16-bit, mono PCM (32 KiB/s) so it stays comfortable on
//! relay links without an extra audio codec dependency.

use anyhow::{bail, ensure, Result};
use iroh::endpoint::{Connection, ConnectionError, ReadError, ReadExactError, RecvStream, SendStream};
use std::time::Duration;
use tokio::time::timeout;

pub const TAG: &[u8; 4] = b"AUD!";
pub const KIND_PCM: u8 = 1;
pub const KIND_GAIN: u8 = 2;
pub const KIND_END: u8 = 3;
pub const DEFAULT_RATE: u32 = 16_000;
pub const DEFAULT_CHANNELS: u8 = 1;
pub const DEFAULT_BITS: u8 = 16;
pub const MAX_FRAME: usize = 8192;
const IDLE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFormat {
    pub rate: u32,
    pub channels: u8,
    pub bits: u8,
}

impl Default for AudioFormat {
    fn default() -> Self { Self { rate: DEFAULT_RATE, channels: DEFAULT_CHANNELS, bits: DEFAULT_BITS } }
}

impl AudioFormat {
    pub fn validate(&self) -> Result<()> {
        ensure!((8000..=48000).contains(&self.rate) && (1..=2).contains(&self.channels)
            && self.bits == 16, "unsupported audio format");
        Ok(())
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = TAG.to_vec();
        out.extend_from_slice(&self.rate.to_be_bytes());
        out.push(self.channels);
        out.push(self.bits);
        out
    }
    pub fn decode(data: &[u8]) -> Result<Self> {
        ensure!(data.len() == 10 && &data[..4] == TAG, "invalid audio handshake");
        let format = Self {
            rate: u32::from_be_bytes(data[4..8].try_into()?),
            channels: data[8],
            bits: data[9],
        };
        format.validate()?;
        Ok(format)
    }
}

pub fn encode_frame(kind: u8, payload: &[u8]) -> Result<Vec<u8>> {
    ensure!(matches!(kind, KIND_PCM | KIND_GAIN | KIND_END), "invalid audio frame kind");
    ensure!(payload.len() <= MAX_FRAME, "audio frame too large");
    let mut out = Vec::with_capacity(3 + payload.len());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

pub fn decode_frame(bytes: &[u8]) -> Result<(u8, &[u8])> {
    ensure!(bytes.len() >= 3, "truncated audio frame");
    let kind = bytes[0];
    let len = u16::from_be_bytes([bytes[1], bytes[2]]) as usize;
    ensure!(len <= MAX_FRAME && bytes.len() == 3 + len, "invalid audio frame length");
    ensure!(matches!(kind, KIND_PCM | KIND_GAIN | KIND_END), "invalid audio frame kind");
    Ok((kind, &bytes[3..]))
}

pub async fn send_frame(writer: &mut SendStream, kind: u8, payload: &[u8]) -> Result<()> {
    let frame = encode_frame(kind, payload)?;
    timeout(IDLE, writer.write_all(&frame)).await??;
    Ok(())
}

/// Returns `None` on clean end-of-stream.
pub async fn recv_frame(reader: &mut RecvStream) -> Result<Option<(u8, Vec<u8>)>> {
    let mut prefix = [0u8; 3];
    match timeout(IDLE, reader.read_exact(&mut prefix)).await {
        Err(_) => bail!("audio read timed out"),
        Ok(Err(ReadExactError::FinishedEarly(0))) => return Ok(None),
        Ok(Err(ReadExactError::ReadError(ReadError::ConnectionLost(ConnectionError::LocallyClosed | ConnectionError::ApplicationClosed(_))))) => return Ok(None),
        Ok(Err(err)) => return Err(err.into()),
        Ok(Ok(())) => {}
    }
    let kind = prefix[0];
    ensure!(matches!(kind, KIND_PCM | KIND_GAIN | KIND_END), "invalid audio frame kind");
    let len = u16::from_be_bytes([prefix[1], prefix[2]]) as usize;
    ensure!(len <= MAX_FRAME, "audio frame exceeds limit");
    if kind == KIND_END { return Ok(None); }
    let mut payload = vec![0u8; len];
    timeout(IDLE, reader.read_exact(&mut payload)).await??;
    Ok(Some((kind, payload)))
}

pub async fn client_open(connection: &Connection, format: &AudioFormat) -> Result<(SendStream, RecvStream, AudioFormat)> {
    format.validate()?;
    let (mut send, mut recv) = connection.open_bi().await?;
    let mut hello = format.encode();
    hello[..4].copy_from_slice(TAG);
    timeout(IDLE, send.write_all(&hello)).await??;
    let mut header = [0u8; 10];
    timeout(IDLE, recv.read_exact(&mut header)).await??;
    Ok((send, recv, AudioFormat::decode(&header)?))
}

pub async fn server_accept(connection: &Connection, format: &AudioFormat) -> Result<(SendStream, RecvStream, AudioFormat)> {
    format.validate()?;
    let (send, mut recv) = connection.accept_bi().await?;
    let mut tag = [0u8; 4];
    timeout(IDLE, recv.read_exact(&mut tag)).await??;
    ensure!(&tag == TAG, "invalid audio handshake");
    server_accept_stream(send, recv, format).await
}

/// Continue after the 4-byte `AUD!` tag was already consumed by the dispatcher.
pub async fn server_accept_stream(mut send: SendStream, mut recv: RecvStream, format: &AudioFormat) -> Result<(SendStream, RecvStream, AudioFormat)> {
    format.validate()?;
    let mut body = [0u8; 6];
    timeout(IDLE, recv.read_exact(&mut body)).await??;
    let negotiated = AudioFormat {
        rate: u32::from_be_bytes(body[0..4].try_into()?),
        channels: body[4],
        bits: body[5],
    };
    negotiated.validate()?;
    timeout(IDLE, send.write_all(&format.encode())).await??;
    Ok((send, recv, negotiated))
}

/// Apply gain in 0..=200 percent to signed 16-bit little-endian PCM samples.
pub fn apply_gain(pcm: &mut [u8], percent: u16) {
    let gain = (percent.min(200) as f32) / 100.0;
    for chunk in pcm.chunks_exact_mut(2) {
        let sample = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 * gain;
        let clamped = sample.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        chunk.copy_from_slice(&clamped.to_le_bytes());
    }
}

/// Windows WinMM PCM capture and playback for 16-bit mono/stereo audio.
#[cfg(windows)]
pub mod device {
    use super::*;
    use anyhow::ensure;
    use std::{ffi::c_void, ptr, time::{Duration, Instant}};

    type Handle = *mut c_void;
    #[repr(C)]
    struct WaveFormatEx {
        format_tag: u16, channels: u16, samples_per_sec: u32,
        avg_bytes_per_sec: u32, block_align: u16, bits_per_sample: u16, size: u16,
    }
    #[repr(C)]
    struct WaveHdr {
        data: *mut u8, buffer_length: u32, bytes_recorded: u32,
        flags: u32, user: usize, user_high: usize, reserved: [usize; 2],
    }
    unsafe extern "system" {
        fn waveInOpen(handle: *mut Handle, device: u32, format: *const WaveFormatEx, callback: usize, instance: usize, flags: u32) -> u32;
        fn waveInPrepareHeader(handle: Handle, header: *mut WaveHdr, size: u32) -> u32;
        fn waveInAddBuffer(handle: Handle, header: *mut WaveHdr, size: u32) -> u32;
        fn waveInStart(handle: Handle) -> u32;
        fn waveInReset(handle: Handle) -> u32;
        fn waveInUnprepareHeader(handle: Handle, header: *mut WaveHdr, size: u32) -> u32;
        fn waveInClose(handle: Handle) -> u32;
        fn waveOutOpen(handle: *mut Handle, device: u32, format: *const WaveFormatEx, callback: usize, instance: usize, flags: u32) -> u32;
        fn waveOutPrepareHeader(handle: Handle, header: *mut WaveHdr, size: u32) -> u32;
        fn waveOutWrite(handle: Handle, header: *mut WaveHdr, size: u32) -> u32;
        fn waveOutReset(handle: Handle) -> u32;
        fn waveOutUnprepareHeader(handle: Handle, header: *mut WaveHdr, size: u32) -> u32;
        fn waveOutClose(handle: Handle) -> u32;
    }
    const WHDR_DONE: u32 = 0x1;
    const WAVE_MAPPER: u32 = u32::MAX;

    fn format_of(spec: &AudioFormat) -> WaveFormatEx {
        let block = spec.channels as u16 * (spec.bits as u16) / 8;
        WaveFormatEx {
            format_tag: 1, channels: spec.channels as u16, samples_per_sec: spec.rate,
            avg_bytes_per_sec: spec.rate * block as u32, block_align: block,
            bits_per_sample: spec.bits as u16, size: 0,
        }
    }
    fn check(err: u32, stage: &str) -> Result<()> {
        ensure!(err == 0, "{stage}: WinMM error {err}");
        Ok(())
    }

    pub struct AudioCapture {
        handle: Handle,
        header: Box<WaveHdr>,
        buffer: Vec<u8>,
        chunk_bytes: usize,
    }
    impl AudioCapture {
        pub fn open(spec: &AudioFormat) -> Result<Self> {
            spec.validate()?;
            let format = format_of(spec);
            let mut handle = ptr::null_mut();
            check(unsafe { waveInOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, 0) }, "waveInOpen")?;
            let chunk_bytes = (spec.rate as usize / 50) * (spec.channels as usize) * (spec.bits as usize / 8);
            let mut capture = Self {
                handle,
                header: Box::new(WaveHdr { data: ptr::null_mut(), buffer_length: 0, bytes_recorded: 0,
                    flags: 0, user: 0, user_high: 0, reserved: [0; 2] }),
                buffer: vec![0u8; chunk_bytes],
                chunk_bytes,
            };
            capture.header.data = capture.buffer.as_mut_ptr();
            capture.header.buffer_length = chunk_bytes as u32;
            check(unsafe { waveInPrepareHeader(handle, &mut *capture.header, std::mem::size_of::<WaveHdr>() as u32) }, "waveInPrepareHeader")?;
            check(unsafe { waveInAddBuffer(handle, &mut *capture.header, std::mem::size_of::<WaveHdr>() as u32) }, "waveInAddBuffer")?;
            check(unsafe { waveInStart(handle) }, "waveInStart")?;
            Ok(capture)
        }

        /// Block briefly until one PCM chunk is captured.
        pub fn read_chunk(&mut self) -> Result<Vec<u8>> {
            let deadline = Instant::now() + Duration::from_secs(2);
            while self.header.flags & WHDR_DONE == 0 {
                ensure!(Instant::now() < deadline, "audio capture timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
            let len = (self.header.bytes_recorded as usize).min(self.chunk_bytes);
            let chunk = self.buffer[..len].to_vec();
            self.header.flags = 0;
            self.header.bytes_recorded = 0;
            check(unsafe { waveInAddBuffer(self.handle, &mut *self.header, std::mem::size_of::<WaveHdr>() as u32) }, "waveInAddBuffer")?;
            Ok(chunk)
        }
    }
    unsafe impl Send for AudioCapture {}
    impl Drop for AudioCapture {
        fn drop(&mut self) {
            unsafe {
                waveInReset(self.handle);
                waveInUnprepareHeader(self.handle, &mut *self.header, std::mem::size_of::<WaveHdr>() as u32);
                waveInClose(self.handle);
            }
        }
    }

    pub struct AudioPlayer {
        handle: Handle,
        header: Box<WaveHdr>,
        buffer: Vec<u8>,
    }
    impl AudioPlayer {
        pub fn open(spec: &AudioFormat) -> Result<Self> {
            spec.validate()?;
            let format = format_of(spec);
            let mut handle = ptr::null_mut();
            check(unsafe { waveOutOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, 0) }, "waveOutOpen")?;
            Ok(Self {
                handle,
                header: Box::new(WaveHdr { data: ptr::null_mut(), buffer_length: 0, bytes_recorded: 0,
                    flags: 0, user: 0, user_high: 0, reserved: [0; 2] }),
                buffer: Vec::new(),
            })
        }
        pub fn write_chunk(&mut self, pcm: &[u8]) -> Result<()> {
            ensure!(!pcm.is_empty() && pcm.len() <= MAX_FRAME, "invalid PCM chunk");
            self.buffer.clear();
            self.buffer.extend_from_slice(pcm);
            self.header.data = self.buffer.as_mut_ptr();
            self.header.buffer_length = pcm.len() as u32;
            self.header.flags = 0;
            check(unsafe { waveOutPrepareHeader(self.handle, &mut *self.header, std::mem::size_of::<WaveHdr>() as u32) }, "waveOutPrepareHeader")?;
            check(unsafe { waveOutWrite(self.handle, &mut *self.header, std::mem::size_of::<WaveHdr>() as u32) }, "waveOutWrite")?;
            let deadline = Instant::now() + Duration::from_secs(2);
            while self.header.flags & WHDR_DONE == 0 {
                ensure!(Instant::now() < deadline, "audio playback timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
            check(unsafe { waveOutUnprepareHeader(self.handle, &mut *self.header, std::mem::size_of::<WaveHdr>() as u32) }, "waveOutUnprepareHeader")
        }
    }
    unsafe impl Send for AudioPlayer {}
    impl Drop for AudioPlayer {
        fn drop(&mut self) {
            unsafe { waveOutReset(self.handle); waveOutClose(self.handle); }
        }
    }
}

/// Full-duplex audio bridge: captured local PCM is pushed to the peer while
/// incoming PCM is played locally. When no audio device is available the
/// encrypted channel still stays open for control and peer audio.
pub async fn bridge(mut send: SendStream, mut recv: RecvStream, format: AudioFormat, use_device: bool) -> Result<()> {
    format.validate()?;
    #[cfg(windows)]
    let capture = if use_device { device::AudioCapture::open(&format).ok() } else { None };
    #[cfg(windows)]
    let mut player = if use_device { device::AudioPlayer::open(&format).ok() } else { None };
    #[cfg(not(windows))]
    let _ = use_device;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(16);
    #[cfg(windows)]
    if let Some(mut capture) = capture {
        std::thread::spawn(move || {
            while let Ok(chunk) = capture.read_chunk() {
                if tx.blocking_send(chunk).is_err() { break; }
            }
        });
    }
    #[cfg(not(windows))]
    drop(tx);
    loop {
        tokio::select! {
            Some(chunk) = rx.recv() => {
                let mut payload = Vec::with_capacity(2 + chunk.len());
                payload.extend_from_slice(&100u16.to_be_bytes());
                payload.extend_from_slice(&chunk);
                if send_frame(&mut send, KIND_PCM, &payload).await.is_err() { break; }
            }
            incoming = recv_frame(&mut recv) => {
                match incoming {
                    Ok(Some((KIND_PCM, mut data))) => {
                        if data.len() >= 2 {
                            let percent = u16::from_be_bytes([data[0], data[1]]).min(200);
                            apply_gain(&mut data[2..], percent);
                            #[cfg(windows)]
                            if let Some(ref mut device) = player {
                                if let Err(err) = device.write_chunk(&data[2..]) {
                                    eprintln!("Audio playback unavailable: {err:#}");
                                    player = None;
                                }
                            }
                        }
                    }
                    Ok(Some((KIND_GAIN, _))) => {},
                    Ok(Some(_)) => {},
                    Ok(None) | Err(_) => break,
                }
            }
        }
    }
    let _ = send.finish();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_frames_roundtrip() -> Result<()> {
        let format = AudioFormat::default();
        assert_eq!(AudioFormat::decode(&format.encode())?, format);
        let frame = encode_frame(KIND_PCM, &[1, 2, 3, 4])?;
        let (kind, payload) = decode_frame(&frame)?;
        assert_eq!((kind, payload), (KIND_PCM, &[1u8, 2, 3, 4][..]));
        assert!(encode_frame(KIND_PCM, &vec![0; MAX_FRAME + 1]).is_err());
        assert!(AudioFormat { rate: 100, channels: 1, bits: 16 }.validate().is_err());
        Ok(())
    }

    #[test]
    fn gain_scales_pcm_without_overflow() {
        let mut pcm = 1000i16.to_le_bytes().to_vec();
        apply_gain(&mut pcm, 150);
        assert_eq!(i16::from_le_bytes([pcm[0], pcm[1]]), 1500);
        let mut loud = i16::MAX.to_le_bytes().to_vec();
        apply_gain(&mut loud, 200);
        assert_eq!(i16::from_le_bytes([loud[0], loud[1]]), i16::MAX);
    }
}
