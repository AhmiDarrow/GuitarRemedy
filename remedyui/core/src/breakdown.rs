//! Song import analysis (`src/lib/breakdown.ts`): MIDI, MusicXML, Guitar Pro and audio files
//! become a [`RemedyBreakdown`] (fretted tab, key, scale, explanation and practice plan).
//!
//! The shipped module kept the fretting tuning and position preference as session globals
//! (`setSessionTuning`, `setSessionPreferPosition`; the upload page also handed the same tuning
//! to `tabEdit`). Here every entry point takes them as [`ImportSettings`].
//!
//! Entry points for an upload: [`breakdown_file`] routes by name and MIME type, like
//! `breakdownFile`; [`midi_bytes_to_guitar_tabs`], [`music_xml_to_breakdown`],
//! [`breakdown_guitar_pro`], [`convert_audio_to_guitar_tabs`] and [`audio_midi_to_breakdown`]
//! handle one format each. Decoding audio files belongs to the interface: it passes a decoder.
//! Defaulted titles (`Untitled`, `MusicXML`, `GP import`, …) are catalog keys, as elsewhere.

use std::collections::HashMap;

use crate::audio_to_midi::{AudioToMidiResult, ConvertOpts, convert_decoded};
use crate::guitarpro::{
    GuitarProNote, GuitarProParseResult, GuitarProSource, gp_export_hint, is_guitar_pro_name,
    parse_guitar_pro,
};
use crate::midi::{MidiParseResult, MidiTempoEvent, parse_midi, ticks_to_beats_warped};
use crate::musicxml::{MusicXmlParseResult, parse_music_xml};
use crate::score::{BreakdownKey, ImportKind, RemedyBreakdown, TabEvent, TabNote, TabScore};
use crate::tab_edit::{apply_score_to_breakdown, clean_up_after_convert};
use crate::tab_score::clamp_import_bpm;
use crate::theory::{
    self, FretPositionPrefer, Fretting, FrettingOptions, STANDARD_TUNING, SequenceOptions,
    detect_key_from_pcs, fretting_for_midi, fretting_for_pcs, fretting_sequence, get_scale, midi_to_name,
    midi_to_name_in_key, smooth_fretting_run,
};
use crate::{Msg, js};

/// The fretting tuning (theory order, low E first; see [`theory::sanitize_tuning`]) and hand
/// position an import uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportSettings {
    pub tuning: [i32; 6],
    pub prefer_position: FretPositionPrefer,
}

impl Default for ImportSettings {
    fn default() -> Self {
        ImportSettings { tuning: STANDARD_TUNING, prefer_position: FretPositionPrefer::Auto }
    }
}

/// Theory string (0 = low E) → display string (0 = high e), clamped.
pub fn theory_string_to_display(string_low_e0: i32) -> i32 {
    (5 - string_low_e0.clamp(-1, 6)).clamp(0, 5)
}

/// Display string (0 = high e) → theory string (0 = low E), clamped.
pub fn display_string_to_theory(string_high_e0: i32) -> i32 {
    theory_string_to_display(string_high_e0)
}

/// MusicXML / Guitar Pro string (1 = high e … 6 = low E) → theory string.
pub fn music_xml_string_to_theory(string1to6: i32) -> i32 {
    match string1to6 {
        1..=6 => 6 - string1to6,
        // A 0–5 display index (of which only 0 is left here).
        0 => display_string_to_theory(0),
        _ => 0,
    }
}

/// MusicXML / Guitar Pro string (1 = high e … 6 = low E) → display string.
pub fn music_xml_string_to_display(string1to6: i32) -> i32 {
    theory_string_to_display(music_xml_string_to_theory(string1to6))
}

fn check_string(s: f64, label: &str, what: &str) -> Result<i32, String> {
    let n = js::round(s);
    if !n.is_finite() || !(0.0..=5.0).contains(&n) {
        return Err(format!(
            "{label}: expected {what} string 0..5 ({}), got {}",
            if what == "theory" { "low E=0" } else { "high e=0" },
            js::num(s)
        ));
    }
    Ok(n as i32)
}

/// A theory string index, or the shipped error text when it is outside 0–5.
pub fn assert_theory_string(s: f64, label: &str) -> Result<i32, String> {
    check_string(s, label, "theory")
}

/// A display string index, or the shipped error text when it is outside 0–5.
pub fn assert_display_string(s: f64, label: &str) -> Result<i32, String> {
    check_string(s, label, "display")
}

/// `durationBeats || 1`, at least an eighth of a beat.
fn note_length(beats: f64) -> f64 {
    if beats == 0.0 || beats.is_nan() { 1.0 } else { beats.max(0.125) }
}

fn events_to_notes(tab: &[TabEvent]) -> Vec<TabNote> {
    tab.iter()
        .map(|t| TabNote {
            string: theory_string_to_display(t.string),
            fret: t.fret,
            time: t.start_beat,
            duration: note_length(t.duration_beats),
            midi: Some(t.midi),
            ..TabNote::default()
        })
        .collect()
}

fn key_of(root: &str, scale_id: &str) -> BreakdownKey {
    BreakdownKey {
        root: root.to_owned(),
        scale_id: scale_id.to_owned(),
        scale_name: scale_name(scale_id).to_owned(),
    }
}

/// `SCALES[id]?.name || id`.
fn scale_name(scale_id: &str) -> &str {
    let s = get_scale(scale_id);
    if s.id == scale_id { s.name } else { scale_id }
}

/// The pitch class of a key root this module named itself.
fn root_pc(root: &str) -> i32 {
    theory::note_to_pc(root).unwrap_or(0)
}

fn scale_notes(root: &str, scale_id: &str) -> Vec<String> {
    theory::scale_note_names(root_pc(root), scale_id).into_iter().map(str::to_owned).collect()
}

/// `[...new Set(values)]`: first occurrences, in order.
fn unique<T: PartialEq + Copy>(values: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut out = Vec::new();
    for v in values {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

/// Fills in what `finish()` derived: the key label, display notes and the timed score.
fn finish(mut b: RemedyBreakdown) -> RemedyBreakdown {
    b.key_label = format!("{} {}", b.key.root, b.key.scale_name);
    b.tab_notes = events_to_notes(&b.tab);
    let time_sig = b.time_sig.unwrap_or([4, 4]);
    b.time_sig = Some(time_sig);
    b.scale_id = b.key.scale_id.clone();
    b.score = TabScore {
        title: Some(b.title.clone()),
        tempo: Some(b.tempo_bpm),
        key: Some(b.key_label.clone()),
        strings: Some(6),
        time_sig: Some(time_sig),
        notes: b.tab_notes.clone(),
        prefer_position: None,
    };
    b
}

/// MusicXML / MIDI key signature fifths → concert root and major / natural minor.
fn fifths_to_root(fifths: i32, mode: &str) -> (&'static str, &'static str) {
    const SHARP_MAJOR: [&str; 8] = ["C", "G", "D", "A", "E", "B", "F#", "C#"];
    const FLAT_MAJOR: [&str; 8] = ["C", "F", "Bb", "Eb", "Ab", "Db", "Gb", "Cb"];
    // Relative minors, by name on the circle.
    const SHARP_MINOR: [&str; 8] = ["A", "E", "B", "F#", "C#", "G#", "D#", "A#"];
    const FLAT_MINOR: [&str; 8] = ["A", "D", "G", "C", "F", "Bb", "Eb", "Ab"];
    let n = fifths.clamp(-7, 7);
    let i = n.unsigned_abs() as usize;
    if mode.to_lowercase().starts_with("min") {
        return (if n >= 0 { SHARP_MINOR[i] } else { FLAT_MINOR[i] }, "natural_minor");
    }
    (if n >= 0 { SHARP_MAJOR[i] } else { FLAT_MAJOR[i] }, "major")
}

fn fret_melody(
    midis: &[i32],
    tuning: &[i32; 6],
    onsets: Option<&[f64]>,
    prefer: FretPositionPrefer,
) -> Vec<Fretting> {
    let onsets = onsets.filter(|o| o.len() == midis.len());
    let run = fretting_sequence(
        midis,
        tuning,
        SequenceOptions { onsets, onset_eps: None, prefer_position: prefer },
    );
    // Smooth only monophonic runs: chord grips already have their own strings.
    if let Some(o) = onsets
        && o.windows(2).any(|w| (w[1] - w[0]).abs() < 1e-6)
    {
        return run;
    }
    smooth_fretting_run(&run, tuning)
}

/// Where a pitch goes when the fretting run has no entry for it.
fn fallback_fret(midi: i32, tuning: &[i32; 6]) -> Fretting {
    fretting_for_midi(midi, tuning, 0, FrettingOptions::default()).unwrap_or(Fretting {
        string: 0,
        fret: 0,
        midi,
    })
}

/// `Math.max(1, Math.min(16, n || 4))` of a meter part.
fn meter_part(n: f64) -> u32 {
    let n = js::round(n);
    if n == 0.0 || n.is_nan() { 4 } else { n.clamp(1.0, 16.0) as u32 }
}

/// Options of [`analyze_notes`].
#[derive(Clone, Copy, Debug, Default)]
pub struct AnalyzeOpts {
    pub tempo_bpm: Option<f64>,
    pub time_sig: Option<[f64; 2]>,
}

/// One note per beat → tab and key (`analyzeNotes`); `title` defaults to `Untitled`.
pub fn analyze_notes(
    midis: &[i32],
    title: Option<&str>,
    opts: AnalyzeOpts,
    s: &ImportSettings,
) -> RemedyBreakdown {
    let pcs: Vec<i32> = midis.iter().map(|m| m.rem_euclid(12)).collect();
    let detected = detect_key_from_pcs(&pcs);
    let frets = fret_melody(midis, &s.tuning, None, s.prefer_position);
    let tab: Vec<TabEvent> = midis
        .iter()
        .enumerate()
        .map(|(i, &midi)| {
            let f = frets.get(i).copied().unwrap_or_else(|| fallback_fret(midi, &s.tuning));
            TabEvent {
                string: f.string,
                fret: f.fret,
                midi,
                start_beat: i as f64,
                duration_beats: 1.0,
                note_name: midi_to_name_in_key(midi, detected.root_pc, detected.scale_id),
                ..TabEvent::default()
            }
        })
        .collect();
    let notes = scale_notes(detected.root, detected.scale_id);
    let tempo_bpm = clamp_import_bpm(opts.tempo_bpm.filter(|t| *t > 0.0).unwrap_or(100.0));
    let time_sig = opts.time_sig.map_or([4, 4], |[a, b]| [meter_part(a), meter_part(b)]);
    let key = key_of(detected.root, detected.scale_id);
    finish(RemedyBreakdown {
        kind: ImportKind::Midi,
        title: title.unwrap_or("Untitled").to_owned(),
        tempo_bpm,
        time_sig: Some(time_sig),
        pitch_classes: unique(pcs),
        explanation: vec![
            Msg::new("Analyzed {count} notes.").with("count", midis.len()),
            Msg::new("Detected tonal center ≈ {root} {scale}.")
                .with("root", detected.root)
                .with("scale", &key.scale_name),
            Msg::new("Scale tones: {tones}.").with("tones", notes.join(", ")),
            Msg::new("Fretting uses your session tuning (always editable)."),
        ],
        practice_plan: vec![
            Msg::new("Drone the root {root}, then ascend the scale slowly.").with("root", detected.root),
            Msg::new("Loop the first four notes at 70% tempo with a metronome."),
            Msg::new("Mark any stretch frets and isolate them for 2 minutes."),
            Msg::new("Play full phrase, then improvise using only scale tones."),
        ],
        confidence: estimate_note_confidence(midis, None, None),
        editable: true,
        key,
        scale_notes: notes,
        tab,
        ..RemedyBreakdown::default()
    })
}

/// What an import's notes came from, for [`estimate_note_confidence`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfidenceSource {
    Midi,
    Audio,
    MusicXml,
    GuitarPro,
}

/// A 0–1 ranking heuristic, not fret or rhythm accuracy: structured imports get a floor,
/// audio is capped.
pub fn estimate_note_confidence(
    midis: &[i32],
    avg_frame_conf: Option<f64>,
    source: Option<ConfidenceSource>,
) -> f64 {
    let (Some(&low), Some(&high)) = (midis.iter().min(), midis.iter().max()) else { return 0.15 };
    let pcs = unique(midis.iter().map(|m| m.rem_euclid(12))).len();
    let span = i64::from(high) - i64::from(low);
    // Prefer moderate register spans (melody-like) over noise sprays.
    let span_score = match span {
        ..=0 => 0.2,
        1..=24 => 0.35,
        25..=36 => 0.28,
        _ => 0.18,
    };
    let pc_score = js::min(0.35, pcs as f64 * 0.04);
    let length_score = js::min(0.2, (midis.len() as f64 + 1.0).log10() * 0.12);
    let mut base = 0.25 + span_score + pc_score + length_score;
    if let Some(c) = avg_frame_conf.filter(|c| c.is_finite()) {
        base = base * 0.45 + c.clamp(0.0, 1.0) * 0.55;
    }
    match source {
        Some(ConfidenceSource::MusicXml | ConfidenceSource::Midi) => base = js::max(base, 0.72),
        Some(ConfidenceSource::Audio) => base = js::min(base, 0.82),
        Some(ConfidenceSource::GuitarPro) => base = js::min(base, 0.9),
        None => {}
    }
    js::clamp(base, 0.12, 0.95)
}

/// The explanation, then the numbered practice plan, as one text (`remedyExplanation`).
pub fn remedy_explanation(result: &RemedyBreakdown, translate: impl Fn(&Msg) -> String) -> String {
    let mut lines: Vec<String> = result.explanation.iter().map(&translate).collect();
    lines.push(String::new());
    lines.push(translate(&Msg::new("Practice plan:")));
    lines
        .extend(result.practice_plan.iter().enumerate().map(|(i, p)| format!("{}. {}", i + 1, translate(p))));
    lines.join("\n")
}

/// A parsed MIDI file → tab and key (`midiToBreakdown`); `clean_up` quantizes and re-frets.
pub fn midi_to_breakdown(
    parsed: &MidiParseResult,
    title: &str,
    midi_bytes: Option<Vec<u8>>,
    clean_up: bool,
    s: &ImportSettings,
) -> RemedyBreakdown {
    let tpq = if parsed.ticks_per_quarter == 0 { 480 } else { parsed.ticks_per_quarter };
    let tempo_bpm = clamp_import_bpm(if parsed.tempo_bpm == 0.0 || parsed.tempo_bpm.is_nan() {
        120.0
    } else {
        parsed.tempo_bpm
    });
    let opening = [MidiTempoEvent { tick: 0, bpm: tempo_bpm }];
    let tempo_map: &[MidiTempoEvent] = if parsed.tempo_map.is_empty() { &opening } else { &parsed.tempo_map };
    let warp = parsed.has_tempo_changes;
    let time_sig = [
        meter_part(f64::from(parsed.time_signature.numerator)),
        match parsed.time_signature.denominator {
            0 => 4,
            d => d,
        },
    ];
    let raw: Vec<(i32, f64, f64)> = parsed
        .notes
        .iter()
        .map(|n| {
            let start = n.start_tick as f64;
            if warp {
                let start_beat = ticks_to_beats_warped(start, tpq, tempo_map, tempo_bpm);
                let end_tick = start + js::max(1.0, n.duration_ticks as f64);
                let end_beat = ticks_to_beats_warped(end_tick, tpq, tempo_map, tempo_bpm);
                (n.pitch, start_beat, js::max(0.125, end_beat - start_beat))
            } else {
                (n.pitch, start / f64::from(tpq), n.duration_ticks as f64 / f64::from(tpq))
            }
        })
        .collect();
    let midis: Vec<i32> = raw.iter().map(|n| n.0).collect();
    let onsets: Vec<f64> = raw.iter().map(|n| n.1).collect();
    // Chord-aware fretting: a shared start beat gets unique strings and a compact grip.
    let frets = fret_melody(&midis, &s.tuning, Some(&onsets), s.prefer_position);
    let preview_pcs: Vec<i32> = midis.iter().map(|m| m.rem_euclid(12)).collect();
    let preview = detect_key_from_pcs(&preview_pcs);
    let notes: Vec<TabEvent> = raw
        .iter()
        .enumerate()
        .map(|(i, &(midi, start_beat, duration_beats))| {
            let f = frets.get(i).copied().unwrap_or_else(|| fallback_fret(midi, &s.tuning));
            TabEvent {
                string: f.string,
                fret: f.fret,
                midi,
                start_beat,
                duration_beats: js::max(0.125, duration_beats),
                note_name: midi_to_name_in_key(midi, preview.root_pc, preview.scale_id),
                ..TabEvent::default()
            }
        })
        .collect();
    let pcs: Vec<i32> = notes.iter().map(|n| n.midi % 12).collect();
    let detected = detect_key_from_pcs(&pcs);
    let tones = scale_notes(detected.root, detected.scale_id);
    let mut warnings = Vec::new();
    if parsed.has_tempo_changes {
        let tempos: Vec<String> =
            unique(parsed.tempo_map.iter().map(|e| e.bpm)).into_iter().map(js::num).collect();
        warnings.push(
            Msg::new("MIDI has multiple tempos ({tempos} BPM). Note spacing is tempo-map warped so wall-clock feel is preserved at opening tempo {bpm} BPM.")
                .with("tempos", tempos.join(", "))
                .with("bpm", js::num(tempo_bpm)),
        );
    }
    if parsed.smpte_division {
        warnings.push(Msg::new(
            "MIDI used SMPTE time division; tick grid was normalized to 480 PPQ (timing may be approximate).",
        ));
    }
    if time_sig != [4, 4] {
        warnings.push(
            Msg::new("Time signature {num}/{den} preserved from MIDI.")
                .with("num", time_sig[0])
                .with("den", time_sig[1]),
        );
    }
    let key = key_of(detected.root, detected.scale_id);
    let confidence = estimate_note_confidence(&midis, None, Some(ConfidenceSource::Midi));
    let mut result = finish(RemedyBreakdown {
        kind: ImportKind::Midi,
        title: title.to_owned(),
        tempo_bpm,
        time_sig: Some(time_sig),
        pitch_classes: unique(pcs),
        explanation: vec![
            Msg::new("Imported MIDI with {count} notes.").with("count", notes.len()),
            Msg::new("Detected ≈ {root} {scale}.").with("root", detected.root).with("scale", &key.scale_name),
            Msg::new("Scale tones: {tones}.").with("tones", tones.join(", ")),
            Msg::new(
                "Fretting uses hand-continuity mapping with chord grips on shared onsets (always editable).",
            ),
            if parsed.has_tempo_changes {
                Msg::new("Opening tempo {bpm} BPM — mid-song tempo changes warped into beat positions.")
                    .with("bpm", js::num(tempo_bpm))
            } else {
                Msg::new("Tempo {bpm} BPM.").with("bpm", js::num(tempo_bpm))
            },
        ],
        practice_plan: vec![
            Msg::new("Play root {root} drone, then scale at 60% tempo.").with("root", detected.root),
            Msg::new("Isolate early measures at {bpm} BPM.").with("bpm", js::num(js::round(tempo_bpm * 0.7))),
            Msg::new("Highlight chord tones (1–3–5) in the tab."),
            Msg::new("Slow full run, then mark sticky frets."),
        ],
        confidence,
        editable: true,
        warnings,
        key,
        scale_notes: tones,
        tab: notes,
        ..RemedyBreakdown::default()
    });
    if clean_up {
        let cleaned = clean_up_after_convert(&result.score, &s.tuning);
        result = apply_score_to_breakdown(&result, &cleaned, &s.tuning);
        result
            .warnings
            .push(Msg::new("Auto-cleaned timing (8th grid) and re-fretted for playable positions."));
    }
    if midi_bytes.is_some() {
        result.midi_bytes = midi_bytes;
    }
    result
}

/// A parsed MusicXML score → tab (written string / fret when present) and its written key.
pub fn music_xml_to_breakdown(parsed: &MusicXmlParseResult, s: &ImportSettings) -> RemedyBreakdown {
    let mut warnings = Vec::new();
    // The parser always reports a key signature (0 fifths when the score has none).
    let (root, scale_id) =
        fifths_to_root(parsed.key_fifths, if parsed.mode.is_empty() { "major" } else { &parsed.mode });
    // Prefer the written key; only mention the detected one when it disagrees.
    if parsed.pitch_classes.len() >= 3 {
        let d = detect_key_from_pcs(&parsed.pitch_classes);
        if d.score > 2.0 && (d.root != root || d.scale_id != scale_id) {
            warnings.push(
                Msg::new("Written key is {written}; pitch content leans {detected}. Keeping the written key for practice labels.")
                    .with("written", format!("{root} {}", scale_name(scale_id)))
                    .with("detected", format!("{} {}", d.root, scale_name(d.scale_id))),
            );
        }
    }
    let tuning = &s.tuning;
    // Parser onsets first; voice cursors for notes without one.
    let mut voice_cursor: HashMap<i32, f64> = HashMap::new();
    let mut voice_last_onset: HashMap<i32, f64> = HashMap::new();
    let mut tab = Vec::new();
    let mut parser_onsets = 0;
    let divisions = f64::from(parsed.divisions.max(1));
    for n in &parsed.notes {
        let voice = if n.voice == 0 { 1 } else { n.voice };
        let fallback = (if n.duration == 0.0 || n.duration.is_nan() { 1.0 } else { n.duration }) / divisions;
        let dur = if n.duration_beats > 0.0 { n.duration_beats } else { fallback };
        let has_onset = n.start_beat.is_finite();
        let onset = if has_onset {
            n.start_beat
        } else if n.chord {
            voice_last_onset.get(&voice).or(voice_cursor.get(&voice)).copied().unwrap_or(0.0)
        } else {
            voice_cursor.get(&voice).copied().unwrap_or(0.0)
        };
        if has_onset {
            parser_onsets += 1;
        }
        let Some(midi) = n.pitch else {
            if !n.chord {
                voice_cursor.insert(voice, onset + dur);
                voice_last_onset.insert(voice, onset);
            }
            continue;
        };
        let (mut string, mut fret) = (n.string.map_or(0, music_xml_string_to_theory), n.fret.unwrap_or(0));
        if n.string.is_none() || n.fret.is_none() {
            let placed = fretting_for_midi(midi, tuning, 0, FrettingOptions::default())
                .or_else(|| fretting_for_pcs(&[midi % 12], tuning, 5, 4).into_iter().next().flatten());
            if let Some(f) = placed {
                (string, fret) = (f.string, f.fret);
            }
        }
        tab.push(TabEvent {
            string,
            fret,
            midi,
            start_beat: onset,
            duration_beats: dur,
            note_name: midi_to_name(midi),
            ..TabEvent::default()
        });
        voice_last_onset.insert(voice, onset);
        if !n.chord {
            voice_cursor.insert(voice, onset + dur);
        }
    }
    if parser_onsets == 0 && !tab.is_empty() {
        warnings.push(Msg::new("MusicXML notes lacked parser onsets — rebuilt voice cursors."));
    }
    let tones = scale_notes(root, scale_id);
    let tempo = clamp_import_bpm(parsed.tempo_bpm.filter(|t| *t > 0.0).unwrap_or(100.0));
    let time_sig = [
        meter_part(f64::from(parsed.time_signature.numerator)),
        match parsed.time_signature.denominator {
            0 => 4,
            d => d,
        },
    ];
    if time_sig != [4, 4] {
        warnings.push(
            Msg::new("Time signature {num}/{den} preserved from MusicXML.")
                .with("num", time_sig[0])
                .with("den", time_sig[1]),
        );
    }
    let midis: Vec<i32> = tab.iter().map(|t: &TabEvent| t.midi).collect();
    let key = key_of(root, scale_id);
    finish(RemedyBreakdown {
        kind: ImportKind::MusicXml,
        title: if parsed.title.is_empty() { "MusicXML".to_owned() } else { parsed.title.clone() },
        tempo_bpm: tempo,
        time_sig: Some(time_sig),
        pitch_classes: parsed.pitch_classes.clone(),
        explanation: vec![
            if parsed.title.is_empty() {
                Msg::new("Parsed MusicXML “score” with {count} pitched notes.").with("count", tab.len())
            } else {
                Msg::new("Parsed MusicXML “{title}” with {count} pitched notes.")
                    .with("title", &parsed.title)
                    .with("count", tab.len())
            },
            Msg::new("Key context: {root} {scale} (written key preferred).")
                .with("root", root)
                .with("scale", &key.scale_name),
            Msg::new("Scale tones: {tones}.").with("tones", tones.join(", ")),
            Msg::new(
                "Tab from MusicXML string/fret when present; otherwise fretted with your session tuning.",
            ),
        ],
        practice_plan: vec![
            Msg::new("Clap the rhythm away from the guitar once."),
            Msg::new("Play open-string rhythm skeleton, then add frets."),
            Msg::new("Loop any two-bar cell at slow tempo."),
            Msg::new("Name scale degrees while playing the melody."),
        ],
        confidence: estimate_note_confidence(&midis, None, Some(ConfidenceSource::MusicXml)),
        editable: true,
        warnings,
        key,
        scale_notes: tones,
        tab,
        ..RemedyBreakdown::default()
    })
}

/// `fileName.replace(/\.\w+$/, '') || fallback`.
fn title_from(file_name: &str, fallback: &'static str) -> String {
    let t = js::strip_extension(file_name);
    if t.is_empty() { fallback } else { t }.to_owned()
}

/// The placeholder melody of the deprecated `breakdownGuitarProStub`.
pub fn breakdown_guitar_pro_stub(file_name: &str, s: &ImportSettings) -> RemedyBreakdown {
    let notes = [64, 67, 69, 71, 72, 71, 69, 67]
        .iter()
        .enumerate()
        .map(|(i, &midi)| GuitarProNote {
            midi,
            start_beat: i as f64,
            duration_beats: 1.0,
            string: None,
            fret: None,
        })
        .collect();
    let parsed = GuitarProParseResult {
        title: title_from(file_name, "GP import"),
        tempo_bpm: 100.0,
        time_signature: None,
        notes,
        source: GuitarProSource::Stub,
        version_hint: None,
        warnings: vec![
            Msg::new("Guitar Pro binary parse fell back to a placeholder melody."),
            gp_export_hint(),
        ],
        music_xml: None,
    };
    guitar_pro_to_breakdown(&parsed, file_name, s)
}

fn gp_source_id(source: GuitarProSource) -> &'static str {
    match source {
        GuitarProSource::Gpif => "gpif",
        GuitarProSource::GpifZip => "gpif-zip",
        GuitarProSource::MusicXmlZip => "musicxml-zip",
        GuitarProSource::BinaryHeader => "binary-header",
        GuitarProSource::Stub => "stub",
    }
}

/// A Guitar Pro parse → tab and key; placeholders are marked and never meant for saving.
pub fn guitar_pro_to_breakdown(
    parsed: &GuitarProParseResult,
    file_name: &str,
    s: &ImportSettings,
) -> RemedyBreakdown {
    let source = gp_source_id(parsed.source);
    if let Some(mx) = parsed.music_xml.as_ref().filter(|m| !m.notes.is_empty()) {
        let b = music_xml_to_breakdown(mx, s);
        let title = if !parsed.title.is_empty() {
            parsed.title.clone()
        } else if !b.title.is_empty() {
            b.title.clone()
        } else {
            title_from(file_name, "GP import")
        };
        let mut explanation = vec![
            Msg::new("Guitar Pro package “{name}” contained MusicXML ({source}).")
                .with("name", file_name)
                .with("source", source),
        ];
        explanation.extend(b.explanation.iter().cloned());
        let warnings = parsed.warnings.iter().chain(&b.warnings).cloned().collect();
        return finish(RemedyBreakdown {
            kind: ImportKind::GuitarPro,
            title,
            warnings,
            explanation,
            status_message: Some(Msg::new("Guitar Pro → MusicXML → tabs · ready")),
            ..b
        });
    }

    let tuning = &s.tuning;
    let midis: Vec<i32> = parsed.notes.iter().map(|n| n.midi).collect();
    let frets = fretting_sequence(&midis, tuning, SequenceOptions::default());
    let tab: Vec<TabEvent> = parsed
        .notes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let (string, fret) = match (n.string, n.fret, frets.get(i)) {
                // GP strings count 1 = high e … 6 = low E.
                (Some(st), Some(fr), _) => (music_xml_string_to_theory(st), fr.max(0)),
                (_, _, Some(f)) => (f.string, f.fret),
                _ => fretting_for_midi(n.midi, tuning, 0, FrettingOptions::default())
                    .map_or((0, 0), |f| (f.string, f.fret)),
            };
            TabEvent {
                string,
                fret,
                midi: n.midi,
                start_beat: n.start_beat,
                duration_beats: note_length(n.duration_beats),
                note_name: midi_to_name(n.midi),
                ..TabEvent::default()
            }
        })
        .collect();
    let pcs: Vec<i32> = tab.iter().map(|t| t.midi.rem_euclid(12)).collect();
    let detected = detect_key_from_pcs(&pcs);
    let tones = scale_notes(detected.root, detected.scale_id);
    let is_stub = matches!(parsed.source, GuitarProSource::Stub | GuitarProSource::BinaryHeader);
    let tab_midis: Vec<i32> = tab.iter().map(|t| t.midi).collect();
    let confidence = if is_stub {
        0.2
    } else {
        estimate_note_confidence(&tab_midis, None, Some(ConfidenceSource::GuitarPro))
    };
    let time_sig = parsed.time_signature.map_or([4, 4], |t| {
        [meter_part(f64::from(t.numerator)), if t.denominator == 0 { 4 } else { t.denominator }]
    });
    let mut warnings = Vec::new();
    if time_sig != [4, 4] {
        warnings.push(
            Msg::new("Time signature {num}/{den} preserved from Guitar Pro.")
                .with("num", time_sig[0])
                .with("den", time_sig[1]),
        );
    }
    warnings.extend(parsed.warnings.iter().cloned());
    if is_stub {
        warnings.push(gp_export_hint());
        warnings.push(Msg::new("Placeholder melody — not auto-saved. Export MIDI/MusicXML for a real tab."));
    }
    let title =
        if parsed.title.is_empty() { title_from(file_name, "GP import") } else { parsed.title.clone() };
    let named = if parsed.title.is_empty() { file_name } else { &parsed.title };
    let tempo = if parsed.tempo_bpm == 0.0 || parsed.tempo_bpm.is_nan() { 120.0 } else { parsed.tempo_bpm };
    let mut explanation =
        vec![match (tab.is_empty(), parsed.version_hint.as_deref().filter(|h| !h.is_empty())) {
            (false, Some(hint)) => Msg::new("Guitar Pro “{title}” → {count} notes ({source}, {hint}).")
                .with("title", named)
                .with("count", tab.len())
                .with("source", source)
                .with("hint", hint),
            (false, None) => Msg::new("Guitar Pro “{title}” → {count} notes ({source}).")
                .with("title", named)
                .with("count", tab.len())
                .with("source", source),
            (true, _) => {
                Msg::new("Guitar Pro “{name}” opened but no pitched notes were readable ({source}).")
                    .with("name", file_name)
                    .with("source", source)
            }
        }];
    let key = key_of(detected.root, detected.scale_id);
    explanation.push(
        Msg::new("Key context ≈ {root} {scale}.").with("root", detected.root).with("scale", &key.scale_name),
    );
    if !tones.is_empty() {
        explanation.push(Msg::new("Scale tones: {tones}.").with("tones", tones.join(", ")));
    }
    explanation.push(if is_stub {
        Msg::new("PLACEHOLDER only — binary GP was not decoded. Export MIDI or MusicXML for real tabs. Not saved to Your tabs.")
    } else {
        Msg::new("GPIF/zip best-effort parse. Complex multi-voice scores may still need MIDI/MusicXML export.")
    });
    let practice_plan = if is_stub {
        vec![
            Msg::new("Re-export this score as MIDI (.mid) or MusicXML from Guitar Pro / TuxGuitar."),
            Msg::new("Upload the export here for accurate fretting and timing."),
            Msg::new("Do not practice the placeholder melody as if it were the song."),
        ]
    } else {
        vec![
            Msg::new("Check fretting against the original GP score if you have it open."),
            Msg::new("Loop the first four bars at {bpm} BPM.").with("bpm", js::num(js::round(tempo * 0.7))),
            Msg::new("Mark any stretch frets and isolate them for 2 minutes."),
            Msg::new("Save to Your tabs once the candidate looks right."),
        ]
    };
    let status = if is_stub {
        Msg::new("Guitar Pro · placeholder (not saved) — export MIDI/MusicXML")
    } else {
        Msg::new("Guitar Pro → tabs · {count} notes · ready").with("count", tab.len())
    };
    finish(RemedyBreakdown {
        kind: ImportKind::GuitarPro,
        title,
        tempo_bpm: clamp_import_bpm(tempo),
        time_sig: Some(time_sig),
        pitch_classes: unique(pcs),
        explanation,
        practice_plan,
        confidence,
        editable: true,
        is_placeholder: is_stub,
        warnings,
        status_message: Some(status),
        key,
        scale_notes: tones,
        tab,
        ..RemedyBreakdown::default()
    })
}

/// Guitar Pro bytes → tab; it never fails, it degrades to a marked placeholder. The tuning
/// also gives GPIF string + fret their pitches.
pub fn breakdown_guitar_pro(bytes: &[u8], file_name: &str, s: &ImportSettings) -> RemedyBreakdown {
    guitar_pro_to_breakdown(&parse_guitar_pro(bytes, file_name, &s.tuning), file_name, s)
}

/// An editable sketch from pitch hints (`breakdownAudioAssist`); without hints, a demo line.
pub fn breakdown_audio_assist(file_name: &str, pitch_hints: &[i32], s: &ImportSettings) -> RemedyBreakdown {
    // A minor-ish demo hints.
    const DEMO: [i32; 8] = [57, 60, 62, 64, 67, 64, 62, 60];
    let pitches = if pitch_hints.is_empty() { &DEMO[..] } else { pitch_hints };
    let base =
        analyze_notes(pitches, Some(&title_from(file_name, "Audio sketch")), AnalyzeOpts::default(), s);
    let mut explanation = vec![
        Msg::new("Audio assist for “{name}”.").with("name", file_name),
        if pitch_hints.is_empty() {
            Msg::new("No pitch tracker data yet — showing an editable candidate sketch.")
        } else {
            Msg::new("Using {count} pitch hints → candidate fretting.").with("count", pitch_hints.len())
        },
        Msg::new("Confirm every note on the fretboard; Remedy will not claim perfect transcription in v1."),
    ];
    explanation.extend(base.explanation.iter().skip(1).cloned());
    finish(RemedyBreakdown {
        kind: ImportKind::Audio,
        confidence: if pitch_hints.is_empty() { 0.25 } else { 0.45 },
        editable: true,
        warnings: vec![
            Msg::new(
                "Audio path is lead-biased multipitch assist (up to ~4 fretted voices) — not studio multi-track tabs.",
            ),
            Msg::new("Always edit candidate fretting before saving to your library."),
        ],
        explanation,
        practice_plan: vec![
            Msg::new("Verify each candidate note against what you hear."),
            Msg::new("Delete false positives before practicing."),
            Msg::new("Once edited, treat it like any MIDI-derived tab."),
            Msg::new("Save only after human confirm."),
        ],
        ..base
    })
}

/// Pipeline stages of the audio converter (the upload stepper).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConvertStage {
    Idle,
    Decode,
    AudioToMidi,
    MidiToTabs,
    Done,
    Error,
}

impl ConvertStage {
    /// The id the shipped app used.
    pub fn id(self) -> &'static str {
        match self {
            ConvertStage::Idle => "idle",
            ConvertStage::Decode => "decode",
            ConvertStage::AudioToMidi => "audio_to_midi",
            ConvertStage::MidiToTabs => "midi_to_tabs",
            ConvertStage::Done => "done",
            ConvertStage::Error => "error",
        }
    }
}

/// Audio extensions routed through decode → MIDI → tabs.
pub const AUDIO_EXTENSIONS: [&str; 15] = [
    "mp3", "wav", "wave", "ogg", "oga", "opus", "m4a", "aac", "mp4", "flac", "webm", "aiff", "aif", "caf",
    "wma",
];

/// The `<input accept>` value: audio and the structured tab sources.
pub const UPLOAD_ACCEPT: &str = ".mp3,.wav,.wave,.ogg,.oga,.opus,.m4a,.aac,.mp4,.flac,.webm,.aiff,.aif,.caf,.wma,audio/*,.mid,.midi,.xml,.musicxml,.mxl,.gp,.gp3,.gp4,.gp5,.gpx,.gp7,.gpif,.grtab,.grtab.json,.json";

pub const AUDIO_FORMATS_LABEL: &str = "MP3, WAV, M4A, OGG/Opus, FLAC, AAC/MP4, WebM, AIFF, CAF, WMA";

pub fn is_audio_upload_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| AUDIO_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

const AUDIO_MIME_TYPES: [&str; 16] = [
    "mpeg", "mp3", "wav", "x-wav", "wave", "ogg", "opus", "mp4", "m4a", "aac", "flac", "webm", "x-m4a",
    "aiff", "x-aiff", "x-caf",
];

/// A MIME type the converter takes (`audio/…`, or `video/webm` / `video/mp4`), parameters allowed.
pub fn is_audio_upload_mime(mime: Option<&str>) -> bool {
    let Some(mime) = mime else { return false };
    let mime = mime.trim().to_ascii_lowercase();
    let Some((main, rest)) = mime.split_once('/') else { return false };
    // The subtype runs to optional spaces and a `;` with anything after it.
    let (sub, params) = match rest.find(|c: char| c == ';' || c.is_whitespace()) {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, ""),
    };
    // `(\s*;.*)?$`: `.` stops at line terminators.
    let params_ok = params.is_empty()
        || (params.trim_start_matches(char::is_whitespace).starts_with(';')
            && !params
                .trim_start_matches(char::is_whitespace)
                .contains(['\n', '\r', '\u{2028}', '\u{2029}']));
    let known = match main {
        "audio" => AUDIO_MIME_TYPES.contains(&sub) || sub == "x-ms-wma",
        "video" => sub == "webm" || sub == "mp4",
        _ => false,
    };
    known && params_ok
}

/// The name or the MIME type says this is audio for the converter.
pub fn is_audio_upload(name: &str, mime: Option<&str>) -> bool {
    is_audio_upload_name(name) || is_audio_upload_mime(mime)
}

/// Extras of [`midi_bytes_to_guitar_tabs`].
#[derive(Clone, Debug, Default)]
pub struct MidiTabsExtra {
    /// Shown before the import's own warnings.
    pub warnings: Vec<Msg>,
    pub kind: Option<ImportKind>,
    pub status_message: Option<Msg>,
    pub confidence: Option<f64>,
    pub clean_up: bool,
}

/// MIDI file bytes → tab and key, for a `.mid` upload and the audio converter's output.
/// Fails only when the bytes are not a MIDI file.
pub fn midi_bytes_to_guitar_tabs(
    midi_bytes: &[u8],
    title: &str,
    extra: MidiTabsExtra,
    s: &ImportSettings,
) -> Result<RemedyBreakdown, Msg> {
    let parsed = parse_midi(midi_bytes)?;
    let stripped = js::strip_extension(title);
    let mut base = midi_to_breakdown(
        &parsed,
        if stripped.is_empty() { title } else { stripped },
        None,
        extra.clean_up,
        s,
    );
    if let Some(kind) = extra.kind {
        base.kind = kind;
    }
    if !extra.warnings.is_empty() {
        base.warnings = extra.warnings.into_iter().chain(base.warnings).collect();
    }
    if extra.status_message.is_some() {
        base.status_message = extra.status_message;
    }
    if let Some(c) = extra.confidence {
        base.confidence = c;
    }
    base.midi_bytes = Some(midi_bytes.to_vec());
    Ok(base)
}

/// `x || fallback` for a number.
fn or_number(x: f64, fallback: f64) -> f64 {
    if x == 0.0 || x.is_nan() { fallback } else { x }
}

/// A finished audio → MIDI conversion → cleaned, playable tab with each note's confidence and
/// articulation hint (`audioMidiToBreakdown`). Fails only if the converter's MIDI does not read.
pub fn audio_midi_to_breakdown(
    converted: &AudioToMidiResult,
    file_name: &str,
    s: &ImportSettings,
) -> Result<RemedyBreakdown, Msg> {
    let title = title_from(file_name, "Audio convert");
    let midi_bytes = converted.midi_bytes();
    if converted.notes.is_empty() {
        let empty = breakdown_audio_assist(file_name, &[], s);
        let mut warnings = converted.warnings.clone();
        warnings.push(Msg::new("No pitches locked — try a cleaner lead clip (or MIDI/MusicXML) instead."));
        let mut explanation = vec![
            Msg::new("1) Decoded “{name}” ({sec}s).")
                .with("name", file_name)
                .with("sec", js::to_fixed(converted.duration_sec, 1)),
            Msg::new("2) MP3→MIDI found no stable notes."),
            Msg::new("3) Tabs skipped — use a dry single-note melody, or upload MIDI/MusicXML."),
        ];
        explanation.extend(empty.explanation.iter().skip(2).cloned());
        let mut result = finish(RemedyBreakdown {
            kind: ImportKind::Audio,
            title,
            tempo_bpm: converted.tempo_bpm,
            confidence: 0.15,
            warnings,
            explanation,
            ..empty
        });
        result.midi_bytes = Some(midi_bytes);
        result.status_message = Some(Msg::new("MP3→MIDI found no notes"));
        return Ok(result);
    }

    let confidences: Vec<f64> =
        converted.notes.iter().map(|n| n.confidence.unwrap_or(f64::from(n.velocity) / 127.0)).collect();
    let avg_frame_conf = Some(confidences.iter().sum::<f64>() / confidences.len() as f64);
    let pitches: Vec<i32> = converted.notes.iter().map(|n| n.pitch).collect();
    let audio_conf = estimate_note_confidence(&pitches, avg_frame_conf, Some(ConfidenceSource::Audio));

    // MIDI → guitar tabs with playable fretting and a clean-up pass.
    let mut warnings = converted.warnings.clone();
    warnings.push(Msg::new("Converted via multipitch assist — use Clean up / Edit tab if anything is off."));
    let extra = MidiTabsExtra {
        warnings,
        kind: Some(ImportKind::Audio),
        status_message: Some(
            Msg::new("Audio → MIDI → tabs · {count} notes (cleaned)").with("count", converted.notes.len()),
        ),
        confidence: Some(audio_conf),
        clean_up: true,
    };
    let tabs = midi_bytes_to_guitar_tabs(&midi_bytes, &title, extra, s)?;
    let cleaned = clean_up_after_convert(&tabs.score, &s.tuning);

    // Confidence and articulation from the detected notes, by order (nearest beat once the
    // clean-up changed the count).
    let tempo_or_100 = or_number(converted.tempo_bpm, 100.0);
    let notes: Vec<TabNote> = cleaned
        .notes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let (conf, art, bend) = match converted.notes.get(i) {
                Some(src) => (Some(confidences[i]), src.articulation, src.bend_target),
                None => {
                    let mut best = &converted.notes[0];
                    let mut best_d = f64::INFINITY;
                    for c in &converted.notes {
                        let d = ((c.time_sec * tempo_or_100) / 60.0 - n.time).abs();
                        if d < best_d {
                            best_d = d;
                            best = c;
                        }
                    }
                    if best_d < 0.35 {
                        (
                            Some(best.confidence.unwrap_or(f64::from(best.velocity) / 127.0)),
                            best.articulation,
                            best.bend_target,
                        )
                    } else {
                        (None, None, None)
                    }
                }
            };
            TabNote {
                confidence: conf.or(n.confidence),
                articulation: art.filter(|a| *a != crate::score::Articulation::None).or(n.articulation),
                bend_target: bend,
                ..n.clone()
            }
        })
        .collect();
    let with_meta = TabScore { prefer_position: Some(s.prefer_position), notes, ..cleaned };
    let kept: Vec<i32> = with_meta.notes.iter().filter_map(|n| n.midi).collect();

    let mut warnings = converted.warnings.clone();
    warnings.push(Msg::new("Pipeline: audio → MIDI → tabs → auto clean (quantize + playable frets)."));
    warnings.push(Msg::new(
        "Still an assist draft — full-band mixes need ear checks; chords keep up to 4 voices when detected.",
    ));
    let sec = js::to_fixed(converted.duration_sec, 1);
    let decoded = if converted.analyzed_sec != 0.0
        && !converted.analyzed_sec.is_nan()
        && converted.analyzed_sec + 0.2 < converted.duration_sec
    {
        Msg::new("1) Decoded “{name}” ({sec}s @ {hz} Hz, analyzed {analyzed}s).")
            .with("name", file_name)
            .with("sec", sec)
            .with("hz", js::num(converted.sample_rate))
            .with("analyzed", js::to_fixed(converted.analyzed_sec, 0))
    } else {
        Msg::new("1) Decoded “{name}” ({sec}s @ {hz} Hz).")
            .with("name", file_name)
            .with("sec", sec)
            .with("hz", js::num(converted.sample_rate))
    };
    let explanation = vec![
        decoded,
        Msg::new("2) Audio→MIDI locked {count} notes @ ~{bpm} BPM (detected ≈ {detected}; lead emphasis + octave repair).")
            .with("count", converted.notes.len())
            .with("bpm", js::num(converted.tempo_bpm))
            .with("detected", js::num(converted.detected_tempo_bpm)),
        Msg::new("3) MIDI→tabs: {count} notes after cleanup · key ≈ {root} {scale}.")
            .with("count", with_meta.notes.len())
            .with("root", &tabs.key.root)
            .with("scale", &tabs.key.scale_name),
        Msg::new("Scale tones: {tones}. Confirm the first phrase against the recording.")
            .with("tones", tabs.scale_notes.join(", ")),
    ];
    let practice_plan = vec![
        Msg::new("Play the recording and check the first 8 tab notes by ear (A/B scrub in the editor)."),
        Msg::new("Loop sticky spots at ~{bpm} BPM.").with("bpm", js::num(js::round(tempo_or_100 * 0.7))),
        Msg::new("Use Edit tab → Clean up again, or fix frets by hand, then save to Your tabs."),
        Msg::new("Download the MIDI if you want to edit further in a DAW."),
    ];
    let status = tabs.status_message.clone();
    let draft = RemedyBreakdown {
        kind: ImportKind::Audio,
        title,
        tempo_bpm: or_number(converted.tempo_bpm, tabs.tempo_bpm),
        detected_tempo_bpm: Some(converted.detected_tempo_bpm),
        analyzed_sec: Some(converted.analyzed_sec),
        note_confidences: Some(confidences.clone()),
        confidence: estimate_note_confidence(&kept, avg_frame_conf, Some(ConfidenceSource::Audio)),
        editable: true,
        warnings,
        explanation,
        practice_plan,
        ..tabs
    };
    let mut polished = apply_score_to_breakdown(&draft, &with_meta, &s.tuning);
    polished.midi_bytes = Some(midi_bytes);
    polished.status_message = status.or_else(|| {
        Some(Msg::new("Audio → MIDI → tabs · {count} notes").with("count", with_meta.notes.len()))
    });
    Ok(polished)
}

/// Decoded audio for [`convert_audio_to_guitar_tabs`]: one buffer per channel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DecodedAudio {
    pub channels: Vec<Vec<f32>>,
    pub sample_rate: f64,
}

/// The whole audio path: decode (the interface's `decode`, called after the decode stage is
/// reported) → MIDI → guitar tabs, with progress for the upload stepper. A file that does
/// not decode gives an editable sketch that says so (`convertAudioToGuitarTabs`).
pub fn convert_audio_to_guitar_tabs(
    file_name: &str,
    decode: impl FnOnce() -> Result<DecodedAudio, Msg>,
    opts: &ConvertOpts,
    s: &ImportSettings,
    progress: &mut dyn FnMut(ConvertStage, Msg),
) -> RemedyBreakdown {
    let name = if file_name.is_empty() { "audio.mp3" } else { file_name };
    progress(ConvertStage::Decode, Msg::new("1/3 Decoding audio…"));
    progress(ConvertStage::AudioToMidi, Msg::new("2/3 Converting audio → MIDI…"));
    let mut step = |pct: f64, message: Msg| {
        progress(
            ConvertStage::AudioToMidi,
            Msg::new("2/3 {message} ({pct}%)").with_msg("message", message).with("pct", js::num(pct)),
        );
    };
    // The shipped converter decoded the file itself, after this step.
    step(2.0, Msg::new("Decoding audio…"));
    let converted = decode().map(|audio| {
        let channels: Vec<&[f32]> = audio.channels.iter().map(Vec::as_slice).collect();
        convert_decoded(&channels, audio.sample_rate, opts, &mut step)
    });
    let result = converted.and_then(|converted| {
        progress(ConvertStage::MidiToTabs, Msg::new("3/3 MIDI → guitar tabs…"));
        audio_midi_to_breakdown(&converted, name, s)
    });
    match result {
        Ok(result) => {
            let done =
                result.status_message.clone().unwrap_or_else(|| Msg::new("Done · audio → MIDI → tabs"));
            progress(ConvertStage::Done, done);
            result
        }
        Err(detail) => {
            progress(
                ConvertStage::Error,
                Msg::new("Converter failed: {detail}").with_msg("detail", detail.clone()),
            );
            let fallback = breakdown_audio_assist(name, &[], s);
            let mut warnings = vec![
                Msg::new("MP3→MIDI could not decode this file ({detail}).")
                    .with_msg("detail", detail.clone()),
            ];
            warnings.extend(fallback.warnings.iter().cloned());
            let mut explanation = vec![
                Msg::new("Audio “{name}” failed the MP3→MIDI→tabs pipeline.").with("name", name),
                Msg::new("Showing an editable sketch — or re-export as MIDI/MusicXML for the solid path."),
            ];
            explanation.extend(fallback.explanation.iter().skip(2).cloned());
            finish(RemedyBreakdown {
                warnings,
                explanation,
                status_message: Some(Msg::new("Converter error: {detail}").with_msg("detail", detail)),
                ..fallback
            })
        }
    }
}

/// `TextDecoder().decode()`: UTF-8 with replacement, without a byte-order mark.
fn utf8_text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()
}

/// An uploaded file → tab and key, routed by name and MIME type (`breakdownFile`): MIDI,
/// MusicXML, Guitar Pro, audio (through `decode_audio`), else a MIDI read attempt, else an
/// honest "unknown format" result. Fails where the shipped code threw: a `.mid` that is not
/// MIDI, or a `.xml` that is not MusicXML.
pub fn breakdown_file(
    name: &str,
    mime: Option<&str>,
    bytes: &[u8],
    decode_audio: impl FnOnce(&[u8]) -> Result<DecodedAudio, Msg>,
    opts: &ConvertOpts,
    s: &ImportSettings,
    progress: &mut dyn FnMut(ConvertStage, Msg),
) -> Result<RemedyBreakdown, Msg> {
    let lower = name.to_lowercase();
    if lower.ends_with(".mid") || lower.ends_with(".midi") {
        progress(ConvertStage::MidiToTabs, Msg::new("MIDI → guitar tabs…"));
        let extra = MidiTabsExtra {
            status_message: Some(Msg::new("MIDI → tabs · ready")),
            ..MidiTabsExtra::default()
        };
        let result = midi_bytes_to_guitar_tabs(bytes, name, extra, s)?;
        progress(ConvertStage::Done, result.status_message.clone().unwrap_or_else(|| Msg::new("Done")));
        return Ok(result);
    }
    if lower.ends_with(".xml") || lower.ends_with(".musicxml") {
        progress(ConvertStage::MidiToTabs, Msg::new("Parsing MusicXML → tabs…"));
        let mut result = music_xml_to_breakdown(&parse_music_xml(&utf8_text(bytes))?, s);
        let status = Msg::new("MusicXML → tabs · ready");
        result.status_message = Some(status.clone());
        progress(ConvertStage::Done, status);
        return Ok(result);
    }
    if is_guitar_pro_name(name) || lower.ends_with(".gpif") {
        progress(ConvertStage::MidiToTabs, Msg::new("Guitar Pro → tabs (best-effort)…"));
        let mut result = breakdown_guitar_pro(bytes, name, s);
        if result.is_placeholder {
            result.warnings.push(Msg::new(
                "Guitar Pro binary is best-effort — placeholder notes are never auto-saved. Prefer MIDI/MusicXML export from your editor.",
            ));
        }
        progress(ConvertStage::Done, result.status_message.clone().unwrap_or_else(|| Msg::new("Done")));
        return Ok(result);
    }
    // The main path: audio → MIDI → guitar tabs.
    if is_audio_upload(&lower, mime) {
        return Ok(convert_audio_to_guitar_tabs(name, || decode_audio(bytes), opts, s, progress));
    }
    progress(ConvertStage::MidiToTabs, Msg::new("Trying MIDI parse…"));
    if let Ok(result) = midi_bytes_to_guitar_tabs(bytes, name, MidiTabsExtra::default(), s) {
        return Ok(result);
    }
    progress(ConvertStage::Error, Msg::new("Unknown format"));
    Ok(finish(RemedyBreakdown {
        kind: ImportKind::Unknown,
        title: name.to_owned(),
        tempo_bpm: 100.0,
        time_sig: Some([4, 4]),
        is_placeholder: true,
        key: BreakdownKey { root: "C".into(), scale_id: "major".into(), scale_name: "Major (Ionian)".into() },
        scale_notes: scale_notes("C", "major"),
        explanation: vec![
            Msg::new("Could not detect format for “{name}”.").with("name", name),
            Msg::new("Upload audio ({formats}) for convert → MIDI → tabs, or a .mid / MusicXML file.")
                .with("formats", AUDIO_FORMATS_LABEL),
        ],
        practice_plan: vec![Msg::new(
            "Re-export from your DAW as MIDI or MusicXML, or try a clean monophonic MP3/WAV.",
        )],
        confidence: 0.0,
        editable: true,
        warnings: vec![Msg::new("Unknown format")],
        status_message: Some(Msg::new("Unknown format")),
        ..RemedyBreakdown::default()
    }))
}

/// Debug / sample ASCII tab from theory-order events, placed by onset (`tabToAscii`);
/// `beats_per_measure` defaults to 4 and `cols_per_beat` to 2.
pub fn tab_to_ascii(
    tab: &[TabEvent],
    measures: usize,
    beats_per_measure: Option<i32>,
    cols_per_beat: Option<i32>,
) -> String {
    let beats_per = beats_per_measure.unwrap_or(4).clamp(1, 16) as usize;
    let cols_per_beat = cols_per_beat.unwrap_or(2).clamp(1, 8) as usize;
    let cols = beats_per * cols_per_beat;
    let max_beat = measures as f64 * beats_per as f64;
    let mut lines: Vec<String> = ["e|", "B|", "G|", "D|", "A|", "E|"].map(String::from).to_vec();
    for m in 0..measures {
        let mut grid: Vec<Vec<Option<String>>> = vec![vec![None; cols]; 6];
        let m0 = (m * beats_per) as f64;
        let m1 = m0 + beats_per as f64;
        for t in tab {
            let start = if t.start_beat.is_finite() { t.start_beat } else { 0.0 };
            if start < m0 || start >= m1 || start >= max_beat {
                continue;
            }
            let row = theory_string_to_display(t.string) as usize;
            let col = js::round((start - m0) * cols_per_beat as f64).clamp(0.0, (cols - 1) as f64) as usize;
            let cell = &mut grid[row][col];
            if cell.is_none() {
                *cell = Some(t.fret.clamp(0, 24).to_string());
            }
        }
        for (line, row) in lines.iter_mut().zip(&grid) {
            for v in row {
                match v {
                    Some(v) => line.push_str(&format!("{v:->2}")),
                    None => line.push_str("--"),
                }
            }
            line.push('|');
        }
    }
    lines.join("\n")
}
