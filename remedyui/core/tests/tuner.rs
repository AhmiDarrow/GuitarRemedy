//! Tuner parity with the shipped `src/lib/tuner.ts` (fixture from `tools/gen-tuner.ts`) and the
//! meaning of `tuner.test.ts`.
mod common;

use common::audio::*;
use guitar_core::audio_to_midi::{Pitch, midi_to_hz};
use guitar_core::tuner::*;
use serde_json::Value;

const TOL: f64 = 1e-9;

fn pitch(v: &Value) -> Pitch {
    Pitch { hz: num(&v["hz"]), confidence: num(&v["confidence"]) }
}

#[track_caller]
fn check_pitch(g: Pitch, w: &Value, ctx: &str) {
    close(g.hz, num(&w["hz"]), TOL, &format!("{ctx}: hz"));
    close(g.confidence, num(&w["confidence"]), TOL, &format!("{ctx}: confidence"));
}

#[track_caller]
fn check_reading(g: &TunerReading, w: &Value, ctx: &str) {
    let c = format!("{ctx}\n got {g:?}\nwant {w}");
    assert_eq!(g.midi as f64, num(&w["midi"]), "{c}");
    assert_eq!(g.note_name, w["noteName"].as_str().unwrap(), "{c}");
    assert_eq!(g.octave as f64, num(&w["octave"]), "{c}");
    assert_eq!(g.in_tune, w["inTune"].as_bool().unwrap(), "{c}");
    assert_eq!(g.string_index.map(|s| s as f64), opt_num(&w["stringIndex"]), "{c}");
    for (got, key) in [
        (g.hz, "hz"),
        (g.confidence, "confidence"),
        (g.cents, "cents"),
        (g.target_hz, "targetHz"),
        (g.lock, "lock"),
        (g.phase, "phase"),
        (g.clarity, "clarity"),
    ] {
        assert!(same(got, num(&w[key]), TOL), "{key}: {c}");
    }
    match (g.level, w.get("level")) {
        (Some(l), Some(v)) => assert!(same(l, num(v), TOL), "level: {c}"),
        (None, None) => {}
        _ => panic!("level presence: {c}"),
    }
}

fn tuning(v: &Value) -> Option<Vec<f64>> {
    v.as_array().map(|a| a.iter().map(num).collect())
}

fn analyze_opts<'a>(o: &Value, t: &'a Option<Vec<f64>>) -> AnalyzeOpts<'a> {
    AnalyzeOpts {
        rms_gate: o.get("rmsGate").map(num),
        focus_string: o.get("focusString").map(|v| num(v) as i32),
        guitar_temperament: o.get("guitarTemperament").and_then(Value::as_bool).unwrap_or(false),
        tuning: t.as_deref(),
    }
}

#[test]
fn frames_match_the_shipped_tuner() {
    let fx = fixture("tuner.json.gz");
    let variants = fx["fns"]["analyzeVariants"].as_array().unwrap();
    for case in fx["frames"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let f = render(&case["recipe"]);
        let sr = num(&case["recipe"]["sr"]);
        close(frame_rms(&f), num(&case["rms"]), TOL, &format!("{name} rms"));
        close(spectral_flux(&f), num(&case["flux"]), TOL, &format!("{name} flux"));
        let g = should_analyze_frame(&f, DEFAULT_RMS_GATE);
        assert_eq!(g.ok, case["gate"]["ok"].as_bool().unwrap(), "{name} gate");
        check_pitch(detect_pitch_yin(&f, sr, DetectOpts::default()), &case["yin"], &format!("{name} yin"));
        let band = DetectOpts { min_hz: 90.0, max_hz: 400.0, threshold: 0.11, rms_gate: 0.01 };
        check_pitch(detect_pitch_yin(&f, sr, band), &case["yinBand"], &format!("{name} yin band"));
        check_pitch(detect_pitch_mpm(&f, sr, DetectOpts::default()), &case["mpm"], &format!("{name} mpm"));
        check_pitch(detect_pitch_mpm(&f, sr, band), &case["mpmBand"], &format!("{name} mpm band"));
        let (ds, dsr) = downsample_frame(&f, sr, TUNER_ANALYSIS_SR);
        assert_eq!(dsr, num(&case["downsample"]["sampleRate"]), "{name} downsample rate");
        check_stats(&ds, &case["downsample"]["stats"], TOL, &format!("{name} downsample"));
        close(phase_vs_target(&f, sr, 440.0), num(&case["phase"]), 1e-7, &format!("{name} phase"));
        close(phase_vs_target(&f, sr, 82.41), num(&case["phaseLow"]), 1e-7, &format!("{name} phase low"));
        close(estimate_noise_floor_gate(&f), num(&case["noiseGate"]), TOL, &format!("{name} noise gate"));
        for (k, (v, want)) in variants.iter().zip(case["analyze"].as_array().unwrap()).enumerate() {
            let t = tuning(&v["opts"]["tuning"]);
            let r =
                analyze_tuner_frame(&f, sr, num(&v["a4"]), num(&v["cents"]), analyze_opts(&v["opts"], &t));
            check_reading(&r, want, &format!("{name} analyze variant {k}"));
        }
    }
}

#[test]
fn helpers_match_the_shipped_tuner() {
    let fx = fixture("tuner.json.gz");
    let f = &fx["fns"];
    for c in f["noteName"].as_array().unwrap() {
        let (n, o) = note_name_from_midi(num(&c["m"]) as i32);
        assert_eq!((n, o as f64), (c["r"]["name"].as_str().unwrap(), num(&c["r"]["octave"])), "{c}");
    }
    for c in f["cents"].as_array().unwrap() {
        let (m, cents, t) = cents_off_pitch(num(&c["hz"]), num(&c["a4"]));
        assert_eq!(m as f64, num(&c["r"]["midi"]), "{c}");
        close(cents, num(&c["r"]["cents"]), TOL, "cents");
        close(t, num(&c["r"]["targetHz"]), TOL, "target");
    }
    for c in f["opens"].as_array().unwrap() {
        let t = tuning(&c["t"]);
        assert_eq!(open_string_midis(t.as_deref()).to_vec(), ints(&c["midis"]), "{c}");
        let labels: Vec<String> =
            c["labels"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
        assert_eq!(open_string_labels(t.as_deref()), labels, "{c}");
    }
    for c in f["nearest"].as_array().unwrap() {
        let t = tuning(&c["t"]);
        let r = nearest_guitar_string(num(&c["m"]), num(&c["max"]), t.as_deref());
        assert_eq!(r.map(|s| s as f64), opt_num(&c["r"]), "{c}");
    }
    for c in f["bands"].as_array().unwrap() {
        let t = tuning(&c["t"]);
        let (lo, hi) = string_hz_band(num(&c["s"]) as usize, num(&c["a4"]), num(&c["semi"]), t.as_deref());
        close(lo, num(&c["r"]["minHz"]), TOL, "band lo");
        close(hi, num(&c["r"]["maxHz"]), TOL, "band hi");
    }
    for c in f["steel"].as_array().unwrap() {
        assert_eq!(steel_inharmonicity_cents(num(&c["m"])), num(&c["r"]), "{c}");
    }
    for c in f["readings"].as_array().unwrap() {
        let e = &c["extra"];
        let t = tuning(&e["tuning"]);
        let extra = ReadingExtra {
            level: e.get("level").map(num),
            lock: e.get("lock").map(num),
            phase: e.get("phase").map(num),
            clarity: e.get("clarity").map(num),
            guitar_temperament: e.get("guitarTemperament").and_then(Value::as_bool).unwrap_or(false),
            tuning: t.as_deref(),
        };
        let r = reading_from_hz(num(&c["hz"]), num(&c["c"]), num(&c["a4"]), num(&c["it"]), extra);
        check_reading(&r, &c["r"], "reading");
    }
    for c in f["median"].as_array().unwrap() {
        assert_eq!(median_filter(&nums(&c["v"])), num(&c["r"]), "{c}");
    }
    for c in f["smooth"].as_array().unwrap() {
        close(smooth_cents(num(&c["p"]), num(&c["n"]), num(&c["a"])), num(&c["r"]), TOL, "smooth");
    }
    for c in f["adaptive"].as_array().unwrap() {
        let r = smooth_cents_adaptive(num(&c["p"]), num(&c["n"]), c["l"].as_bool().unwrap());
        close(r, num(&c["r"]), TOL, "adaptive");
    }
    for c in f["history"].as_array().unwrap() {
        assert_eq!(push_history(&nums(&c["h"]), num(&c["v"]), num(&c["max"]) as usize), nums(&c["r"]), "{c}");
    }
    for c in f["parabolic"].as_array().unwrap() {
        close(parabolic_offset(num(&c["a"]), num(&c["b"]), num(&c["c"])), num(&c["r"]), TOL, "parabolic");
    }
    for c in f["fuse"].as_array().unwrap() {
        check_pitch(fuse_pitch_detectors(pitch(&c["y"]), pitch(&c["m"])), &c["r"], "fuse");
    }
    for c in f["mic"].as_array().unwrap() {
        let text =
            match format_mic_permission_error(c["name"].as_str().unwrap(), c["message"].as_str().unwrap()) {
                MicErrorText::Catalog(m) => m.english(),
                MicErrorText::Raw(s) => s,
            };
        assert_eq!(text, c["r"].as_str().unwrap(), "{c}");
    }
}

#[test]
fn live_tuner_matches_the_shipped_frame_handler() {
    let fx = fixture("tuner.json.gz");
    let live = &fx["live"];
    let mut tuner = LiveTuner::new(&LiveTunerOptions {
        a4: Some(num(&live["opts"]["a4"])),
        in_tune_cents: Some(num(&live["opts"]["inTuneCents"])),
        ..Default::default()
    });
    for (k, step) in live["steps"].as_array().unwrap().iter().enumerate() {
        if let Some(a) = step["action"].as_object() {
            if let Some(v) = a.get("setFocusString") {
                tuner.set_focus_string(opt_num(v).map(|x| x as i32));
            }
            if let Some(v) = a.get("setRmsGate") {
                tuner.set_rms_gate(num(v));
            }
        }
        let f = render(&step["recipe"]);
        assert_eq!(f.len(), tuner.wanted_fft_size(), "step {k}: window size");
        let r = tuner.handle_frame(&f, 48000.0);
        check_reading(&r, &step["reading"][0], &format!("live step {k}"));
        assert_eq!(tuner.wanted_fft_size() as f64, num(&step["fftAfter"]), "step {k}: next window");
    }
}

// --- tuner.test.ts ---

fn sine(hz: f64, sr: f64, seconds: f64, amp: f64) -> Vec<f32> {
    let n = (sr * seconds).floor() as usize;
    (0..n).map(|i| (amp * ((2.0 * std::f64::consts::PI * hz * i as f64) / sr).sin()) as f32).collect()
}

#[test]
fn names_cents_and_strings() {
    assert_eq!(note_name_from_midi(69), ("A", 4));
    assert_eq!(note_name_from_midi(40), ("E", 2));
    assert_eq!(cents_off_pitch(440.0, 440.0).0, 69);
    assert!(cents_off_pitch(440.0, 440.0).1.abs() < 0.5);
    assert!(cents_off_pitch(midi_to_hz(69.0, 440.0) * 2f64.powf(10.0 / 1200.0), 440.0).1 > 8.0);
    assert!(cents_off_pitch(midi_to_hz(69.0, 440.0) * 2f64.powf(-10.0 / 1200.0), 440.0).1 < -8.0);
    assert_eq!(nearest_guitar_string(40.0, 2.0, None), Some(0));
    assert_eq!(nearest_guitar_string(64.0, 2.0, None), Some(5));
    assert_eq!(nearest_guitar_string(72.0, 2.0, None), None);
    let drop = [38.0, 45.0, 50.0, 55.0, 59.0, 64.0];
    assert_eq!(open_string_midis(Some(&drop))[0], 38);
    assert_eq!(nearest_guitar_string(40.0, 2.0, Some(&drop)), Some(0));
    assert!(open_string_labels(Some(&drop))[0].starts_with('D'));
    let (lo, hi) = string_hz_band(0, 440.0, 4.0, None);
    assert!(lo < midi_to_hz(40.0, 440.0) && hi > midi_to_hz(40.0, 440.0) && hi < midi_to_hz(50.0, 440.0));
}

#[test]
fn readings_and_smoothing() {
    let r = reading_from_hz(440.0, 0.9, 440.0, DEFAULT_CENTS_IN_TUNE, ReadingExtra::default());
    assert_eq!((r.note_name, r.octave, r.in_tune, r.string_index), ("A", 4, true, None));
    let s = reading_from_hz(0.0, 0.1, 440.0, 5.0, ReadingExtra::default());
    assert_eq!((s.note_name, s.hz), ("—", 0.0));
    assert_eq!(smooth_cents(0.0, 10.0, 0.5), 5.0);
    assert!(smooth_cents_adaptive(0.0, 30.0, false).abs() > smooth_cents_adaptive(0.0, 2.0, false).abs());
    assert!(parabolic_offset(1.0, 2.0, 1.0).abs() < 0.01);
    assert_eq!(median_filter(&[100.0, 440.0, 441.0, 439.0, 9000.0]), 440.0);
    assert_eq!(median_filter(&[]), 0.0);
    let mut h = Vec::new();
    for i in 0..10 {
        h = push_history(&h, i as f64, 5);
    }
    assert_eq!(h, vec![5.0, 6.0, 7.0, 8.0, 9.0]);
    let almost = reading_from_hz(
        midi_to_hz(69.0, 440.0) * 2f64.powf(4.0 / 1200.0),
        0.9,
        440.0,
        5.0,
        ReadingExtra::default(),
    );
    let off = reading_from_hz(
        midi_to_hz(69.0, 440.0) * 2f64.powf(12.0 / 1200.0),
        0.9,
        440.0,
        5.0,
        ReadingExtra::default(),
    );
    assert!(almost.in_tune && !off.in_tune);
    let e4 = midi_to_hz(64.0, 440.0);
    let plain = reading_from_hz(e4, 0.9, 440.0, 5.0, ReadingExtra::default());
    let steel =
        reading_from_hz(e4, 0.9, 440.0, 5.0, ReadingExtra { guitar_temperament: true, ..Default::default() });
    assert!(steel.cents < plain.cents);
    assert!(steel_inharmonicity_cents(64.0) > steel_inharmonicity_cents(40.0));
}

#[test]
fn detectors_lock_clean_tones() {
    assert_eq!(frame_rms(&[0.0; 512]), 0.0);
    assert!(frame_rms(&sine(440.0, 44100.0, 0.05, 0.5)) > 0.1);
    let a4 = detect_pitch_yin(&sine(440.0, 44100.0, 0.2, 0.4), 44100.0, DetectOpts::default());
    assert!(a4.confidence > 0.5 && a4.hz > 437.0 && a4.hz < 443.0);
    let e2 = midi_to_hz(40.0, 440.0);
    let low = detect_pitch_yin(&sine(e2, 44100.0, 0.2, 0.45), 44100.0, DetectOpts::default());
    assert!(low.confidence > 0.4 && low.hz > e2 * 0.98 && low.hz < e2 * 1.02);
    let high =
        detect_pitch_yin(&sine(midi_to_hz(64.0, 440.0), 44100.0, 0.12, 0.4), 44100.0, DetectOpts::default());
    assert_eq!(cents_off_pitch(high.hz, 440.0).0, 64);
    assert_eq!(detect_pitch_yin(&sine(440.0, 44100.0, 0.1, 0.0005), 44100.0, DetectOpts::default()).hz, 0.0);
    let mpm = detect_pitch_mpm(&sine(440.0, 44100.0, 0.2, 0.4), 44100.0, DetectOpts::default());
    assert!(mpm.confidence > 0.4 && mpm.hz > 430.0 && mpm.hz < 450.0);
    let p = |hz, confidence| Pitch { hz, confidence };
    assert_eq!(fuse_pitch_detectors(p(440.0, 0.9), p(220.0, 0.4)).hz, 220.0);
    assert_eq!(fuse_pitch_detectors(p(220.0, 0.4), p(440.0, 0.9)).hz, 220.0);
    assert_eq!(fuse_pitch_detectors(p(440.0, 0.9), p(300.0, 0.4)).hz, 440.0);
    let f48 = sine(440.0, 48000.0, 0.05, 0.3);
    let (ds, sr) = downsample_frame(&f48, 48000.0, TUNER_ANALYSIS_SR);
    assert!(sr <= TUNER_ANALYSIS_SR * 1.05 && ds.len() < f48.len());
    let phase = phase_vs_target(&sine(440.0, 44100.0, 0.1, 0.4), 44100.0, 440.0);
    assert!(phase.is_finite() && phase.abs() <= 0.5);
    let quiet = estimate_noise_floor_gate(&[0.0; 8000]);
    let noisy = estimate_noise_floor_gate(&sine(120.0, 16000.0, 0.5, 0.02));
    assert!(quiet >= 0.002 && noisy >= quiet && noisy <= 0.04);
    assert!(!should_analyze_frame(&[0.0; 1024], DEFAULT_RMS_GATE).ok);
    assert!(should_analyze_frame(&sine(440.0, 44100.0, 0.08, 0.35), DEFAULT_RMS_GATE).ok);
}

#[test]
fn mic_errors_read_for_players() {
    let t = |n: &str, m: &str| match format_mic_permission_error(n, m) {
        MicErrorText::Catalog(m) => m.english(),
        MicErrorText::Raw(s) => s,
    };
    let denied = t("NotAllowedError", "Permission denied");
    assert!(
        denied.contains("Microphone blocked")
            && denied.contains("Listen again")
            && denied.contains("force-stop")
    );
    assert!(t("NotFoundError", "Requested device not found").contains("No microphone found"));
    assert!(t("NotReadableError", "Could not start audio source").contains("busy"));
    assert!(t("", "Permission denied by system").contains("Microphone permission needed"));
    assert!(t("", "").contains("Could not open the microphone"));
    assert!(is_constraint_failure("OverconstrainedError") && !is_constraint_failure("NotAllowedError"));
    assert!(tuner_audio_failed(Some("no audio device")).english().contains("tuner audio"));
    assert_eq!(tuner_audio_failed(None).key, "Could not start the tuner audio. Try again.");
}

#[test]
fn worklet_keeps_buffered_audio_when_asked_for_its_size() {
    let mut c = FrameCollector::default();
    let mut posted: Vec<usize> = Vec::new();
    let block = [0.1f32; 128];
    for _ in 0..32 {
        c.push(&block, |w| posted.push(w.len()));
    }
    c.set_fft_size(8192);
    for _ in 0..32 {
        c.push(&block, |w| posted.push(w.len()));
    }
    assert_eq!(posted, vec![8192]);
    c.set_fft_size(4096);
    for _ in 0..32 {
        c.push(&block, |w| posted.push(w.len()));
    }
    assert_eq!(posted, vec![8192, 4096]);
    c.set_fft_size(1000);
    assert_eq!(c.fft_size(), 4096);
}

#[test]
fn hostile_frames_do_not_panic() {
    let odd: Vec<f32> = (0..9000).map(|i| [f32::NAN, f32::INFINITY, -3.0, 0.0][i % 4]).collect();
    let mut live = LiveTuner::new(&LiveTunerOptions {
        tuning: Some(vec![f64::NAN; 6]),
        focus_string: Some(9),
        ..Default::default()
    });
    for sr in [0.0, -1.0, f64::NAN, f64::INFINITY, 1.0, 48000.0] {
        for f in [&[][..], &odd[..64], &odd[..]] {
            let _ = analyze_tuner_frame(
                f,
                sr,
                f64::NAN,
                5.0,
                AnalyzeOpts { focus_string: Some(-1), ..Default::default() },
            );
            let _ = live.handle_frame(f, sr);
            let _ =
                detect_pitch_yin(f, sr, DetectOpts { min_hz: 0.0, max_hz: f64::NAN, ..Default::default() });
            let _ = detect_pitch_mpm(f, sr, DetectOpts { min_hz: -5.0, max_hz: 0.0, ..Default::default() });
            let _ = estimate_noise_floor_gate(f);
        }
    }
    let mut c = FrameCollector::default();
    c.push(&[], |_| {});
    assert_eq!(push_history(&[], 1.0, 0), vec![1.0]);
}
