//! The chromatic guitar tuner's analysis, ported from `src/lib/tuner.ts`: YIN + MPM cross-check,
//! downsample, string-focus band, steel inharmonicity, noise-floor calibration, strobe phase,
//! and the live tuner's lock / smoothing state machine with its frame collector (the worklet).
//!
//! Microphone access belongs to the interface: it feeds [`FrameCollector`] and hands each full
//! window to [`LiveTuner::handle_frame`].

// `!(x > 0.0)` spells out how the JavaScript comparisons treat NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::audio_to_midi::{Pitch, midi_to_hz, tau_range, yin_cmnd};
use crate::theory::{NOTE_NAMES, STANDARD_TUNING};
use crate::{Msg, js};

/// Standard tuning open-string MIDI (E2 A2 D3 G3 B3 E4), theory order (0 = low E).
pub const GUITAR_OPEN_MIDI: [i32; 6] = STANDARD_TUNING;
pub const GUITAR_STRING_LABELS: [&str; 6] = ["E2", "A2", "D3", "G3", "B3", "E4"];
pub const DEFAULT_CENTS_IN_TUNE: f64 = 5.0;
pub const DEFAULT_RMS_GATE: f64 = 0.008;
/// Target analysis rate after downsampling (guitar fundamentals).
pub const TUNER_ANALYSIS_SR: f64 = 16000.0;
pub const TUNER_FFT_HUNT: usize = 8192;
pub const TUNER_FFT_LOCKED: usize = 4096;

/// A tuner reading.
#[derive(Debug, Clone, PartialEq)]
pub struct TunerReading {
    /// Detected frequency, or 0 if silent/unreliable.
    pub hz: f64,
    pub confidence: f64,
    /// Nearest MIDI note (-1 when silent).
    pub midi: i32,
    /// Note name without octave ("—" when silent).
    pub note_name: &'static str,
    pub octave: i32,
    /// Cents sharp (+) / flat (−) vs equal temperament at A4.
    pub cents: f64,
    pub target_hz: f64,
    pub in_tune: bool,
    /// Open string 0 = low E … 5 = high e, when near one.
    pub string_index: Option<usize>,
    /// Signal level 0..1 (meters).
    pub level: Option<f64>,
    /// How locked the note is 0..1.
    pub lock: f64,
    /// Strobe phase error −0.5..0.5.
    pub phase: f64,
    /// Spectral clarity 0..1.
    pub clarity: f64,
}

pub fn note_name_from_midi(midi: i32) -> (&'static str, i32) {
    (NOTE_NAMES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 1)
}

/// Open-string MIDI in theory order (0 = low E); standard unless six strings are given.
pub fn open_string_midis(tuning: Option<&[f64]>) -> [i32; 6] {
    match tuning {
        Some(t) if t.len() == 6 => {
            let mut out = [0; 6];
            for (o, &n) in out.iter_mut().zip(t) {
                let n = if n.is_nan() { 0.0 } else { n };
                *o = js::clamp(js::round(n), 0.0, 127.0) as i32;
            }
            out
        }
        _ => GUITAR_OPEN_MIDI,
    }
}

/// Labels like E2 / A2 for a theory-order tuning.
pub fn open_string_labels(tuning: Option<&[f64]>) -> Vec<String> {
    open_string_midis(tuning)
        .iter()
        .map(|&m| {
            let (name, octave) = note_name_from_midi(m);
            format!("{name}{octave}")
        })
        .collect()
}

/// Nearest equal-tempered pitch at `a4`: MIDI note, cents (1 decimal) and its frequency.
pub fn cents_off_pitch(hz: f64, a4: f64) -> (i32, f64, f64) {
    if !hz.is_finite() || hz <= 0.0 {
        return (-1, 0.0, 0.0);
    }
    let midi = js::round(69.0 + 12.0 * (hz / a4).log2());
    let target_hz = midi_to_hz(midi, a4);
    let cents = js::round(1200.0 * (hz / target_hz).log2() * 10.0) / 10.0;
    (midi as i32, cents, target_hz)
}

pub fn nearest_guitar_string(midi: f64, max_semitones: f64, tuning: Option<&[f64]>) -> Option<usize> {
    let mut best = None;
    let mut best_dist = f64::INFINITY;
    for (i, &open) in open_string_midis(tuning).iter().enumerate() {
        let d = (open as f64 - midi).abs();
        if d < best_dist {
            best_dist = d;
            best = Some(i);
        }
    }
    if best_dist > max_semitones { None } else { best }
}

/// RMS level 0..1 (soft-clipped).
pub fn frame_rms(frame: &[f32]) -> f64 {
    if frame.is_empty() {
        return 0.0;
    }
    let mut s = 0.0;
    for &x in frame {
        s += x as f64 * x as f64;
    }
    js::min(1.0, (s / frame.len() as f64).sqrt() * 4.0)
}

/// Mean |Δsample| proxy for spectral flux (high on attacks / noise).
pub fn spectral_flux(frame: &[f32]) -> f64 {
    if frame.len() < 4 {
        return 0.0;
    }
    let mut s = 0.0;
    for w in frame.windows(2) {
        s += (w[1] as f64 - w[0] as f64).abs();
    }
    js::min(1.0, (s / frame.len() as f64) * 8.0)
}

/// Gate result of [`should_analyze_frame`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gate {
    pub ok: bool,
    pub level: f64,
    pub flux: f64,
}

/// Skip full pitch analysis when too quiet or too noisy.
pub fn should_analyze_frame(frame: &[f32], rms_gate: f64) -> Gate {
    let level = frame_rms(frame);
    let flux = spectral_flux(frame);
    let ok = !(level < rms_gate * 4.0 || (flux > 0.55 && level < 0.15));
    Gate { ok, level, flux }
}

/// Parabolic vertex offset for y0,y1,y2 (peaks or troughs).
pub fn parabolic_offset(y0: f64, y1: f64, y2: f64) -> f64 {
    let denom = y0 - 2.0 * y1 + y2;
    if denom.abs() < 1e-12 {
        return 0.0;
    }
    let delta = (0.5 * (y0 - y2)) / denom;
    if delta.abs() < 1.5 { delta } else { 0.0 }
}

/// Box-average downsample toward [`TUNER_ANALYSIS_SR`] (borrows when nothing to do).
pub fn downsample_frame(
    frame: &[f32],
    sample_rate: f64,
    target_rate: f64,
) -> (std::borrow::Cow<'_, [f32]>, f64) {
    use std::borrow::Cow;
    if sample_rate <= target_rate * 1.05 || frame.len() < 64 || sample_rate.is_nan() {
        return (Cow::Borrowed(frame), sample_rate);
    }
    let ratio = sample_rate / target_rate;
    let out_len = (frame.len() as f64 / ratio).floor();
    if !(out_len >= 32.0) {
        return (Cow::Borrowed(frame), sample_rate);
    }
    let out = (0..out_len as usize)
        .map(|i| {
            let start = (i as f64 * ratio).floor() as usize;
            let end = frame.len().min(((i + 1) as f64 * ratio).floor() as usize);
            let mut s = 0.0;
            let mut n = 0;
            for &x in frame.get(start..end).unwrap_or(&[]) {
                s += x as f64;
                n += 1;
            }
            if n > 0 { (s / n as f64) as f32 } else { 0.0 }
        })
        .collect();
    (Cow::Owned(out), target_rate)
}

/// Detector options (`minHz`, `maxHz`, YIN `threshold`, `rmsGate`).
#[derive(Debug, Clone, Copy)]
pub struct DetectOpts {
    pub min_hz: f64,
    pub max_hz: f64,
    pub threshold: f64,
    pub rms_gate: f64,
}

impl Default for DetectOpts {
    fn default() -> Self {
        DetectOpts { min_hz: 70.0, max_hz: 1200.0, threshold: 0.12, rms_gate: DEFAULT_RMS_GATE }
    }
}

fn rms(frame: &[f32]) -> f64 {
    let mut s = 0.0;
    for &x in frame {
        s += x as f64 * x as f64;
    }
    (s / frame.len() as f64).sqrt()
}

/// YIN pitch detection with CMNDF + absolute threshold.
pub fn detect_pitch_yin(frame: &[f32], sample_rate: f64, o: DetectOpts) -> Pitch {
    let n = frame.len();
    if n < 64 || !(sample_rate > 0.0) {
        return Pitch::NONE;
    }
    if rms(frame) < o.rms_gate {
        return Pitch::NONE;
    }
    let Some((tau_min, tau_max)) = tau_range(n, sample_rate, o.min_hz, o.max_hz) else {
        return Pitch::NONE;
    };
    let cmnd = yin_cmnd(frame, tau_max);
    let c = |t: usize| cmnd[t] as f64;
    let mut tau_est = None;
    let mut tau = tau_min;
    while tau <= tau_max {
        if c(tau) < o.threshold {
            while tau < tau_max && cmnd[tau + 1] < cmnd[tau] {
                tau += 1;
            }
            tau_est = Some(tau);
            break;
        }
        tau += 1;
    }
    let tau_est = match tau_est {
        Some(t) => t,
        None => {
            let mut best = tau_min;
            let mut best_v = cmnd[tau_min];
            for (t, &v) in cmnd.iter().enumerate().take(tau_max + 1).skip(tau_min + 1) {
                if v < best_v {
                    best_v = v;
                    best = t;
                }
            }
            if best_v as f64 > 0.45 {
                return Pitch { hz: 0.0, confidence: js::max(0.0, 1.0 - best_v as f64) };
            }
            best
        }
    };
    let mut refined = tau_est as f64;
    if tau_est > tau_min && tau_est < tau_max {
        refined += parabolic_offset(c(tau_est - 1), c(tau_est), c(tau_est + 1));
    }
    let mut hz = sample_rate / refined;
    if hz < o.min_hz || hz > o.max_hz {
        return Pitch::NONE;
    }
    hz = prefer_fundamental(hz, &cmnd, sample_rate, tau_min, tau_max, o.threshold + 0.05);
    let at = js::round(sample_rate / hz);
    let conf_at = if at >= 0.0 && (at as usize) < cmnd.len() { cmnd[at as usize] } else { cmnd[tau_est] };
    let confidence = js::clamp(1.0 - conf_at as f64, 0.0, 1.0);
    if confidence < 0.35 {
        return Pitch { hz: 0.0, confidence };
    }
    Pitch { hz, confidence }
}

/// If 2× period looks almost as good, drop an octave (common guitar error).
fn prefer_fundamental(
    hz: f64,
    cmnd: &[f32],
    sample_rate: f64,
    tau_min: usize,
    tau_max: usize,
    thr: f64,
) -> f64 {
    let tau = sample_rate / hz;
    let tau2 = tau * 2.0;
    if tau2 > tau_max as f64 - 1.0 || tau2 < tau_min as f64 {
        return hz;
    }
    let i = js::round(tau) as usize;
    let j = js::round(tau2) as usize;
    if j >= cmnd.len() || i >= cmnd.len() {
        return hz;
    }
    let (ci, cj) = (cmnd[i] as f64, cmnd[j] as f64);
    // A clean tone is as periodic at twice its period as at once: only a period that is
    // visibly imperfect, with a clearly better double, is an octave too high.
    if ci > 0.03 && cj < ci * 0.5 && cj < thr + 0.08 {
        return sample_rate / tau2;
    }
    let tau3 = tau * 3.0;
    let k = js::round(tau3) as usize;
    if ci > 0.03 && k < cmnd.len() && tau3 <= tau_max as f64 && (cmnd[k] as f64) < ci * 0.5 && (cmnd[k] as f64) < thr {
        return sample_rate / tau3;
    }
    hz
}

/// McLeod Pitch Method (normalized square difference peak pick).
pub fn detect_pitch_mpm(frame: &[f32], sample_rate: f64, o: DetectOpts) -> Pitch {
    let n = frame.len();
    if n < 64 || !(sample_rate > 0.0) {
        return Pitch::NONE;
    }
    if rms(frame) < o.rms_gate {
        return Pitch::NONE;
    }
    let Some((tau_min, tau_max)) = tau_range(n, sample_rate, o.min_hz, o.max_hz) else {
        return Pitch::NONE;
    };
    let mut nsdf = vec![0f32; tau_max + 1];
    for (tau, slot) in nsdf.iter_mut().enumerate() {
        let (mut ac, mut m) = (0.0, 0.0);
        for i in 0..n - tau {
            let a = frame[i] as f64;
            let b = frame[i + tau] as f64;
            ac += a * b;
            m += a * a + b * b;
        }
        *slot = if m > 0.0 { (2.0 * ac / m) as f32 } else { 0.0 };
    }
    let v = |t: usize| nsdf[t] as f64;
    let is_peak = |t: usize| nsdf[t] > nsdf[t - 1] && nsdf[t] >= nsdf[t + 1];
    let clarity_key = 0.9;
    let mut max_pos: Option<usize> = None;
    let mut max_val = -1.0;
    let mut armed = false;
    for tau in tau_min..tau_max {
        if v(tau) < 0.0 {
            armed = true;
        }
        if !armed || !is_peak(tau) {
            continue;
        }
        if v(tau) > max_val {
            max_val = v(tau);
            max_pos = Some(tau);
        }
        if v(tau) >= clarity_key * 0.95 && max_pos.is_some() {
            max_pos = Some(tau);
            max_val = v(tau);
            break;
        }
    }
    if max_pos.is_none() || max_val < 0.55 {
        max_pos = Some(tau_min);
        max_val = -1.0;
        for tau in tau_min..tau_max {
            if is_peak(tau) && v(tau) > max_val {
                max_val = v(tau);
                max_pos = Some(tau);
            }
        }
    }
    let Some(max_pos) = max_pos.filter(|_| max_val >= 0.55) else {
        return Pitch { hz: 0.0, confidence: js::max(0.0, max_val) };
    };
    let mut refined = max_pos as f64;
    if max_pos > tau_min && max_pos < tau_max {
        refined += parabolic_offset(v(max_pos - 1), v(max_pos), v(max_pos + 1));
    }
    let mut hz = sample_rate / refined;
    let tau_half = refined / 2.0;
    if tau_half > tau_min as f64 + 1.0 {
        let ih = js::round(tau_half) as usize;
        if ih < nsdf.len() && v(ih) >= max_val * 0.92 && v(ih) >= 0.7 {
            hz = sample_rate
                / (ih as f64
                    + parabolic_offset(v(ih.saturating_sub(1).max(1)), v(ih), v(tau_max.min(ih + 1))));
            max_val = v(ih);
        }
    }
    if hz < o.min_hz || hz > o.max_hz {
        return Pitch::NONE;
    }
    Pitch { hz, confidence: js::min(1.0, max_val) }
}

/// Fuse YIN + MPM: agreement → weighted average; octave apart → the lower; else the surer.
pub fn fuse_pitch_detectors(yin: Pitch, mpm: Pitch) -> Pitch {
    if yin.hz <= 0.0 && mpm.hz <= 0.0 {
        return Pitch::NONE;
    }
    if yin.hz <= 0.0 {
        return mpm;
    }
    if mpm.hz <= 0.0 {
        return yin;
    }
    let ratio = if yin.hz > mpm.hz { yin.hz / mpm.hz } else { mpm.hz / yin.hz };
    if ratio < 1.03 {
        let w = yin.confidence + mpm.confidence;
        let w = if w == 0.0 || w.is_nan() { 1.0 } else { w };
        let hz = (yin.hz * yin.confidence + mpm.hz * mpm.confidence) / w;
        return Pitch { hz, confidence: js::min(1.0, (yin.confidence + mpm.confidence) / 2.0 + 0.08) };
    }
    if ratio > 1.9 && ratio < 2.15 {
        return Pitch {
            hz: js::min(yin.hz, mpm.hz),
            confidence: js::max(yin.confidence, mpm.confidence) * 0.92,
        };
    }
    if yin.confidence >= mpm.confidence { yin } else { mpm }
}

/// Hz band around a focused open string (± semitones).
pub fn string_hz_band(string_index: usize, a4: f64, semitones: f64, tuning: Option<&[f64]>) -> (f64, f64) {
    let midi = open_string_midis(tuning).get(string_index).copied().unwrap_or(40);
    let center = midi_to_hz(midi as f64, a4);
    let min_hz = js::max(55.0, center * 2f64.powf(-semitones / 12.0));
    let max_hz = js::min(1400.0, center * 2f64.powf(semitones / 12.0));
    (min_hz, max_hz)
}

/// Slight sharp bias for steel strings (cents), stronger on the plain strings.
pub fn steel_inharmonicity_cents(midi: f64) -> f64 {
    if midi >= 64.0 {
        1.2
    } else if midi >= 59.0 {
        0.9
    } else if midi >= 55.0 {
        0.5
    } else if midi >= 50.0 {
        0.25
    } else {
        0.1
    }
}

/// Phase of the signal vs `target_hz` for the strobe (−0.5..0.5 cycle).
pub fn phase_vs_target(frame: &[f32], sample_rate: f64, target_hz: f64) -> f64 {
    if frame.is_empty() || !(sample_rate > 0.0) || !(target_hz > 0.0) {
        return 0.0;
    }
    let w = (2.0 * std::f64::consts::PI * target_hz) / sample_rate;
    let periods = (sample_rate / target_hz).floor() * 8.0;
    let n = if periods == 0.0 || periods.is_nan() {
        frame.len()
    } else {
        js::min(frame.len() as f64, periods) as usize
    };
    let (mut c, mut s) = (0.0, 0.0);
    for (i, &x) in frame.iter().enumerate().take(n) {
        c += x as f64 * (w * i as f64).cos();
        s += x as f64 * (w * i as f64).sin();
    }
    js::clamp(s.atan2(c) / (2.0 * std::f64::consts::PI), -0.5, 0.5)
}

/// Suggested RMS gate from a quiet room sample (lower quartile of short-window RMS).
pub fn estimate_noise_floor_gate(frame: &[f32]) -> f64 {
    if frame.is_empty() {
        return DEFAULT_RMS_GATE;
    }
    let win = (frame.len() / 32).max(64);
    let mut levels: Vec<f64> = frame.chunks_exact(win).map(rms).collect();
    if levels.is_empty() {
        return DEFAULT_RMS_GATE;
    }
    levels.sort_by(|a, b| js::cmp(*a, *b));
    let q = levels[(levels.len() as f64 * 0.25).floor() as usize];
    js::clamp(q * 2.8, 0.002, 0.04)
}

/// Median of the finite positive values (0 when none).
pub fn median_filter(values: &[f64]) -> f64 {
    let mut v: Vec<f64> = values.iter().copied().filter(|x| x.is_finite() && *x > 0.0).collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| js::cmp(*a, *b));
    v[v.len() / 2]
}

/// Exponential moving average.
pub fn smooth_cents(prev: f64, next: f64, alpha: f64) -> f64 {
    if !next.is_finite() {
        return prev;
    }
    if !prev.is_finite() {
        return next;
    }
    prev * (1.0 - alpha) + next * alpha
}

/// Adaptive smooth: snappier when far from target, stickier near zero.
pub fn smooth_cents_adaptive(prev: f64, next: f64, locked: bool) -> f64 {
    let err = (next - prev).abs();
    let alpha = if locked {
        if err > 10.0 {
            0.62
        } else if err > 3.0 {
            0.42
        } else {
            0.28
        }
    } else if err > 15.0 {
        0.55
    } else if err > 5.0 {
        0.38
    } else {
        0.22
    };
    smooth_cents(prev, next, alpha)
}

/// Extras of [`reading_from_hz`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ReadingExtra<'a> {
    pub level: Option<f64>,
    pub lock: Option<f64>,
    pub phase: Option<f64>,
    pub clarity: Option<f64>,
    pub guitar_temperament: bool,
    /// Theory-order opens for string tagging.
    pub tuning: Option<&'a [f64]>,
}

/// A reading for a frequency (silent when below 60 Hz or too unsure).
pub fn reading_from_hz(
    hz: f64,
    confidence: f64,
    a4: f64,
    in_tune_cents: f64,
    extra: ReadingExtra,
) -> TunerReading {
    if !hz.is_finite() || hz < 60.0 || confidence < 0.28 {
        return TunerReading {
            hz: 0.0,
            confidence,
            midi: -1,
            note_name: "—",
            octave: 0,
            cents: 0.0,
            target_hz: 0.0,
            in_tune: false,
            string_index: None,
            level: Some(extra.level.unwrap_or(0.0)),
            lock: 0.0,
            phase: 0.0,
            clarity: extra.clarity.unwrap_or(0.0),
        };
    }
    let (midi, mut cents, target_hz) = cents_off_pitch(hz, a4);
    if extra.guitar_temperament {
        cents = js::round((cents - steel_inharmonicity_cents(midi as f64)) * 10.0) / 10.0;
    }
    let (name, octave) = note_name_from_midi(midi);
    TunerReading {
        hz,
        confidence,
        midi,
        note_name: name,
        octave,
        cents,
        target_hz,
        in_tune: cents.abs() <= in_tune_cents,
        string_index: nearest_guitar_string(midi as f64, 2.0, extra.tuning),
        level: extra.level,
        lock: extra.lock.unwrap_or(0.0),
        phase: extra.phase.unwrap_or(0.0),
        clarity: extra.clarity.unwrap_or(confidence),
    }
}

/// Options of [`analyze_tuner_frame`].
#[derive(Debug, Clone, Copy, Default)]
pub struct AnalyzeOpts<'a> {
    pub rms_gate: Option<f64>,
    pub focus_string: Option<i32>,
    pub guitar_temperament: bool,
    pub tuning: Option<&'a [f64]>,
}

fn band(focus: Option<i32>, a4: f64, tuning: Option<&[f64]>) -> (f64, f64) {
    match focus {
        Some(s) if (0..6).contains(&s) => string_hz_band(s as usize, a4, 5.0, tuning),
        _ => (70.0, 1200.0),
    }
}

/// Full frame analysis: gate → downsample → YIN + MPM fuse → reading.
pub fn analyze_tuner_frame(
    frame: &[f32],
    sample_rate: f64,
    a4: f64,
    in_tune_cents: f64,
    o: AnalyzeOpts,
) -> TunerReading {
    let rms_gate = o.rms_gate.unwrap_or(DEFAULT_RMS_GATE);
    let gate = should_analyze_frame(frame, rms_gate);
    if !gate.ok {
        return reading_from_hz(
            0.0,
            0.0,
            a4,
            in_tune_cents,
            ReadingExtra {
                level: Some(gate.level),
                clarity: Some(js::max(0.0, 1.0 - gate.flux)),
                tuning: o.tuning,
                ..Default::default()
            },
        );
    }
    let (ds, sr) = downsample_frame(frame, sample_rate, TUNER_ANALYSIS_SR);
    let (min_hz, max_hz) = band(o.focus_string, a4, o.tuning);
    let yin = detect_pitch_yin(&ds, sr, DetectOpts { min_hz, max_hz, threshold: 0.11, rms_gate });
    let mpm = detect_pitch_mpm(&ds, sr, DetectOpts { min_hz, max_hz, rms_gate, ..Default::default() });
    let fused = fuse_pitch_detectors(yin, mpm);
    let phase = if fused.hz > 0.0 { phase_vs_target(&ds, sr, fused.hz) } else { 0.0 };
    reading_from_hz(
        fused.hz,
        fused.confidence,
        a4,
        in_tune_cents,
        ReadingExtra {
            level: Some(gate.level),
            clarity: Some(js::clamp(fused.confidence * (1.0 - gate.flux * 0.35), 0.0, 1.0)),
            phase: Some(phase),
            guitar_temperament: o.guitar_temperament,
            tuning: o.tuning,
            ..Default::default()
        },
    )
}

/// Ring buffer for the cents sparkline: keep at most `max` values.
pub fn push_history(hist: &[f64], value: f64, max: usize) -> Vec<f64> {
    let mut next = if hist.len() >= max {
        hist[(hist.len() + 1).saturating_sub(max).min(hist.len())..].to_vec()
    } else {
        hist.to_vec()
    };
    next.push(value);
    next
}

/// The live tuner's options (`TunerLiveOptions`).
#[derive(Debug, Clone, Default)]
pub struct LiveTunerOptions {
    pub a4: Option<f64>,
    pub in_tune_cents: Option<f64>,
    pub focus_string: Option<i32>,
    pub rms_gate: Option<f64>,
    /// Steel-string bias (default on).
    pub guitar_temperament: Option<bool>,
    /// Theory-order open MIDI (0 = low E), standard when absent.
    pub tuning: Option<Vec<f64>>,
}

/// The live tuner's per-frame state (`startLiveTuner`'s frame handler and controls).
#[derive(Debug, Clone)]
pub struct LiveTuner {
    a4: f64,
    in_tune_cents: f64,
    rms_gate: f64,
    focus_string: Option<i32>,
    guitar_temperament: bool,
    tuning: [f64; 6],
    smooth_c: f64,
    has_smooth: bool,
    hz_window: Vec<f64>,
    locked_midi: i32,
    lock_count: i32,
    silence_frames: i32,
    use_locked_fft: bool,
}

impl LiveTuner {
    pub fn new(o: &LiveTunerOptions) -> Self {
        LiveTuner {
            a4: o.a4.unwrap_or(440.0),
            in_tune_cents: o.in_tune_cents.unwrap_or(DEFAULT_CENTS_IN_TUNE),
            rms_gate: o.rms_gate.unwrap_or(DEFAULT_RMS_GATE),
            focus_string: o.focus_string,
            guitar_temperament: o.guitar_temperament != Some(false),
            tuning: open_string_midis(o.tuning.as_deref()).map(|m| m as f64),
            smooth_c: 0.0,
            has_smooth: false,
            hz_window: Vec::new(),
            locked_midi: -1,
            lock_count: 0,
            silence_frames: 0,
            use_locked_fft: false,
        }
    }

    pub fn set_rms_gate(&mut self, g: f64) {
        self.rms_gate = js::clamp(g, 0.001, 0.08);
    }

    pub fn rms_gate(&self) -> f64 {
        self.rms_gate
    }

    pub fn set_focus_string(&mut self, s: Option<i32>) {
        self.focus_string = s;
    }

    pub fn focus_string(&self) -> Option<i32> {
        self.focus_string
    }

    /// Noise calibrate from ~1 s of room audio; the gate is used as is (`calibrateNoiseFloor`).
    pub fn calibrate_noise_floor(&mut self, room: &[f32]) -> f64 {
        self.rms_gate = estimate_noise_floor_gate(room);
        self.rms_gate
    }

    /// Analysis window the tuner wants now (shorter while locked, to track bends).
    pub fn wanted_fft_size(&self) -> usize {
        if self.use_locked_fft { TUNER_FFT_LOCKED } else { TUNER_FFT_HUNT }
    }

    fn silent(&self, confidence: f64, level: f64, flux: f64, lock: Option<f64>) -> TunerReading {
        let t = &self.tuning;
        reading_from_hz(
            0.0,
            confidence,
            self.a4,
            self.in_tune_cents,
            ReadingExtra {
                level: Some(level),
                lock,
                clarity: Some(js::max(0.0, 1.0 - flux)),
                tuning: Some(t),
                ..Default::default()
            },
        )
    }

    fn holding(&self, level: f64, flux: f64) -> TunerReading {
        let (name, octave) = note_name_from_midi(self.locked_midi);
        TunerReading {
            hz: 0.0,
            confidence: js::max(0.15, 0.5 - self.silence_frames as f64 * 0.02),
            midi: self.locked_midi,
            note_name: name,
            octave,
            cents: js::round(self.smooth_c * 10.0) / 10.0,
            target_hz: midi_to_hz(self.locked_midi as f64, self.a4),
            in_tune: self.smooth_c.abs() <= self.in_tune_cents,
            string_index: nearest_guitar_string(self.locked_midi as f64, 2.0, Some(&self.tuning)),
            level: Some(level),
            lock: js::min(1.0, self.lock_count as f64 / 12.0) * 0.6,
            phase: 0.0,
            clarity: js::max(0.0, 1.0 - flux),
        }
    }

    fn lose(&mut self) {
        self.hz_window.clear();
        self.has_smooth = false;
        self.lock_count = (self.lock_count - 2).max(0);
        if self.lock_count == 0 {
            self.locked_midi = -1;
        }
    }

    /// Analyse one window from the microphone and return the reading to show.
    pub fn handle_frame(&mut self, buf: &[f32], sample_rate: f64) -> TunerReading {
        let gate = should_analyze_frame(buf, self.rms_gate);
        let level = gate.level;
        if !gate.ok {
            self.silence_frames += 1;
            if self.silence_frames > 14 {
                self.lose();
                return self.silent(0.0, level, gate.flux, Some(js::min(1.0, self.lock_count as f64 / 12.0)));
            }
            if self.has_smooth && self.locked_midi >= 0 {
                return self.holding(level, gate.flux);
            }
            return self.silent(0.0, level, gate.flux, None);
        }
        let (ds, sr) = downsample_frame(buf, sample_rate, TUNER_ANALYSIS_SR);
        let (min_hz, max_hz) = band(self.focus_string, self.a4, Some(&self.tuning));
        let yin = detect_pitch_yin(
            &ds,
            sr,
            DetectOpts { min_hz, max_hz, threshold: 0.11, rms_gate: self.rms_gate },
        );
        let mpm = detect_pitch_mpm(
            &ds,
            sr,
            DetectOpts { min_hz, max_hz, rms_gate: self.rms_gate, ..Default::default() },
        );
        let raw = fuse_pitch_detectors(yin, mpm);
        if !(raw.hz > 0.0 && raw.confidence >= 0.35) {
            self.silence_frames += 1;
            if self.silence_frames > 18 {
                self.lose();
                self.use_locked_fft = false;
                return self.silent(
                    raw.confidence,
                    level,
                    gate.flux,
                    Some(js::min(1.0, self.lock_count as f64 / 12.0)),
                );
            }
            if self.has_smooth && self.locked_midi >= 0 {
                return self.holding(level, gate.flux);
            }
            return self.silent(raw.confidence, level, gate.flux, None);
        }
        self.silence_frames = 0;
        let locked = self.lock_count >= 6;
        let max_win = if locked { 3 } else { 7 };
        self.hz_window.push(raw.hz);
        while self.hz_window.len() > max_win {
            self.hz_window.remove(0);
        }
        let hz_med = median_filter(&self.hz_window);
        let base = reading_from_hz(
            hz_med,
            raw.confidence,
            self.a4,
            self.in_tune_cents,
            ReadingExtra {
                level: Some(level),
                guitar_temperament: self.guitar_temperament,
                clarity: Some(js::clamp(raw.confidence * (1.0 - gate.flux * 0.35), 0.0, 1.0)),
                tuning: Some(&self.tuning),
                ..Default::default()
            },
        );
        if base.midi == self.locked_midi {
            self.lock_count = (self.lock_count + 1).min(24);
        } else if self.lock_count < 3 {
            self.locked_midi = base.midi;
            self.lock_count = 1;
        } else if (base.midi - self.locked_midi).abs() >= 1 && raw.confidence > 0.55 {
            self.locked_midi = base.midi;
            self.lock_count = 4;
        }
        let display_midi = if self.locked_midi >= 0 { self.locked_midi } else { base.midi };
        let mut target_hz = midi_to_hz(display_midi as f64, self.a4);
        if self.guitar_temperament {
            target_hz *= 2f64.powf(steel_inharmonicity_cents(display_midi as f64) / 1200.0);
        }
        let cents_raw =
            if hz_med > 0.0 && target_hz > 0.0 { 1200.0 * (hz_med / target_hz).log2() } else { base.cents };
        let now_locked = self.lock_count >= 6;
        let c = if self.has_smooth {
            smooth_cents_adaptive(self.smooth_c, cents_raw, now_locked)
        } else {
            cents_raw
        };
        self.smooth_c = c;
        self.has_smooth = true;
        let (name, octave) = note_name_from_midi(display_midi);
        let phase = phase_vs_target(&ds, sr, target_hz);
        self.use_locked_fft = now_locked;
        TunerReading {
            hz: js::round(hz_med * 10.0) / 10.0,
            confidence: raw.confidence,
            midi: display_midi,
            note_name: name,
            octave,
            cents: js::round(c * 10.0) / 10.0,
            target_hz: midi_to_hz(display_midi as f64, self.a4),
            in_tune: c.abs() <= self.in_tune_cents,
            string_index: nearest_guitar_string(display_midi as f64, 2.0, Some(&self.tuning)),
            level: Some(level),
            lock: js::min(1.0, self.lock_count as f64 / 12.0),
            phase,
            clarity: base.clarity,
        }
    }
}

/// Collects microphone blocks into analysis windows (the AudioWorklet processor).
#[derive(Debug, Clone)]
pub struct FrameCollector {
    buf: Vec<f32>,
    pos: usize,
    fft: usize,
}

impl Default for FrameCollector {
    fn default() -> Self {
        FrameCollector { buf: vec![0.0; TUNER_FFT_HUNT], pos: 0, fft: TUNER_FFT_HUNT }
    }
}

impl FrameCollector {
    /// Switch window size (2048 / 4096 / 8192). Asking for the current size keeps the
    /// partially filled window.
    pub fn set_fft_size(&mut self, n: usize) {
        if n != self.fft && matches!(n, 2048 | 4096 | 8192) {
            self.fft = n;
            self.buf = vec![0.0; n];
            self.pos = 0;
        }
    }

    pub fn fft_size(&self) -> usize {
        self.fft
    }

    /// Append a block; `on_window` gets every window that fills.
    pub fn push(&mut self, input: &[f32], mut on_window: impl FnMut(&[f32])) {
        for &x in input {
            self.buf[self.pos] = x;
            self.pos += 1;
            if self.pos >= self.fft {
                on_window(&self.buf);
                self.pos = 0;
            }
        }
    }
}

/// Player-facing text for a microphone failure (`formatMicPermissionError`): a catalog
/// message, or the error's own text when it has no better explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MicErrorText {
    Catalog(Msg),
    Raw(String),
}

/// Map a getUserMedia / DOMException `name` and `message` into short player-facing copy.
pub fn format_mic_permission_error(name: &str, message: &str) -> MicErrorText {
    let m = |k| MicErrorText::Catalog(Msg::new(k));
    match name {
        "NotAllowedError" | "PermissionDeniedError" => {
            return m(
                "Microphone blocked for the tuner. On Android: App info → Permissions → Microphone → Allow, force-stop the app, reopen, then tap Listen again. If it is already Allowed, reinstall the latest APK (WebView mic bridge).",
            );
        }
        "NotFoundError" | "DevicesNotFoundError" => {
            return m("No microphone found. Plug one in or check device settings, then try again.");
        }
        "NotReadableError" | "TrackStartError" => {
            return m(
                "Microphone is busy or blocked by another app. Close other apps using the mic, then try again.",
            );
        }
        "SecurityError" => {
            return m(
                "Microphone blocked in this context. Use the installed app or HTTPS, allow mic access, then try again.",
            );
        }
        "OverconstrainedError" => {
            return m(
                "Could not open the microphone with tuner settings. Check mic permissions and try again.",
            );
        }
        _ => {}
    }
    let lower = message.to_lowercase();
    if ["permission", "not allowed", "denied", "secure"].iter().any(|w| lower.contains(w)) {
        return m(
            "Microphone permission needed. Allow mic access for GuitarRemedy (Android: App info → Permissions → Microphone), force-stop and reopen, then tap Listen again.",
        );
    }
    if !message.trim().is_empty() {
        return MicErrorText::Raw(message.to_string());
    }
    m("Could not open the microphone. Allow mic access, then tap Listen again.")
}

/// Whether a failed microphone open was about constraints (retry with plain audio).
pub fn is_constraint_failure(name: &str) -> bool {
    name == "OverconstrainedError" || name == "ConstraintNotSatisfiedError"
}

/// "Microphone not available here…" (no microphone API on this platform).
pub fn mic_unavailable() -> Msg {
    Msg::new(
        "Microphone not available here. Use the Android app, desktop app, or a browser that supports mic access.",
    )
}

/// "Could not start the tuner audio…" with the failure's detail when there is one.
pub fn tuner_audio_failed(detail: Option<&str>) -> Msg {
    match detail.filter(|d| !d.is_empty()) {
        Some(d) => Msg::new("Could not start the tuner audio: {detail}").with("detail", d),
        None => Msg::new("Could not start the tuner audio. Try again."),
    }
}
