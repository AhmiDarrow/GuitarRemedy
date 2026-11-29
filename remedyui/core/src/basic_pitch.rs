//! Spotify Basic Pitch multipitch assist, ported from `src/lib/basicPitchAssist.ts`, running
//! the shipped model natively.
//!
//! The model (`public/models/basic-pitch`, TensorFlow.js graph format) is executed by a small
//! interpreter for its graph ([`graph`]), with the TensorFlow.js CPU kernels' arithmetic, so
//! no Python, converter step or native library is needed. The windowing (`inference.ts`) and
//! note decoding (`toMidi.ts`) are ported from `@spotify/basic-pitch` 1.0.1.
//!
//! Basic Pitch, its weights and the ported code: Copyright 2022 Spotify AB, licensed under the
//! Apache License, Version 2.0 (<http://www.apache.org/licenses/LICENSE-2.0>); see
//! `docs/THIRD_PARTY.md`.

// `!(a > b)` spells out how the JavaScript comparisons treat NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod graph;

use std::borrow::Cow;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::mpsc;

use crate::audio_to_midi::{DEFAULT_TPQ, DetectedNote};
use crate::js;

/// Basic Pitch's sample rate.
pub const BP_SR: f64 = 22050.0;
/// Bundled model, as the web build serves it.
pub const BASIC_PITCH_MODEL_URL: &str = "/models/basic-pitch/model.json";

const MODEL_JSON: &str = include_str!("../../../public/models/basic-pitch/model.json");
const MODEL_WEIGHTS: &[u8] = include_bytes!("../../../public/models/basic-pitch/group1-shard1of1.bin");

const FFT_HOP: usize = 256;
const ANNOTATIONS_FPS: f64 = 86.0; // floor(22050 / 256)
const AUDIO_N_SAMPLES: usize = 22050 * 2 - FFT_HOP;
const N_OVERLAPPING_FRAMES: usize = 30;
const N_OVERLAP_OVER_2: usize = N_OVERLAPPING_FRAMES / 2;
const OVERLAP_LENGTH_FRAMES: usize = N_OVERLAPPING_FRAMES * FFT_HOP;
const HOP_SIZE: usize = AUDIO_N_SAMPLES - OVERLAP_LENGTH_FRAMES;
const ANNOT_N_FRAMES: usize = 86 * 2;
const MIDI_OFFSET: f64 = 21.0;
const MAX_FREQ_IDX: usize = 87;
/// Frames of model output per pitch (88 piano keys) and per contour bin (3 per semitone).
pub const N_PITCHES: usize = 88;
pub const N_CONTOUR_BINS: usize = 264;

/// A Basic Pitch note event in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BasicPitchNote {
    pub start_time_seconds: f64,
    pub duration_seconds: f64,
    pub pitch_midi: f64,
    pub amplitude: f64,
}

/// Linear resample of mono PCM (borrows the input when the rate already matches).
pub fn resample_mono(samples: &[f32], from_rate: f64, to_rate: f64) -> Cow<'_, [f32]> {
    if !from_rate.is_finite() || from_rate <= 0.0 {
        return Cow::Borrowed(samples);
    }
    if (from_rate - to_rate).abs() < 0.5 {
        return Cow::Borrowed(samples);
    }
    let ratio = from_rate / to_rate;
    let n = js::max(1.0, (samples.len() as f64 / ratio).floor());
    let n = if n.is_finite() { n as usize } else { 0 };
    let at = |j: f64| -> f64 {
        if samples.is_empty() {
            return 0.0;
        }
        let last = samples.len() - 1;
        samples[(j as usize).min(last)] as f64
    };
    (0..n)
        .map(|i| {
            let src = i as f64 * ratio;
            let j = src.floor();
            let fr = src - j;
            let a = at(j);
            let b = at(j + 1.0);
            (a + (b - a) * fr) as f32
        })
        .collect::<Vec<f32>>()
        .into()
}

fn register_score(midi: f64) -> f64 {
    if !(36.0..=88.0).contains(&midi) {
        0.0
    } else if (45.0..=76.0).contains(&midi) {
        1.0
    } else if (40.0..45.0).contains(&midi) {
        0.75
    } else if midi > 76.0 && midi <= 84.0 {
        0.7
    } else {
        0.35
    }
}

fn reg(n: &DetectedNote) -> f64 {
    register_score(n.pitch as f64)
}

fn conf(n: &DetectedNote, d: f64) -> f64 {
    n.confidence.unwrap_or(d)
}

/// Basic Pitch note events → detected notes in ticks at `tempo_bpm` (+ A4 shift).
pub fn basic_pitch_notes_to_detected(
    notes: &[BasicPitchNote],
    tempo_bpm: f64,
    tpq: f64,
    a4: f64,
) -> Vec<DetectedNote> {
    let tempo = if tempo_bpm.is_nan() || tempo_bpm == 0.0 { 100.0 } else { tempo_bpm };
    let bpm = js::clamp(tempo, 30.0, 300.0);
    let sec_per_beat = 60.0 / bpm;
    let shift = if a4.is_finite() && a4 > 0.0 && (a4 - 440.0).abs() > 0.05 {
        js::round(12.0 * (a4 / 440.0).log2())
    } else {
        0.0
    };
    let mut out: Vec<DetectedNote> = notes
        .iter()
        .filter(|n| {
            n.pitch_midi.is_finite()
                && n.duration_seconds > 0.04
                && n.pitch_midi + shift >= 36.0
                && n.pitch_midi + shift <= 88.0
        })
        .map(|n| {
            let pitch = js::round(n.pitch_midi) + shift;
            let start_sec = js::max(0.0, n.start_time_seconds);
            let dur_sec = js::max(0.05, n.duration_seconds);
            let c = js::clamp(n.amplitude, 0.0, 1.0);
            DetectedNote {
                pitch: pitch as i32,
                start: js::round((start_sec / sec_per_beat) * tpq) as i64,
                duration: js::max(1.0, js::round((dur_sec / sec_per_beat) * tpq)) as i64,
                velocity: js::clamp(js::round(40.0 + c * 87.0), 1.0, 127.0) as i32,
                time_sec: start_sec,
                duration_sec: dur_sec,
                confidence: Some(c),
                articulation: None,
                bend_target: None,
            }
        })
        .collect();
    out.sort_by(|a, b| a.start.cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
    out
}

/// Prefer frettable guitar-register notes when Basic Pitch returns a dense poly spray.
pub fn thin_to_guitar_lead(notes: &[DetectedNote], max_simul: usize) -> Vec<DetectedNote> {
    if notes.is_empty() {
        return Vec::new();
    }
    let score = |n: &DetectedNote| reg(n) * (0.4 + 0.6 * conf(n, 0.5));
    let kept: Vec<&DetectedNote> = if notes.len() > 8 {
        let mut scored: Vec<(&DetectedNote, f64)> = notes.iter().map(|n| (n, score(n))).collect();
        scored.sort_by(|a, b| js::cmp(b.1, a.1));
        let at = (scored.len() - 1).min((scored.len() as f64 * 0.7).floor() as usize);
        let floor = scored[at].1;
        let mut kept: Vec<&DetectedNote> =
            scored.into_iter().filter(|x| x.1 >= floor * 0.85).map(|x| x.0).collect();
        kept.sort_by_key(|n| n.start);
        kept
    } else {
        let mut kept: Vec<&DetectedNote> = notes.iter().collect();
        kept.sort_by(|a, b| js::cmp(score(b), score(a)).then(a.start.cmp(&b.start)));
        kept
    };
    let mut out: Vec<DetectedNote> = Vec::new();
    for n in kept {
        let active: Vec<usize> = (0..out.len())
            .filter(|&i| {
                out[i].start < n.start.saturating_add(n.duration)
                    && out[i].start.saturating_add(out[i].duration) > n.start
            })
            .collect();
        if active.len() >= max_simul {
            let weakest = active
                .iter()
                .copied()
                .reduce(|w, o| if conf(&out[o], 0.0) < conf(&out[w], 0.0) { o } else { w });
            if let Some(w) = weakest.filter(|&w| conf(n, 0.0) > conf(&out[w], 0.0) + 0.05) {
                out.remove(w);
                out.push(n.clone());
            }
            continue;
        }
        out.push(n.clone());
    }
    out.sort_by_key(|n| n.start);
    out
}

fn voice_score(n: &DetectedNote) -> f64 {
    reg(n) * 2.1 + conf(n, 0.5) * 1.5 + js::min(1.0, n.duration_sec * 1.8)
}

fn by_time_pitch_desc_conf(a: &DetectedNote, b: &DetectedNote) -> std::cmp::Ordering {
    js::cmp(a.time_sec, b.time_sec).then(b.pitch.cmp(&a.pitch)).then(js::cmp(conf(b, 0.0), conf(a, 0.0)))
}

/// Keep playable multipitch (up to `max_voices` simultaneous) instead of one line.
pub fn extract_playable_voices(
    notes: &[DetectedNote],
    max_voices: f64,
    cluster_sec: f64,
    min_conf: f64,
) -> Vec<DetectedNote> {
    if notes.is_empty() {
        return Vec::new();
    }
    let max_voices = js::clamp(max_voices, 1.0, 6.0) as usize;
    let mut sorted: Vec<&DetectedNote> = notes.iter().filter(|n| conf(n, 0.5) >= min_conf * 0.7).collect();
    sorted.sort_by(|a, b| by_time_pitch_desc_conf(a, b));
    if sorted.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<DetectedNote> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let t0 = sorted[i].time_sec;
        // The first note always joins (the TypeScript never ends this loop when it would not: NaN times).
        let mut cluster: Vec<&DetectedNote> = vec![sorted[i]];
        i += 1;
        while i < sorted.len() && sorted[i].time_sec <= t0 + cluster_sec {
            cluster.push(sorted[i]);
            i += 1;
        }
        // Unique pitches in first-seen order, keeping the strongest per pitch.
        let mut by_pitch: Vec<&DetectedNote> = Vec::new();
        for n in cluster {
            match by_pitch.iter_mut().find(|p| p.pitch == n.pitch) {
                Some(prev) => {
                    if voice_score(n) > voice_score(prev) {
                        *prev = n;
                    }
                }
                None => by_pitch.push(n),
            }
        }
        let mut voices = by_pitch;
        voices.sort_by(|a, b| js::cmp(voice_score(b), voice_score(a)));
        if voices.len() > 1 {
            let top = voices[0];
            let top_score = voice_score(top);
            voices.retain(|v| std::ptr::eq(*v, top) || reg(v) >= 0.55 || voice_score(v) >= top_score * 0.55);
        }
        voices.truncate(max_voices);
        voices.sort_by_key(|v| v.pitch);
        let start_sec = voices.iter().fold(f64::INFINITY, |m, v| js::min(m, v.time_sec));
        let max_end = voices.iter().fold(f64::NEG_INFINITY, |m, v| js::max(m, v.time_sec + v.duration_sec));
        let dur_sec = js::max(0.06, max_end - start_sec);
        let last_score = voices.last().map_or(0.0, |v| voice_score(v));
        let count = voices.len();
        for v in &voices {
            let c = conf(v, 0.5);
            if c < min_conf && count > 1 && voice_score(v) < last_score * 0.9 {
                continue;
            }
            let ratio = if v.duration_sec > 0.0 && v.duration > 0 {
                v.duration as f64 / v.duration_sec
            } else {
                480.0 / 0.5
            };
            let d = js::max(0.06, js::min(v.duration_sec + 0.02, dur_sec));
            out.push(DetectedNote {
                time_sec: start_sec,
                duration_sec: d,
                start: js::max(0.0, js::round(v.start as f64 + (start_sec - v.time_sec) * ratio)) as i64,
                duration: js::max(1.0, js::round(d * ratio)) as i64,
                ..(*v).clone()
            });
        }
    }
    out.sort_by(|a, b| js::cmp(a.time_sec, b.time_sec).then(a.pitch.cmp(&b.pitch)));
    let mut cleaned: Vec<DetectedNote> = Vec::new();
    for n in out {
        let dup = cleaned.iter().position(|c| {
            c.pitch == n.pitch
                && (c.time_sec - n.time_sec).abs() < cluster_sec
                && c.time_sec + c.duration_sec > n.time_sec
        });
        match dup {
            Some(d) => {
                if conf(&n, 0.0) > conf(&cleaned[d], 0.0) {
                    cleaned[d] = n;
                }
            }
            None => cleaned.push(n),
        }
    }
    cleaned
}

/// True when a draft has simultaneous fretted voices worth keeping.
pub fn has_multipitch_content(notes: &[DetectedNote], cluster_sec: f64) -> bool {
    if notes.len() < 2 {
        return false;
    }
    let mut sorted: Vec<&DetectedNote> = notes.iter().collect();
    sorted.sort_by(|a, b| js::cmp(a.time_sec, b.time_sec));
    for i in 0..sorted.len() {
        let mut simul = 1;
        for j in i + 1..sorted.len() {
            if sorted[j].time_sec - sorted[i].time_sec > cluster_sec {
                break;
            }
            if sorted[j].pitch != sorted[i].pitch {
                simul += 1;
            }
            if simul >= 2 {
                return true;
            }
        }
    }
    false
}

/// Collapse multipitch spray into one playable monophonic lead line.
pub fn extract_monophonic_melody(
    notes: &[DetectedNote],
    max_jump: f64,
    min_gap_sec: f64,
) -> Vec<DetectedNote> {
    if notes.is_empty() {
        return Vec::new();
    }
    let mut sorted: Vec<&DetectedNote> = notes.iter().collect();
    sorted.sort_by(|a, b| by_time_pitch_desc_conf(a, b));
    let score_pick = |n: &DetectedNote, prev: Option<i32>| -> f64 {
        let mut s = reg(n) * 2.2 + conf(n, 0.5) * 1.4 + js::min(1.2, n.duration_sec * 2.0);
        if let Some(prev) = prev {
            let jump = (n.pitch - prev).abs() as f64;
            if jump == 0.0 {
                s += 0.35;
            } else if jump <= 2.0 {
                s += 0.55;
            } else if jump <= 5.0 {
                s += 0.15;
            } else if jump <= max_jump {
                s -= (jump - 5.0) * 0.12;
            } else {
                s -= (jump - max_jump) * 0.45 + 0.8;
            }
            let oct = js::round((n.pitch - prev) as f64 / 12.0).abs();
            if oct >= 1.0 {
                s -= oct * 0.55;
            }
        }
        s
    };
    let pick = |cluster: &[&DetectedNote], prev: Option<i32>| -> DetectedNote {
        let mut best = cluster[0];
        for &b in &cluster[1..] {
            if !(score_pick(best, prev) >= score_pick(b, prev)) {
                best = b;
            }
        }
        best.clone()
    };
    let mut melody: Vec<DetectedNote> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let t0 = sorted[i].time_sec;
        // The first note always joins (with NaN times the TypeScript throws here).
        let mut cluster: Vec<&DetectedNote> = vec![sorted[i]];
        i += 1;
        while i < sorted.len() && sorted[i].time_sec <= t0 + min_gap_sec {
            cluster.push(sorted[i]);
            i += 1;
        }
        let prev = melody.last().map(|m| m.pitch);
        if let Some(last) = melody.last().cloned() {
            let last_end = last.time_sec + last.duration_sec;
            if t0 < last_end - 0.02 {
                let best = pick(&cluster, prev);
                let prev2 = if melody.len() > 1 { Some(melody[melody.len() - 2].pitch) } else { None };
                if score_pick(&best, prev) > score_pick(&last, prev2) + 0.35
                    && reg(&best) >= reg(&last) - 0.15
                {
                    let cut = js::max(0.05, t0 - last.time_sec);
                    let k = melody.len() - 1;
                    melody[k] = DetectedNote {
                        duration_sec: cut,
                        duration: js::max(
                            1.0,
                            js::round((cut / js::max(0.05, last.duration_sec)) * last.duration as f64),
                        ) as i64,
                        ..last
                    };
                    melody.push(best);
                }
                continue;
            }
        }
        melody.push(pick(&cluster, prev));
    }
    let mut merged: Vec<DetectedNote> = Vec::new();
    for n in melody {
        if let Some(prev) = merged
            .last_mut()
            .filter(|p| p.pitch == n.pitch && n.time_sec <= p.time_sec + p.duration_sec + 0.08)
        {
            let end = js::max(prev.time_sec + prev.duration_sec, n.time_sec + n.duration_sec);
            let dur_sec = end - prev.time_sec;
            let ratio = if prev.duration_sec > 0.0 { dur_sec / prev.duration_sec } else { 1.0 };
            prev.duration = js::max(1.0, js::round(prev.duration as f64 * ratio)) as i64;
            prev.duration_sec = dur_sec;
            prev.confidence = Some(js::max(conf(prev, 0.0), conf(&n, 0.0)));
            prev.velocity = prev.velocity.max(n.velocity);
        } else {
            merged.push(n);
        }
    }
    merged
}

/// Quality score for ranking pitch engines / stems (higher = better fretting draft).
pub fn score_detected_melody(notes: &[DetectedNote]) -> f64 {
    if notes.len() < 2 {
        return 0.0;
    }
    let mut sorted: Vec<&DetectedNote> = notes.iter().collect();
    sorted.sort_by(|a, b| js::cmp(a.time_sec, b.time_sec).then(a.pitch.cmp(&b.pitch)));
    let (mut c, mut r, mut jumps, mut dur, mut chord_bonus) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut last: Option<&DetectedNote> = None;
    for &n in &sorted {
        c += conf(n, 0.5);
        r += reg(n);
        dur += n.duration_sec;
        match last {
            Some(lm) => {
                if n.time_sec - lm.time_sec <= 0.05 {
                    chord_bonus += 0.35;
                } else {
                    let d = (n.pitch - lm.pitch).abs() as f64;
                    jumps += if d > 7.0 { d * 1.4 } else { d * 0.2 };
                    last = Some(n);
                }
            }
            None => last = Some(n),
        }
        if last.is_some_and(|lm| (n.time_sec - lm.time_sec).abs() <= 0.05 && n.pitch > lm.pitch) {
            last = Some(n);
        }
    }
    let len = sorted.len() as f64;
    let (first, final_note) = (sorted[0], sorted[sorted.len() - 1]);
    let span = js::max(0.5, final_note.time_sec + final_note.duration_sec - first.time_sec);
    let density = js::min(1.6, len / js::max(4.0, span * 2.2));
    (c / len) * 90.0 + (r / len) * 40.0 + js::min(30.0, dur * 3.0) + density * 18.0 - jumps * 0.4
        + js::min(20.0, len * 0.55)
        + js::min(12.0, chord_bonus * 2.5)
}

/// Whether Basic Pitch output is worth entering in the engine race.
pub fn prefer_basic_pitch_notes(notes: &[DetectedNote]) -> bool {
    if notes.len() < 3 {
        return false;
    }
    let avg = notes.iter().fold(0.0, |s, n| s + conf(n, 0.5)) / notes.len() as f64;
    avg >= 0.2 || notes.len() >= 6
}

/// The model's raw activations for a whole clip, `n_frames` rows each (≈86 per second).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Activations {
    pub n_frames: usize,
    /// Note frames, `n_frames × 88`.
    pub frames: Vec<f32>,
    /// Onsets, `n_frames × 88`.
    pub onsets: Vec<f32>,
    /// Pitch contours, `n_frames × 264`.
    pub contours: Vec<f32>,
}

/// The Basic Pitch network, loaded once.
pub struct BasicPitchModel {
    graph: graph::Graph,
}

impl std::fmt::Debug for BasicPitchModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BasicPitchModel")
    }
}

/// The bundled model (parsed on first use).
pub fn bundled() -> Result<&'static BasicPitchModel, &'static str> {
    static MODEL: OnceLock<Result<BasicPitchModel, String>> = OnceLock::new();
    MODEL.get_or_init(|| BasicPitchModel::load(MODEL_JSON, MODEL_WEIGHTS)).as_ref().map_err(|e| e.as_str())
}

impl BasicPitchModel {
    /// Load a TensorFlow.js graph model (`model.json` text + its weight shards concatenated).
    pub fn load(model_json: &str, weights: &[u8]) -> Result<Self, String> {
        let json: serde_json::Value = serde_json::from_str(model_json).map_err(|e| e.to_string())?;
        Ok(BasicPitchModel { graph: graph::Graph::load(&json, weights)? })
    }

    /// Run the network over 22.05 kHz mono audio (`BasicPitch.evaluateModel`): 2 s windows
    /// with 30 overlapping frames, analysed on all cores. `progress` gets the same fractions
    /// the TypeScript reports (window index / window count, then 1).
    pub fn evaluate(&self, audio: &[f32], progress: &mut dyn FnMut(f64)) -> Result<Activations, String> {
        let pad = OVERLAP_LENGTH_FRAMES / 2;
        let total = pad + audio.len();
        let sample = |i: usize| if i < pad { 0.0 } else { audio.get(i - pad).copied().unwrap_or(0.0) };
        let mut starts = Vec::new();
        let mut start = 0;
        while start + AUDIO_N_SAMPLES <= total {
            starts.push(start);
            start += HOP_SIZE;
        }
        while start < total {
            starts.push(start);
            start += HOP_SIZE;
        }
        let n_out = (audio.len() as f64 * (ANNOTATIONS_FPS / BP_SR)).floor() as usize;
        let per_window = ANNOT_N_FRAMES - 2 * N_OVERLAP_OVER_2;
        let needed = n_out.div_ceil(per_window).min(starts.len());
        let windows = starts.len();
        let next = AtomicUsize::new(0);
        let (tx, rx) = mpsc::channel::<(usize, Result<graph::Outputs, String>)>();
        let mut results: Vec<Option<graph::Outputs>> = (0..needed).map(|_| None).collect();
        let mut error = None;
        std::thread::scope(|s| {
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            for _ in 0..cores.min(needed) {
                let tx = tx.clone();
                let next = &next;
                let starts = &starts;
                let check = crate::stop::current();
                s.spawn(move || {
                    crate::stop::inherit(check, || loop {
                        let w = next.fetch_add(1, AtomicOrdering::Relaxed);
                        if w >= needed || crate::stop::stopped() {
                            break;
                        }
                        let input: Vec<f32> = (0..AUDIO_N_SAMPLES).map(|k| sample(starts[w] + k)).collect();
                        if tx.send((w, self.graph.run(input))).is_err() {
                            break;
                        }
                    });
                });
            }
            drop(tx);
            if windows > 0 {
                progress(0.0);
            }
            let mut done = 0;
            for (w, r) in rx {
                match r {
                    Ok(o) => results[w] = Some(o),
                    Err(e) => {
                        error.get_or_insert(e);
                    }
                }
                done += 1;
                if done < windows {
                    progress(done as f64 / windows as f64);
                }
            }
            for k in done + 1..windows {
                progress(k as f64 / windows as f64);
            }
        });
        progress(1.0);
        if let Some(e) = error {
            return Err(e);
        }
        if crate::stop::stopped() {
            return Err("stopped".into());
        }
        let mut act = Activations { n_frames: n_out, ..Default::default() };
        let mut calculated = 0;
        for o in results.into_iter().flatten() {
            let take = per_window.min(n_out - calculated);
            let rows = N_OVERLAP_OVER_2..N_OVERLAP_OVER_2 + take;
            act.frames.extend_from_slice(&o.frames[rows.start * N_PITCHES..rows.end * N_PITCHES]);
            act.onsets.extend_from_slice(&o.onsets[rows.start * N_PITCHES..rows.end * N_PITCHES]);
            act.contours
                .extend_from_slice(&o.contours[rows.start * N_CONTOUR_BINS..rows.end * N_CONTOUR_BINS]);
            calculated += take;
        }
        Ok(act)
    }
}

/// A decoded note in model frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteEvent {
    pub start_frame: usize,
    pub duration_frames: usize,
    pub pitch_midi: f64,
    pub amplitude: f64,
}

/// Options of [`output_to_notes_poly`] (`outputToNotesPoly`'s parameters).
#[derive(Debug, Clone, Copy)]
pub struct PolyOpts {
    pub onset_thresh: f64,
    pub frame_thresh: f64,
    pub min_note_len: usize,
    pub infer_onsets: bool,
    pub max_freq: Option<f64>,
    pub min_freq: Option<f64>,
    pub melodia_trick: bool,
    pub energy_tolerance: usize,
}

impl Default for PolyOpts {
    fn default() -> Self {
        PolyOpts {
            onset_thresh: 0.5,
            frame_thresh: 0.3,
            min_note_len: 5,
            infer_onsets: true,
            max_freq: None,
            min_freq: None,
            melodia_trick: true,
            energy_tolerance: 11,
        }
    }
}

fn hz_to_midi_f(hz: f64) -> f64 {
    12.0 * (hz.log2() - 440f64.log2()) + 69.0
}

/// `Array.prototype.fill(0, start, end)` index resolution.
fn fill_index(x: f64, len: usize) -> usize {
    let t = if x.is_nan() { 0.0 } else { x.trunc() };
    if t < 0.0 { js::max(len as f64 + t, 0.0) as usize } else { js::min(t, len as f64) as usize }
}

fn js_max_fold(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(0.0, js::max)
}

/// Decode activations into polyphonic note events (`outputToNotesPoly`). `frames` and
/// `onsets` are `n × 88`; like the TypeScript, `frames` is constrained in place.
pub fn output_to_notes_poly(
    frames: &mut [f64],
    onsets: &mut [f64],
    o: PolyOpts,
) -> Result<Vec<NoteEvent>, String> {
    const W: usize = N_PITCHES;
    let n_frames = frames.len() / W;
    let thresh = o.frame_thresh;
    for (freq, low) in [(o.max_freq, false), (o.min_freq, true)] {
        let Some(hz) = freq.filter(|h| *h != 0.0 && !h.is_nan()) else { continue };
        let idx = hz_to_midi_f(hz) - MIDI_OFFSET;
        let (a, b) = if low { (0, fill_index(idx, W)) } else { (fill_index(idx, W), W) };
        for row in onsets.chunks_mut(W).chain(frames.chunks_mut(W)) {
            row[a..b.max(a)].fill(0.0);
        }
    }
    let inferred: Vec<f64> = if o.infer_onsets {
        if n_frames == 0 {
            return Err("Cannot read properties of undefined (reading 'length')".into());
        }
        // frame_diff = min over n=1,2 of frames[r] − frames[r−n] (zero before the start).
        let mut diff = vec![0.0; n_frames * W];
        for r in 0..n_frames {
            for c in 0..W {
                let v = frames[r * W + c];
                let d1 = v - if r >= 1 { frames[(r - 1) * W + c] } else { 0.0 };
                let d2 = v - if r >= 2 { frames[(r - 2) * W + c] } else { 0.0 };
                diff[r * W + c] = if r < 2 { 0.0 } else { js::max(js::min(d1, d2), 0.0) };
            }
        }
        let onset_max = js_max_fold(onsets.iter().copied());
        let diff_max = js_max_fold(diff.iter().copied());
        onsets.iter().zip(&diff).map(|(&on, &d)| js::max(on, (onset_max * d) / diff_max)).collect()
    } else {
        onsets.to_vec()
    };
    // Relative maxima over time (order 1), then those above the onset threshold, latest first.
    let mut starts: Vec<(usize, usize)> = Vec::new();
    for r in 0..n_frames {
        for c in 0..W {
            let v = inferred[r * W + c];
            let is_peak = (r == 0 || v > inferred[(r - 1) * W + c])
                && (r + 1 >= n_frames || v > inferred[(r + 1) * W + c]);
            if (if is_peak { v } else { 0.0 }) > o.onset_thresh {
                starts.push((r, c));
            }
        }
    }
    starts.reverse();
    let mut remaining = frames.to_vec();
    let mut notes = Vec::new();
    let clear_around = |remaining: &mut [f64], j: usize, freq: usize| {
        remaining[j * W + freq] = 0.0;
        if freq < MAX_FREQ_IDX {
            remaining[j * W + freq + 1] = 0.0;
        }
        if freq > 0 {
            remaining[j * W + freq - 1] = 0.0;
        }
    };
    let mean = |frames: &[f64], a: isize, b: isize, freq: usize| -> f64 {
        let mut sum = 0.0;
        for r in a.max(0)..b.min(n_frames as isize) {
            sum += frames[r as usize * W + freq];
        }
        sum / (b - a) as f64
    };
    for (start, freq) in starts {
        if start + 1 >= n_frames {
            continue;
        }
        let mut i = start + 1;
        let mut k = 0;
        while i + 1 < n_frames && k < o.energy_tolerance {
            if remaining[i * W + freq] < thresh {
                k += 1;
            } else {
                k = 0;
            }
            i += 1;
        }
        i -= k;
        if i - start <= o.min_note_len {
            continue;
        }
        for j in start..i {
            clear_around(&mut remaining, j, freq);
        }
        notes.push(NoteEvent {
            start_frame: start,
            duration_frames: i - start,
            pitch_midi: freq as f64 + MIDI_OFFSET,
            amplitude: mean(frames, start as isize, i as isize, freq),
        });
    }
    if o.melodia_trick && n_frames > 0 {
        // Per-row max (last index of the maximum) so each step need not rescan everything.
        let row_max = |remaining: &[f64], r: usize| -> (f64, usize) {
            let row = &remaining[r * W..(r + 1) * W];
            let mut best = 0;
            let mut nan = false;
            for (c, &v) in row.iter().enumerate() {
                nan |= v.is_nan();
                if !(row[best] > v) {
                    best = c;
                }
            }
            (if nan { f64::NAN } else { row.iter().copied().fold(f64::NEG_INFINITY, js::max) }, best)
        };
        let mut rows: Vec<(f64, usize)> = (0..n_frames).map(|r| row_max(&remaining, r)).collect();
        loop {
            let global = rows.iter().fold(0.0, |m, r| js::max(m, r.0));
            if !(global > thresh) {
                break;
            }
            let (mut i_mid, mut freq) = (0usize, 0usize);
            let mut best_v = remaining[0];
            for (r, &(v, c)) in rows.iter().enumerate() {
                if v > best_v {
                    best_v = v;
                    i_mid = r;
                    freq = c;
                }
            }
            remaining[i_mid * W + freq] = 0.0;
            let mut i = i_mid + 1;
            let mut k = 0;
            while i + 1 < n_frames && k < o.energy_tolerance {
                if remaining[i * W + freq] < thresh {
                    k += 1;
                } else {
                    k = 0;
                }
                clear_around(&mut remaining, i, freq);
                i += 1;
            }
            let fwd_end = i;
            let i_end = i as isize - 1 - k as isize;
            let mut i = i_mid as isize - 1;
            let mut k = 0;
            while i > 0 && k < o.energy_tolerance {
                if remaining[i as usize * W + freq] < thresh {
                    k += 1;
                } else {
                    k = 0;
                }
                clear_around(&mut remaining, i as usize, freq);
                i -= 1;
            }
            let i_start = i + 1 + k as isize;
            let first = (i + 1).max(0) as usize;
            for (r, row) in rows.iter_mut().enumerate().take(fwd_end.min(n_frames)).skip(first) {
                *row = row_max(&remaining, r);
            }
            rows[i_mid] = row_max(&remaining, i_mid);
            let amplitude = mean(frames, i_start, i_end, freq);
            if i_end - i_start <= o.min_note_len as isize {
                continue;
            }
            notes.push(NoteEvent {
                start_frame: i_start as usize,
                duration_frames: (i_end - i_start) as usize,
                pitch_midi: freq as f64 + MIDI_OFFSET,
                amplitude,
            });
        }
    }
    Ok(notes)
}

fn model_frame_to_time(frame: usize) -> f64 {
    let window_offset =
        (FFT_HOP as f64 / BP_SR) * (ANNOT_N_FRAMES as f64 - AUDIO_N_SAMPLES as f64 / FFT_HOP as f64) + 0.0018;
    (frame as f64 * FFT_HOP as f64) / BP_SR - window_offset * (frame / ANNOT_N_FRAMES) as f64
}

/// Note events in model frames → seconds (`noteFramesToTime`).
pub fn note_frames_to_time(notes: &[NoteEvent]) -> Vec<BasicPitchNote> {
    notes
        .iter()
        .map(|n| BasicPitchNote {
            pitch_midi: n.pitch_midi,
            amplitude: n.amplitude,
            start_time_seconds: model_frame_to_time(n.start_frame),
            duration_seconds: model_frame_to_time(n.start_frame + n.duration_frames)
                - model_frame_to_time(n.start_frame),
        })
        .collect()
}

/// Run Basic Pitch on mono PCM at any rate (`runBasicPitchOnPcm`; band 70–1200 Hz by
/// default). Pitch bends are not computed: the TypeScript drops them from its result too.
pub fn run_basic_pitch_on_pcm(
    model: &BasicPitchModel,
    samples: &[f32],
    sample_rate: f64,
    min_hz: Option<f64>,
    max_hz: Option<f64>,
    progress: &mut dyn FnMut(f64),
) -> Result<Vec<BasicPitchNote>, String> {
    let mono = resample_mono(samples, sample_rate, BP_SR);
    let act = model.evaluate(&mono, &mut |p| progress(js::clamp(p, 0.0, 1.0)))?;
    let mut frames: Vec<f64> = act.frames.iter().map(|&x| x as f64).collect();
    let mut onsets: Vec<f64> = act.onsets.iter().map(|&x| x as f64).collect();
    let poly = output_to_notes_poly(
        &mut frames,
        &mut onsets,
        PolyOpts {
            max_freq: Some(max_hz.unwrap_or(1200.0)),
            min_freq: Some(min_hz.unwrap_or(70.0)),
            ..Default::default()
        },
    )?;
    Ok(note_frames_to_time(&poly))
}

/// Basic Pitch → detected notes for audio→MIDI: thin, keep ≤4 voices, snap to 16ths
/// (`notesFromBasicPitch`).
pub fn notes_from_basic_pitch(
    model: &BasicPitchModel,
    samples: &[f32],
    sample_rate: f64,
    tempo_bpm: f64,
    a4: f64,
    progress: &mut dyn FnMut(f64),
) -> Result<Vec<DetectedNote>, String> {
    let bp = run_basic_pitch_on_pcm(model, samples, sample_rate, None, None, progress)?;
    let mut notes = basic_pitch_notes_to_detected(&bp, tempo_bpm, DEFAULT_TPQ, a4);
    notes = thin_to_guitar_lead(&notes, 4);
    notes = extract_playable_voices(&notes, 4.0, 0.045, 0.2);
    let sec_per_beat = 60.0 / js::clamp(tempo_bpm, 30.0, 300.0);
    let grid = sec_per_beat / 4.0;
    Ok(notes
        .into_iter()
        .map(|n| {
            let q_start = js::round(n.time_sec / grid) * grid;
            let q_end = js::round((n.time_sec + n.duration_sec) / grid) * grid;
            let dur_sec = js::max(grid * 0.5, q_end - q_start);
            DetectedNote {
                time_sec: q_start,
                duration_sec: dur_sec,
                start: js::round((q_start / sec_per_beat) * DEFAULT_TPQ) as i64,
                duration: js::max(1.0, js::round((dur_sec / sec_per_beat) * DEFAULT_TPQ)) as i64,
                ..n
            }
        })
        .collect())
}
