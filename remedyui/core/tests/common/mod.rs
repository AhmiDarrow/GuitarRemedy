//! Shared by the audio parity tests: fixture loading, the test-signal recipes of
//! `remedyui/tools/gen-shared.ts`, and tolerant comparisons.
#![allow(dead_code)]

use std::io::Read;

use guitar_core::audio_to_midi::{DetectedNote, PitchFrame, js};
use serde_json::Value;

pub fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let gz = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut text = String::new();
    flate2::read::GzDecoder::new(&gz[..]).read_to_string(&mut text).expect("gunzip");
    serde_json::from_str(&text).expect("fixture JSON")
}

/// A number from the fixture (non-finite values are written as strings).
pub fn num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => match s.as_str() {
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            _ => f64::NAN,
        },
        _ => f64::NAN,
    }
}

pub fn opt_num(v: &Value) -> Option<f64> {
    if v.is_null() { None } else { Some(num(v)) }
}

pub fn nums(v: &Value) -> Vec<f64> {
    v.as_array().map(|a| a.iter().map(num).collect()).unwrap_or_default()
}

pub fn ints(v: &Value) -> Vec<i32> {
    nums(v).into_iter().map(|x| x as i32).collect()
}

pub fn same(a: f64, b: f64, tol: f64) -> bool {
    if a.is_nan() || b.is_nan() {
        return a.is_nan() && b.is_nan();
    }
    if a == b {
        return true;
    }
    (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()))
}

#[track_caller]
pub fn close(got: f64, want: f64, tol: f64, ctx: &str) {
    assert!(same(got, want, tol), "{ctx}: got {got}, want {want}");
}

/// The 32-bit LCG of gen-shared.ts.
pub struct Lcg(u32);

impl Lcg {
    pub fn new(seed: u32) -> Self {
        Lcg(seed)
    }
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        self.0 as f64 / 4294967296.0
    }
}

/// `render(recipe)` of gen-shared.ts.
pub fn render(r: &Value) -> Vec<f32> {
    let sr = num(&r["sr"]);
    let n = match r.get("n") {
        Some(v) if !v.is_null() => num(v) as usize,
        _ => (num(&r["seconds"]) * sr).floor() as usize,
    };
    let notes: Vec<(f64, f64, f64, f64, Vec<f64>)> = r["notes"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| (num(&t["hz"]), num(&t["start"]), num(&t["dur"]), num(&t["amp"]), nums(&t["harm"])))
                .collect()
        })
        .unwrap_or_default();
    let clicks = r
        .get("clicks")
        .filter(|c| c.is_object())
        .map(|c| (num(&c["every"]) as usize, num(&c["len"]), num(&c["amp"])));
    let mut noise =
        r.get("noise").filter(|c| c.is_object()).map(|c| (num(&c["amp"]), Lcg::new(num(&c["seed"]) as u32)));
    let pi = std::f64::consts::PI;
    (0..n)
        .map(|i| {
            let mut v = 0.0;
            for (hz, start, dur, amp, harm) in &notes {
                let t = i as f64 / sr - start;
                if t < 0.0 || t >= *dur {
                    continue;
                }
                let env = js::min(1.0, t * 60.0) * (-t * 2.0).exp() * js::min(1.0, (dur - t) * 30.0);
                for (h, hm) in harm.iter().enumerate() {
                    v += amp * env * hm * (2.0 * pi * hz * (h + 1) as f64 * t).sin();
                }
            }
            if let Some((every, len, amp)) = clicks {
                let k = (i % every) as f64;
                if k < len {
                    v += amp * (1.0 - k / len);
                }
            }
            if let Some((amp, rng)) = noise.as_mut() {
                v += *amp * (rng.next() * 2.0 - 1.0);
            }
            v as f32
        })
        .collect()
}

/// Compare a sample buffer with a `stats()` summary of gen-shared.ts.
#[track_caller]
pub fn check_stats(got: &[f32], want: &Value, tol: f64, ctx: &str) {
    assert_eq!(got.len() as f64, num(&want["len"]), "{ctx}: length");
    let (mut sum, mut sum_sq, mut abs_max) = (0.0, 0.0, 0.0f64);
    for &x in got {
        let x = x as f64;
        sum += x;
        sum_sq += x * x;
        abs_max = abs_max.max(x.abs());
    }
    close(sum_sq, num(&want["sumSq"]), tol, &format!("{ctx}: sum of squares"));
    close(abs_max, num(&want["absMax"]), tol, &format!("{ctx}: peak"));
    let scale = num(&want["sumSq"]).sqrt().max(1.0);
    assert!(
        (sum - num(&want["sum"])).abs() <= tol * scale * 10.0,
        "{ctx}: sum {sum} vs {}",
        num(&want["sum"])
    );
    let picks = nums(&want["picks"]);
    for (k, &p) in picks.iter().enumerate() {
        let i = k * (got.len() - 1) / 63;
        close(got[i] as f64, p, tol, &format!("{ctx}: sample {i}"));
    }
}

pub fn notes(v: &Value) -> Vec<DetectedNote> {
    serde_json::from_value(v.clone()).expect("notes")
}

pub fn frames(v: &Value) -> Vec<PitchFrame> {
    serde_json::from_value(v.clone()).expect("frames")
}

#[track_caller]
pub fn check_notes(got: &[DetectedNote], want: &Value, tol: f64, ctx: &str) {
    let want = notes(want);
    assert_eq!(got.len(), want.len(), "{ctx}: note count\n got {got:?}\nwant {want:?}");
    for (k, (g, w)) in got.iter().zip(&want).enumerate() {
        let c = format!("{ctx}: note {k}\n got {g:?}\nwant {w:?}");
        assert_eq!(
            (g.pitch, g.start, g.duration, g.velocity),
            (w.pitch, w.start, w.duration, w.velocity),
            "{c}"
        );
        assert_eq!((g.articulation, g.bend_target), (w.articulation, w.bend_target), "{c}");
        assert!(same(g.time_sec, w.time_sec, tol) && same(g.duration_sec, w.duration_sec, tol), "{c}");
        match (g.confidence, w.confidence) {
            (Some(a), Some(b)) => assert!(same(a, b, tol), "{c}"),
            (a, b) => assert_eq!(a.is_some(), b.is_some(), "{c}"),
        }
    }
}

#[track_caller]
pub fn check_frames(got: &[PitchFrame], want: &Value, tol: f64, ctx: &str) {
    let want = frames(want);
    assert_eq!(got.len(), want.len(), "{ctx}: frame count");
    for (k, (g, w)) in got.iter().zip(&want).enumerate() {
        let c = format!("{ctx}: frame {k}\n got {g:?}\nwant {w:?}");
        assert_eq!(g.midi, w.midi, "{c}");
        assert!(
            same(g.time_sec, w.time_sec, tol)
                && same(g.hz, w.hz, tol)
                && same(g.confidence, w.confidence, tol),
            "{c}"
        );
    }
}
