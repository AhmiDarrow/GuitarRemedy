//! Audio → MIDI, ported from `src/lib/audioToMidi.ts`: drum-transient gate, median HPSS stem
//! race, melody-band emphasis, autocorrelation + YIN pitch tracking, onset tempo, note cleanup
//! and the engine race against Basic Pitch ([`crate::basic_pitch`]).
//!
//! Decoding files belongs to the interface: it hands this module PCM (per channel or mono).
//! The arithmetic mirrors the TypeScript, including where it stores into a `Float32Array`
//! (rounded to `f32`) and where it keeps a full `f64`, so results match the shipped code.
//! Writing the MIDI file itself is `crate::midi`'s job: [`simple_midi_notes`] gives it the notes.

// `!(x > 0.0)` spells out how the JavaScript comparisons treat NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use std::borrow::Cow;
use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::basic_pitch;

/// Ticks per quarter note of every converted draft.
pub const DEFAULT_TPQ: f64 = 480.0;
const DEFAULT_NOTE_CAP: usize = 2400;

/// JavaScript number semantics the port depends on (`Math.round`, `Math.max`, `toFixed`, …).
pub mod js {
    use std::cmp::Ordering;

    /// `Math.round`: halves round toward +∞.
    pub fn round(x: f64) -> f64 {
        let f = x.floor();
        if x - f >= 0.5 { f + 1.0 } else { f }
    }

    /// `Math.max` of two numbers (NaN wins).
    pub fn max(a: f64, b: f64) -> f64 {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else if a > b {
            a
        } else {
            b
        }
    }

    /// `Math.min` of two numbers (NaN wins).
    pub fn min(a: f64, b: f64) -> f64 {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else if a < b {
            a
        } else {
            b
        }
    }

    /// `Math.max(lo, Math.min(hi, x))`.
    pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
        max(lo, min(hi, x))
    }

    /// The ordering a `(a, b) => a - b` sort comparator gives. NaN sorts last (JavaScript
    /// leaves it to the engine) so the order stays total.
    pub fn cmp(a: f64, b: f64) -> Ordering {
        match (a.is_nan(), b.is_nan()) {
            (false, false) => {
                if a < b {
                    Ordering::Less
                } else if a > b {
                    Ordering::Greater
                } else {
                    Ordering::Equal
                }
            }
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
        }
    }

    /// `Number.prototype.toFixed`: exact decimal value, halves round away from zero.
    pub fn to_fixed(x: f64, digits: usize) -> String {
        if x.is_nan() {
            return "NaN".into();
        }
        if x.abs() >= 1e21 {
            return num(x);
        }
        let neg = x < 0.0;
        let a = x.abs();
        // Enough digits to print the binary value exactly.
        let bits = a.to_bits();
        let exp = ((bits >> 52) & 0x7ff) as i64;
        let e = if exp == 0 { -1074 } else { exp - 1075 };
        let exact_digits = (-e).max(0) as usize;
        let s = format!("{:.*}", exact_digits.max(digits + 1), a);
        let (int_part, frac_part) = s.split_once('.').unwrap_or((s.as_str(), ""));
        let mut kept: Vec<u8> = int_part.bytes().chain(frac_part.bytes().take(digits)).collect();
        let next = frac_part.as_bytes().get(digits).copied().unwrap_or(b'0');
        if next >= b'5' {
            let mut i = kept.len();
            loop {
                if i == 0 {
                    kept.insert(0, b'1');
                    break;
                }
                i -= 1;
                if kept[i] == b'9' {
                    kept[i] = b'0';
                } else {
                    kept[i] += 1;
                    break;
                }
            }
        }
        let int_len = kept.len() - digits;
        let mut out = String::with_capacity(kept.len() + 2);
        if neg {
            out.push('-');
        }
        out.push_str(std::str::from_utf8(&kept[..int_len]).unwrap_or("0"));
        if digits > 0 {
            out.push('.');
            out.push_str(std::str::from_utf8(&kept[int_len..]).unwrap_or(""));
        }
        out
    }

    /// `String(number)`.
    pub fn num(x: f64) -> String {
        if x.is_nan() {
            return "NaN".into();
        }
        if x.is_infinite() {
            return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
        }
        if x == 0.0 {
            return "0".into();
        }
        let a = x.abs();
        if (1e-6..1e21).contains(&a) {
            format!("{x}")
        } else {
            let s = format!("{x:e}");
            match s.split_once('e') {
                Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
                _ => s,
            }
        }
    }
}

/// A user-facing string the TypeScript passes through `tx()`: the English source sentence
/// (the catalog key) and its `{placeholder}` values, for the interface to translate.
// merge: unify with a shared message type if another module defines one
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Msg {
    pub key: &'static str,
    pub args: Vec<(&'static str, String)>,
}

impl Msg {
    pub fn new(key: &'static str) -> Self {
        Msg { key, args: Vec::new() }
    }

    pub fn with(key: &'static str, args: &[(&'static str, String)]) -> Self {
        Msg { key, args: args.to_vec() }
    }

    /// The English sentence with its placeholders filled (what `tx()` shows in English).
    pub fn english(&self) -> String {
        let mut out = String::with_capacity(self.key.len());
        let mut rest = self.key;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            let name_len = after.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
            if name_len > 0 && after.as_bytes().get(name_len) == Some(&b'}') {
                let name = &after[..name_len];
                match self.args.iter().find(|(k, _)| *k == name) {
                    Some((_, v)) => out.push_str(v),
                    None => out.push_str(&rest[open..open + name_len + 2]),
                }
                rest = &after[name_len + 1..];
            } else {
                out.push('{');
                rest = after;
            }
        }
        out.push_str(rest);
        out
    }
}

/// One detector's answer: frequency (0 when silent or unreliable) and confidence 0..1.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pitch {
    pub hz: f64,
    pub confidence: f64,
}

impl Pitch {
    pub const NONE: Pitch = Pitch { hz: 0.0, confidence: 0.0 };
}

/// A pitched analysis frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PitchFrame {
    pub time_sec: f64,
    pub hz: f64,
    pub midi: i32,
    pub confidence: f64,
}

/// Guitar articulation hint (assist — always editable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Articulation {
    #[default]
    None,
    Bend,
    Slide,
    Hammer,
    Pull,
}

/// A detected note. `start`/`duration` are ticks at [`DEFAULT_TPQ`] (unless a caller chose
/// another resolution); non-finite tick math saturates instead of becoming NaN.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedNote {
    pub pitch: i32,
    pub start: i64,
    pub duration: i64,
    pub velocity: i32,
    pub time_sec: f64,
    pub duration_sec: f64,
    /// 0..1 average frame confidence when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub articulation: Option<Articulation>,
    /// Bend/slide/hammer target pitch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend_target: Option<i32>,
}

impl DetectedNote {
    fn conf_or(&self, d: f64) -> f64 {
        self.confidence.unwrap_or(d)
    }
}

/// Note for `crate::midi::build_simple_midi` (`{ pitch, start, duration, velocity }`).
// merge: replace with crate::midi's simple-note input type
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimpleMidiNote {
    pub pitch: i32,
    pub start: i64,
    pub duration: i64,
    pub velocity: i32,
}

/// A parsed MIDI note (`MidiNote` in `midi.ts`).
// merge: replace with crate::midi::MidiNote
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiNote {
    pub pitch: i32,
    pub start_tick: i64,
    pub duration_ticks: i64,
    pub velocity: i32,
    pub channel: u8,
    pub track: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VoiceMode {
    #[default]
    Auto,
    Mono,
    Multi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SwingFeel {
    #[default]
    None,
    Light,
    Medium,
}

impl SwingFeel {
    pub fn as_str(self) -> &'static str {
        match self {
            SwingFeel::None => "none",
            SwingFeel::Light => "light",
            SwingFeel::Medium => "medium",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StemKind {
    Mix,
    Harmonic,
    Percussive,
    #[default]
    Lead,
    Side,
    Auto,
}

impl StemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            StemKind::Mix => "mix",
            StemKind::Harmonic => "harmonic",
            StemKind::Percussive => "percussive",
            StemKind::Lead => "lead",
            StemKind::Side => "side",
            StemKind::Auto => "auto",
        }
    }
}

/// Pitch engine choice: Basic Pitch when the model runs, else autocorrelation (`auto`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PitchEngine {
    #[default]
    Auto,
    BasicPitch,
    Autocorr,
}

/// An engine in the race.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    BasicPitch,
    Autocorr,
}

fn f(x: f32) -> f64 {
    x as f64
}

/// Seconds/ticks math result → stored tick (saturating; NaN → 0).
fn tick(x: f64) -> i64 {
    x as i64
}

fn valid_a4(a4: Option<f64>) -> f64 {
    match a4 {
        Some(v) if v.is_finite() && v > 0.0 => v,
        _ => 440.0,
    }
}

/// Run `f(0..count)` across the CPU's cores, keeping the order.
pub(crate) fn par_map<T: Send>(count: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = cores.min(count.div_ceil(8)).max(1);
    if threads <= 1 {
        return (0..count).map(f).collect();
    }
    let chunk = count.div_ceil(threads);
    std::thread::scope(|s| {
        let f = &f;
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                s.spawn(move || {
                    ((t * chunk).min(count)..((t + 1) * chunk).min(count)).map(f).collect::<Vec<T>>()
                })
            })
            .collect();
        let mut out = Vec::with_capacity(count);
        for h in handles {
            match h.join() {
                Ok(v) => out.extend(v),
                Err(e) => std::panic::resume_unwind(e),
            }
        }
        out
    })
}

/// Hz → nearest MIDI note (-1 when not a frequency).
pub fn hz_to_midi(hz: f64, a4: f64) -> i32 {
    if !hz.is_finite() || hz <= 0.0 {
        return -1;
    }
    js::round(69.0 + 12.0 * (hz / a4).log2()) as i32
}

pub fn midi_to_hz(midi: f64, a4: f64) -> f64 {
    a4 * 2f64.powf((midi - 69.0) / 12.0)
}

/// Parabolic peak refine (shared by autocorr + YIN).
fn parabolic_delta(y0: f64, y1: f64, y2: f64) -> f64 {
    let denom = 2.0 * (2.0 * y1 - y2 - y0);
    if denom.abs() < 1e-12 {
        return 0.0;
    }
    let delta = (y0 - y2) / denom;
    if delta.abs() < 1.0 { delta } else { 0.0 }
}

fn rms(frame: &[f32]) -> f64 {
    let mut s = 0.0;
    for &x in frame {
        s += f(x) * f(x);
    }
    (s / frame.len() as f64).sqrt()
}

/// YIN's lag search range (`tauMin`, `tauMax`), or `None` when it is too small.
pub(crate) fn tau_range(n: usize, sample_rate: f64, min_hz: f64, max_hz: f64) -> Option<(usize, usize)> {
    let tau_min = js::max(2.0, (sample_rate / max_hz).floor());
    let tau_max = js::min((n / 2) as f64 - 2.0, (sample_rate / min_hz).floor());
    if tau_max.is_nan() || tau_min.is_nan() || tau_max <= tau_min + 2.0 {
        return None;
    }
    Some((tau_min as usize, tau_max as usize))
}

/// YIN difference function and its cumulative mean normalized form (both `Float32Array`).
pub(crate) fn yin_cmnd(frame: &[f32], tau_max: usize) -> Vec<f32> {
    let n = frame.len();
    let mut d = vec![0f32; tau_max + 1];
    for (tau, slot) in d.iter_mut().enumerate().skip(1) {
        let mut sum = 0.0;
        for i in 0..n.saturating_sub(tau) {
            let delta = f(frame[i]) - f(frame[i + tau]);
            sum += delta * delta;
        }
        *slot = sum as f32;
    }
    let mut cmnd = vec![0f32; tau_max + 1];
    cmnd[0] = 1.0;
    let mut running = 0.0;
    for tau in 1..=tau_max {
        running += f(d[tau]);
        cmnd[tau] = if running > 0.0 { (f(d[tau]) * tau as f64 / running) as f32 } else { 1.0 };
    }
    cmnd
}

/// Options of [`detect_pitch_yin_convert`].
#[derive(Debug, Clone, Copy)]
pub struct YinConvertOpts {
    pub min_hz: f64,
    pub max_hz: f64,
    pub threshold: f64,
    pub rms_gate: f64,
}

impl Default for YinConvertOpts {
    fn default() -> Self {
        YinConvertOpts { min_hz: 80.0, max_hz: 1200.0, threshold: 0.15, rms_gate: 0.01 }
    }
}

/// YIN pitch (de Cheveigné & Kawahara) — better octave stability than plain autocorr.
pub fn detect_pitch_yin_convert(frame: &[f32], sample_rate: f64, o: YinConvertOpts) -> Pitch {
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
    let mut tau_est: Option<usize> = None;
    let mut tau = tau_min;
    while tau <= tau_max {
        if f(cmnd[tau]) < o.threshold {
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
            if f(best_v) > 0.5 {
                return Pitch { hz: 0.0, confidence: js::max(0.0, 1.0 - f(best_v)) };
            }
            best
        }
    };
    let mut refined = tau_est as f64
        + if tau_est > tau_min && tau_est < tau_max {
            parabolic_delta(f(cmnd[tau_est - 1]), f(cmnd[tau_est]), f(cmnd[tau_est + 1]))
        } else {
            0.0
        };
    let mut hz = sample_rate / refined;
    let tau2 = refined * 2.0;
    if tau2 <= tau_max as f64 - 1.0 && tau2 >= tau_min as f64 {
        let i = js::round(refined) as usize;
        let j = js::round(tau2) as usize;
        if j < cmnd.len()
            && i < cmnd.len()
            && f(cmnd[j]) <= f(cmnd[i]) * 1.1
            && f(cmnd[j]) < o.threshold + 0.1
        {
            hz = sample_rate / tau2;
            refined = tau2;
        }
    }
    if hz < o.min_hz || hz > o.max_hz {
        return Pitch::NONE;
    }
    let at = js::round(refined);
    let conf_at = if at >= 0.0 && (at as usize) < cmnd.len() { cmnd[at as usize] } else { cmnd[tau_est] };
    let confidence = js::clamp(1.0 - f(conf_at), 0.0, 1.0);
    if confidence < 0.32 {
        return Pitch { hz: 0.0, confidence };
    }
    Pitch { hz, confidence }
}

/// Autocorrelation pitch for one mono frame, fused with YIN when both lock.
pub fn detect_pitch_hz(frame: &[f32], sample_rate: f64, min_hz: f64, max_hz: f64) -> Pitch {
    let n = frame.len();
    if n < 32 || !(sample_rate > 0.0) {
        return Pitch::NONE;
    }
    if rms(frame) < 0.01 {
        return Pitch::NONE;
    }
    let min_lag = js::max(2.0, (sample_rate / max_hz).floor());
    let max_lag = js::min(n as f64 - 2.0, (sample_rate / min_hz).floor());
    if max_lag.is_nan() || min_lag.is_nan() || max_lag <= min_lag {
        return Pitch::NONE;
    }
    let (min_lag, max_lag) = (min_lag as usize, max_lag as usize);
    let mut mean = 0.0;
    for &x in frame {
        mean += f(x);
    }
    mean /= n as f64;
    let mut r0 = 0.0;
    for &x in frame {
        let v = f(x) - mean;
        r0 += v * v;
    }
    if r0 < 1e-12 {
        return Pitch::NONE;
    }
    let corr_at = |lag: usize| {
        let mut corr = 0.0;
        for i in 0..n - lag {
            corr += (f(frame[i]) - mean) * (f(frame[i + lag]) - mean);
        }
        corr
    };
    let mut best_lag = min_lag;
    let mut best_corr = f64::NEG_INFINITY;
    for lag in min_lag..=max_lag {
        let corr = corr_at(lag);
        if corr > best_corr {
            best_corr = corr;
            best_lag = lag;
        }
    }
    let ac_conf = js::clamp(best_corr / r0, 0.0, 1.0);
    let mut ac_hz = 0.0;
    if ac_conf >= 0.25 {
        let lag = best_lag;
        let mut refined = lag as f64;
        if lag > min_lag && lag < max_lag {
            refined = lag as f64 + parabolic_delta(corr_at(lag - 1), best_corr, corr_at(lag + 1));
        }
        let hz = sample_rate / refined;
        if hz >= min_hz && hz <= max_hz {
            ac_hz = hz;
        }
    }
    let yin = detect_pitch_yin_convert(
        frame,
        sample_rate,
        YinConvertOpts { min_hz, max_hz, rms_gate: 0.01, ..Default::default() },
    );
    if ac_hz > 0.0 && yin.hz > 0.0 {
        let ratio = if ac_hz > yin.hz { ac_hz / yin.hz } else { yin.hz / ac_hz };
        if ratio < 1.03 {
            let conf = js::min(1.0, (ac_conf + yin.confidence) * 0.55);
            return Pitch { hz: (ac_hz + yin.hz) / 2.0, confidence: conf };
        }
        if ratio > 1.85 && ratio < 2.15 {
            let lo = js::min(ac_hz, yin.hz);
            return Pitch { hz: lo, confidence: js::max(ac_conf, yin.confidence) * 0.92 };
        }
        return if ac_conf >= yin.confidence { Pitch { hz: ac_hz, confidence: ac_conf } } else { yin };
    }
    if yin.hz > 0.0 && yin.confidence >= 0.4 {
        return yin;
    }
    if ac_hz > 0.0 {
        return Pitch { hz: ac_hz, confidence: ac_conf };
    }
    if yin.hz > 0.0 {
        return yin;
    }
    Pitch { hz: 0.0, confidence: js::max(ac_conf, yin.confidence) }
}

/// Options of [`track_pitch_frames`].
#[derive(Debug, Clone, Copy)]
pub struct TrackOpts {
    pub hop_sec: f64,
    pub window_sec: f64,
    pub min_confidence: f64,
    pub a4: Option<f64>,
}

impl Default for TrackOpts {
    fn default() -> Self {
        TrackOpts { hop_sec: 0.046, window_sec: 0.09, min_confidence: 0.28, a4: None }
    }
}

fn sample_count(x: f64) -> Option<usize> {
    if x.is_finite() && x >= 0.0 { Some(x.min(usize::MAX as f64) as usize) } else { None }
}

/// Walk mono PCM and emit pitched frames (frames are analysed on all cores).
pub fn track_pitch_frames(samples: &[f32], sample_rate: f64, o: TrackOpts) -> Vec<PitchFrame> {
    let a4 = valid_a4(o.a4);
    let (Some(hop), Some(win)) = (
        sample_count(js::max(1.0, (sample_rate * o.hop_sec).floor())),
        sample_count(js::max(64.0, (sample_rate * o.window_sec).floor())),
    ) else {
        return Vec::new();
    };
    let hop = hop.max(1);
    let count = if samples.len() > win { (samples.len() - win).div_ceil(hop) } else { 0 };
    par_map(count, |k| {
        let start = k * hop;
        let p = detect_pitch_hz(&samples[start..start + win], sample_rate, 80.0, 1200.0);
        if p.hz > 0.0 && p.confidence >= o.min_confidence {
            let midi = hz_to_midi(p.hz, a4);
            if (36..=88).contains(&midi) {
                return Some(PitchFrame {
                    time_sec: start as f64 / sample_rate,
                    hz: p.hz,
                    midi,
                    confidence: p.confidence,
                });
            }
        }
        None
    })
    .into_iter()
    .flatten()
    .collect()
}

/// Repair octave / harmonic errors, preferring continuity with the running melody register.
pub fn repair_octave_frames(frames: &[PitchFrame]) -> Vec<PitchFrame> {
    let mut out = frames.to_vec();
    if frames.len() < 2 {
        return out;
    }
    let mut seed: Vec<i32> = out.iter().filter(|f| f.confidence >= 0.35).take(12).map(|f| f.midi).collect();
    let mut register = if seed.is_empty() {
        out[0].midi as f64
    } else {
        seed.sort();
        seed[seed.len() / 2] as f64
    };
    for i in 0..out.len() {
        let mut m = out[i].midi as f64;
        while m - register > 7.0 {
            m -= 12.0;
        }
        while register - m > 7.0 {
            m += 12.0;
        }
        if i > 0 {
            let prev = out[i - 1].midi as f64;
            let mut best = m;
            let mut best_dist = (m - prev).abs();
            for cand in [m - 12.0, m, m + 12.0] {
                if !(36.0..=88.0).contains(&cand) {
                    continue;
                }
                let d = (cand - prev).abs() + (cand - register).abs() * 0.35;
                if d < best_dist {
                    best_dist = d;
                    best = cand;
                }
            }
            m = best;
        }
        out[i].midi = m as i32;
        out[i].hz = midi_to_hz(m, 440.0);
        register = register * 0.85 + m * 0.15;
    }
    out
}

/// Drop isolated low-confidence blips that don't form a real note.
pub fn filter_low_confidence_frames(
    frames: &[PitchFrame],
    min_confidence: f64,
    min_run: usize,
) -> Vec<PitchFrame> {
    let strong: Vec<&PitchFrame> = frames.iter().filter(|f| f.confidence >= min_confidence).collect();
    let mut kept = Vec::new();
    let mut run: Vec<PitchFrame> = Vec::new();
    let flush = |run: &mut Vec<PitchFrame>, kept: &mut Vec<PitchFrame>| {
        if run.len() >= min_run {
            kept.append(run);
        } else if run.len() == 1 && run[0].confidence >= 0.55 {
            kept.push(run[0]);
        }
        run.clear();
    };
    for fr in strong {
        match run.last() {
            Some(prev) if (fr.midi - prev.midi).abs() > 1 => {
                flush(&mut run, &mut kept);
                run.push(*fr);
            }
            _ => run.push(*fr),
        }
    }
    flush(&mut run, &mut kept);
    kept
}

/// Options of [`quantize_detected_notes`].
#[derive(Debug, Clone, Copy)]
pub struct QuantizeOpts {
    pub tempo_bpm: f64,
    pub ticks_per_quarter: f64,
    /// 4 = quarter, 8 = 8th, 16 = 16th.
    pub grid_divisions: f64,
    /// 0..1 blend toward the grid.
    pub strength: f64,
    pub swing: SwingFeel,
}

impl Default for QuantizeOpts {
    fn default() -> Self {
        QuantizeOpts {
            tempo_bpm: 100.0,
            ticks_per_quarter: DEFAULT_TPQ,
            grid_divisions: 16.0,
            strength: 0.85,
            swing: SwingFeel::None,
        }
    }
}

/// Snap onsets/durations to a musical grid, with optional 8th-note swing.
pub fn quantize_detected_notes(notes: &[DetectedNote], o: QuantizeOpts) -> Vec<DetectedNote> {
    let tpq = o.ticks_per_quarter;
    let grid = js::max(1.0, js::round(tpq / (o.grid_divisions / 4.0)));
    let tick_to_sec = |t: f64| (t * 60.0) / (o.tempo_bpm * tpq);
    let swing_ratio = match o.swing {
        SwingFeel::Medium => 0.28,
        SwingFeel::Light => 0.16,
        SwingFeel::None => 0.0,
    };
    let eighth = js::max(1.0, js::round(tpq / 2.0));
    let snap = |t: f64| js::max(0.0, js::round(t / grid) * grid);
    let s = o.strength;
    notes
        .iter()
        .map(|n| {
            let mut q_start = snap(n.start as f64);
            if swing_ratio > 0.0 {
                let slot = js::round(q_start / eighth);
                if slot % 2.0 == 1.0 {
                    q_start = js::round(q_start + eighth * swing_ratio);
                }
            }
            let blended_start = js::round(n.start as f64 * (1.0 - s) + q_start * s);
            let mut q_dur = snap(n.duration as f64);
            if q_dur < grid {
                q_dur = grid;
            }
            let blended_dur = js::max(grid, js::round(n.duration as f64 * (1.0 - s) + q_dur * s));
            DetectedNote {
                start: tick(blended_start),
                duration: tick(blended_dur),
                time_sec: tick_to_sec(blended_start),
                duration_sec: tick_to_sec(blended_dur),
                ..n.clone()
            }
        })
        .collect()
}

/// Soften drum/transient spikes before pitch tracking (full-band assist).
pub fn gate_drum_transients(samples: &[f32], sample_rate: f64, strength: f64, long_ms: f64) -> Vec<f32> {
    if samples.len() < 64 || !(sample_rate > 0.0) {
        return samples.to_vec();
    }
    let strength = js::clamp(strength, 0.0, 1.0);
    let long_n = js::max(32.0, ((long_ms / 1000.0) * sample_rate).floor());
    let alpha = 1.0 - (-1.0 / long_n).exp();
    let mut out = vec![0f32; samples.len()];
    let mut env = 0.0;
    for (o, &x) in out.iter_mut().zip(samples) {
        let ax = f(x).abs();
        env += alpha * (ax - env);
        let ratio = ax / (env + 1e-6);
        *o = if ratio > 2.5 && env > 1e-5 {
            let t = js::min(1.0, (ratio - 2.5) / 4.0);
            let gate = 1.0 - strength * t * 0.85;
            (f(x) * js::max(0.12, gate)) as f32
        } else {
            x
        };
    }
    out
}

/// Infer bend / slide / hammer-on / pull-off between consecutive monophonic notes.
pub fn detect_articulations(notes: &[DetectedNote], tempo_bpm: f64) -> Vec<DetectedNote> {
    let with_default = |n: &DetectedNote| DetectedNote {
        articulation: Some(n.articulation.unwrap_or_default()),
        ..n.clone()
    };
    if notes.len() < 2 {
        return notes.iter().map(with_default).collect();
    }
    let mut out: Vec<DetectedNote> = notes.iter().map(with_default).collect();
    out.sort_by(|a, b| js::cmp(a.time_sec, b.time_sec).then(a.pitch.cmp(&b.pitch)));
    for i in 0..out.len() - 1 {
        let (b_time, b_pitch) = (out[i + 1].time_sec, out[i + 1].pitch);
        let a = &mut out[i];
        if (a.time_sec - b_time).abs() < 0.03 {
            continue;
        }
        let gap = b_time - (a.time_sec + a.duration_sec);
        let semi = b_pitch - a.pitch;
        let abs_semi = semi.abs();
        if (-0.02..=0.09).contains(&gap) && (1..=5).contains(&abs_semi) {
            if abs_semi <= 2 {
                a.articulation = Some(if semi > 0 { Articulation::Hammer } else { Articulation::Pull });
                a.bend_target = Some(b_pitch);
            } else {
                a.articulation = Some(Articulation::Slide);
                a.bend_target = Some(b_pitch);
            }
        }
        if a.duration_sec >= 60.0 / tempo_bpm * 0.4
            && (-0.05..=0.04).contains(&gap)
            && (1..=2).contains(&semi)
            && a.articulation == Some(Articulation::None)
        {
            a.articulation = Some(Articulation::Bend);
            a.bend_target = Some(b_pitch);
        }
    }
    out
}

/// A simple beat grid (`buildBeatGrid`).
#[derive(Debug, Clone, PartialEq)]
pub struct BeatGrid {
    pub beats: Vec<f64>,
    pub bar_beats: Vec<f64>,
    pub swing: SwingFeel,
    pub tempo_bpm: f64,
}

/// Beat grid from tempo + meter (barlines as beat times).
pub fn build_beat_grid(
    duration_sec: f64,
    tempo_bpm: f64,
    time_sig_num: Option<f64>,
    swing: SwingFeel,
) -> BeatGrid {
    let tempo = if tempo_bpm.is_nan() || tempo_bpm == 0.0 { 100.0 } else { tempo_bpm };
    let bpm = js::clamp(tempo, 30.0, 300.0);
    let sec_per_beat = 60.0 / bpm;
    let beats_per_bar = js::clamp(time_sig_num.unwrap_or(4.0), 1.0, 16.0);
    let mut beats = Vec::new();
    let mut bar_beats = Vec::new();
    let mut t = 0.0;
    let mut i = 0u32;
    let six = |t: f64| js::to_fixed(t, 6).parse::<f64>().unwrap_or(f64::NAN);
    while t <= duration_sec + 1e-6 {
        beats.push(six(t));
        if (i as f64) % beats_per_bar == 0.0 {
            bar_beats.push(six(t));
        }
        t += sec_per_beat;
        i += 1;
        if i > 20000 {
            break;
        }
    }
    BeatGrid { beats, bar_beats, swing, tempo_bpm: bpm }
}

fn by_start_pitch(a: &DetectedNote, b: &DetectedNote) -> Ordering {
    a.start.cmp(&b.start).then(a.pitch.cmp(&b.pitch))
}

/// Merge overlapping / back-to-back same-pitch notes. With `same_pitch_only` false, a note
/// that lands within the gap of a different pitch is dropped (as the TypeScript does).
pub fn merge_adjacent_notes(
    notes: &[DetectedNote],
    ticks_per_quarter: f64,
    same_pitch_only: bool,
) -> Vec<DetectedNote> {
    let mut sorted = notes.to_vec();
    sorted.sort_by(by_start_pitch);
    let mut out: Vec<DetectedNote> = Vec::new();
    for n in sorted {
        if let Some(prev) = out.last_mut() {
            let gap = (n.start as f64) - (prev.start as f64 + prev.duration as f64);
            let same = prev.pitch == n.pitch;
            if gap <= ticks_per_quarter / 8.0 && (same || !same_pitch_only) {
                if same {
                    let end =
                        prev.start.saturating_add(prev.duration).max(n.start.saturating_add(n.duration));
                    prev.duration = end.saturating_sub(prev.start);
                    prev.duration_sec =
                        js::max(prev.duration_sec, n.time_sec + n.duration_sec - prev.time_sec);
                    prev.velocity = prev.velocity.max(n.velocity);
                }
                continue;
            }
        }
        out.push(n);
    }
    out
}

/// Drop very short / quiet ghost notes that clutter tabs.
pub fn drop_ghost_notes(
    notes: &[DetectedNote],
    min_duration_sec: f64,
    min_velocity: f64,
) -> Vec<DetectedNote> {
    notes
        .iter()
        .filter(|n| n.duration_sec >= min_duration_sec && n.velocity as f64 >= min_velocity)
        .cloned()
        .collect()
}

/// BPM from note onset intervals (median IOI → tempo).
pub fn estimate_tempo_from_notes(
    notes: &[DetectedNote],
    default_bpm: f64,
    min_bpm: f64,
    max_bpm: f64,
) -> f64 {
    if notes.len() < 4 {
        return default_bpm;
    }
    let mut starts: Vec<f64> = notes.iter().map(|n| n.time_sec).collect();
    starts.sort_by(|a, b| js::cmp(*a, *b));
    let mut iois: Vec<f64> =
        starts.windows(2).map(|w| w[1] - w[0]).filter(|d| (0.12..=1.6).contains(d)).collect();
    if iois.len() < 3 {
        return default_bpm;
    }
    iois.sort_by(|a, b| js::cmp(*a, *b));
    let med = iois[iois.len() / 2];
    let mut bpm = 60.0 / med;
    if bpm > max_bpm {
        bpm = 60.0 / (med * 2.0);
    }
    if bpm < min_bpm {
        bpm = 60.0 / (med / 2.0);
    }
    let mut cands: Vec<f64> = [bpm, bpm / 2.0, bpm * 2.0]
        .into_iter()
        .map(js::round)
        .filter(|b| *b >= min_bpm && *b <= max_bpm)
        .collect();
    if cands.is_empty() {
        return default_bpm;
    }
    cands.sort_by(|a, b| js::cmp((a - 100.0).abs(), (b - 100.0).abs()));
    cands[0]
}

/// Options of [`snap_notes_to_onsets`].
#[derive(Debug, Clone, Copy)]
pub struct OnsetSnapOpts {
    pub search_sec: f64,
    pub strength: f64,
    pub tempo_bpm: f64,
}

impl Default for OnsetSnapOpts {
    fn default() -> Self {
        OnsetSnapOpts { search_sec: 0.055, strength: 0.65, tempo_bpm: 100.0 }
    }
}

/// Soft-snap note onsets toward local energy peaks (onset flux).
pub fn snap_notes_to_onsets(
    notes: &[DetectedNote],
    samples: &[f32],
    sample_rate: f64,
    o: OnsetSnapOpts,
) -> Vec<DetectedNote> {
    if notes.is_empty() || (samples.len() as f64) < sample_rate * 0.2 || !(sample_rate > 0.0) {
        return notes.to_vec();
    }
    let tpq = DEFAULT_TPQ;
    let Some(hop) = sample_count(js::max(32.0, (sample_rate * 0.005).floor())) else {
        return notes.to_vec();
    };
    let win = hop * 2;
    let mut env: Vec<f64> = Vec::new();
    let mut i = hop;
    while i + win < samples.len() {
        let (mut e0, mut e1) = (0.0, 0.0);
        for j in 0..hop {
            let a = f(samples[i - hop + j]);
            let b = f(samples[i + j]);
            e0 += a * a;
            e1 += b * b;
        }
        let d = e1 / hop as f64 - e0 / hop as f64;
        env.push(if d > 0.0 { d } else { 0.0 });
        i += hop;
    }
    if env.len() < 8 {
        return notes.to_vec();
    }
    let sec_per_hop = hop as f64 / sample_rate;
    let search_hops = js::max(1.0, js::round(o.search_sec / sec_per_hop));
    let sec_to_tick = |s: f64| js::max(0.0, js::round((s * o.tempo_bpm * tpq) / 60.0));
    notes
        .iter()
        .map(|n| {
            let center = js::round(n.time_sec / sec_per_hop);
            if !center.is_finite() || !search_hops.is_finite() {
                return n.clone();
            }
            let mut best_idx = center;
            let mut best_val = -1.0;
            let lo = js::max(0.0, center - search_hops);
            let hi = js::min(env.len() as f64 - 1.0, center + search_hops);
            let mut k = lo;
            while k <= hi {
                let v = env[k as usize];
                if v > best_val {
                    best_val = v;
                    best_idx = k;
                }
                k += 1.0;
            }
            if best_val <= 1e-12 {
                return n.clone();
            }
            let peak_sec = js::max(0.0, best_idx * sec_per_hop);
            let blended = n.time_sec * (1.0 - o.strength) + peak_sec * o.strength;
            let end_sec = n.time_sec + n.duration_sec;
            let new_dur_sec = js::max(0.06, end_sec - blended);
            DetectedNote {
                start: tick(sec_to_tick(blended)),
                duration: tick(js::max(1.0, sec_to_tick(new_dur_sec))),
                time_sec: blended,
                duration_sec: new_dur_sec,
                ..n.clone()
            }
        })
        .collect()
}

/// Rebuild ticks after a tempo change (keeps wall-clock times).
pub fn retempo_detected_notes(notes: &[DetectedNote], tempo_bpm: f64, tpq: f64) -> Vec<DetectedNote> {
    let tempo = if tempo_bpm.is_nan() || tempo_bpm == 0.0 { 100.0 } else { tempo_bpm };
    let bpm = js::clamp(tempo, 30.0, 300.0);
    let sec_to_tick = |sec: f64| js::max(0.0, js::round((sec * bpm * tpq) / 60.0));
    notes
        .iter()
        .map(|n| DetectedNote {
            start: tick(sec_to_tick(n.time_sec)),
            duration: tick(js::max(1.0, sec_to_tick(n.duration_sec))),
            ..n.clone()
        })
        .collect()
}

/// Options of [`frames_to_notes`].
#[derive(Debug, Clone, Copy)]
pub struct FramesToNotesOpts {
    pub tempo_bpm: f64,
    pub ticks_per_quarter: f64,
    pub min_duration_sec: f64,
    pub max_gap_sec: f64,
    pub quantize: bool,
    pub grid_divisions: f64,
}

impl Default for FramesToNotesOpts {
    fn default() -> Self {
        FramesToNotesOpts {
            tempo_bpm: 100.0,
            ticks_per_quarter: DEFAULT_TPQ,
            min_duration_sec: 0.09,
            max_gap_sec: 0.11,
            quantize: true,
            grid_divisions: 16.0,
        }
    }
}

/// Group stable pitch frames into note events.
pub fn frames_to_notes(frames: &[PitchFrame], o: FramesToNotesOpts) -> Vec<DetectedNote> {
    if frames.is_empty() {
        return Vec::new();
    }
    let cleaned =
        filter_low_confidence_frames(&repair_octave_frames(&median_filter_midi_frames(frames)), 0.32, 2);
    if cleaned.is_empty() {
        return Vec::new();
    }
    let tpq = o.ticks_per_quarter;
    let sec_to_ticks = |sec: f64| js::max(1.0, js::round((sec * o.tempo_bpm * tpq) / 60.0));
    struct Seg {
        midi: i32,
        start_sec: f64,
        end_sec: f64,
        conf: f64,
        n: f64,
    }
    let mut segs: Vec<Seg> = Vec::new();
    let mut cur: Option<Seg> = None;
    for fr in &cleaned {
        let Some(c) = cur.as_mut() else {
            cur = Some(Seg {
                midi: fr.midi,
                start_sec: fr.time_sec,
                end_sec: fr.time_sec,
                conf: fr.confidence,
                n: 1.0,
            });
            continue;
        };
        let gap = fr.time_sec - c.end_sec;
        if fr.midi == c.midi && gap <= o.max_gap_sec {
            c.end_sec = fr.time_sec;
            c.conf += fr.confidence;
            c.n += 1.0;
        } else if (fr.midi - c.midi).abs() == 1 && gap <= o.max_gap_sec * 0.5 && fr.confidence < c.conf / c.n
        {
            c.end_sec = fr.time_sec;
        } else {
            segs.extend(cur.take());
            cur = Some(Seg {
                midi: fr.midi,
                start_sec: fr.time_sec,
                end_sec: fr.time_sec,
                conf: fr.confidence,
                n: 1.0,
            });
        }
    }
    segs.extend(cur);
    let mut notes = Vec::new();
    for s in &segs {
        let end = s.end_sec + 0.045;
        let dur_sec = js::max(o.min_duration_sec, end - s.start_sec);
        if dur_sec < o.min_duration_sec * 0.7 {
            continue;
        }
        let avg_conf = s.conf / s.n;
        if avg_conf < 0.28 && dur_sec < 0.15 {
            continue;
        }
        let vel = js::clamp(js::round(48.0 + avg_conf * 62.0), 40.0, 110.0);
        notes.push(DetectedNote {
            pitch: s.midi,
            start: tick(sec_to_ticks(s.start_sec)),
            duration: tick(sec_to_ticks(dur_sec)),
            velocity: vel as i32,
            time_sec: s.start_sec,
            duration_sec: dur_sec,
            confidence: Some(js::clamp(avg_conf, 0.0, 1.0)),
            articulation: None,
            bend_target: None,
        });
    }
    let mut merged = merge_adjacent_notes(&notes, tpq, true);
    merged = drop_ghost_notes(&merged, o.min_duration_sec * 0.85, 42.0);
    if o.quantize {
        merged = quantize_detected_notes(
            &merged,
            QuantizeOpts {
                tempo_bpm: o.tempo_bpm,
                ticks_per_quarter: tpq,
                grid_divisions: o.grid_divisions,
                strength: 0.9,
                ..Default::default()
            },
        );
        merged = merge_adjacent_notes(&merged, tpq, true);
    }
    merged
}

/// How [`audio_buffer_to_mono`] mixes stereo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MonoMode {
    /// (L+R)/2 — center-panned leads sit here.
    #[default]
    Mid,
    /// Equal-weight mix of every channel.
    Average,
    /// (L−R)/2 — hard-panned content.
    Side,
}

fn sample_at(ch: &[f32], i: usize) -> f64 {
    ch.get(i).map_or(f64::NAN, |&x| f(x))
}

/// Mix decoded channels (all as long as the first) toward a mono lead track.
pub fn audio_buffer_to_mono(channels: &[&[f32]], mode: MonoMode) -> Vec<f32> {
    let Some(first) = channels.first() else {
        return Vec::new();
    };
    let len = first.len();
    if channels.len() == 1 {
        return first.to_vec();
    }
    if mode != MonoMode::Average {
        let (l, r) = (channels[0], channels[1]);
        let sign = if mode == MonoMode::Mid { 1.0 } else { -1.0 };
        return (0..len).map(|i| (0.5 * (sample_at(l, i) + sign * sample_at(r, i))) as f32).collect();
    }
    let mut out = vec![0f32; len];
    for ch in channels {
        for (i, o) in out.iter_mut().enumerate() {
            *o = (f(*o) + sample_at(ch, i)) as f32;
        }
    }
    let inv = 1.0 / channels.len() as f64;
    for o in &mut out {
        *o = (f(*o) * inv) as f32;
    }
    out
}

/// Stereo mid (L+R)/2 plus side (L−R)/2 when the side carries energy.
pub fn audio_buffer_to_mid_side(channels: &[&[f32]]) -> (Vec<f32>, Option<Vec<f32>>) {
    let mid = audio_buffer_to_mono(channels, MonoMode::Mid);
    if channels.len() < 2 {
        return (mid, None);
    }
    let side = audio_buffer_to_mono(channels, MonoMode::Side);
    let mut energy = 0.0;
    let step = (side.len() / 2000).max(1);
    for &x in side.iter().step_by(step) {
        energy += f(x) * f(x);
    }
    if energy < 1e-8 {
        return (mid, None);
    }
    (mid, Some(side))
}

/// The engine race winner.
#[derive(Debug, Clone, PartialEq)]
pub struct RaceWinner {
    pub engine: Engine,
    pub notes: Vec<DetectedNote>,
    pub score: f64,
}

/// Score-race the engines' drafts; Basic Pitch gets a +2 tie-break.
pub fn race_pitch_engines(candidates: &[(Engine, Vec<DetectedNote>)]) -> Option<RaceWinner> {
    let mut best: Option<RaceWinner> = None;
    for (engine, notes) in candidates {
        if notes.len() < 2 {
            continue;
        }
        let mut score = score_note_draft(notes);
        if *engine == Engine::BasicPitch {
            score += 2.0;
        }
        if best.as_ref().is_none_or(|b| score > b.score) {
            best = Some(RaceWinner { engine: *engine, notes: notes.clone(), score });
        }
    }
    best
}

/// Guitar / lead register preference (D3–E5 sweet spot).
pub fn guitar_register_score(midi: f64) -> f64 {
    if !midi.is_finite() {
        return 0.0;
    }
    if (52.0..=76.0).contains(&midi) {
        1.0
    } else if (47.0..52.0).contains(&midi) {
        0.75
    } else if midi > 76.0 && midi <= 84.0 {
        0.7
    } else if (40.0..47.0).contains(&midi) {
        0.45
    } else if midi > 84.0 && midi <= 88.0 {
        0.35
    } else {
        0.15
    }
}

/// Snap a detected BPM toward the ½×/1×/2× candidate whose grid best matches onsets.
pub fn snap_tempo_bpm(raw_bpm: f64, samples: &[f32], sample_rate: f64, min_bpm: f64, max_bpm: f64) -> f64 {
    if !raw_bpm.is_finite() || raw_bpm <= 0.0 {
        return 100.0;
    }
    let mapped = [raw_bpm, raw_bpm / 2.0, raw_bpm * 2.0].map(js::round);
    let candidates: Vec<f64> = mapped
        .iter()
        .enumerate()
        .filter(|&(i, &b)| b >= min_bpm && b <= max_bpm && mapped.iter().position(|&x| x == b) == Some(i))
        .map(|(_, &b)| b)
        .collect();
    let clamped = js::clamp(js::round(raw_bpm), min_bpm, max_bpm);
    if candidates.len() <= 1 {
        return clamped;
    }
    let Some(hop) = sample_count(js::max(64.0, (sample_rate * 0.01).floor())) else {
        return clamped;
    };
    let win = hop * 2;
    let mut onset: Vec<f64> = Vec::new();
    let mut i = hop;
    while i + win < samples.len() {
        let (mut e0, mut e1) = (0.0, 0.0);
        for j in 0..hop {
            let a = f(samples[i - hop + j]);
            let b = f(samples[i + j]);
            e0 += a * a;
            e1 += b * b;
        }
        let d = e1 - e0;
        onset.push(if d > 0.0 { d } else { 0.0 });
        i += hop;
    }
    if onset.len() < 16 {
        return clamped;
    }
    let mut best_bpm = js::round(raw_bpm);
    let mut best_score = f64::NEG_INFINITY;
    for &bpm in &candidates {
        let period = (60.0 / bpm) * (sample_rate / hop as f64);
        if period < 2.0 || period > onset.len() as f64 / 2.0 {
            continue;
        }
        let mut score = 0.0;
        let steps = js::min(48.0, (onset.len() as f64 / period).floor()) as usize;
        for k in 1..=steps {
            let idx = js::round(k as f64 * period);
            if idx >= 0.0 && idx < onset.len() as f64 {
                score += onset[idx as usize];
            }
            let half = js::round(k as f64 * period + period / 2.0);
            if half >= 0.0 && half < onset.len() as f64 {
                score += onset[half as usize] * 0.35;
            }
        }
        let center_bias = 1.0 - js::min(1.0, (bpm - 100.0).abs() / 120.0);
        score *= 0.85 + 0.15 * center_bias;
        if score > best_score {
            best_score = score;
            best_bpm = bpm;
        }
    }
    const COMMON: [f64; 19] = [
        60., 72., 76., 80., 84., 88., 92., 96., 100., 104., 108., 112., 116., 120., 128., 132., 140., 144.,
        160.,
    ];
    COMMON.into_iter().find(|c| (c - best_bpm).abs() <= 1.5).unwrap_or(best_bpm)
}

/// 3-point median smooth on the MIDI stream (kills single-frame flicker).
pub fn median_filter_midi_frames(frames: &[PitchFrame]) -> Vec<PitchFrame> {
    let mut out = frames.to_vec();
    if frames.len() < 3 {
        return out;
    }
    for i in 1..out.len() - 1 {
        let (a, b, c) = (frames[i - 1].midi, frames[i].midi, frames[i + 1].midi);
        let mid = a + b + c - a.min(b).min(c) - a.max(b).max(c);
        if mid != b {
            out[i].midi = mid;
            out[i].hz = midi_to_hz(mid as f64, 440.0);
        }
    }
    out
}

/// Light harmonic emphasis: envelope-smoothed sustain vs fast residual.
pub fn harmonic_emphasis(samples: &[f32], sample_rate: f64, smooth_ms: f64, mix: f64) -> Vec<f32> {
    if samples.len() < 16 || !(sample_rate > 0.0) {
        return samples.to_vec();
    }
    let alpha = 1.0 - (-1.0 / js::max(1.0, (smooth_ms / 1000.0) * sample_rate)).exp();
    let mut env = 0.0;
    samples
        .iter()
        .map(|&x| {
            let x = f(x);
            let ax = x.abs();
            env += alpha * (ax - env);
            let gate = if env > 1e-6 { js::min(1.0, env / (ax + 1e-6)) } else { 0.0 };
            let shaped = x * (0.35 + 0.65 * gate);
            (x * (1.0 - mix) + shaped * mix) as f32
        })
        .collect()
}

/// Quality score for a pitch-frame stream (higher = cleaner monophonic melody).
pub fn score_pitch_frames(frames: &[PitchFrame]) -> f64 {
    if frames.len() < 3 {
        return 0.0;
    }
    let (mut conf_sum, mut jumps, mut reg_sum) = (0.0, 0.0, 0.0);
    for (i, fr) in frames.iter().enumerate() {
        conf_sum += fr.confidence;
        reg_sum += guitar_register_score(fr.midi as f64);
        if i > 0 {
            let d = (fr.midi - frames[i - 1].midi).abs() as f64;
            jumps += if d > 7.0 { d * 1.5 } else { d * 0.25 };
        }
    }
    let len = frames.len() as f64;
    let density = js::min(1.0, len / 40.0);
    (conf_sum / len) * 100.0 + density * 25.0 + (reg_sum / len) * 35.0 - jumps * 0.35
}

/// Result of [`pick_best_melody_stem`].
#[derive(Debug, Clone)]
pub struct StemPick<'a> {
    pub stem: StemKind,
    pub pcm: Cow<'a, [f32]>,
    pub score: f64,
}

/// Race lead / harmonic / mix (/ side) stems and keep the cleanest pitch track.
pub fn pick_best_melody_stem<'a>(
    samples: &'a [f32],
    sample_rate: f64,
    candidates: Option<&[StemKind]>,
    a4: Option<f64>,
    side_pcm: Option<&'a [f32]>,
) -> StemPick<'a> {
    let side = side_pcm.filter(|s| s.len() == samples.len() && !s.is_empty());
    let default_list: &[StemKind] = if side.is_some() {
        &[StemKind::Lead, StemKind::Harmonic, StemKind::Mix, StemKind::Side]
    } else {
        &[StemKind::Lead, StemKind::Harmonic, StemKind::Mix]
    };
    let list = candidates.unwrap_or(default_list);
    let a4 = valid_a4(a4);
    let sep = separate_hpss(samples, sample_rate, HpssOpts::default());
    let mut best_stem = StemKind::Lead;
    let mut best_score = f64::NEG_INFINITY;
    for &kind in list {
        let pcm: &[f32] = match kind {
            StemKind::Mix => samples,
            StemKind::Harmonic => &sep.harmonic,
            StemKind::Lead => &sep.lead,
            StemKind::Side => match side {
                Some(s) => s,
                None => continue,
            },
            StemKind::Percussive => &sep.percussive,
            StemKind::Auto => continue,
        };
        let prepared = emphasize_melody_band(pcm, sample_rate, MelodyBandOpts::default());
        let frames = track_pitch_frames(
            &prepared,
            sample_rate,
            TrackOpts { min_confidence: 0.34, hop_sec: 0.042, window_sec: 0.09, a4: Some(a4) },
        );
        let repaired =
            filter_low_confidence_frames(&repair_octave_frames(&median_filter_midi_frames(&frames)), 0.32, 2);
        let score = score_pitch_frames(&repaired);
        if score > best_score {
            best_score = score;
            best_stem = kind;
        }
    }
    let pcm = match best_stem {
        StemKind::Mix => Cow::Borrowed(samples),
        StemKind::Harmonic => Cow::Owned(sep.harmonic),
        StemKind::Side => Cow::Borrowed(side.unwrap_or(samples)),
        StemKind::Percussive => Cow::Owned(sep.percussive),
        StemKind::Lead | StemKind::Auto => Cow::Owned(sep.lead),
    };
    StemPick { stem: best_stem, pcm, score: best_score }
}

/// Median-filter HPSS output.
#[derive(Debug, Clone, PartialEq)]
pub struct Hpss {
    pub harmonic: Vec<f32>,
    pub percussive: Vec<f32>,
    /// Lead-oriented blend: harmonic + mild residual for attack.
    pub lead: Vec<f32>,
}

/// Options of [`separate_hpss`] (`None` = the TypeScript default).
#[derive(Debug, Clone, Copy, Default)]
pub struct HpssOpts {
    pub hop: Option<usize>,
    pub win_frames: Option<f64>,
    pub lead_mix: Option<f64>,
}

/// Median-filter HPSS (harmonic–percussive split) on frame RMS, O(n · win).
pub fn separate_hpss(samples: &[f32], sample_rate: f64, o: HpssOpts) -> Hpss {
    let hop =
        o.hop.unwrap_or_else(|| sample_count(js::max(256.0, (sample_rate * 0.012).floor())).unwrap_or(256));
    let win_frames = ((js::max(5.0, o.win_frames.unwrap_or(17.0)) as i64 as i32) | 1).max(1) as usize;
    let lead_mix = o.lead_mix.unwrap_or(0.82);
    let n = samples.len();
    if hop == 0 || (n as f64) < hop as f64 * 4.0 || !(sample_rate > 0.0) {
        let copy = samples.to_vec();
        return Hpss { lead: copy.clone(), harmonic: copy, percussive: vec![0.0; n] };
    }
    let n_frames = ((n - hop) / hop).max(1);
    let mut mag = vec![0f32; n_frames];
    for (fi, m) in mag.iter_mut().enumerate() {
        let start = fi * hop;
        let end = n.min(start + hop);
        let mut e = 0.0;
        for &x in &samples[start..end] {
            e += f(x) * f(x);
        }
        *m = (e / (end - start).max(1) as f64).sqrt() as f32;
    }
    let half = (win_frames - 1) / 2;
    let mut harm_mag = vec![0f32; n_frames];
    let mut scratch = vec![0f32; win_frames];
    for (fi, hm) in harm_mag.iter_mut().enumerate() {
        for (k, s) in scratch.iter_mut().enumerate() {
            let j = (fi + k).saturating_sub(half).min(n_frames - 1);
            *s = mag[j];
        }
        for a in 0..=half {
            let mut min_i = a;
            for b in a + 1..win_frames {
                if scratch[b] < scratch[min_i] {
                    min_i = b;
                }
            }
            scratch.swap(a, min_i);
        }
        *hm = scratch[half];
    }
    let mut harmonic = vec![0f32; n];
    let mut percussive = vec![0f32; n];
    for fi in 0..n_frames {
        let m = f(mag[fi]);
        let h_ratio = if m > 1e-9 { js::min(1.0, f(harm_mag[fi]) / m) } else { 1.0 };
        let p_ratio = 1.0 - h_ratio;
        let start = fi * hop;
        let end = if fi == n_frames - 1 { n } else { n.min(start + hop) };
        for i in start..end {
            let x = f(samples[i]);
            harmonic[i] = (x * h_ratio) as f32;
            percussive[i] = (x * p_ratio) as f32;
        }
    }
    for i in (n_frames * hop).min(n)..n {
        harmonic[i] = samples[i];
        percussive[i] = 0.0;
    }
    let mut lead: Vec<f32> = (0..n)
        .map(|i| (f(harmonic[i]) * lead_mix + f(samples[i]) * (1.0 - lead_mix) * 0.35) as f32)
        .collect();
    let mut peak = 1e-6;
    for &x in &lead {
        let a = f(x).abs();
        if a > peak {
            peak = a;
        }
    }
    if peak > 1.0 {
        let inv = 1.0 / peak;
        for x in &mut lead {
            *x = (f(*x) * inv) as f32;
        }
    }
    Hpss { harmonic, percussive, lead }
}

/// Pick a stem for pitch tracking (`lead` = HPSS harmonic blend).
pub fn select_stem<'a>(
    samples: &'a [f32],
    sample_rate: f64,
    stem: StemKind,
    side_pcm: Option<&'a [f32]>,
    a4: Option<f64>,
) -> Cow<'a, [f32]> {
    match stem {
        StemKind::Mix => Cow::Borrowed(samples),
        StemKind::Side => match side_pcm {
            Some(s) if s.len() == samples.len() => Cow::Borrowed(s),
            _ => Cow::Borrowed(samples),
        },
        StemKind::Auto => pick_best_melody_stem(samples, sample_rate, None, a4, side_pcm).pcm,
        _ => {
            let sep = separate_hpss(samples, sample_rate, HpssOpts::default());
            Cow::Owned(match stem {
                StemKind::Harmonic => sep.harmonic,
                StemKind::Percussive => sep.percussive,
                _ => sep.lead,
            })
        }
    }
}

/// Score a note draft for the engine race (higher = cleaner fretting draft).
pub fn score_note_draft(notes: &[DetectedNote]) -> f64 {
    basic_pitch::score_detected_melody(notes)
}

/// `monophonic` of [`RefineOpts`]: force mono, keep multipitch, or decide (`auto`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Monophonic {
    Yes,
    No,
    #[default]
    Auto,
}

/// Options of [`refine_detected_notes`].
#[derive(Debug, Clone, Copy)]
pub struct RefineOpts<'a> {
    pub monophonic: Monophonic,
    /// Overrides `monophonic` when set.
    pub voice_mode: Option<VoiceMode>,
    pub max_voices: usize,
    /// PCM for the onset-attack snap.
    pub samples: Option<&'a [f32]>,
    pub sample_rate: f64,
    pub tempo_bpm: f64,
    pub quantize: bool,
    pub grid_divisions: f64,
    pub swing: SwingFeel,
    pub detect_articulations: bool,
}

impl Default for RefineOpts<'_> {
    fn default() -> Self {
        RefineOpts {
            monophonic: Monophonic::Auto,
            voice_mode: None,
            max_voices: 4,
            samples: None,
            sample_rate: 0.0,
            tempo_bpm: 100.0,
            quantize: true,
            grid_divisions: 16.0,
            swing: SwingFeel::None,
            detect_articulations: true,
        }
    }
}

/// Post-process shared by the autocorrelation and Basic Pitch winners.
pub fn refine_detected_notes(notes: &[DetectedNote], o: RefineOpts) -> Vec<DetectedNote> {
    let voice_mode = o.voice_mode.unwrap_or(match o.monophonic {
        Monophonic::Yes => VoiceMode::Mono,
        Monophonic::No => VoiceMode::Multi,
        Monophonic::Auto => VoiceMode::Auto,
    });
    let max_voices = o.max_voices as f64;
    let mut out = match voice_mode {
        VoiceMode::Mono => basic_pitch::extract_monophonic_melody(notes, 7.0, 0.04),
        VoiceMode::Auto => {
            if basic_pitch::has_multipitch_content(notes, 0.05) {
                basic_pitch::extract_playable_voices(notes, max_voices, 0.045, 0.22)
            } else {
                basic_pitch::extract_monophonic_melody(notes, 7.0, 0.04)
            }
        }
        VoiceMode::Multi => basic_pitch::extract_playable_voices(notes, max_voices, 0.05, 0.18),
    };
    out = drop_ghost_notes(&out, 0.09, 45.0);
    out = merge_adjacent_notes(&out, DEFAULT_TPQ, true);
    let tempo = o.tempo_bpm;
    if let Some(samples) =
        o.samples.filter(|s| !s.is_empty() && o.sample_rate != 0.0 && !o.sample_rate.is_nan())
    {
        out = snap_notes_to_onsets(
            &out,
            samples,
            o.sample_rate,
            OnsetSnapOpts { tempo_bpm: tempo, strength: 0.6, search_sec: 0.05 },
        );
    }
    if o.quantize {
        out = quantize_detected_notes(
            &out,
            QuantizeOpts {
                tempo_bpm: tempo,
                ticks_per_quarter: DEFAULT_TPQ,
                grid_divisions: o.grid_divisions,
                strength: 0.88,
                swing: o.swing,
            },
        );
        out = merge_adjacent_notes(&out, DEFAULT_TPQ, true);
    }
    if out.len() > 10 {
        let mut conf_sorted: Vec<&DetectedNote> = out.iter().collect();
        conf_sorted.sort_by(|a, b| js::cmp(b.conf_or(0.0), a.conf_or(0.0)));
        let at = (conf_sorted.len() - 1).min((conf_sorted.len() as f64 * 0.7).floor() as usize);
        if let Some(floor) = conf_sorted[at].confidence.filter(|c| *c > 0.28) {
            let mut filtered: Vec<DetectedNote> =
                out.iter().filter(|n| n.conf_or(0.0) >= floor * 0.88).cloned().collect();
            if filtered.len() >= 4.max((out.len() as f64 * 0.4).floor() as usize) {
                filtered.sort_by(by_start_pitch);
                out = filtered;
            }
        }
    }
    if out.len() > 16 && !basic_pitch::has_multipitch_content(&out, 0.05) {
        let mut with_reg: Vec<(f64, &DetectedNote)> = out
            .iter()
            .map(|n| (guitar_register_score(n.pitch as f64) * (0.55 + 0.45 * n.conf_or(0.5)), n))
            .collect();
        with_reg.sort_by(|a, b| js::cmp(b.0, a.0));
        let keep_n = 10.max((out.len() as f64 * 0.78).ceil() as usize);
        let mut kept: Vec<DetectedNote> = with_reg.iter().take(keep_n).map(|x| x.1.clone()).collect();
        kept.sort_by_key(|n| n.start);
        if kept.len() >= 6 && kept.len() < out.len() {
            out = kept;
        }
    }
    if o.detect_articulations && out.len() >= 2 {
        out = detect_articulations(&out, tempo);
    }
    out
}

/// Blend energy-onset tempo with note-IOI tempo when they nearly agree.
pub fn blend_tempo_estimates(energy_bpm: f64, note_bpm: f64, max_delta: f64) -> f64 {
    let e = js::round(energy_bpm);
    let n = js::round(note_bpm);
    if !n.is_finite() || n < 60.0 || n > 180.0 {
        return e;
    }
    if !e.is_finite() || e < 60.0 {
        return n;
    }
    if (e - n).abs() <= max_delta {
        return js::round(e * 0.55 + n * 0.45);
    }
    let e_in = (70.0..=140.0).contains(&e);
    let n_in = (70.0..=140.0).contains(&n);
    if n_in && !e_in {
        return n;
    }
    if e_in && !n_in {
        return e;
    }
    if (e * 2.0 - n).abs() <= max_delta || (n * 2.0 - e).abs() <= max_delta {
        let lo = js::min(e, n);
        let hi = js::max(e, n);
        return if (70.0..=140.0).contains(&lo) {
            lo
        } else if (70.0..=140.0).contains(&hi) {
            hi
        } else {
            e
        };
    }
    e
}

/// Options of [`emphasize_melody_band`].
#[derive(Debug, Clone, Copy)]
pub struct MelodyBandOpts {
    pub hp_hz: f64,
    pub strength: f64,
    pub lead_mode: bool,
}

impl Default for MelodyBandOpts {
    fn default() -> Self {
        MelodyBandOpts { hp_hz: 180.0, strength: 0.85, lead_mode: true }
    }
}

/// Emphasize the mid/high melody band and soften low-end thump before pitch tracking.
pub fn emphasize_melody_band(samples: &[f32], sample_rate: f64, o: MelodyBandOpts) -> Vec<f32> {
    if samples.len() < 4 || !(sample_rate > 0.0) {
        return samples.to_vec();
    }
    let harm;
    let source: &[f32] = if o.lead_mode {
        harm = harmonic_emphasis(samples, sample_rate, 45.0, 0.65);
        &harm
    } else {
        samples
    };
    let rc = 1.0 / (2.0 * std::f64::consts::PI * o.hp_hz);
    let dt = 1.0 / sample_rate;
    let alpha = rc / (rc + dt);
    let mut hp = vec![0f32; source.len()];
    let mut prev_x = f(source[0]);
    let mut prev_y = 0.0;
    for (h, &x) in hp.iter_mut().zip(source) {
        let x = f(x);
        let y = alpha * (prev_y + x - prev_x);
        *h = y as f32;
        prev_x = x;
        prev_y = y;
    }
    let rc_l = 1.0 / (2.0 * std::f64::consts::PI * 3500.0);
    let alpha_l = dt / (rc_l + dt);
    let mut prev_l = f(hp[0]);
    let band: Vec<f32> = hp
        .iter()
        .map(|&h| {
            prev_l += alpha_l * (f(h) - prev_l);
            prev_l as f32
        })
        .collect();
    let mut peak = 1e-6;
    let mut out: Vec<f32> = samples
        .iter()
        .zip(&band)
        .map(|(&s, &b)| {
            let v = f(s) * (1.0 - o.strength) + f(b) * o.strength;
            if v.abs() > peak {
                peak = v.abs();
            }
            v as f32
        })
        .collect();
    if peak > 1.0 {
        let inv = 1.0 / peak;
        for x in &mut out {
            *x = (f(*x) * inv) as f32;
        }
    }
    out
}

/// The first `max_sec` seconds (`None`, 0 or non-finite = everything) and their length.
pub fn trim_samples(samples: &[f32], sample_rate: f64, max_sec: Option<f64>) -> (&[f32], f64) {
    match max_sec {
        Some(m) if m > 0.0 && m.is_finite() => {
            let n = sample_count((m * sample_rate).floor()).unwrap_or(0).min(samples.len());
            (&samples[..n], n as f64 / sample_rate)
        }
        _ => (samples, samples.len() as f64 / sample_rate),
    }
}

/// Tempo from onset-energy autocorrelation (≈60–180 BPM), else `default_bpm`.
pub fn detect_tempo_bpm(
    samples: &[f32],
    sample_rate: f64,
    default_bpm: f64,
    min_bpm: f64,
    max_bpm: f64,
) -> f64 {
    if (samples.len() as f64) < sample_rate * 0.5 {
        return default_bpm;
    }
    let Some(hop) = sample_count(js::max(64.0, (sample_rate * 0.01).floor())) else {
        return default_bpm;
    };
    let win = hop * 2;
    let mut env: Vec<f64> = Vec::new();
    let mut i = 0;
    while i + win < samples.len() {
        let mut e = 0.0;
        for &v in &samples[i..i + win] {
            e += f(v) * f(v);
        }
        env.push(e / win as f64);
        i += hop;
    }
    if env.len() < 32 {
        return default_bpm;
    }
    let mut onset = vec![0f32; env.len()];
    for i in 1..env.len() {
        let d = env[i] - env[i - 1];
        onset[i] = if d > 0.0 { d as f32 } else { 0.0 };
    }
    let mut mean = 0.0;
    for &x in &onset {
        mean += f(x);
    }
    mean /= onset.len() as f64;
    if mean < 1e-10 {
        return default_bpm;
    }
    let frames_per_sec = sample_rate / hop as f64;
    let min_lag = ((60.0 / max_bpm) * frames_per_sec).floor();
    let max_lag = js::min(onset.len() as f64 - 2.0, ((60.0 / min_bpm) * frames_per_sec).floor());
    if max_lag.is_nan() || min_lag.is_nan() || max_lag <= min_lag || min_lag < 0.0 {
        return default_bpm;
    }
    let (min_lag, max_lag) = (min_lag as usize, max_lag as usize);
    let mut best_lag = min_lag;
    let mut best_corr = f64::NEG_INFINITY;
    for lag in min_lag..=max_lag {
        let mut corr = 0.0;
        for i in 0..onset.len() - lag {
            corr += f(onset[i]) * f(onset[i + lag]);
        }
        if corr > best_corr {
            best_corr = corr;
            best_lag = lag;
        }
    }
    let bpm = (60.0 * sample_rate) / (best_lag as f64 * hop as f64);
    if !bpm.is_finite() || bpm < min_bpm || bpm > max_bpm {
        return default_bpm;
    }
    js::round(bpm)
}

/// What a conversion produced. The MIDI file is `crate::midi::build_simple_midi` of
/// [`AudioToMidiResult::midi_notes`] at `tempo_bpm`, 480 TPQ, 4/4.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioToMidiResult {
    pub notes: Vec<DetectedNote>,
    pub tempo_bpm: f64,
    /// Tempo estimated from onset energy (before a user override).
    pub detected_tempo_bpm: f64,
    pub duration_sec: f64,
    pub sample_rate: f64,
    pub warnings: Vec<Msg>,
    /// Seconds of source audio actually analyzed (after trim).
    pub analyzed_sec: f64,
    pub trim_sec: f64,
}

impl AudioToMidiResult {
    /// The notes as `build_simple_midi` takes them.
    pub fn midi_notes(&self) -> Vec<SimpleMidiNote> {
        simple_midi_notes(&self.notes)
    }
}

/// Notes for `crate::midi::build_simple_midi` (duration at least one tick).
pub fn simple_midi_notes(notes: &[DetectedNote]) -> Vec<SimpleMidiNote> {
    notes
        .iter()
        .map(|n| SimpleMidiNote {
            pitch: n.pitch,
            start: n.start,
            duration: n.duration.max(1),
            velocity: n.velocity,
        })
        .collect()
}

/// Options of [`pcm_to_midi`].
#[derive(Debug, Clone, Copy, Default)]
pub struct PcmToMidiOpts<'a> {
    pub tempo_bpm: Option<f64>,
    /// Concert A4 in Hz (Profile). Default 440.
    pub a4: Option<f64>,
    /// Skip melody-band emphasis (already-filtered PCM).
    pub skip_melody_band: bool,
    /// Skip the HPSS stem split (already separated).
    pub skip_hpss: bool,
    /// Stem to pitch-track (default `auto`).
    pub stem: Option<StemKind>,
    pub note_cap: Option<usize>,
    /// Analyze only the first N seconds (0 / `None` = full).
    pub max_sec: Option<f64>,
    /// Stereo side (L−R) aligned with the samples.
    pub side_pcm: Option<&'a [f32]>,
}

const W_LEAD: &str =
    "Audio→MIDI is lead-biased multipitch assist (up to ~4 fretted voices) — not studio multi-track tabs.";
const W_EDIT: &str = "Edit or Clean up the candidate tab before practicing or saving.";
const M_TRACK_AC: &str = "Tracking pitch (autocorrelation)…";
const W_NO_PITCH: &str = "No stable pitches found — check that the clip has a clear single-note melody.";

/// Shared front half of both conversions: trim warning, stem choice, melody band, tempo.
struct Prepared<'a> {
    prepared: Cow<'a, [f32]>,
    detected_tempo: f64,
    tempo_bpm: f64,
}

#[allow(clippy::too_many_arguments)]
fn prepare<'a>(
    work: Cow<'a, [f32]>,
    side_trimmed: Option<&'a [f32]>,
    sample_rate: f64,
    a4: f64,
    analyzed_sec: f64,
    opts: &PcmToMidiOpts,
    warnings: &mut Vec<Msg>,
    progress: &mut dyn FnMut(f64, Msg),
) -> Prepared<'a> {
    progress(6.0, Msg::new("Separating lead stem (HPSS)…"));
    let stem_kind = opts.stem.unwrap_or(StemKind::Auto);
    let chosen: StemKind;
    let stem_pcm: Cow<'a, [f32]>;
    if !opts.skip_hpss && stem_kind == StemKind::Auto {
        progress(10.0, Msg::new("Comparing lead / harmonic / mix stems…"));
        let probe_sec =
            js::min(12.0, if analyzed_sec == 0.0 || analyzed_sec.is_nan() { 12.0 } else { analyzed_sec });
        let probe = trim_samples(&work, sample_rate, Some(probe_sec)).0;
        let side_probe = side_trimmed
            .filter(|s| s.len() == work.len())
            .map(|s| trim_samples(s, sample_rate, Some(probe_sec)).0);
        let best = pick_best_melody_stem(probe, sample_rate, None, Some(a4), side_probe);
        let (best_stem, best_score) = (best.stem, best.score);
        drop(best);
        chosen = best_stem;
        stem_pcm = match work {
            Cow::Borrowed(w) => select_stem(w, sample_rate, best_stem, side_trimmed, Some(a4)),
            Cow::Owned(w) => {
                Cow::Owned(select_stem(&w, sample_rate, best_stem, side_trimmed, Some(a4)).into_owned())
            }
        };
        let args = [("stem", best_stem.as_str().to_string()), ("score", js::to_fixed(best_score, 1))];
        warnings.push(if side_probe.is_some() {
            Msg::with(
                "Full-band auto-stem picked “{stem}” (score {score}) — HPSS lead / harmonic / mix / side.",
                &args,
            )
        } else {
            Msg::with(
                "Full-band auto-stem picked “{stem}” (score {score}) — HPSS lead / harmonic / mix.",
                &args,
            )
        });
    } else if !opts.skip_hpss && stem_kind != StemKind::Mix {
        stem_pcm = match work {
            Cow::Borrowed(w) => select_stem(w, sample_rate, stem_kind, side_trimmed, Some(a4)),
            Cow::Owned(w) => {
                Cow::Owned(select_stem(&w, sample_rate, stem_kind, side_trimmed, Some(a4)).into_owned())
            }
        };
        chosen = stem_kind;
        warnings.push(Msg::with(
            "Applied median HPSS → {stem} stem to reduce drums/bass before pitch track.",
            &[("stem", stem_kind.as_str().to_string())],
        ));
    } else {
        stem_pcm = work;
        chosen = StemKind::Mix;
    }
    progress(18.0, Msg::new("Preparing melody band…"));
    let prepared = if opts.skip_melody_band {
        stem_pcm
    } else {
        Cow::Owned(emphasize_melody_band(&stem_pcm, sample_rate, MelodyBandOpts::default()))
    };
    if !opts.skip_melody_band {
        warnings.push(Msg::with(
            "Applied lead emphasis (harmonic envelope + melody-band filter) on “{stem}” stem.",
            &[("stem", chosen.as_str().to_string())],
        ));
    }
    progress(26.0, Msg::new("Detecting tempo…"));
    let raw_tempo = detect_tempo_bpm(&prepared, sample_rate, 100.0, 60.0, 180.0);
    let detected_tempo = snap_tempo_bpm(raw_tempo, &prepared, sample_rate, 60.0, 180.0);
    if detected_tempo != raw_tempo {
        warnings.push(Msg::with(
            "Tempo snap {raw} → {bpm} BPM (½×/2× + onset grid check).",
            &[("raw", js::num(raw_tempo)), ("bpm", js::num(detected_tempo))],
        ));
    }
    let tempo_bpm = opts.tempo_bpm.unwrap_or(detected_tempo);
    match opts.tempo_bpm {
        None => warnings.push(Msg::with(
            "Estimated tempo ≈ {bpm} BPM from onset energy.",
            &[("bpm", js::num(detected_tempo))],
        )),
        Some(t) => warnings.push(Msg::with(
            "Using your tempo override: {bpm} BPM (detected ≈ {detected}).",
            &[("bpm", js::num(t)), ("detected", js::num(detected_tempo))],
        )),
    }
    Prepared { prepared, detected_tempo, tempo_bpm }
}

fn trim_warning(opts: &PcmToMidiOpts, analyzed_sec: f64, full_duration: f64, warnings: &mut Vec<Msg>) {
    if opts.max_sec.is_some_and(|m| m > 0.0) && analyzed_sec + 0.05 < full_duration {
        warnings.push(Msg::with(
            "Analyzed first {analyzed}s of {full}s (trim).",
            &[("analyzed", js::to_fixed(analyzed_sec, 0)), ("full", js::to_fixed(full_duration, 0))],
        ));
    }
}

/// Tempo refine from note spacing when the user gave no tempo (`None` = unchanged).
fn tempo_refine(
    notes: &mut Vec<DetectedNote>,
    tempo_bpm: &mut f64,
    detected_tempo: f64,
    swing: SwingFeel,
    warnings: &mut Vec<Msg>,
) {
    if notes.len() < 4 {
        return;
    }
    let note_tempo = estimate_tempo_from_notes(notes, detected_tempo, 60.0, 180.0);
    let blended = blend_tempo_estimates(detected_tempo, note_tempo, 12.0);
    if blended != *tempo_bpm && (blended - *tempo_bpm).abs() >= 2.0 {
        let prev = *tempo_bpm;
        *tempo_bpm = blended;
        *notes = retempo_detected_notes(notes, blended, DEFAULT_TPQ);
        *notes = quantize_detected_notes(
            notes,
            QuantizeOpts {
                tempo_bpm: blended,
                ticks_per_quarter: DEFAULT_TPQ,
                grid_divisions: 16.0,
                strength: 0.9,
                swing,
            },
        );
        *notes = merge_adjacent_notes(notes, DEFAULT_TPQ, true);
        warnings.push(Msg::with(
            "Tempo refined {prev} → {bpm} BPM (energy onset × note spacing).",
            &[("prev", js::num(prev)), ("bpm", js::num(blended))],
        ));
    }
}

fn cap_notes(notes: &mut Vec<DetectedNote>, note_cap: Option<usize>, warnings: &mut Vec<Msg>) {
    if notes.is_empty() {
        warnings.push(Msg::new(W_NO_PITCH));
    }
    let cap = note_cap.unwrap_or(DEFAULT_NOTE_CAP);
    if notes.len() > cap {
        notes.truncate(cap);
        warnings.push(Msg::with(
            "Truncated to first {count} detected notes for performance.",
            &[("count", cap.to_string())],
        ));
    }
}

/// Mono PCM → notes + tempo (`pcmToMidi`, the classic autocorrelation path).
pub fn pcm_to_midi(
    samples: &[f32],
    sample_rate: f64,
    opts: &PcmToMidiOpts,
    progress: &mut dyn FnMut(f64, Msg),
) -> AudioToMidiResult {
    let a4 = valid_a4(opts.a4);
    let mut warnings = vec![
        Msg::new(W_LEAD),
        Msg::new(
            "Full-band path: stereo mid → HPSS stem race → melody band → guitar-register score → tempo snap → quantize.",
        ),
        Msg::new(W_EDIT),
    ];
    let full_duration = samples.len() as f64 / sample_rate;
    let (work, analyzed_sec) = trim_samples(samples, sample_rate, opts.max_sec);
    let side_trimmed = opts
        .side_pcm
        .filter(|s| s.len() == samples.len())
        .map(|s| trim_samples(s, sample_rate, opts.max_sec).0);
    trim_warning(opts, analyzed_sec, full_duration, &mut warnings);
    let stem_kind = opts.stem.unwrap_or(StemKind::Auto);
    let Prepared { prepared, detected_tempo, mut tempo_bpm } = prepare(
        Cow::Borrowed(work),
        side_trimmed,
        sample_rate,
        a4,
        analyzed_sec,
        opts,
        &mut warnings,
        progress,
    );
    progress(40.0, Msg::new("Tracking pitch…"));
    let min_conf = if stem_kind == StemKind::Mix && opts.skip_hpss { 0.3 } else { 0.36 };
    let frames = track_pitch_frames(
        &prepared,
        sample_rate,
        TrackOpts { min_confidence: min_conf, hop_sec: 0.038, window_sec: 0.09, a4: Some(a4) },
    );
    if a4 != 440.0 {
        warnings.push(Msg::with("Using Profile A4 = {hz} Hz for pitch → MIDI.", &[("hz", js::num(a4))]));
    }
    progress(70.0, Msg::new("Building notes…"));
    let mut notes = frames_to_notes(
        &frames,
        FramesToNotesOpts {
            tempo_bpm,
            min_duration_sec: 0.1,
            max_gap_sec: 0.1,
            quantize: false,
            grid_divisions: 16.0,
            ..Default::default()
        },
    );
    let before_refine = notes.len();
    notes = refine_detected_notes(
        &notes,
        RefineOpts {
            monophonic: Monophonic::Auto,
            max_voices: 4,
            samples: Some(&prepared),
            sample_rate,
            tempo_bpm,
            quantize: true,
            grid_divisions: 16.0,
            ..Default::default()
        },
    );
    if notes.len() != before_refine {
        warnings.push(if basic_pitch::has_multipitch_content(&notes, 0.05) {
            Msg::new("Refined draft: multipitch keep + ghost drop + onset snap.")
        } else {
            Msg::new("Refined draft: melody extract + ghost drop + onset snap + register keep.")
        });
    }
    if opts.tempo_bpm.is_none() {
        tempo_refine(&mut notes, &mut tempo_bpm, detected_tempo, SwingFeel::None, &mut warnings);
    }
    cap_notes(&mut notes, opts.note_cap, &mut warnings);
    progress(90.0, Msg::new("Writing MIDI…"));
    progress(100.0, Msg::new("Audio → MIDI done"));
    AudioToMidiResult {
        notes,
        tempo_bpm,
        detected_tempo_bpm: detected_tempo,
        duration_sec: full_duration,
        sample_rate,
        warnings,
        analyzed_sec,
        trim_sec: analyzed_sec,
    }
}

/// Options of [`convert_pcm`] (`AudioConvertOpts` + the PCM-level extras).
#[derive(Debug, Clone, Copy, Default)]
pub struct ConvertOpts<'a> {
    pub base: PcmToMidiOpts<'a>,
    pub pitch_engine: PitchEngine,
    pub voice_mode: VoiceMode,
    pub swing: SwingFeel,
    /// Soften drum spikes before pitch (`None` = on).
    pub drum_gate: Option<bool>,
}

/// Mono PCM → notes, racing Basic Pitch against autocorrelation (`pcmToMidiAsync`).
pub fn convert_pcm(
    samples: &[f32],
    sample_rate: f64,
    opts: &ConvertOpts,
    progress: &mut dyn FnMut(f64, Msg),
) -> AudioToMidiResult {
    let engine = opts.pitch_engine;
    let base = &opts.base;
    if engine == PitchEngine::Autocorr {
        return pcm_to_midi(samples, sample_rate, base, progress);
    }
    let a4 = valid_a4(base.a4);
    let voice_mode = opts.voice_mode;
    let swing = opts.swing;
    let full_duration = samples.len() as f64 / sample_rate;
    let (trimmed, analyzed_sec) = trim_samples(samples, sample_rate, base.max_sec);
    let side_trimmed = base
        .side_pcm
        .filter(|s| s.len() == samples.len())
        .map(|s| trim_samples(s, sample_rate, base.max_sec).0);
    let mut warnings = vec![
        Msg::new(W_LEAD),
        Msg::new(
            "Full-band path: stereo mid (+ side) → drum gate → HPSS stem race → engine race (Basic Pitch multipitch vs autocorr) → tempo snap → swing quantize.",
        ),
        Msg::new(W_EDIT),
    ];
    let mut work = Cow::Borrowed(trimmed);
    if opts.drum_gate != Some(false) && !base.skip_hpss {
        work = Cow::Owned(gate_drum_transients(trimmed, sample_rate, 0.5, 50.0));
        warnings.push(Msg::new("Applied drum-transient gate before stem race (softens kick/snare spikes)."));
    }
    trim_warning(base, analyzed_sec, full_duration, &mut warnings);
    let Prepared { prepared, detected_tempo, mut tempo_bpm } =
        prepare(work, side_trimmed, sample_rate, a4, analyzed_sec, base, &mut warnings, progress);

    let mut race_pool: Vec<(Engine, Vec<DetectedNote>)> = Vec::new();
    let classic_opts = PcmToMidiOpts {
        tempo_bpm: Some(tempo_bpm),
        a4: Some(a4),
        skip_melody_band: true,
        skip_hpss: true,
        stem: Some(StemKind::Mix),
        note_cap: base.note_cap,
        ..Default::default()
    };
    progress(32.0, Msg::new("Loading Basic Pitch model (free Apache-2.0)…"));
    match basic_pitch::bundled() {
        Ok(model) => {
            progress(40.0, Msg::new("Running Basic Pitch multipitch assist…"));
            let at22k = basic_pitch::resample_mono(&prepared, sample_rate, basic_pitch::BP_SR);
            let result = basic_pitch::notes_from_basic_pitch(
                model,
                &at22k,
                basic_pitch::BP_SR,
                tempo_bpm,
                a4,
                &mut |pct| {
                    progress(
                        40.0 + js::round(pct * 0.28),
                        Msg::with("Basic Pitch… {pct}%", &[("pct", js::num(pct))]),
                    )
                },
            );
            match result {
                Ok(bp_notes) => {
                    if basic_pitch::prefer_basic_pitch_notes(&bp_notes) {
                        race_pool.push((Engine::BasicPitch, bp_notes));
                        if a4 != 440.0 {
                            warnings.push(Msg::with(
                                "Using Profile A4 = {hz} Hz for Basic Pitch pitch shift.",
                                &[("hz", js::num(a4))],
                            ));
                        }
                    } else {
                        warnings.push(Msg::new(
                            "Basic Pitch returned too few notes — not entered in engine race.",
                        ));
                    }
                }
                Err(detail) => warnings.push(Msg::with(
                    "Basic Pitch failed ({detail}) — autocorrelation only.",
                    &[("detail", detail)],
                )),
            }
        }
        Err(_) => {
            if engine == PitchEngine::BasicPitch {
                warnings.push(Msg::new(
                    "Basic Pitch model unavailable (need public/models/basic-pitch/) — autocorrelation fallback.",
                ));
            }
        }
    }
    if engine == PitchEngine::Auto || race_pool.is_empty() {
        progress(if engine == PitchEngine::BasicPitch { 70.0 } else { 42.0 }, Msg::new(M_TRACK_AC));
        let classic = pcm_to_midi(&prepared, sample_rate, &classic_opts, &mut |pct, m| {
            progress(42.0 + js::round(pct * 0.35), m)
        });
        if classic.notes.len() >= 2 {
            race_pool.push((Engine::Autocorr, classic.notes));
        }
    }
    let winner = race_pitch_engines(&race_pool);
    if let Some(w) = &winner {
        let score = js::to_fixed(w.score, 1);
        warnings.push(if w.engine == Engine::BasicPitch {
            Msg::with(
                "Pitch engine race winner: Basic Pitch (Apache-2.0 multipitch) · score {score} → playable fretting draft (up to 4 voices).",
                &[("score", score)],
            )
        } else if race_pool.iter().any(|c| c.0 == Engine::BasicPitch) {
            Msg::with(
                "Pitch engine race winner: autocorrelation · score {score} (beat Basic Pitch on this clip).",
                &[("score", score)],
            )
        } else {
            Msg::with("Pitch engine: autocorrelation · score {score}.", &[("score", score)])
        });
    }
    let winner_engine = winner.as_ref().map(|w| w.engine);
    let mut notes = winner.map(|w| w.notes).unwrap_or_default();

    if notes.is_empty() {
        progress(40.0, Msg::new(M_TRACK_AC));
        let classic = pcm_to_midi(&prepared, sample_rate, &classic_opts, &mut |pct, m| {
            progress(40.0 + js::round(pct * 0.55), m)
        });
        let extra: Vec<Msg> = classic.warnings.iter().filter(|w| !warnings.contains(w)).cloned().collect();
        warnings.extend(extra);
        return AudioToMidiResult {
            duration_sec: full_duration,
            analyzed_sec,
            trim_sec: analyzed_sec,
            warnings,
            ..classic
        };
    }

    progress(78.0, Msg::new("Building notes…"));
    let before_refine = notes.len();
    let monophonic = match voice_mode {
        VoiceMode::Mono => Monophonic::Yes,
        VoiceMode::Multi => Monophonic::No,
        VoiceMode::Auto if winner_engine == Some(Engine::BasicPitch) => Monophonic::No,
        VoiceMode::Auto => Monophonic::Auto,
    };
    notes = refine_detected_notes(
        &notes,
        RefineOpts {
            monophonic,
            voice_mode: Some(voice_mode),
            max_voices: if voice_mode == VoiceMode::Mono { 1 } else { 4 },
            samples: Some(&prepared),
            sample_rate,
            tempo_bpm,
            quantize: true,
            grid_divisions: 16.0,
            swing,
            detect_articulations: true,
        },
    );
    let multi = basic_pitch::has_multipitch_content(&notes, 0.05);
    if notes.len() != before_refine || multi {
        warnings.push(if multi {
            Msg::new("Refined draft: multipitch keep (≤4 voices) + ghost drop + onset snap + quantize.")
        } else {
            Msg::new("Refined draft: melody extract + ghost drop + onset snap + register keep.")
        });
    }
    if swing != SwingFeel::None {
        warnings.push(Msg::with(
            "Applied {swing} 8th-note swing feel on the beat grid.",
            &[("swing", swing.as_str().to_string())],
        ));
    }
    match voice_mode {
        VoiceMode::Mono => warnings.push(Msg::new("Lock lead (mono): forced single melody line.")),
        VoiceMode::Multi => {
            warnings.push(Msg::new("Multipitch mode: keeping playable chord voices when detected."))
        }
        VoiceMode::Auto => {}
    }
    let art_count = notes.iter().filter(|n| n.articulation.is_some_and(|a| a != Articulation::None)).count();
    if art_count > 0 {
        warnings.push(Msg::with(
            "Marked {count} bend/slide/hammer hints (assist — edit if wrong).",
            &[("count", art_count.to_string())],
        ));
    }
    if base.tempo_bpm.is_none() {
        tempo_refine(&mut notes, &mut tempo_bpm, detected_tempo, swing, &mut warnings);
    }
    cap_notes(&mut notes, base.note_cap, &mut warnings);
    progress(90.0, Msg::new("Writing MIDI…"));
    progress(100.0, Msg::new("Audio → MIDI done"));
    AudioToMidiResult {
        notes,
        tempo_bpm,
        detected_tempo_bpm: detected_tempo,
        duration_sec: full_duration,
        sample_rate,
        warnings,
        analyzed_sec,
        trim_sec: analyzed_sec,
    }
}

/// Decoded channels → notes (`convertArrayBufferToMidi` after the interface decoded the file;
/// it reports "Decoding audio…" itself). Uses mid + side as the TypeScript does.
pub fn convert_decoded(
    channels: &[&[f32]],
    sample_rate: f64,
    opts: &ConvertOpts,
    progress: &mut dyn FnMut(f64, Msg),
) -> AudioToMidiResult {
    let (mid, side) = audio_buffer_to_mid_side(channels);
    let opts = ConvertOpts {
        base: PcmToMidiOpts { side_pcm: side.as_deref(), note_cap: None, ..opts.base },
        ..*opts
    };
    convert_pcm(&mid, sample_rate, &opts, progress)
}

/// Options of [`convert_stem_drafts`].
#[derive(Debug, Clone, Default)]
pub struct StemDraftOpts {
    pub tempo_bpm: Option<f64>,
    pub a4: Option<f64>,
    pub skip_melody_band: bool,
    pub max_sec: Option<f64>,
    pub voice_mode: VoiceMode,
    pub swing: SwingFeel,
    /// Soften drum spikes (`None` = on).
    pub drum_gate: Option<bool>,
    /// Stems to draft (default lead / harmonic / mix, + side when present).
    pub stems: Option<Vec<StemKind>>,
}

/// One stem's draft. Its MIDI file is `build_simple_midi(simple_midi_notes(&notes))` at
/// `tempo_bpm`, 480 TPQ, 4/4.
#[derive(Debug, Clone, PartialEq)]
pub struct StemDraft {
    pub stem: StemKind,
    pub notes: Vec<DetectedNote>,
    pub tempo_bpm: f64,
    pub score: f64,
}

/// Per-stem drafts for merge/compare, best score first (`convertStemDrafts`).
pub fn convert_stem_drafts(channels: &[&[f32]], sample_rate: f64, opts: &StemDraftOpts) -> Vec<StemDraft> {
    let (mid, side) = audio_buffer_to_mid_side(channels);
    let (work, _) = trim_samples(&mid, sample_rate, opts.max_sec);
    let side_trimmed = side
        .as_deref()
        .filter(|s| s.len() == mid.len())
        .map(|s| trim_samples(s, sample_rate, opts.max_sec).0);
    let a4 = valid_a4(opts.a4);
    let default_list: &[StemKind] = if side_trimmed.is_some() {
        &[StemKind::Lead, StemKind::Harmonic, StemKind::Mix, StemKind::Side]
    } else {
        &[StemKind::Lead, StemKind::Harmonic, StemKind::Mix]
    };
    let list = opts.stems.as_deref().unwrap_or(default_list);
    let mut out = Vec::new();
    for &stem in list {
        let pcm = select_stem(work, sample_rate, stem, side_trimmed, Some(a4));
        let gated = if opts.drum_gate == Some(false) {
            pcm
        } else {
            Cow::Owned(gate_drum_transients(&pcm, sample_rate, 0.45, 50.0))
        };
        let prepared = if opts.skip_melody_band {
            gated
        } else {
            Cow::Owned(emphasize_melody_band(&gated, sample_rate, MelodyBandOpts::default()))
        };
        let result = pcm_to_midi(
            &prepared,
            sample_rate,
            &PcmToMidiOpts {
                tempo_bpm: opts.tempo_bpm,
                a4: Some(a4),
                skip_melody_band: true,
                skip_hpss: true,
                stem: Some(StemKind::Mix),
                ..Default::default()
            },
            &mut |_, _| {},
        );
        let notes = refine_detected_notes(
            &result.notes,
            RefineOpts {
                voice_mode: Some(opts.voice_mode),
                samples: Some(&prepared),
                sample_rate,
                tempo_bpm: result.tempo_bpm,
                quantize: true,
                swing: opts.swing,
                ..Default::default()
            },
        );
        let score = score_note_draft(&notes);
        out.push(StemDraft { stem, notes, tempo_bpm: result.tempo_bpm, score });
    }
    out.sort_by(|a, b| js::cmp(b.score, a.score));
    out
}

/// Detected notes as parsed MIDI notes for fretting pipelines.
pub fn detected_to_midi_notes(notes: &[DetectedNote]) -> Vec<MidiNote> {
    notes
        .iter()
        .map(|n| MidiNote {
            pitch: n.pitch,
            start_tick: n.start,
            duration_ticks: n.duration,
            velocity: n.velocity,
            channel: 0,
            track: 0,
        })
        .collect()
}

/// A tone for [`synthesize_tone_pcm`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub hz: f64,
    pub start_sec: f64,
    pub duration_sec: f64,
}

/// Synthetic mono tones (tests and demos).
pub fn synthesize_tone_pcm(tones: &[Tone], sample_rate: f64, total_sec: Option<f64>) -> Vec<f32> {
    let end = total_sec
        .unwrap_or_else(|| tones.iter().fold(0.5, |m, t| js::max(m, t.start_sec + t.duration_sec)) + 0.05);
    let n = sample_count((end * sample_rate).floor()).unwrap_or(0);
    let mut out = vec![0f32; n];
    for t in tones {
        let i0 = (t.start_sec * sample_rate).floor();
        let i1 = js::min(n as f64, ((t.start_sec + t.duration_sec) * sample_rate).floor());
        if !(i0.is_finite() && i1.is_finite()) || i0 < 0.0 {
            continue;
        }
        let mut i = i0;
        while i < i1 {
            let tt = (i - i0) / sample_rate;
            let env = js::min(1.0, tt * 30.0) * js::min(1.0, (t.duration_sec - tt) * 20.0);
            let k = i as usize;
            out[k] = (f(out[k]) + 0.35 * env * (2.0 * std::f64::consts::PI * t.hz * (i / sample_rate)).sin())
                as f32;
            i += 1.0;
        }
    }
    out
}
