//! Conservative sender-side adaptation. RTT is a congestion hint, not a
//! measurement of input-to-display latency. Callers must separately observe
//! decoder/display performance and account for codecs that reject updates.
use std::time::{Duration, Instant};
use iroh::endpoint::{Connection, PathId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile { pub bitrate: u32, pub fps: u32 }
/// Frame-rate floor for every sender. A remote desktop has to stay fluid, so
/// congestion only costs bitrate; dropping below this would freeze the visual
/// feedback that makes remote input usable.
pub const MIN_FPS: u32 = 60;
const LEVELS: [Profile; 5] = [
    Profile { bitrate: 8_000_000, fps: MIN_FPS }, Profile { bitrate: 6_000_000, fps: MIN_FPS },
    Profile { bitrate: 4_000_000, fps: MIN_FPS }, Profile { bitrate: 2_500_000, fps: MIN_FPS },
    Profile { bitrate: 1_200_000, fps: MIN_FPS },
];

/// User-selectable quality tier. `Auto` keeps the original adaptive ladder;
/// other tiers scale the starting bitrate while preserving the 60 fps floor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QualityPreset {
    #[default]
    Auto,
    Original,
    Ultra,
    High,
    Balanced,
    Smooth,
    Eco,
}

impl QualityPreset {
    pub fn from_env() -> Self {
        match std::env::var("NMDESK_QUALITY").as_deref() {
            Ok("original") => Self::Original,
            Ok("ultra") => Self::Ultra,
            Ok("high") => Self::High,
            Ok("balanced") => Self::Balanced,
            Ok("smooth") => Self::Smooth,
            Ok("eco") => Self::Eco,
            _ => Self::Auto,
        }
    }

    pub fn factor(self) -> f32 {
        match self {
            Self::Auto | Self::High => 1.0,
            Self::Original => 1.5,
            Self::Ultra => 1.25,
            Self::Balanced => 0.7,
            Self::Smooth => 0.45,
            Self::Eco => 0.25,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "智能自动",
            Self::Original => "原画",
            Self::Ultra => "超清",
            Self::High => "高清",
            Self::Balanced => "均衡",
            Self::Smooth => "流畅",
            Self::Eco => "省流",
        }
    }
}

pub struct Controller {
    profiles: [Profile; 5],
    level: usize,
    baseline_ms: f64,
    last_change: Instant,
    last_bad: Instant,
    path_id: Option<PathId>,
    packets: Option<(u64, u64)>,
}
impl Controller {
    pub fn new(now: Instant) -> Self {
        Self { profiles: LEVELS, level: 0, baseline_ms: 0.0, last_change: now, last_bad: now, path_id: None, packets: None }
    }

    #[cfg(windows)]
    pub fn with_encoder(now: Instant, max_fps: u32, bitrate: u32) -> Self {
        Self::with_encoder_quality(now, max_fps, bitrate, QualityPreset::Auto)
    }

    #[cfg(windows)]
    pub fn with_encoder_quality(now: Instant, max_fps: u32, bitrate: u32, preset: QualityPreset) -> Self {
        let mut controller = Self::new(now);
        let floor = MIN_FPS.min(max_fps);
        // Congestion first costs bitrate, then the headroom above the floor.
        let target = (bitrate as f32 * preset.factor()).round() as u32;
        let target = target.max(1_200_000.min(bitrate));
        let steps = [target, target * 3 / 4, target / 2, target * 3 / 8, target / 4];
        let floor_bitrate = 1_200_000u32.min(target);
        for (index, (profile, step)) in controller.profiles.iter_mut().zip(steps).enumerate() {
            profile.bitrate = step.max(floor_bitrate);
            profile.fps = if index < 2 { max_fps } else { floor };
        }
        controller
    }

    pub fn profile(&self) -> Profile { self.profiles[self.level] }
    fn path_changed(&mut self, now: Instant) {
        self.baseline_ms = 0.0;
        self.last_change = now;
        self.last_bad = now;
        self.packets = None;
    }

    /// Queue pressure and QUIC loss are network signals. An IDR request can
    /// also come from a slow local decoder or initial join, and is not one.
    pub fn observe_connection(&mut self, now: Instant, connection: &Connection, backed_up: bool) -> Option<Profile> {
        let paths = connection.paths();
        let path = paths.iter().find(|path| path.is_selected());
        let id = path.as_ref().map(|path| path.id());
        if id != self.path_id {
            self.path_id = id;
            self.path_changed(now);
        }
        let mut packet_loss = false;
        let mut rtt = Duration::ZERO;
        if let Some(path) = path {
            rtt = path.rtt();
            let stats = path.stats();
            let sent = stats.sent_packets.saturating_sub(stats.sent_plpmtud_probes);
            let lost = stats.lost_packets.saturating_sub(stats.lost_plpmtud_probes);
            if let Some((old_sent, old_lost)) = self.packets.replace((sent, lost)) {
                let sent = sent.saturating_sub(old_sent);
                let lost = lost.saturating_sub(old_lost);
                packet_loss = sent >= 100 && lost >= sent.div_ceil(50);
            }
        }
        self.observe(now, rtt, backed_up || packet_loss)
    }
    /// Supply a dropped frame/queue overflow, or a periodic RTT sample.
    pub fn observe(&mut self, now: Instant, rtt: Duration, dropped: bool) -> Option<Profile> {
        let sample = rtt.as_secs_f64() * 1000.0;
        if sample > 0.0 {
            self.baseline_ms = if self.baseline_ms == 0.0 { sample } else { (self.baseline_ms * 1.001).min(sample) };
        }
        let congested = dropped || (self.baseline_ms > 0.0 && sample > self.baseline_ms + 80.0) || sample > 500.0;
        if congested {
            self.last_bad = now;
            if self.level + 1 < self.profiles.len() && now.saturating_duration_since(self.last_change) >= Duration::from_secs(2) {
                self.level += 1; self.last_change = now; return Some(self.profile());
            }
        } else if self.level > 0 && now.saturating_duration_since(self.last_bad) >= Duration::from_secs(10)
            && now.saturating_duration_since(self.last_change) >= Duration::from_secs(10) {
            self.level -= 1; self.last_change = now; return Some(self.profile());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drops_step_down_and_stable_period_recovers_gradually() {
        let start = Instant::now(); let mut c = Controller::new(start);
        assert_eq!(c.observe(start + Duration::from_secs(2), Duration::from_millis(20), true).unwrap(), LEVELS[1]);
        assert!(c.observe(start + Duration::from_secs(3), Duration::from_millis(20), true).is_none());
        assert_eq!(c.observe(start + Duration::from_secs(4), Duration::from_millis(20), true).unwrap(), LEVELS[2]);
        assert!(c.observe(start + Duration::from_secs(13), Duration::from_millis(20), false).is_none());
        assert_eq!(c.observe(start + Duration::from_secs(14), Duration::from_millis(20), false).unwrap(), LEVELS[1]);
    }
    #[test]
    fn stable_high_rtt_does_not_immediately_reduce_quality() {
        let start = Instant::now(); let mut c = Controller::new(start);
        assert!(c.observe(start + Duration::from_secs(2), Duration::from_millis(210), false).is_none());
        assert!(c.observe(start + Duration::from_secs(4), Duration::from_millis(210), false).is_none());
        assert_eq!(c.observe(start + Duration::from_secs(6), Duration::from_millis(350), false).unwrap(), LEVELS[1]);
    }
    #[cfg(windows)]
    #[test]
    fn high_refresh_reduces_bitrate_before_reducing_fps() {
        let start = Instant::now();
        let mut c = Controller::with_encoder(start, 120, 16_000_000);
        assert_eq!(c.profile(), Profile { fps: 120, bitrate: 16_000_000 });
        let rtt = Duration::from_millis(20);
        assert_eq!(c.observe(start + Duration::from_secs(2), rtt, true).unwrap().fps, 120);
        assert_eq!(c.observe(start + Duration::from_secs(4), rtt, true).unwrap().fps, 60);
    }

    #[test]
    fn sustained_congestion_never_drops_below_the_frame_rate_floor() {
        let start = Instant::now();
        let mut c = Controller::new(start);
        for step in 1..=8u64 {
            c.observe(start + Duration::from_secs(2 * step), Duration::from_millis(20), true);
            assert!(c.profile().fps >= MIN_FPS, "level {} dropped to {} fps", c.level, c.profile().fps);
        }
        assert_eq!(c.profile(), LEVELS[LEVELS.len() - 1]);
    }

    #[cfg(windows)]
    #[test]
    fn encoder_profiles_keep_the_floor_on_every_display() {
        for max_fps in [60u32, 75, 90, 120] {
            let controller = Controller::with_encoder(Instant::now(), max_fps, 8_000_000);
            let mut previous = u32::MAX;
            for profile in controller.profiles {
                assert!(profile.fps >= MIN_FPS.min(max_fps), "{max_fps} Hz display dropped to {} fps", profile.fps);
                assert!(profile.bitrate <= previous, "bitrate ladder must not grow");
                previous = profile.bitrate;
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn quality_presets_scale_bitrate_without_breaking_the_ladder() {
        let start = Instant::now();
        let presets = [
            QualityPreset::Auto, QualityPreset::Original, QualityPreset::Ultra,
            QualityPreset::High, QualityPreset::Balanced, QualityPreset::Smooth, QualityPreset::Eco,
        ];
        let mut bitrates = Vec::new();
        for preset in presets {
            let controller = Controller::with_encoder_quality(start, 120, 8_000_000, preset);
            bitrates.push(controller.profile().bitrate);
            let mut previous = u32::MAX;
            for profile in controller.profiles {
                assert!(profile.fps >= MIN_FPS, "quality {preset:?} dropped below fps floor");
                assert!(profile.bitrate <= previous, "quality {preset:?} ladder grew");
                previous = profile.bitrate;
            }
        }
        assert!(bitrates[1] > bitrates[0]); // Original > Auto
        assert!(bitrates[6] < bitrates[0]); // Eco < Auto
        assert_eq!(QualityPreset::from_env(), QualityPreset::Auto);
    }
}
