//! Shared tab timing and open-string pitches for the display index, high e = 0
//! (`src/lib/tabScore.ts`).

use crate::data::TabSong;
use crate::js;
use crate::score::{TabNote, TabScore};
use crate::theory::STANDARD_TUNING;

/// The one BPM range for practice, playback and imports.
pub const BPM_MIN: f64 = 30.0;
pub const BPM_MAX: f64 = 300.0;
pub const BPM_DEFAULT: f64 = 80.0;

pub fn clamp_practice_bpm(n: f64, fallback: f64) -> f64 {
    if !n.is_finite() {
        return fallback;
    }
    js::round(n).clamp(BPM_MIN, BPM_MAX)
}

/// Imported tempos follow the practice range, falling back to 100.
pub fn clamp_import_bpm(n: f64) -> f64 {
    clamp_practice_bpm(n, 100.0)
}

/// Seconds per beat at a tempo, scaled by playback speed (0 means 1).
pub fn beat_duration_sec(tempo_bpm: f64, speed: f64) -> f64 {
    let speed = if speed == 0.0 || speed.is_nan() { 1.0 } else { speed };
    60.0 / clamp_practice_bpm(tempo_bpm, 100.0) / speed.clamp(0.25, 4.0)
}

pub fn beats_to_seconds(beats: f64, tempo_bpm: f64, speed: f64) -> f64 {
    beats * beat_duration_sec(tempo_bpm, speed)
}

/// Standard open strings in display order, high e first.
pub const STANDARD_OPEN_MIDI_HIGH_TO_LOW: [i32; 6] = [64, 59, 55, 50, 45, 40];

/// Open strings in display order from a theory-order (low E first) tuning; anything but six
/// strings is standard.
pub fn open_midi_high_to_low(tuning: &[i32]) -> [i32; 6] {
    let t: [i32; 6] = tuning.try_into().unwrap_or(STANDARD_TUNING);
    std::array::from_fn(|i| t[5 - i])
}

/// The pitch of a display string and fret under a theory-order tuning.
pub fn midi_from_display_string_fret(string_high_e0: i32, fret: i32, tuning: &[i32]) -> i32 {
    open_midi_high_to_low(tuning)[string_high_e0.clamp(0, 5) as usize].saturating_add(fret.clamp(0, 24))
}

/// A library tab's measures as a timed score.
pub fn tab_song_to_score(song: &TabSong, tuning: &[i32]) -> TabScore {
    let tempo = clamp_import_bpm(if song.tempo == 0.0 || song.tempo.is_nan() { 100.0 } else { song.tempo });
    let beats_per = f64::from(if song.time_sig[0] == 0 { 4 } else { song.time_sig[0] });
    let open = open_midi_high_to_low(tuning);
    let mut notes = Vec::new();
    let mut measure_beat = 0.0;
    for measure in &song.measures {
        // Cursor for older notes without `start`: they pack left to right.
        let mut cursor = 0.0_f64;
        for n in &measure.notes {
            let string = i32::from(n.string.min(5));
            let fret = n.fret.max(0);
            let duration = n.duration.filter(|d| *d != 0.0 && !d.is_nan()).unwrap_or(1.0).max(0.125);
            let start = n.start.filter(|s| s.is_finite());
            let onset = start.map_or(cursor, |s| s.min(beats_per - 0.001).max(0.0));
            notes.push(TabNote {
                string,
                fret,
                time: measure_beat + onset,
                duration,
                midi: Some(open[string as usize].saturating_add(fret)),
                ..TabNote::default()
            });
            cursor = if start.is_some() { cursor.max(onset + duration) } else { onset + duration };
        }
        measure_beat += beats_per;
    }
    TabScore {
        title: Some(song.title.clone()),
        tempo: Some(tempo),
        strings: Some(6),
        time_sig: Some(song.time_sig.map(|n| if n == 0 { 4 } else { n })),
        notes,
        key: None,
        prefer_position: None,
    }
}
