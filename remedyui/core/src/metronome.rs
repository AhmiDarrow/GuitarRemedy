//! The metronome's timing, accents, count-in and tap tempo (`src/lib/metronome.ts`). The
//! audio side schedules one click every [`sub_beat_duration_sec`] and asks a
//! [`MetronomeClock`] what each one is.

use serde::{Deserialize, Serialize};

use crate::tab_score::{BPM_DEFAULT, beat_duration_sec as shared_beat_duration_sec, clamp_practice_bpm};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetronomeConfig {
    pub bpm: f64,
    /// Beats per bar (2–7); each is a quarter.
    pub beats_per_bar: u32,
    /// 1 quarters, 2 eighths, 3 triplets, 4 sixteenths.
    pub subdivision: u32,
    /// Accent beat 1.
    pub accent: bool,
    /// Count-in bars before the main loop.
    pub count_in_bars: u32,
}

pub const DEFAULT_METRONOME: MetronomeConfig =
    MetronomeConfig { bpm: 80.0, beats_per_bar: 4, subdivision: 1, accent: true, count_in_bars: 0 };

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ClickKind {
    Accent,
    Beat,
    Sub,
    Count,
}

/// How a click sounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickSound {
    pub frequency_hz: f64,
    pub duration_sec: f64,
    pub volume_db: f64,
}

impl ClickKind {
    pub fn sound(self) -> ClickSound {
        let (frequency_hz, duration_sec, volume_db) = match self {
            ClickKind::Accent => (880.0, 0.05, -4.0),
            ClickKind::Count => (880.0, 0.05, -6.0),
            ClickKind::Beat => (660.0, 0.05, -10.0),
            ClickKind::Sub => (440.0, 0.03, -16.0),
        };
        ClickSound { frequency_hz, duration_sec, volume_db }
    }
}

pub fn clamp_bpm(n: f64) -> f64 {
    clamp_practice_bpm(n, BPM_DEFAULT)
}

pub fn beat_duration_sec(bpm: f64) -> f64 {
    shared_beat_duration_sec(clamp_bpm(bpm), 1.0)
}

pub fn sub_beat_duration_sec(bpm: f64, subdivision: u32) -> f64 {
    beat_duration_sec(bpm) / f64::from(subdivision.max(1))
}

/// The beat within the bar (from 0) of a running click index.
pub fn beat_in_bar(click: u64, beats_per_bar: u32, subdivision: u32) -> u32 {
    let sub = u64::from(subdivision.max(1));
    let cycle = u64::from(beats_per_bar.max(1)) * sub;
    (click % cycle / sub) as u32
}

pub fn is_beat_pulse(click: u64, subdivision: u32) -> bool {
    click.is_multiple_of(u64::from(subdivision.max(1)))
}

pub fn is_downbeat(click: u64, beats_per_bar: u32, subdivision: u32) -> bool {
    beat_in_bar(click, beats_per_bar, subdivision) == 0 && is_beat_pulse(click, subdivision)
}

pub fn click_kind(click: u64, cfg: &MetronomeConfig, counting_in: bool) -> ClickKind {
    let down = is_downbeat(click, cfg.beats_per_bar, cfg.subdivision);
    if counting_in && down {
        ClickKind::Count
    } else if down && cfg.accent {
        ClickKind::Accent
    } else if is_beat_pulse(click, cfg.subdivision) {
        ClickKind::Beat
    } else {
        ClickKind::Sub
    }
}

/// Clicks in `count_in_bars` bars.
pub fn count_in_click_count(count_in_bars: u32, beats_per_bar: u32, subdivision: u32) -> u64 {
    u64::from(count_in_bars).saturating_mul(u64::from(beats_per_bar)).saturating_mul(u64::from(subdivision))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatInfo {
    /// Running click index from 0, count-in included.
    pub beat: u64,
    pub bar_beat: u32,
    pub kind: ClickKind,
    pub counting_in: bool,
}

/// The running state of a started metronome.
#[derive(Clone, Debug)]
pub struct MetronomeClock {
    config: MetronomeConfig,
    click: u64,
    count_in_left: u64,
}

impl MetronomeClock {
    pub fn new(config: MetronomeConfig) -> Self {
        let count_in_left =
            count_in_click_count(config.count_in_bars, config.beats_per_bar, config.subdivision);
        MetronomeClock { config, click: 0, count_in_left }
    }

    /// Seconds between clicks.
    pub fn step_sec(&self) -> f64 {
        sub_beat_duration_sec(self.config.bpm, self.config.subdivision)
    }

    /// Describes the next click and moves on.
    pub fn tick(&mut self) -> BeatInfo {
        let counting_in = self.count_in_left > 0;
        let info = BeatInfo {
            beat: self.click,
            bar_beat: beat_in_bar(self.click, self.config.beats_per_bar, self.config.subdivision),
            kind: click_kind(self.click, &self.config, counting_in),
            counting_in,
        };
        self.count_in_left = self.count_in_left.saturating_sub(1);
        self.click += 1;
        info
    }
}

/// Tap tempo from recent tap times in milliseconds: the median of the plausible gaps.
pub fn bpm_from_taps(timestamps_ms: &[f64]) -> Option<f64> {
    let mut gaps: Vec<f64> =
        timestamps_ms.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > 100.0 && *g < 2500.0).collect();
    gaps.sort_by(f64::total_cmp);
    gaps.get(gaps.len() / 2).map(|mid| clamp_bpm(60000.0 / mid))
}
