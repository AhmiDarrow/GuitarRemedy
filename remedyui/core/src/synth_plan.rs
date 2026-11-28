//! What a native player needs from `src/lib/audio.ts`: concert-pitch math, the play-along
//! synth's voice and envelope (Tone.js `PolySynth(Synth)`, triangle, ADSR 5 ms / 180 ms /
//! 0.35 / 600 ms at −6 dB) and the schedules of scales, chords and progressions as event
//! lists. Times are seconds after "now"; like the web app, the first note starts 50 ms in.
//!
//! Theory lookups (scale pitch classes, chord tones, chord symbols) come from `crate::theory`:
//! [`play_scale_plan`], [`play_chord_plan`] and [`progression_chords`] take what the shipped
//! player took (note names, scale ids, chord symbols); the `*_plan` functions under them take
//! the resolved numbers.

use crate::audio_to_midi::midi_to_hz;
use crate::js;
use crate::theory::{self, STANDARD_TUNING};

/// The synth voice: triangle oscillator through this envelope, at this gain.
pub const ATTACK_SEC: f64 = 0.005;
pub const DECAY_SEC: f64 = 0.18;
pub const SUSTAIN: f64 = 0.35;
pub const RELEASE_SEC: f64 = 0.6;
/// Synth volume, −6 dB.
pub const VOLUME_DB: f64 = -6.0;
/// Tone's `8n` at its default 120 BPM transport: the length of a single tapped note.
pub const DEFAULT_NOTE_SEC: f64 = 0.25;
/// Lead-in before the first scheduled note.
pub const LEAD_IN_SEC: f64 = 0.05;

/// Linear gain of [`VOLUME_DB`].
pub fn volume_gain() -> f64 {
    10f64.powf(VOLUME_DB / 20.0)
}

/// Concert A for playback: 400–480 Hz is honoured, anything else is 440 (`setPlaybackA4`).
pub fn clamp_playback_a4(hz: f64) -> f64 {
    if hz.is_finite() && (400.0..=480.0).contains(&hz) { hz } else { 440.0 }
}

/// Frequency of a MIDI note at `a4` (440 when `a4` is not a positive number).
pub fn midi_note_hz(midi: f64, a4: f64) -> f64 {
    midi_to_hz(midi, if a4.is_finite() && a4 > 0.0 { a4 } else { 440.0 })
}

/// A tapped note's length in seconds (at least 50 ms; `playNote`).
pub fn note_duration(seconds: f64) -> f64 {
    if seconds.is_finite() { js::max(0.05, seconds) } else { DEFAULT_NOTE_SEC }
}

/// MIDI note of a fretted string (`playFret`); `None` for an unknown string.
pub fn fret_midi(string_index: usize, fret: i32, tuning: Option<&[i32]>) -> Option<i32> {
    let open = tuning.and_then(|t| t.get(string_index)).or_else(|| STANDARD_TUNING.get(string_index))?;
    Some(open + fret)
}

/// Sounding notes → unique pitch classes 0–11, ascending (fretboard highlight).
pub fn midis_to_pitch_classes(midis: &[i32]) -> Vec<i32> {
    let mut pcs: Vec<i32> = midis.iter().map(|m| m.rem_euclid(12)).collect();
    pcs.sort_unstable();
    pcs.dedup();
    pcs
}

fn approach(from: f64, to: f64, rise: f64, t: f64) -> f64 {
    // Tone's exponentialApproachValueAtTime: setTargetAtTime with this time constant…
    let tc = (rise + 1.0).ln() / 200f64.ln();
    let target_at = |x: f64| to + (from - to) * (-x / tc).exp();
    // …held at 90 % of the ramp, then linear to the target at its end.
    let hold = rise * 0.9;
    if t < hold {
        target_at(t)
    } else if t < rise {
        let h = target_at(hold);
        h + (to - h) * ((t - hold) / (rise - hold))
    } else {
        to
    }
}

fn attack_decay(t: f64) -> f64 {
    if t <= 0.0 {
        0.0
    } else if t < ATTACK_SEC {
        t / ATTACK_SEC
    } else {
        approach(1.0, SUSTAIN, DECAY_SEC, t - ATTACK_SEC)
    }
}

/// Envelope level (0..1, before [`volume_gain`]) `t` seconds after a note starts that is
/// released after `hold` seconds; 0 once the release has finished.
pub fn envelope_level(t: f64, hold: f64) -> f64 {
    if t < hold {
        return attack_decay(t);
    }
    let level = attack_decay(hold);
    if level <= 0.0 {
        return 0.0;
    }
    approach(level, 0.0, RELEASE_SEC, t - hold)
}

/// How long a note sounds in total (hold + release).
pub fn sounding_sec(hold: f64) -> f64 {
    hold + RELEASE_SEC
}

/// A note to play: start time, pitch, and how long before its release.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlannedNote {
    pub time: f64,
    pub midi: i32,
    pub hz: f64,
    pub hold: f64,
}

/// A fretboard highlight (`PlayNotesEvent`): the notes sounding together from `time`.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub time: f64,
    pub midis: Vec<i32>,
    pub index: usize,
}

/// A scheduled phrase and how long it lasts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub notes: Vec<PlannedNote>,
    pub highlights: Vec<Highlight>,
    pub duration_sec: f64,
}

/// Options of [`sequence_plan`].
#[derive(Debug, Clone, Copy)]
pub struct SequenceOpts {
    pub bpm: f64,
    /// Note length in beats (0.5 = eighths).
    pub note_beats: f64,
    /// Spacing in beats (default: `note_beats`).
    pub gap_beats: Option<f64>,
    /// Hold each note this long (overrides `note_beats` for the length only).
    pub hold_sec: Option<f64>,
    pub a4: f64,
}

impl Default for SequenceOpts {
    fn default() -> Self {
        SequenceOpts { bpm: 80.0, note_beats: 0.5, gap_beats: None, hold_sec: None, a4: 440.0 }
    }
}

/// One note after another (`playMidiSequence`).
pub fn sequence_plan(midis: &[i32], o: SequenceOpts) -> Plan {
    let step = (60.0 / o.bpm) * o.gap_beats.unwrap_or(o.note_beats);
    let hold = match o.hold_sec {
        Some(h) => js::max(0.05, h),
        None => js::max(0.05, (60.0 / o.bpm) * o.note_beats * 0.9),
    };
    if midis.is_empty() {
        return Plan::default();
    }
    let mut plan = Plan { duration_sec: js::max(0.0, midis.len() as f64 * step), ..Default::default() };
    for (i, &m) in midis.iter().enumerate() {
        let t = LEAD_IN_SEC + i as f64 * step;
        plan.notes.push(PlannedNote { time: t, midi: m, hz: midi_note_hz(m as f64, o.a4), hold });
        plan.highlights.push(Highlight { time: t, midis: vec![m], index: i });
    }
    plan
}

/// The root a scale starts from: the name as given when it has an octave, else octave 3
/// (resolve with `crate::theory::name_to_midi`).
pub fn scale_root_name(root: &str) -> String {
    if root.bytes().any(|b| b.is_ascii_digit()) { root.to_string() } else { format!("{root}3") }
}

/// Scale walk up from `root_midi` through `pitch_classes` for `octaves`, then the top root;
/// `reverse` walks back down (`playScale`).
pub fn scale_notes(root_midi: i32, pitch_classes: &[i32], octaves: i32, reverse: bool) -> Vec<i32> {
    let mut notes = Vec::new();
    for o in 0..octaves {
        for &pc in pitch_classes {
            let mut m = root_midi + o * 12 + ((pc - (root_midi % 12) + 12) % 12);
            if m < root_midi {
                m += 12;
            }
            notes.push(m);
        }
    }
    notes.push(root_midi + octaves * 12);
    if reverse {
        let back: Vec<i32> = notes.iter().rev().skip(1).copied().collect();
        notes.extend(back);
    }
    notes
}

/// `playScale(root, scaleId)`: `None` for a root the shipped player could not read (it threw).
pub fn play_scale_plan(
    root: &str,
    scale_id: &str,
    octaves: i32,
    reverse: bool,
    bpm: f64,
    a4: f64,
) -> Option<Plan> {
    let pcs = theory::scale_pitch_classes(theory::note_to_pc(root)?, scale_id);
    let root_midi = theory::name_to_midi(&scale_root_name(root), 4)?;
    Some(scale_plan(root_midi, &pcs, octaves, reverse, bpm, a4))
}

/// Scale walk at `bpm` in eighths (`playScale`).
pub fn scale_plan(
    root_midi: i32,
    pitch_classes: &[i32],
    octaves: i32,
    reverse: bool,
    bpm: f64,
    a4: f64,
) -> Plan {
    sequence_plan(
        &scale_notes(root_midi, pitch_classes, octaves, reverse),
        SequenceOpts { bpm, note_beats: 0.5, a4, ..Default::default() },
    )
}

/// `playChord(root, qualityOrId)`: the octave in `root` is ignored; `None` for a root the
/// shipped player could not read (it threw).
pub fn play_chord_plan(root: &str, quality: &str, arpeggio: bool, bpm: f64, a4: f64) -> Option<Plan> {
    let name: String = root.chars().filter(|c| !c.is_ascii_digit()).collect();
    let pc = theory::note_to_pc(if name.is_empty() { root } else { &name })?;
    Some(chord_plan(&theory::chord_notes(pc, quality), arpeggio, bpm, a4))
}

/// A chord's tones strummed (30 ms roll, 1.2 s each, lasts 1.4 s) or arpeggiated in eighths
/// at `bpm` (`playChord`; tones from `crate::theory::chord_notes`).
pub fn chord_plan(midis: &[i32], arpeggio: bool, bpm: f64, a4: f64) -> Plan {
    if midis.is_empty() {
        return Plan::default();
    }
    if arpeggio {
        return sequence_plan(midis, SequenceOpts { bpm, note_beats: 0.5, a4, ..Default::default() });
    }
    let when = LEAD_IN_SEC;
    Plan {
        notes: midis
            .iter()
            .enumerate()
            .map(|(i, &m)| PlannedNote {
                time: when + i as f64 * 0.03,
                midi: m,
                hz: midi_note_hz(m as f64, a4),
                hold: 1.2,
            })
            .collect(),
        highlights: vec![Highlight { time: when, midis: midis.to_vec(), index: 0 }],
        duration_sec: 1.4,
    }
}

/// A resolved chord symbol of a progression: `name_to_midi(root + "3")`, the root's pitch
/// class and the chord's intervals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressionChord {
    pub root_midi: i32,
    pub root_pc: i32,
    pub intervals: Vec<i32>,
}

/// The chord symbols of `playProgression` resolved; `None` for one it skips.
pub fn progression_chords<S: AsRef<str>>(symbols: &[S]) -> Vec<Option<ProgressionChord>> {
    symbols
        .iter()
        .map(|sym| {
            let p = theory::parse_chord_symbol(sym.as_ref())?;
            Some(ProgressionChord {
                root_midi: theory::name_to_midi(&format!("{}3", p.root), 4)?,
                root_pc: theory::note_to_pc(p.root)?,
                intervals: theory::get_chord(p.chord_id).intervals.to_vec(),
            })
        })
        .collect()
}

/// A progression, `beats_per_chord` beats each, voiced upward from octave 3; unparsed
/// symbols (`None`) are skipped (`playProgression`).
pub fn progression_plan(
    chords: &[Option<ProgressionChord>],
    bpm: f64,
    beats_per_chord: f64,
    a4: f64,
) -> Plan {
    let beat_sec = 60.0 / bpm;
    let hold = js::max(0.2, beats_per_chord * beat_sec * 0.85);
    let gap = beats_per_chord * beat_sec;
    let mut plan = Plan::default();
    let mut i = 0usize;
    for chord in chords.iter().flatten() {
        let when = LEAD_IN_SEC + i as f64 * gap;
        let mut chord_midis = Vec::with_capacity(chord.intervals.len());
        for (v, &iv) in chord.intervals.iter().enumerate() {
            let pc = (chord.root_pc + (iv % 12)) % 12;
            let mut midi = chord.root_midi + ((pc - (chord.root_midi % 12) + 12) % 12);
            if midi < chord.root_midi {
                midi += 12;
            }
            chord_midis.push(midi);
            plan.notes.push(PlannedNote {
                time: when + v as f64 * 0.025,
                midi,
                hz: midi_note_hz(midi as f64, a4),
                hold,
            });
        }
        if !chord_midis.is_empty() {
            plan.highlights.push(Highlight { time: when, midis: chord_midis, index: i });
        }
        i += 1;
    }
    plan.duration_sec = js::max(0.0, i as f64 * gap + hold);
    plan
}
