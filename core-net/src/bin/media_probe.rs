#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use nm_core_net_probe::windows_media::{Capture, Pipeline, Source};
    use std::time::{Duration, Instant};
    let mut pipeline = Pipeline::new(0, 0, Source::Screen)?;
    println!("Desktop stream: {}x{}, target {} fps", pipeline.width, pipeline.height, pipeline.max_fps);
    let start = Instant::now();
    let mut captured = 0;
    let mut repeated = 0;
    let mut encoded = 0;
    let mut keyframes = 0;
    let mut requested = false;
    while start.elapsed() < Duration::from_secs(5) {
        for _ in 0..8 { if let Some(frame) = pipeline.poll()? { encoded += 1; if frame.keyframe { keyframes += 1; } } else { break; } }
        if !requested && start.elapsed() >= Duration::from_secs(2) { pipeline.request_keyframe()?; requested = true; }
        match pipeline.capture_once(10, false)? {
            Capture::Submitted => captured += 1,
            Capture::Repeated => repeated += 1,
            Capture::Unchanged | Capture::EncoderBusy => {}
        }
    }
    println!("Submitted {captured}, repeated {repeated}, encoded {encoded} desktop frames in five seconds, including {keyframes} keyframes");
    Ok(())
}

#[cfg(not(windows))]
fn main() { eprintln!("The DXGI media probe is available only on Windows."); }
