//! Guitar theory engine: notes, scales, chords and fretting (`src/lib/theory.ts`).
//!
//! Where the TypeScript takes "a note name or a pitch class", these take the pitch class;
//! turn a name into one with [`note_to_pc`]. Fretting uses the theory string index
//! (0 = low E).

use serde::{Deserialize, Serialize};

use crate::js;

pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const FLAT_NAMES: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];

/// Enharmonic flats and sharps, as their sharp-side names.
pub const FLAT_TO_SHARP: [(&str, &str); 9] = [
    ("Cb", "B"),
    ("Db", "C#"),
    ("Eb", "D#"),
    ("Fb", "E"),
    ("Gb", "F#"),
    ("Ab", "G#"),
    ("Bb", "A#"),
    ("E#", "F"),
    ("B#", "C"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ScaleCategory {
    Scale,
    Mode,
    Pentatonic,
    Other,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ScaleDef {
    pub id: &'static str,
    pub name: &'static str,
    pub intervals: &'static [i32],
    pub degrees: &'static [&'static str],
    pub category: ScaleCategory,
}

const fn scale(
    id: &'static str,
    name: &'static str,
    intervals: &'static [i32],
    degrees: &'static [&'static str],
    category: ScaleCategory,
) -> ScaleDef {
    ScaleDef { id, name, intervals, degrees, category }
}

use ScaleCategory::{Mode, Other, Pentatonic, Scale};

const SEVEN: &[&str] = &["1", "2", "3", "4", "5", "6", "7"];

/// Every scale, in the shipped order (`SCALE_LIST`).
pub static SCALE_LIST: [ScaleDef; 16] = [
    scale("major", "Major (Ionian)", &[0, 2, 4, 5, 7, 9, 11], SEVEN, Scale),
    scale(
        "natural_minor",
        "Natural Minor (Aeolian)",
        &[0, 2, 3, 5, 7, 8, 10],
        &["1", "2", "b3", "4", "5", "b6", "b7"],
        Scale,
    ),
    scale(
        "harmonic_minor",
        "Harmonic Minor",
        &[0, 2, 3, 5, 7, 8, 11],
        &["1", "2", "b3", "4", "5", "b6", "7"],
        Scale,
    ),
    // Jazz / ascending form only (raised 6 and 7 both ways).
    scale(
        "melodic_minor",
        "Melodic Minor (ascending / jazz)",
        &[0, 2, 3, 5, 7, 9, 11],
        &["1", "2", "b3", "4", "5", "6", "7"],
        Scale,
    ),
    scale("dorian", "Dorian", &[0, 2, 3, 5, 7, 9, 10], &["1", "2", "b3", "4", "5", "6", "b7"], Mode),
    scale("phrygian", "Phrygian", &[0, 1, 3, 5, 7, 8, 10], &["1", "b2", "b3", "4", "5", "b6", "b7"], Mode),
    scale("lydian", "Lydian", &[0, 2, 4, 6, 7, 9, 11], &["1", "2", "3", "#4", "5", "6", "7"], Mode),
    scale("mixolydian", "Mixolydian", &[0, 2, 4, 5, 7, 9, 10], &["1", "2", "3", "4", "5", "6", "b7"], Mode),
    scale("locrian", "Locrian", &[0, 1, 3, 5, 6, 8, 10], &["1", "b2", "b3", "4", "b5", "b6", "b7"], Mode),
    scale("major_pentatonic", "Major Pentatonic", &[0, 2, 4, 7, 9], &["1", "2", "3", "5", "6"], Pentatonic),
    scale(
        "minor_pentatonic",
        "Minor Pentatonic",
        &[0, 3, 5, 7, 10],
        &["1", "b3", "4", "5", "b7"],
        Pentatonic,
    ),
    scale("blues", "Blues", &[0, 3, 5, 6, 7, 10], &["1", "b3", "4", "b5", "5", "b7"], Other),
    scale("whole_tone", "Whole Tone", &[0, 2, 4, 6, 8, 10], &["1", "2", "3", "#4", "#5", "#6"], Other),
    scale(
        "half_whole_dim",
        "Half-Whole Diminished",
        &[0, 1, 3, 4, 6, 7, 9, 10],
        &["1", "b2", "b3", "3", "#4", "5", "6", "b7"],
        Other,
    ),
    scale(
        "whole_half_dim",
        "Whole-Half Diminished",
        &[0, 2, 3, 5, 6, 8, 9, 11],
        &["1", "2", "b3", "4", "b5", "b6", "6", "7"],
        Other,
    ),
    scale(
        "chromatic",
        "Chromatic",
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        &["1", "b2", "2", "b3", "3", "4", "b5", "5", "b6", "6", "b7", "7"],
        Other,
    ),
];

/// The canonical id of a scale id or its camelCase alias; anything unknown is `major`.
pub fn resolve_scale_id(id: &str) -> &'static str {
    get_scale(id).id
}

/// `getScale`: by id or camelCase alias, else major.
pub fn get_scale(id: &str) -> &'static ScaleDef {
    let id = match id {
        "naturalMinor" => "natural_minor",
        "harmonicMinor" => "harmonic_minor",
        "melodicMinor" => "melodic_minor",
        "majorPentatonic" => "major_pentatonic",
        "minorPentatonic" => "minor_pentatonic",
        "wholeTone" => "whole_tone",
        "halfWholeDim" => "half_whole_dim",
        "wholeHalfDim" => "whole_half_dim",
        other => other,
    };
    SCALE_LIST.iter().find(|s| s.id == id).unwrap_or(&SCALE_LIST[0])
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ChordDef {
    pub id: &'static str,
    pub name: &'static str,
    pub intervals: &'static [i32],
    pub symbol: &'static str,
}

const fn chord(
    id: &'static str,
    name: &'static str,
    intervals: &'static [i32],
    symbol: &'static str,
) -> ChordDef {
    ChordDef { id, name, intervals, symbol }
}

pub static CHORDS: [ChordDef; 16] = [
    chord("maj", "Major", &[0, 4, 7], ""),
    chord("min", "Minor", &[0, 3, 7], "m"),
    chord("dim", "Diminished", &[0, 3, 6], "dim"),
    chord("aug", "Augmented", &[0, 4, 8], "aug"),
    chord("sus2", "Sus2", &[0, 2, 7], "sus2"),
    chord("sus4", "Sus4", &[0, 5, 7], "sus4"),
    chord("7", "Dominant 7", &[0, 4, 7, 10], "7"),
    chord("maj7", "Major 7", &[0, 4, 7, 11], "maj7"),
    chord("min7", "Minor 7", &[0, 3, 7, 10], "m7"),
    chord("dim7", "Dim 7", &[0, 3, 6, 9], "dim7"),
    chord("m7b5", "Half-dim", &[0, 3, 6, 10], "m7b5"),
    chord("9", "Dominant 9", &[0, 4, 7, 10, 14], "9"),
    chord("add9", "Add9", &[0, 4, 7, 14], "add9"),
    chord("6", "Major 6", &[0, 4, 7, 9], "6"),
    chord("min6", "Minor 6", &[0, 3, 7, 9], "m6"),
    chord("5", "Power chord", &[0, 7], "5"),
];

/// A chord by its id, else major.
pub fn get_chord(id: &str) -> &'static ChordDef {
    CHORDS.iter().find(|c| c.id == id).unwrap_or(&CHORDS[0])
}

/// Open strings in theory order: low E first.
pub const STANDARD_TUNING: [i32; 6] = [40, 45, 50, 55, 59, 64];

#[derive(Debug)]
pub struct TuningDef {
    pub id: &'static str,
    pub name: &'static str,
    pub midi: [i32; 6],
}

const fn tuning(id: &'static str, name: &'static str, midi: [i32; 6]) -> TuningDef {
    TuningDef { id, name, midi }
}

/// The preset tunings. `custom` is a placeholder: its notes come from the store that selects it.
pub static TUNINGS: [TuningDef; 7] = [
    tuning("standard", "Standard (EADGBE)", STANDARD_TUNING),
    tuning("drop_d", "Drop D", [38, 45, 50, 55, 59, 64]),
    tuning("half_down", "Half Step Down", [39, 44, 49, 54, 58, 63]),
    tuning("open_g", "Open G", [38, 43, 50, 55, 59, 62]),
    tuning("open_d", "Open D", [38, 45, 50, 54, 57, 62]),
    tuning("dadgad", "DADGAD", [38, 45, 50, 55, 57, 62]),
    tuning("custom", "Custom", STANDARD_TUNING),
];

pub fn tuning_preset(id: &str) -> Option<&'static TuningDef> {
    TUNINGS.iter().find(|t| t.id == id)
}

/// Six open strings from untrusted numbers: each rounded into 0–127; anything but six
/// numbers is standard tuning (`setEditorTuning`, `setSessionTuning`).
pub fn sanitize_tuning(tuning: Option<&[f64]>) -> [i32; 6] {
    match tuning {
        Some(t) if t.len() == 6 => std::array::from_fn(|i| {
            let n = if t[i].is_nan() { 0.0 } else { t[i] };
            js::round(n).clamp(0.0, 127.0) as i32
        }),
        _ => STANDARD_TUNING,
    }
}

/// The sharp-side name of a note name; `None` where the shipped app threw.
pub fn normalize_note_name(name: &str) -> Option<&'static str> {
    let cleaned = name.trim().replacen('♯', "#", 1).replacen('♭', "b", 1);
    let lookup = |s: &str| {
        NOTE_NAMES
            .iter()
            .copied()
            .find(|n| *n == s)
            .or_else(|| FLAT_TO_SHARP.iter().find(|(f, _)| *f == s).map(|(_, sharp)| *sharp))
    };
    lookup(&cleaned).or_else(|| {
        let mut chars = cleaned.chars();
        let upper: String = chars.next()?.to_uppercase().chain(chars).collect();
        lookup(&upper)
    })
}

/// The pitch class (0 = C) of a note name.
pub fn note_to_pc(note: &str) -> Option<i32> {
    let name = normalize_note_name(note)?;
    NOTE_NAMES.iter().position(|n| *n == name).map(|i| i as i32)
}

/// Any number folded into 0–11.
pub fn pitch_class(n: i32) -> i32 {
    n.rem_euclid(12)
}

pub fn pc_to_name(pc: i32) -> &'static str {
    NOTE_NAMES[pitch_class(pc) as usize]
}

fn octave_of(midi: i32) -> i32 {
    midi.div_euclid(12) - 1
}

pub fn midi_to_name(midi: i32) -> String {
    format!("{}{}", pc_to_name(midi), octave_of(midi))
}

/// Key-aware spelling: flats in flat keys and minor flavours, sharps otherwise.
pub fn midi_to_name_in_key(midi: i32, root_pc: i32, scale_id: &str) -> String {
    let scale_id = if scale_id.is_empty() { "major" } else { scale_id };
    let id = scale_id.to_lowercase();
    // The shipped app's camelCase → snake_case step only moves underscores about, so these
    // substring tests see the same words either way.
    let use_flats = ["minor", "dorian", "phrygian", "locrian", "blues"].iter().any(|w| id.contains(w))
        || [1, 3, 5, 8, 10].contains(&pitch_class(root_pc));
    let names = if use_flats { &FLAT_NAMES } else { &NOTE_NAMES };
    format!("{}{}", names[pitch_class(midi) as usize], octave_of(midi))
}

/// `nameToMidi`: a letter, an optional accidental and an optional octave.
pub fn name_to_midi(note: &str, default_octave: i32) -> Option<i32> {
    let mut chars = note.trim().chars().peekable();
    let letter = chars.next().filter(|c| matches!(c, 'A'..='G' | 'a'..='g'))?;
    let mut name = String::from(letter.to_ascii_uppercase());
    if let Some(acc) = chars.next_if(|c| matches!(c, '#' | 'b' | '♯' | '♭')) {
        name.push(match acc {
            '♯' => '#',
            '♭' => 'b',
            other => other,
        });
    }
    let rest: String = chars.collect();
    let octave = if rest.is_empty() {
        default_octave
    } else {
        let digits = rest.strip_prefix('-').unwrap_or(&rest);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        rest.parse().ok()?
    };
    let base = note_to_pc(&name)?;
    octave.checked_add(1)?.checked_mul(12)?.checked_add(base)
}

/// `noteToMidi`: an octave written in the name wins over `octave`.
pub fn note_to_midi(note: &str, octave: i32) -> Option<i32> {
    name_to_midi(note, if note.bytes().any(|b| b.is_ascii_digit()) { 4 } else { octave })
}

pub fn scale_pitch_classes(root_pc: i32, scale_id: &str) -> Vec<i32> {
    get_scale(scale_id).intervals.iter().map(|i| (pitch_class(root_pc) + i) % 12).collect()
}

pub fn scale_note_names(root_pc: i32, scale_id: &str) -> Vec<&'static str> {
    scale_pitch_classes(root_pc, scale_id).into_iter().map(pc_to_name).collect()
}

pub fn chord_pitch_classes(root_pc: i32, chord_id: &str) -> Vec<i32> {
    get_chord(chord_id).intervals.iter().map(|i| (pitch_class(root_pc) + i % 12) % 12).collect()
}

/// Chord-symbol quality text → chord id.
pub fn resolve_chord_id(quality: &str) -> &'static str {
    let quality = if quality.is_empty() { "maj" } else { quality };
    // A capital M alone means major ("M7"); lower-casing would make it minor.
    let raw = quality.trim();
    let major_m = raw.starts_with('M') && !matches!(raw.chars().nth(1), Some('a' | 'i' | 'A' | 'I'));
    let q = if major_m { format!("maj{}", &raw[1..]) } else { raw.to_owned() }.to_lowercase();
    match q.as_str() {
        "" | "maj" | "major" | "△" => return "maj",
        "m" | "min" | "minor" | "-" => return "min",
        "7" | "dom7" => return "7",
        "maj7" | "major7" | "△7" => return "maj7",
        "m7" | "min7" | "mi7" | "-7" => return "min7",
        "dim" | "°" | "o" => return "dim",
        "dim7" | "°7" | "o7" => return "dim7",
        "m7b5" | "min7b5" | "ø" | "ø7" | "halfdim" => return "m7b5",
        "aug" | "+" => return "aug",
        "sus2" => return "sus2",
        "sus4" | "sus" => return "sus4",
        "9" | "dom9" => return "9",
        "add9" => return "add9",
        "6" | "maj6" => return "6",
        "min6" | "m6" => return "min6",
        "5" | "power" => return "5",
        _ => {}
    }
    // Prefix match for symbols like "maj7#11" or "m7b9", in this order.
    if let Some(rest) = q.strip_prefix("major").or_else(|| q.strip_prefix("maj")) {
        return if ["7", "9", "11", "13"].iter().any(|n| rest.starts_with(n)) { "maj7" } else { "maj" };
    }
    if q.starts_with("11") || q.starts_with("13") {
        return "7";
    }
    const PREFIXES: [(&[&str], &str); 13] = [
        (&["maj7", "major7"], "maj7"),
        (&["m7b5", "min7b5", "ø"], "m7b5"),
        (&["m7", "min7", "mi7", "-7"], "min7"),
        (&["dim7", "°7", "o7"], "dim7"),
        (&["dim", "°"], "dim"),
        (&["aug", "+"], "aug"),
        (&["sus2"], "sus2"),
        (&["sus"], "sus4"),
        (&["add9"], "add9"),
        (&["9"], "9"),
        (&["m6", "min6"], "min6"),
        (&["6"], "6"),
        (&["7"], "7"),
    ];
    for (prefixes, id) in PREFIXES {
        if prefixes.iter().any(|p| q.starts_with(p)) {
            return id;
        }
    }
    if q.starts_with('m') || q.starts_with('-') { "min" } else { "maj" }
}

/// The chord's MIDI notes from middle C's octave.
pub fn chord_notes(root_pc: i32, quality: &str) -> Vec<i32> {
    let base = 60 + pitch_class(root_pc);
    get_chord(resolve_chord_id(quality)).intervals.iter().map(|i| base + i).collect()
}

/// The degree of `pc` above `root_pc` in a scale, if it belongs to it.
pub fn degree_of(pc: i32, root_pc: i32, scale: &ScaleDef) -> Option<&'static str> {
    let interval = pitch_class(pitch_class(pc) - pitch_class(root_pc));
    let idx = scale.intervals.iter().position(|i| *i == interval)?;
    scale.degrees.get(idx).copied()
}

pub fn degree_label(root_pc: i32, note_pc: i32, scale_id: &str) -> Option<&'static str> {
    degree_of(note_pc, root_pc, get_scale(scale_id))
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FretCell {
    pub string: usize,
    pub fret: i32,
    pub midi: i32,
    pub pc: i32,
    pub note: &'static str,
    pub in_scale: bool,
    pub is_root: bool,
    pub degree: Option<&'static str>,
}

/// One row per string, frets 0 to `frets` (the shipped default is 15).
pub fn build_fretboard(
    tuning: &[i32],
    frets: i32,
    root_pc: i32,
    scale_id: &str,
    lefty: bool,
) -> Vec<Vec<FretCell>> {
    let root = pitch_class(root_pc);
    let pcs = scale_pitch_classes(root, scale_id);
    let mut strings = tuning.to_vec();
    if lefty {
        strings.reverse();
    }
    let cell = |string: usize, open: i32, fret: i32| {
        let midi = open.saturating_add(fret);
        let pc = pitch_class(midi);
        FretCell {
            string,
            fret,
            midi,
            pc,
            note: pc_to_name(pc),
            in_scale: pcs.contains(&pc),
            is_root: pc == root,
            degree: degree_label(root, pc, scale_id),
        }
    };
    strings.iter().enumerate().map(|(s, &open)| (0..=frets).map(|f| cell(s, open, f)).collect()).collect()
}

/// Where one pitch is played: `string` is the theory index (0 = low E).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fretting {
    pub string: i32,
    pub fret: i32,
    pub midi: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrettingOptions {
    pub prefer_string: Option<i32>,
    /// Default 17.
    pub max_fret: Option<i32>,
    /// Default: the preferred fret.
    pub position_center: Option<i32>,
}

/// Keeps the first of the lowest-scoring candidates.
fn keep_best(best: &mut Option<(Fretting, f64)>, f: Fretting, score: f64) {
    if best.is_none_or(|(_, s)| score < s) {
        *best = Some((f, score));
    }
}

/// Every `(string index, fret)` that sounds `midi` within `0..=max_fret`.
fn places(midi: i32, tuning: &[i32], max_fret: i32) -> impl Iterator<Item = (usize, i32)> + '_ {
    tuning
        .iter()
        .enumerate()
        .map(move |(s, open)| (s, midi.saturating_sub(*open)))
        .filter(move |(_, fret)| (0..=max_fret).contains(fret))
}

fn gap(a: i32, b: i32) -> f64 {
    (f64::from(a) - f64::from(b)).abs()
}

/// `fret` frets above the twelfth, weighted.
fn above_twelve(fret: i32, weight: f64) -> f64 {
    if fret > 12 { f64::from(fret - 12) * weight } else { 0.0 }
}

fn fallback_fretting(midi: i32, tuning: &[i32], max_fret: i32) -> Fretting {
    let open = tuning.first().copied().unwrap_or(0);
    Fretting { string: 0, fret: midi.saturating_sub(open).clamp(0, max_fret.max(0)), midi }
}

/// Best fretting for one pitch on a tuning.
pub fn fretting_for_midi(
    midi: i32,
    tuning: &[i32],
    prefer_fret: i32,
    opts: FrettingOptions,
) -> Option<Fretting> {
    let max_fret = opts.max_fret.unwrap_or(17);
    let center = opts.position_center.unwrap_or(prefer_fret);
    let mut best = None;
    for (s, fret) in places(midi, tuning, max_fret) {
        let dist = gap(fret, prefer_fret);
        let string_jump = opts.prefer_string.map_or(0.0, |p| gap(s as i32, p) * 1.15);
        // Prefer staying in a hand position (4-fret window) and mid-neck comfort.
        let out_of_position = if gap(fret, center) > 4.0 { gap(fret, center) * 0.55 } else { 0.0 };
        let open_bias = if fret == 0 && prefer_fret > 3 { 0.4 } else { 0.0 };
        let score = dist * 1.1
            + string_jump
            + out_of_position
            + open_bias
            + above_twelve(fret, 0.08)
            + f64::from(fret) * 0.015
            + (tuning.len() as f64 - 1.0 - s as f64) * 0.02;
        keep_best(&mut best, Fretting { string: s as i32, fret, midi }, score);
    }
    best.map(|(f, _)| f)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FretPositionPrefer {
    #[default]
    Auto,
    Open,
    Mid,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SequenceOptions<'a> {
    /// Same length as the pitches: notes sharing an onset are fretted as a chord.
    pub onsets: Option<&'a [f64]>,
    /// Default 0.001.
    pub onset_eps: Option<f64>,
    pub prefer_position: FretPositionPrefer,
}

/// The hand's running position along a line.
struct Hand {
    prefer_fret: i32,
    prefer_string: Option<i32>,
    center: i32,
}

impl Hand {
    fn new(prefer: FretPositionPrefer) -> Self {
        let fret = match prefer {
            FretPositionPrefer::Open => 2,
            FretPositionPrefer::Mid => 7,
            FretPositionPrefer::Auto => 5,
        };
        Hand { prefer_fret: fret, prefer_string: None, center: fret }
    }

    /// Slow hand drift: don't teleport the position every note.
    fn follow(&mut self, f: Fretting) {
        self.prefer_fret = js::round_i32(f64::from(self.prefer_fret) * 0.35 + f64::from(f.fret) * 0.65);
        self.prefer_string = Some(f.string);
        if f.fret > 0 {
            self.center = js::round_i32(f64::from(self.center) * 0.55 + f64::from(f.fret) * 0.45);
        }
    }

    /// One note of a line. `next` triggers the one-note look-ahead when it is a leap away;
    /// chord-aware sequences weigh it without the position-window and high-fret terms.
    fn place(&self, midi: i32, next: Option<i32>, tuning: &[i32], max_fret: i32, chordal: bool) -> Fretting {
        let opts = FrettingOptions {
            prefer_string: self.prefer_string,
            max_fret: Some(max_fret),
            position_center: Some(self.center),
        };
        let base = fretting_for_midi(midi, tuning, self.prefer_fret, opts)
            .unwrap_or_else(|| fallback_fretting(midi, tuning, if chordal { max_fret } else { 17 }));
        let Some(next) = next.filter(|n| gap(*n, midi) >= 3.0) else { return base };
        let mut best = base;
        let mut best_cost = f64::INFINITY;
        for (s, fret) in places(midi, tuning, 17) {
            let mut here = gap(fret, self.prefer_fret) * 1.1
                + self.prefer_string.map_or(0.0, |p| gap(s as i32, p) * 1.2);
            if !chordal {
                here += if gap(fret, self.center) > 4.0 { gap(fret, self.center) * 0.5 } else { 0.0 };
            }
            // Cost of reaching the next note from this candidate.
            let mut next_cost: f64 = 6.0;
            for (ns, nf) in places(next, tuning, 17) {
                let mut c = gap(ns as i32, s as i32) * 1.3 + gap(nf, fret) * 0.55;
                if !chordal {
                    c += above_twelve(nf, 0.15);
                }
                next_cost = next_cost.min(c);
            }
            let cost = here * 0.65 + next_cost;
            if cost < best_cost {
                best_cost = cost;
                best = Fretting { string: s as i32, fret, midi };
            }
        }
        best
    }
}

/// A melody as playable frets with hand continuity.
pub fn fretting_sequence(midis: &[i32], tuning: &[i32], opts: SequenceOptions<'_>) -> Vec<Fretting> {
    if let Some(onsets) = opts.onsets.filter(|o| o.len() == midis.len() && !midis.is_empty()) {
        let eps = opts.onset_eps.unwrap_or(1e-3);
        return sequence_with_onsets(midis, onsets, tuning, eps, opts.prefer_position);
    }
    let max_fret = if opts.prefer_position == FretPositionPrefer::Open { 12 } else { 17 };
    let mut hand = Hand::new(opts.prefer_position);
    midis
        .iter()
        .enumerate()
        .map(|(i, &midi)| {
            let f = hand.place(midi, midis.get(i + 1).copied(), tuning, max_fret, false);
            hand.follow(f);
            f
        })
        .collect()
}

/// A simultaneous chord: one string per pitch in a compact shape, in the input order.
pub fn fret_chord_voices(
    midis: &[i32],
    tuning: &[i32],
    position_center: i32,
    max_fret: i32,
) -> Vec<Fretting> {
    let mut order: Vec<(i32, usize)> = midis.iter().copied().zip(0..).collect();
    order.sort_unstable();
    let mut used: Vec<i32> = Vec::new();
    // The highest and lowest fret taken so far, for the span penalty.
    let mut taken: Option<(i32, i32)> = None;
    let mut placed: Vec<(Fretting, usize)> = Vec::new();
    for (midi, idx) in order {
        let mut best = None;
        for (s, fret) in places(midi, tuning, max_fret) {
            if used.contains(&(s as i32)) {
                continue;
            }
            let span = taken.map_or(0.0, |(low, high)| gap(fret, low).max(gap(fret, high)));
            let score = gap(fret, position_center) * 1.1
                + if span > 4.0 { span * 0.7 } else { 0.0 }
                + above_twelve(fret, 0.12)
                + f64::from(fret) * 0.02;
            keep_best(&mut best, Fretting { string: s as i32, fret, midi }, score);
        }
        // Reuse a string only when no free one works.
        if best.is_none() {
            for (s, fret) in places(midi, tuning, max_fret) {
                let reuse = if used.contains(&(s as i32)) { 8.0 } else { 0.0 };
                let score = gap(fret, position_center) + reuse;
                keep_best(&mut best, Fretting { string: s as i32, fret, midi }, score);
            }
        }
        let f = best.map_or_else(|| fallback_fretting(midi, tuning, max_fret), |(f, _)| f);
        if !used.contains(&f.string) {
            used.push(f.string);
        }
        taken = Some(taken.map_or((f.fret, f.fret), |(l, h)| (l.min(f.fret), h.max(f.fret))));
        placed.push((f, idx));
    }
    placed.sort_by_key(|(_, idx)| *idx);
    placed.into_iter().map(|(f, _)| f).collect()
}

fn sequence_with_onsets(
    midis: &[i32],
    onsets: &[f64],
    tuning: &[i32],
    eps: f64,
    prefer: FretPositionPrefer,
) -> Vec<Fretting> {
    let mut out = Vec::with_capacity(midis.len());
    let mut hand = Hand::new(prefer);
    let max_fret = if prefer == FretPositionPrefer::Open { 12 } else { 17 };
    let mut i = 0;
    while i < midis.len() {
        let t0 = onsets[i];
        let mut j = i + 1;
        while j < midis.len() && (onsets[j] - t0).abs() <= eps {
            j += 1;
        }
        if j - i == 1 {
            let next = (j < midis.len() && (onsets[j] - t0).abs() > eps).then(|| midis[j]);
            let f = hand.place(midis[i], next, tuning, max_fret, true);
            out.push(f);
            hand.follow(f);
        } else {
            let grip = fret_chord_voices(&midis[i..j], tuning, hand.center, 17);
            let held: Vec<f64> = grip.iter().filter(|f| f.fret > 0).map(|f| f64::from(f.fret)).collect();
            if !held.is_empty() {
                let avg = held.iter().sum::<f64>() / held.len() as f64;
                hand.prefer_fret = js::round_i32(f64::from(hand.prefer_fret) * 0.3 + avg * 0.7);
                hand.center = js::round_i32(f64::from(hand.center) * 0.45 + avg * 0.55);
            }
            hand.prefer_string = grip.get(grip.len() / 2).map(|f| f.string);
            out.extend(grip);
        }
        i = j;
    }
    out
}

/// Second pass: reduces large string jumps where the same pitch sits closer.
pub fn smooth_fretting_run(run: &[Fretting], tuning: &[i32]) -> Vec<Fretting> {
    let mut out = run.to_vec();
    for i in 1..out.len() {
        let prev = out[i - 1];
        let cur = out[i];
        if gap(cur.string, prev.string) <= 1.0 && gap(cur.fret, prev.fret) <= 5.0 {
            continue;
        }
        let mut best = cur;
        let mut best_cost = gap(cur.string, prev.string) * 2.0 + gap(cur.fret, prev.fret) * 0.5;
        for (s, fret) in places(cur.midi, tuning, 17) {
            let cost =
                gap(s as i32, prev.string) * 2.0 + gap(fret, prev.fret) * 0.5 + above_twelve(fret, 0.2);
            if cost < best_cost {
                best_cost = cost;
                best = Fretting { string: s as i32, fret, midi: cur.midi };
            }
        }
        out[i] = best;
    }
    out
}

/// The nearest place for each pitch class around a hand position.
pub fn fretting_for_pcs(pcs: &[i32], tuning: &[i32], prefer_fret: i32, window: i32) -> Vec<Option<Fretting>> {
    pcs.iter()
        .map(|&pc| {
            let mut best = None;
            for (s, open) in tuning.iter().enumerate() {
                for fret in 0..=15 {
                    let midi = open.saturating_add(fret);
                    if pitch_class(midi) != pitch_class(pc) {
                        continue;
                    }
                    let inside = fret >= prefer_fret && fret <= prefer_fret.saturating_add(window);
                    let score =
                        gap(fret, prefer_fret) + if inside { 0.0 } else { 3.0 } + (15.0 - s as f64) * 0.05;
                    keep_best(&mut best, Fretting { string: s as i32, fret, midi }, score);
                }
            }
            best.map(|(f, _)| f)
        })
        .collect()
}

/// Every place in a fret range that sounds one of the pitch classes.
pub fn scale_positions(pcs: &[i32], tuning: &[i32], min_fret: i32, max_fret: i32) -> Vec<Fretting> {
    let set: Vec<i32> = pcs.iter().map(|&p| pitch_class(p)).collect();
    let mut out = Vec::new();
    for (s, open) in tuning.iter().enumerate() {
        for fret in min_fret..=max_fret {
            let midi = open.saturating_add(fret);
            if set.contains(&pitch_class(midi)) {
                out.push(Fretting { string: s as i32, fret, midi });
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedKey {
    pub root: &'static str,
    pub root_pc: i32,
    pub scale_id: &'static str,
    pub score: f64,
}

/// The best-covering key for a set of pitches (`detectKeyFromPcs`, `detectKeyAndScale`).
pub fn detect_key_from_pcs(pcs: &[i32]) -> DetectedKey {
    let mut seen = [false; 12];
    for &p in pcs {
        seen[pitch_class(p) as usize] = true;
    }
    const CANDIDATES: [&str; 7] =
        ["major", "natural_minor", "dorian", "mixolydian", "minor_pentatonic", "major_pentatonic", "blues"];
    let mut best = DetectedKey { root: "C", root_pc: 0, scale_id: "major", score: -1.0 };
    for scale_id in CANDIDATES {
        for root in 0..12 {
            let set = scale_pitch_classes(root, scale_id);
            let (mut hit, mut miss) = (0, 0);
            for p in (0..12).filter(|&p| seen[p as usize]) {
                if set.contains(&p) {
                    hit += 1;
                } else {
                    miss += 1;
                }
            }
            let coverage = f64::from(hit) / set.len().max(1) as f64;
            let score = f64::from(hit * 2 - miss * 3) + coverage;
            if score > best.score {
                best = DetectedKey { root: pc_to_name(root), root_pc: root, scale_id, score };
            }
        }
    }
    best
}

pub fn transpose_pc(pc: i32, semitones: i32) -> i32 {
    (i64::from(pc) + i64::from(semitones)).rem_euclid(12) as i32
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedChord {
    pub root: &'static str,
    pub quality: String,
    pub chord_id: &'static str,
}

pub fn parse_chord_symbol(symbol: &str) -> Option<ParsedChord> {
    let mut chars = symbol.trim().chars().peekable();
    let letter = chars.next().filter(|c| matches!(c, 'A'..='G' | 'a'..='g'))?;
    let mut root = String::from(letter.to_ascii_uppercase());
    if let Some(acc) = chars.next_if(|c| matches!(c, '#' | 'b' | '♯' | '♭')) {
        root.push(acc);
    }
    let rest: String = chars.collect();
    if rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let root = normalize_note_name(&root)?;
    let quality = if rest.trim().is_empty() { "maj" } else { rest.trim() };
    Some(ParsedChord { root, quality: quality.to_owned(), chord_id: resolve_chord_id(quality) })
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CagedShape {
    pub name: &'static str,
    pub open_root: i32,
    pub barre_hint: bool,
    pub fret: i32,
    pub quality: &'static str,
    pub root: &'static str,
}

/// The five CAGED forms of a root; `minor` only labels them.
pub fn caged_shapes(root_pc: i32, minor: bool) -> Vec<CagedShape> {
    [
        ("C form", 0, false),
        ("A form", 9, true),
        ("G form", 7, false),
        ("E form", 4, true),
        ("D form", 2, false),
    ]
    .into_iter()
    .map(|(name, open_root, barre_hint)| CagedShape {
        name,
        open_root,
        barre_hint,
        fret: pitch_class(pitch_class(root_pc) - open_root),
        quality: if minor { "minor" } else { "major" },
        root: pc_to_name(root_pc),
    })
    .collect()
}

pub fn interval_name(semitones: i32) -> &'static str {
    const NAMES: [&str; 12] = [
        "Unison",
        "Minor 2nd",
        "Major 2nd",
        "Minor 3rd",
        "Major 3rd",
        "Perfect 4th",
        "Tritone",
        "Perfect 5th",
        "Minor 6th",
        "Major 6th",
        "Minor 7th",
        "Major 7th",
    ];
    // Twelve semitones up is an octave, not a unison.
    if semitones != 0 && semitones % 12 == 0 {
        return "Octave";
    }
    NAMES[pitch_class(semitones) as usize]
}
