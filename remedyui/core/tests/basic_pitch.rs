//! Basic Pitch parity with the shipped TensorFlow.js model run (`@spotify/basic-pitch` through
//! `src/lib/basicPitchAssist.ts` and `pcmToMidiAsync`; fixture from `tools/gen-basic-pitch.ts`).
//! Run with `--release`: the model is slow unoptimized.
mod common;

use common::audio::*;
use guitar_core::Msg;
use guitar_core::audio_to_midi::*;
use guitar_core::basic_pitch::{self as bp, BasicPitchNote, PolyOpts};
use serde_json::Value;

fn b64(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let bytes: Vec<u8> = s.bytes().filter(|&c| c != b'=').map(val).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut acc = 0u32;
        for (k, &v) in chunk.iter().enumerate() {
            acc |= (v as u32) << (18 - 6 * k);
        }
        out.extend_from_slice(&acc.to_be_bytes()[1..chunk.len()]);
    }
    out
}

fn f32s(v: &Value) -> Vec<f32> {
    b64(v.as_str().unwrap()).as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}

fn max_diff(a: &[f32], b: &[f32]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).abs()).fold(0.0, f64::max)
}

#[test]
fn model_activations_match_tensorflow_js() {
    let fx = fixture("basic_pitch.json.gz");
    let model = bp::bundled().expect("bundled model loads");
    let audio = render(&fx["recipes"]["short"]);
    let mut percents = Vec::new();
    let act = model.evaluate(&audio, &mut |p| percents.push(p)).expect("model runs");
    let a = &fx["activations"];
    assert_eq!(act.n_frames as f64, num(&a["rows"]));
    assert_eq!(percents, nums(&a["percents"]));
    let (frames, onsets, contours) = (f32s(&a["frames"]), f32s(&a["onsets"]), f32s(&a["contours"]));
    let d =
        [max_diff(&act.frames, &frames), max_diff(&act.onsets, &onsets), max_diff(&act.contours, &contours)];
    let exact = act
        .frames
        .iter()
        .chain(&act.onsets)
        .chain(&act.contours)
        .zip(frames.iter().chain(&onsets).chain(&contours))
        .filter(|(x, y)| x == y)
        .count();
    eprintln!(
        "Basic Pitch vs TensorFlow.js over {} values: max |Δ| frames {:.3e}, onsets {:.3e}, contours {:.3e}; bit-identical {exact}",
        frames.len() + onsets.len() + contours.len(),
        d[0],
        d[1],
        d[2]
    );
    assert!(d.iter().all(|&x| x < 1e-5), "activations differ: {d:?}");
}

fn bp_note(v: &Value) -> BasicPitchNote {
    BasicPitchNote {
        start_time_seconds: num(&v["startTimeSeconds"]),
        duration_seconds: num(&v["durationSeconds"]),
        pitch_midi: num(&v["pitchMidi"]),
        amplitude: num(&v["amplitude"]),
    }
}

#[track_caller]
fn check_bp_notes(got: &[BasicPitchNote], want: &Value, ctx: &str) {
    let want: Vec<BasicPitchNote> = want.as_array().unwrap().iter().map(bp_note).collect();
    assert_eq!(got.len(), want.len(), "{ctx}: note count");
    for (k, (g, w)) in got.iter().zip(&want).enumerate() {
        let ok = same(g.start_time_seconds, w.start_time_seconds, 1e-12)
            && same(g.duration_seconds, w.duration_seconds, 1e-12)
            && g.pitch_midi == w.pitch_midi
            && same(g.amplitude, w.amplitude, 1e-6);
        assert!(ok, "{ctx}: note {k}\n got {g:?}\nwant {w:?}");
    }
}

#[test]
fn note_decoding_matches_basic_pitch() {
    let fx = fixture("basic_pitch.json.gz");
    let a = &fx["activations"];
    let frames: Vec<f64> = f32s(&a["frames"]).into_iter().map(f64::from).collect();
    let onsets: Vec<f64> = f32s(&a["onsets"]).into_iter().map(f64::from).collect();
    for c in fx["decode"].as_array().unwrap() {
        let g = &c["args"];
        let o = PolyOpts {
            onset_thresh: num(&g[0]),
            frame_thresh: num(&g[1]),
            min_note_len: num(&g[2]) as usize,
            infer_onsets: g[3].as_bool().unwrap(),
            max_freq: opt_num(&g[4]),
            min_freq: opt_num(&g[5]),
            melodia_trick: g[6].as_bool().unwrap(),
            energy_tolerance: 11,
        };
        let (mut f, mut on) = (frames.clone(), onsets.clone());
        let events = bp::output_to_notes_poly(&mut f, &mut on, o).unwrap();
        check_bp_notes(&bp::note_frames_to_time(&events), &c["r"], &format!("decode {g}"));
    }
}

#[test]
fn notes_from_basic_pitch_match() {
    let fx = fixture("basic_pitch.json.gz");
    let model = bp::bundled().unwrap();
    let song = render(&fx["recipes"]["song"]);
    let sr = num(&fx["recipes"]["song"]["sr"]);
    let raw = bp::run_basic_pitch_on_pcm(model, &song, sr, None, None, &mut |_| {}).unwrap();
    check_bp_notes(&raw, &fx["raw"], "song");
    for c in fx["fromBp"].as_array().unwrap() {
        let r = bp::notes_from_basic_pitch(model, &song, sr, num(&c["tempoBpm"]), num(&c["a4"]), &mut |_| {})
            .unwrap();
        check_notes(&r, &c["r"], 1e-9, &format!("notesFromBasicPitch {c}"));
    }
    let tiny = render(&fx["recipes"]["tiny"]);
    let err = bp::notes_from_basic_pitch(model, &tiny, 22050.0, 100.0, 440.0, &mut |_| {}).unwrap_err();
    assert_eq!(err, fx["tinyError"].as_str().unwrap());
}

#[test]
fn engine_race_conversions_match() {
    let fx = fixture("basic_pitch.json.gz");
    for p in fx["pipelines"].as_array().unwrap() {
        let name = p["name"].as_str().unwrap();
        let recipe = &fx["recipes"][name];
        let s = render(recipe);
        let o = &p["opts"];
        let g = |k: &str| o.get(k).map(num);
        let opts = ConvertOpts {
            base: PcmToMidiOpts {
                tempo_bpm: g("tempoBpm"),
                a4: g("a4"),
                skip_hpss: o.get("skipHpss").and_then(Value::as_bool).unwrap_or(false),
                max_sec: g("maxSec"),
                ..Default::default()
            },
            pitch_engine: match o.get("pitchEngine").and_then(Value::as_str) {
                Some("basic-pitch") => PitchEngine::BasicPitch,
                Some("autocorr") => PitchEngine::Autocorr,
                _ => PitchEngine::Auto,
            },
            voice_mode: match o.get("voiceMode").and_then(Value::as_str) {
                Some("mono") => VoiceMode::Mono,
                Some("multi") => VoiceMode::Multi,
                _ => VoiceMode::Auto,
            },
            swing: match o.get("swing").and_then(Value::as_str) {
                Some("light") => SwingFeel::Light,
                Some("medium") => SwingFeel::Medium,
                _ => SwingFeel::None,
            },
            drum_gate: o.get("drumGate").and_then(Value::as_bool),
        };
        let mut progress: Vec<(f64, String)> = Vec::new();
        let r = convert_pcm(&s, num(&recipe["sr"]), &opts, &mut |pct, m| progress.push((pct, m.english())));
        let ctx = format!("convert {name} {o}");
        let want: Vec<String> =
            p["warnings"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect();
        assert_eq!(r.warnings.iter().map(Msg::english).collect::<Vec<_>>(), want, "{ctx}");
        check_notes(&r.notes, &p["notes"], 1e-9, &ctx);
        assert_eq!(
            (r.tempo_bpm, r.detected_tempo_bpm),
            (num(&p["tempoBpm"]), num(&p["detectedTempoBpm"])),
            "{ctx}"
        );
        assert_eq!(
            (r.duration_sec, r.analyzed_sec),
            (num(&p["durationSec"]), num(&p["analyzedSec"])),
            "{ctx}"
        );
        let want: Vec<(f64, String)> = p["progress"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (num(&e[0]), e[1].as_str().unwrap().to_string()))
            .collect();
        assert_eq!(progress, want, "{ctx} progress");
    }
}

#[test]
fn broken_models_are_errors() {
    assert!(bp::BasicPitchModel::load("{}", &[]).is_err());
    assert!(bp::BasicPitchModel::load("not json", &[]).is_err());
    let json = include_str!("../../../public/models/basic-pitch/model.json");
    assert!(bp::BasicPitchModel::load(json, &[0; 16]).is_err(), "short weights");
    let model = bp::bundled().unwrap();
    let silent = model.evaluate(&[0.0; 30000], &mut |_| {}).unwrap();
    assert_eq!(silent.n_frames, (30000.0f64 * 86.0 / 22050.0).floor() as usize);
    let odd = model.evaluate(&[f32::NAN; 3000], &mut |_| {}).unwrap();
    let mut frames: Vec<f64> = odd.frames.iter().map(|&x| x as f64).collect();
    let mut onsets: Vec<f64> = odd.onsets.iter().map(|&x| x as f64).collect();
    let _ = bp::output_to_notes_poly(&mut frames, &mut onsets, PolyOpts::default());
}
