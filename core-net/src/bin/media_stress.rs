//! Paced capture/encode diagnostic without a viewer. Prints the capture,
//! repeat and encoder counters once per second so a stalled desktop capture can
//! be reproduced and inspected in isolation.
#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use nm_core_net_probe::windows_media::{Capture, Pipeline, Source};
    use std::time::{Duration, Instant};
    let seconds: u64 = std::env::args().nth(1).and_then(|v| v.parse().ok()).unwrap_or(20);
    let mut pipeline = Pipeline::new(0, 0, Source::Screen)?;
    println!("Desktop stream: {}x{}, target {} fps", pipeline.width, pipeline.height, pipeline.max_fps);
    let start = Instant::now();
    let period = Duration::from_nanos(1_000_000_000 / 60);
    let mut next = Instant::now();
    let (mut submitted, mut repeated, mut encoded, mut unchanged, mut busy) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut last_print = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        for _ in 0..8 {
            if pipeline.poll()?.is_some() { encoded += 1; } else { break; }
        }
        let now = Instant::now();
        if now >= next {
            match pipeline.capture_once(0, true)? {
                Capture::Submitted => { submitted += 1; next += period; }
                Capture::Repeated => { repeated += 1; next += period; }
                Capture::Unchanged => { unchanged += 1; std::thread::sleep(Duration::from_millis(2)); }
                Capture::EncoderBusy => { busy += 1; std::thread::sleep(Duration::from_millis(1)); }
            }
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
        if last_print.elapsed() >= Duration::from_secs(1) {
            println!("t={}s submit={submitted} repeat={repeated} encode={encoded} unchanged={unchanged} busy={busy}", start.elapsed().as_secs());
            last_print = Instant::now();
        }
    }
    println!("done: submit={submitted} repeat={repeated} encode={encoded}");
    Ok(())
}

#[cfg(not(windows))]
fn main() { eprintln!("Windows only"); }
