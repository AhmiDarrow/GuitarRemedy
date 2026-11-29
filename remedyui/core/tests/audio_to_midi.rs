//! Audio → MIDI parity with the shipped `src/lib/audioToMidi.ts` and the note helpers of
//! `basicPitchAssist.ts` (fixture from `tools/gen-audio-to-midi.ts`), and the meaning of
//! `audioToMidi.test.ts` / `basicPitchAssist.test.ts`.
mod common;

use common::audio::*;
use guitar_core::audio_to_midi::*;
use guitar_core::basic_pitch::{self as bp, BasicPitchNote};
use guitar_core::{Msg, js};
use serde_json::Value;

const TOL: f64 = 1e-9;

fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().expect("array")
}

fn swing(v: &Value) -> SwingFeel {
    match v.as_str() {
        Some("light") => SwingFeel::Light,
        Some("medium") => SwingFeel::Medium,
        _ => SwingFeel::None,
    }
}

fn stem(s: &str) -> StemKind {
    match s {
        "mix" => StemKind::Mix,
        "harmonic" => StemKind::Harmonic,
        "percussive" => StemKind::Percussive,
        "lead" => StemKind::Lead,
        "side" => StemKind::Side,
        _ => StemKind::Auto,
    }
}

fn voice(v: &Value) -> Option<VoiceMode> {
    v.as_str().map(|s| match s {
        "mono" => VoiceMode::Mono,
        "multi" => VoiceMode::Multi,
        _ => VoiceMode::Auto,
    })
}

fn f(v: &Value, key: &str) -> Option<f64> {
    v.get(key).map(num)
}

fn b(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(Value::as_bool)
}

#[test]
fn note_helpers_match() {
    let fx = fixture("audio_to_midi.json.gz");
    let n = &fx["notes"];
    for (si, set) in arr(&n["sets"]).iter().enumerate() {
        let input = notes(set);
        let c = |what: &str, k: usize| format!("set {si} {what} {k}");
        let q = [
            QuantizeOpts::default(),
            QuantizeOpts {
                tempo_bpm: 120.0,
                grid_divisions: 8.0,
                strength: 1.0,
                swing: SwingFeel::Medium,
                ..Default::default()
            },
            QuantizeOpts {
                tempo_bpm: 90.0,
                ticks_per_quarter: 960.0,
                grid_divisions: 16.0,
                strength: 0.5,
                swing: SwingFeel::Light,
            },
        ];
        for (k, o) in q.into_iter().enumerate() {
            check_notes(&quantize_detected_notes(&input, o), &n["quantize"][si][k], TOL, &c("quantize", k));
        }
        for (k, (tpq, same)) in [(480.0, true), (480.0, false), (960.0, true)].into_iter().enumerate() {
            check_notes(&merge_adjacent_notes(&input, tpq, same), &n["merge"][si][k], TOL, &c("merge", k));
        }
        for (k, (d, v)) in [(0.07, 42.0), (0.2, 60.0)].into_iter().enumerate() {
            check_notes(&drop_ghost_notes(&input, d, v), &n["ghost"][si][k], TOL, &c("ghost", k));
        }
        for (k, (d, lo, hi)) in [(100.0, 60.0, 180.0), (90.0, 70.0, 140.0)].into_iter().enumerate() {
            assert_eq!(
                estimate_tempo_from_notes(&input, d, lo, hi),
                num(&n["tempo"][si][k]),
                "{}",
                c("tempo", k)
            );
        }
        for (k, t) in [100.0, 60.0].into_iter().enumerate() {
            check_notes(
                &detect_articulations(&input, t),
                &n["articulations"][si][k],
                TOL,
                &c("articulations", k),
            );
        }
        for (k, t) in [120.0, 75.0, 0.0].into_iter().enumerate() {
            check_notes(
                &retempo_detected_notes(&input, t, DEFAULT_TPQ),
                &n["retempo"][si][k],
                TOL,
                &c("retempo", k),
            );
        }
        let refine = [
            RefineOpts { monophonic: Monophonic::Yes, ..Default::default() },
            RefineOpts { monophonic: Monophonic::No, ..Default::default() },
            RefineOpts::default(),
            RefineOpts {
                voice_mode: Some(VoiceMode::Multi),
                max_voices: 3,
                swing: SwingFeel::Light,
                tempo_bpm: 120.0,
                ..Default::default()
            },
            RefineOpts {
                quantize: false,
                detect_articulations: false,
                tempo_bpm: 80.0,
                ..Default::default()
            },
            RefineOpts {
                voice_mode: Some(VoiceMode::Mono),
                max_voices: 1,
                grid_divisions: 8.0,
                ..Default::default()
            },
        ];
        for (k, o) in refine.into_iter().enumerate() {
            check_notes(&refine_detected_notes(&input, o), &n["refine"][si][k], TOL, &c("refine", k));
        }
        for (k, (mv, cl, mc)) in
            [(4.0, 0.045, 0.22), (2.0, 0.08, 0.4), (9.0, 0.045, 0.22)].into_iter().enumerate()
        {
            check_notes(
                &bp::extract_playable_voices(&input, mv, cl, mc),
                &n["voices"][si][k],
                TOL,
                &c("voices", k),
            );
        }
        for (k, m) in [4, 2].into_iter().enumerate() {
            check_notes(&bp::thin_to_guitar_lead(&input, m), &n["thin"][si][k], TOL, &c("thin", k));
        }
        for (k, (j, g)) in [(7.0, 0.04), (4.0, 0.08)].into_iter().enumerate() {
            check_notes(&bp::extract_monophonic_melody(&input, j, g), &n["mono"][si][k], TOL, &c("mono", k));
        }
        close(bp::score_detected_melody(&input), num(&n["score"][si]), TOL, &c("score", 0));
        assert_eq!(
            bp::has_multipitch_content(&input, 0.05),
            n["multi"][si][0].as_bool().unwrap(),
            "{}",
            c("multi", 0)
        );
        assert_eq!(
            bp::has_multipitch_content(&input, 0.01),
            n["multi"][si][1].as_bool().unwrap(),
            "{}",
            c("multi", 1)
        );
        assert_eq!(
            bp::prefer_basic_pitch_notes(&input),
            n["prefer"][si].as_bool().unwrap(),
            "{}",
            c("prefer", 0)
        );
        let sets = arr(&n["sets"]);
        let other = notes(&sets[(si + 5) % sets.len()]);
        let race = race_pitch_engines(&[(Engine::Autocorr, input.clone()), (Engine::BasicPitch, other)]);
        let want = &n["race"][si];
        match race {
            None => assert!(want.is_null(), "{}", c("race", 0)),
            Some(w) => {
                let engine = if w.engine == Engine::BasicPitch { "basic-pitch" } else { "autocorr" };
                assert_eq!(engine, want["engine"].as_str().unwrap(), "{}", c("race", 0));
                close(w.score, num(&want["score"]), TOL, &c("race score", 0));
                check_notes(&w.notes, &want["notes"], TOL, &c("race notes", 0));
            }
        }
    }
}

fn bp_note(v: &Value) -> BasicPitchNote {
    BasicPitchNote {
        start_time_seconds: num(&v["startTimeSeconds"]),
        duration_seconds: num(&v["durationSeconds"]),
        pitch_midi: num(&v["pitchMidi"]),
        amplitude: num(&v["amplitude"]),
    }
}

#[test]
fn basic_pitch_mapping_grids_and_tempo_blend_match() {
    let fx = fixture("audio_to_midi.json.gz");
    let raw: Vec<BasicPitchNote> = arr(&fx["bp"]["notes"]).iter().map(bp_note).collect();
    for c in arr(&fx["bp"]["cases"]) {
        let r = bp::basic_pitch_notes_to_detected(&raw, num(&c["tempo"]), num(&c["tpq"]), num(&c["a4"]));
        check_notes(&r, &c["r"], TOL, &format!("bp notes {c}"));
    }
    for g in arr(&fx["grids"]) {
        let sig = g.get("sig").and_then(Value::as_array).map(|s| num(&s[0]));
        let r = build_beat_grid(num(&g["d"]), num(&g["t"]), sig, swing(&g["swing"]));
        assert_eq!(r.beats, nums(&g["r"]["beats"]), "beats {g}");
        assert_eq!(r.bar_beats, nums(&g["r"]["barBeats"]), "bars {g}");
        assert_eq!(r.tempo_bpm, num(&g["r"]["tempoBpm"]), "tempo {g}");
        assert_eq!(r.swing.as_str(), g["r"]["swing"].as_str().unwrap());
    }
    for c in arr(&fx["blends"]) {
        assert!(same(blend_tempo_estimates(num(&c["e"]), num(&c["n"]), 12.0), num(&c["r"]), 0.0), "{c}");
        assert!(same(blend_tempo_estimates(num(&c["e"]), num(&c["n"]), 6.0), num(&c["r6"]), 0.0), "{c}");
    }
}

#[test]
fn frame_helpers_match() {
    let fx = fixture("audio_to_midi.json.gz");
    let fr = &fx["frames"];
    for (k, set) in arr(&fr["sets"]).iter().enumerate() {
        let input = frames(set);
        check_frames(&repair_octave_frames(&input), &fr["repair"][k], TOL, &format!("repair {k}"));
        check_frames(
            &filter_low_confidence_frames(&input, 0.32, 2),
            &fr["filter"][k][0],
            TOL,
            &format!("filter {k}"),
        );
        check_frames(
            &filter_low_confidence_frames(&input, 0.5, 3),
            &fr["filter"][k][1],
            TOL,
            &format!("filter2 {k}"),
        );
        check_frames(&median_filter_midi_frames(&input), &fr["median"][k], TOL, &format!("median {k}"));
        check_notes(
            &frames_to_notes(&input, FramesToNotesOpts::default()),
            &fr["notes"][k][0],
            TOL,
            &format!("notes {k}"),
        );
        let o = FramesToNotesOpts {
            tempo_bpm: 120.0,
            quantize: false,
            min_duration_sec: 0.05,
            max_gap_sec: 0.2,
            ..Default::default()
        };
        check_notes(&frames_to_notes(&input, o), &fr["notes"][k][1], TOL, &format!("notes2 {k}"));
        close(score_pitch_frames(&input), num(&fr["score"][k]), TOL, &format!("score {k}"));
    }
}

fn hpss_check(got: &Hpss, want: &Value, ctx: &str) {
    check_stats(&got.harmonic, &want["h"], TOL, &format!("{ctx} harmonic"));
    check_stats(&got.percussive, &want["p"], TOL, &format!("{ctx} percussive"));
    check_stats(&got.lead, &want["l"], TOL, &format!("{ctx} lead"));
}

#[test]
fn signal_stages_match() {
    let fx = fixture("audio_to_midi.json.gz");
    let sets = arr(&fx["notes"]["sets"]);
    for case in arr(&fx["signals"]) {
        let name = case["name"].as_str().unwrap();
        let recipe = &fx["recipes"][name];
        let s = render(recipe);
        let sr = num(&recipe["sr"]);
        let win = (sr * 0.09).floor() as usize;
        for w in arr(&case["windows"]) {
            let i = ((num(&w["at"]) * sr).floor() as usize).min(s.len());
            let fr = &s[i..(i + win).min(s.len())];
            let p = detect_pitch_hz(fr, sr, 80.0, 1200.0);
            close(p.hz, num(&w["hz"]["hz"]), TOL, &format!("{name} detect {w}"));
            close(p.confidence, num(&w["hz"]["confidence"]), TOL, &format!("{name} detect conf"));
            let y = detect_pitch_yin_convert(fr, sr, YinConvertOpts::default());
            close(y.hz, num(&w["yin"]["hz"]), TOL, &format!("{name} yin"));
            close(y.confidence, num(&w["yin"]["confidence"]), TOL, &format!("{name} yin conf"));
            let y = detect_pitch_yin_convert(
                fr,
                sr,
                YinConvertOpts { min_hz: 100.0, max_hz: 900.0, threshold: 0.2, rms_gate: 0.02 },
            );
            close(y.hz, num(&w["yinOpts"]["hz"]), TOL, &format!("{name} yin opts"));
            close(y.confidence, num(&w["yinOpts"]["confidence"]), TOL, &format!("{name} yin opts conf"));
        }
        check_frames(
            &track_pitch_frames(&s, sr, TrackOpts::default()),
            &case["frames"],
            TOL,
            &format!("{name} frames"),
        );
        let o = TrackOpts { hop_sec: 0.03, window_sec: 0.06, min_confidence: 0.4, a4: Some(432.0) };
        check_frames(
            &track_pitch_frames(&s, sr, o),
            &case["framesOpts"],
            TOL,
            &format!("{name} frames opts"),
        );
        check_stats(&gate_drum_transients(&s, sr, 0.5, 50.0), &case["gate"], TOL, &format!("{name} gate"));
        check_stats(&gate_drum_transients(&s, sr, 2.0, 10.0), &case["gate2"], TOL, &format!("{name} gate2"));
        check_stats(&harmonic_emphasis(&s, sr, 45.0, 0.65), &case["harm"], TOL, &format!("{name} harm"));
        check_stats(&harmonic_emphasis(&s, sr, 10.0, 0.3), &case["harm2"], TOL, &format!("{name} harm2"));
        check_stats(
            &emphasize_melody_band(&s, sr, MelodyBandOpts::default()),
            &case["band"],
            TOL,
            &format!("{name} band"),
        );
        let o = MelodyBandOpts { lead_mode: false, hp_hz: 100.0, strength: 0.5 };
        check_stats(&emphasize_melody_band(&s, sr, o), &case["band2"], TOL, &format!("{name} band2"));
        hpss_check(&separate_hpss(&s, sr, HpssOpts::default()), &case["hpss"], &format!("{name} hpss"));
        let o = HpssOpts { hop: Some(300), win_frames: Some(8.0), lead_mix: Some(0.6) };
        hpss_check(&separate_hpss(&s, sr, o), &case["hpss2"], &format!("{name} hpss2"));
        let raw = detect_tempo_bpm(&s, sr, 100.0, 60.0, 180.0);
        assert_eq!(raw, num(&case["tempo"]), "{name} tempo");
        assert_eq!(detect_tempo_bpm(&s, sr, 90.0, 70.0, 150.0), num(&case["tempoOpts"]), "{name} tempo opts");
        for (k, bpm) in [raw, 118.0, 40.0, 250.0, f64::NAN, 61.0].into_iter().enumerate() {
            assert_eq!(snap_tempo_bpm(bpm, &s, sr, 60.0, 180.0), num(&case["snap"][k]), "{name} snap {k}");
        }
        assert_eq!(snap_tempo_bpm(raw, &s, sr, 50.0, 200.0), num(&case["snapOpts"]), "{name} snap opts");
        let best = pick_best_melody_stem(&s, sr, None, Some(440.0), None);
        assert_eq!(best.stem.as_str(), case["best"]["stem"].as_str().unwrap(), "{name} stem");
        close(best.score, num(&case["best"]["score"]), TOL, &format!("{name} stem score"));
        check_stats(&best.pcm, &case["best"]["pcm"], TOL, &format!("{name} stem pcm"));
        let (t, sec) = trim_samples(&s, sr, Some(1.5));
        assert_eq!(
            (t.len() as f64, sec),
            (num(&case["trimmed"]["len"]), num(&case["trimmed"]["sec"])),
            "{name} trim"
        );
        for (k, pair) in arr(&fx["bp"]["resample"]).iter().enumerate() {
            let r = bp::resample_mono(&s, num(&pair[0]), num(&pair[1]));
            check_stats(&r, &case["resample"][k], TOL, &format!("{name} resample {k}"));
        }
        for (j, set) in [9, 13].into_iter().enumerate() {
            let input = notes(&sets[set]);
            let opts = [
                OnsetSnapOpts::default(),
                OnsetSnapOpts { strength: 1.0, search_sec: 0.08, tempo_bpm: 100.0 },
            ];
            for (k, o) in opts.into_iter().enumerate() {
                let r = snap_notes_to_onsets(&input, &s, sr, o);
                check_notes(&r, &case["onsets"][j][k], TOL, &format!("{name} onsets {j} {k}"));
            }
        }
    }
}

fn pcm_opts<'a>(o: &Value, side: Option<&'a [f32]>) -> PcmToMidiOpts<'a> {
    PcmToMidiOpts {
        tempo_bpm: f(o, "tempoBpm"),
        a4: f(o, "a4"),
        skip_melody_band: b(o, "skipMelodyBand").unwrap_or(false),
        skip_hpss: b(o, "skipHpss").unwrap_or(false),
        stem: o.get("stem").and_then(Value::as_str).map(stem),
        note_cap: f(o, "noteCap").map(|x| x as usize),
        max_sec: f(o, "maxSec"),
        side_pcm: side,
    }
}

fn english(w: &[Msg]) -> Vec<String> {
    w.iter().map(Msg::english).collect()
}

fn strings(v: &Value) -> Vec<String> {
    arr(v).iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

#[test]
fn pcm_to_midi_matches() {
    let fx = fixture("audio_to_midi.json.gz");
    for p in arr(&fx["pipelines"]) {
        let name = p["name"].as_str().unwrap();
        let recipe = &fx["recipes"][name];
        let s = render(recipe);
        let side = p["side"].as_str().map(|n| render(&fx["recipes"][n]));
        let mut progress: Vec<(f64, String)> = Vec::new();
        let r = pcm_to_midi(&s, num(&recipe["sr"]), &pcm_opts(&p["opts"], side.as_deref()), &mut |pct, m| {
            progress.push((pct, m.english()))
        });
        let ctx = format!("pipeline {name} {}", p["opts"]);
        assert_eq!(english(&r.warnings), strings(&p["warnings"]), "{ctx}");
        check_notes(&r.notes, &p["notes"], TOL, &ctx);
        assert_eq!(r.tempo_bpm, num(&p["tempoBpm"]), "{ctx}");
        assert_eq!(r.detected_tempo_bpm, num(&p["detectedTempoBpm"]), "{ctx}");
        assert!(
            same(r.duration_sec, num(&p["durationSec"]), 0.0)
                && same(r.analyzed_sec, num(&p["analyzedSec"]), 0.0),
            "{ctx}"
        );
        assert_eq!(r.sample_rate, num(&p["sampleRate"]), "{ctx}");
        let want: Vec<(f64, String)> =
            arr(&p["progress"]).iter().map(|e| (num(&e[0]), e[1].as_str().unwrap().to_string())).collect();
        assert_eq!(progress, want, "{ctx} progress");
        assert_eq!(r.midi_notes().len(), r.notes.len());
    }
}

#[test]
fn stem_drafts_match() {
    let fx = fixture("audio_to_midi.json.gz");
    for d in arr(&fx["drafts"]) {
        let chs: Vec<Vec<f32>> =
            arr(&d["channels"]).iter().map(|n| render(&fx["recipes"][n.as_str().unwrap()])).collect();
        let refs: Vec<&[f32]> = chs.iter().map(Vec::as_slice).collect();
        let sr = num(&fx["recipes"][d["channels"][0].as_str().unwrap()]["sr"]);
        let o = &d["opts"];
        let opts = StemDraftOpts {
            tempo_bpm: f(o, "tempoBpm"),
            a4: f(o, "a4"),
            skip_melody_band: b(o, "skipMelodyBand").unwrap_or(false),
            max_sec: f(o, "maxSec"),
            voice_mode: voice(&o["voiceMode"]).unwrap_or_default(),
            swing: swing(&o["swing"]),
            drum_gate: b(o, "drumGate"),
            stems: o.get("stems").map(|s| arr(s).iter().map(|x| stem(x.as_str().unwrap())).collect()),
        };
        let r = convert_stem_drafts(&refs, sr, &opts);
        let want = arr(&d["r"]);
        assert_eq!(r.len(), want.len(), "drafts {o}");
        for (g, w) in r.iter().zip(want) {
            assert_eq!(g.stem.as_str(), w["stem"].as_str().unwrap(), "drafts {o}");
            close(g.score, num(&w["score"]), TOL, &format!("draft score {o}"));
            check_notes(&g.notes, &w["notes"], TOL, &format!("draft {} {o}", g.stem.as_str()));
        }
    }
}

#[test]
fn small_helpers_match() {
    let fx = fixture("audio_to_midi.json.gz");
    let m = &fx["misc"];
    for c in arr(&m["mono"]) {
        let chs: Vec<Vec<f32>> =
            arr(&c["chs"]).iter().map(|ch| nums(ch).into_iter().map(|x| x as f32).collect()).collect();
        let refs: Vec<&[f32]> = chs.iter().map(Vec::as_slice).collect();
        let mode = match c["mode"].as_str().unwrap() {
            "average" => MonoMode::Average,
            "side" => MonoMode::Side,
            _ => MonoMode::Mid,
        };
        let got: Vec<f64> = audio_buffer_to_mono(&refs, mode).into_iter().map(|x| x as f64).collect();
        assert_eq!(got, nums(&c["r"]), "{c}");
    }
    for c in arr(&m["midSide"]) {
        let chs: Vec<Vec<f32>> =
            arr(&c["chs"]).iter().map(|n| render(&fx["recipes"][n.as_str().unwrap()])).collect();
        let refs: Vec<&[f32]> = chs.iter().map(Vec::as_slice).collect();
        let (mid, side) = audio_buffer_to_mid_side(&refs);
        check_stats(&mid, &c["mid"], TOL, "mid");
        match side {
            Some(s) => check_stats(&s, &c["side"], TOL, "side"),
            None => assert!(c["side"].is_null(), "side presence"),
        }
    }
    for c in arr(&m["synth"]) {
        let tones: Vec<Tone> = arr(&c["tones"])
            .iter()
            .map(|t| Tone {
                hz: num(&t["hz"]),
                start_sec: num(&t["startSec"]),
                duration_sec: num(&t["durationSec"]),
            })
            .collect();
        check_stats(&synthesize_tone_pcm(&tones, num(&c["sr"]), f(c, "total")), &c["r"], TOL, "synth");
    }
    for c in arr(&m["hzToMidi"]) {
        assert_eq!(hz_to_midi(num(&c["hz"]), num(&c["a4"])) as f64, num(&c["r"]), "{c}");
    }
    for c in arr(&m["midiToHz"]) {
        close(midi_to_hz(num(&c["m"]), num(&c["a4"])), num(&c["r"]), 1e-12, "midiToHz");
    }
    for c in arr(&m["register"]) {
        assert_eq!(guitar_register_score(num(&c["m"])), num(&c["r"]), "{c}");
    }
    let mn = detected_to_midi_notes(&notes(&fx["notes"]["sets"][8]));
    for (g, w) in mn.iter().zip(arr(&m["detected"])) {
        assert_eq!(
            (
                g.pitch as f64,
                g.start_tick as f64,
                g.duration_ticks as f64,
                g.velocity as f64,
                g.channel as f64,
                g.track as f64
            ),
            (
                num(&w["pitch"]),
                num(&w["startTick"]),
                num(&w["durationTicks"]),
                num(&w["velocity"]),
                num(&w["channel"]),
                num(&w["track"])
            ),
        );
    }
}

// --- audioToMidi.test.ts / basicPitchAssist.test.ts ---

fn n(
    pitch: i32,
    start: i64,
    duration: i64,
    velocity: i32,
    time_sec: f64,
    duration_sec: f64,
    conf: f64,
) -> DetectedNote {
    DetectedNote {
        pitch,
        start,
        duration,
        velocity,
        time_sec,
        duration_sec,
        confidence: Some(conf),
        articulation: None,
        bend_target: None,
    }
}

fn tone(hz: f64, start_sec: f64, duration_sec: f64) -> Tone {
    Tone { hz, start_sec, duration_sec }
}

#[test]
fn conversions_and_detection() {
    assert_eq!(hz_to_midi(440.0, 440.0), 69);
    assert_eq!(midi_to_hz(69.0, 440.0).round(), 440.0);
    assert_eq!(hz_to_midi(0.0, 440.0), -1);
    assert_eq!(hz_to_midi(432.0, 432.0), 69);
    assert!(hz_to_midi(440.0, 432.0) >= 69);
    let sr = 22050.0;
    let frame: Vec<f32> = (0..2205)
        .map(|i| (0.4 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / sr).sin()) as f32)
        .collect();
    let p = detect_pitch_hz(&frame, sr, 80.0, 1200.0);
    assert!(p.confidence > 0.4 && (p.hz - 440.0).abs() < 8.0 && hz_to_midi(p.hz, 440.0) == 69);
    assert_eq!(detect_pitch_hz(&[0.0; 2048], sr, 80.0, 1200.0), Pitch::NONE);
    let pcm = synthesize_tone_pcm(&[tone(440.0, 0.0, 0.4)], sr, Some(0.45));
    let y = detect_pitch_yin_convert(&pcm[1102..1102 + 1984], sr, YinConvertOpts::default());
    assert!(y.confidence > 0.35 && y.hz > 420.0 && y.hz < 460.0);
}

#[test]
fn mixdown_and_register() {
    let (l, r) = (vec![0.4f32; 512], vec![-0.2f32; 512]);
    let (mid, side) = audio_buffer_to_mid_side(&[&l, &r]);
    assert_eq!(mid.len(), 512);
    assert_eq!(side.map(|s| s.len()), Some(512));
    assert!(audio_buffer_to_mid_side(&[&l]).1.is_none());
    let (one, zero) = ([1f32; 3], [0f32; 3]);
    assert!((audio_buffer_to_mono(&[&one, &zero], MonoMode::Mid)[0] - 0.5).abs() < 1e-6);
    assert!((audio_buffer_to_mono(&[&one, &zero], MonoMode::Average)[0] - 0.5).abs() < 1e-6);
    assert!((audio_buffer_to_mono(&[&one, &zero], MonoMode::Side)[0] - 0.5).abs() < 1e-6);
    assert!(guitar_register_score(64.0) > guitar_register_score(40.0));
    assert!(guitar_register_score(69.0) > guitar_register_score(88.0));
    assert_eq!(guitar_register_score(60.0), 1.0);
}

#[test]
fn frames_notes_and_tempo() {
    let fr = |t: f64, midi: i32, c: f64| PitchFrame {
        time_sec: t,
        hz: midi_to_hz(midi as f64, 440.0),
        midi,
        confidence: c,
    };
    assert_eq!(
        median_filter_midi_frames(&[fr(0.0, 69, 0.8), fr(0.05, 81, 0.5), fr(0.1, 69, 0.8)])[1].midi,
        69
    );
    let fixed =
        repair_octave_frames(&[fr(0.0, 69, 0.7), fr(0.05, 81, 0.4), fr(0.1, 69, 0.65), fr(0.2, 55, 0.2)]);
    assert!((fixed[1].midi - 69).abs() <= 1);
    assert!(
        filter_low_confidence_frames(&fixed, 0.32, 2).iter().all(|f| f.confidence >= 0.32 || f.midi == 69)
    );
    let melody = synthesize_tone_pcm(
        &[
            tone(midi_to_hz(60.0, 440.0), 0.05, 0.35),
            tone(midi_to_hz(64.0, 440.0), 0.45, 0.35),
            tone(midi_to_hz(67.0, 440.0), 0.85, 0.4),
        ],
        22050.0,
        Some(1.4),
    );
    let frames =
        track_pitch_frames(&melody, 22050.0, TrackOpts { min_confidence: 0.25, ..Default::default() });
    assert!(frames.len() > 5);
    let notes = frames_to_notes(
        &frames,
        FramesToNotesOpts { tempo_bpm: 100.0, min_duration_sec: 0.06, ..Default::default() },
    );
    assert!(notes.len() >= 2 && (notes[0].pitch - 60).abs() <= 1);
    let sr = 8000.0;
    let clicks: Vec<f32> = (0..16000).map(|i| if i % 4000 < 20 { 0.9 } else { 0.02 }).collect();
    assert!((60.0..=180.0).contains(&snap_tempo_bpm(118.0, &clicks, sr, 60.0, 180.0)));
    assert!(snap_tempo_bpm(40.0, &clicks, sr, 60.0, 180.0) >= 60.0);
    let q = quantize_detected_notes(
        &[DetectedNote { confidence: None, ..n(60, 100, 200, 80, 0.1, 0.2, 0.0) }],
        QuantizeOpts { tempo_bpm: 120.0, strength: 1.0, ..Default::default() },
    );
    assert_eq!(q[0].start % 120, 0);
    let line: Vec<DetectedNote> =
        (0..8).map(|i| n(60 + i % 4, i as i64 * 480, 400, 90, i as f64 * 0.5, 0.4, 0.8)).collect();
    let from_notes = estimate_tempo_from_notes(&line, 100.0, 60.0, 180.0);
    assert!((100.0..=140.0).contains(&from_notes));
    assert!((100.0..=140.0).contains(&blend_tempo_estimates(118.0, from_notes, 12.0)));
    let re = retempo_detected_notes(&line, 100.0, DEFAULT_TPQ);
    assert_ne!(re[1].start, line[1].start);
    assert_eq!(re[0].time_sec, line[0].time_sec);
    let g = build_beat_grid(4.0, 120.0, Some(4.0), SwingFeel::None);
    assert!(g.beats.len() > 4 && g.bar_beats[0] == 0.0 && g.tempo_bpm == 120.0);
}

#[test]
fn pipelines_and_stems() {
    let sr = 22050.0;
    let pcm = synthesize_tone_pcm(&[tone(440.0, 0.05, 0.4), tone(554.37, 0.55, 0.4)], sr, Some(1.2));
    let r = pcm_to_midi(
        &pcm,
        sr,
        &PcmToMidiOpts { tempo_bpm: Some(100.0), ..Default::default() },
        &mut |_, _| {},
    );
    assert!(!r.notes.is_empty() && r.tempo_bpm == 100.0 && r.duration_sec > 0.5);
    assert!(r.warnings.iter().any(|w| w.key.contains("lead-biased")));
    let two = synthesize_tone_pcm(&[tone(440.0, 0.0, 0.35), tone(494.0, 0.4, 0.35)], sr, Some(1.0));
    let base = PcmToMidiOpts {
        tempo_bpm: Some(100.0),
        skip_hpss: true,
        skip_melody_band: true,
        ..Default::default()
    };
    let classic = pcm_to_midi(&two, sr, &base, &mut |_, _| {});
    let via = convert_pcm(
        &two,
        sr,
        &ConvertOpts { base, pitch_engine: PitchEngine::Autocorr, ..Default::default() },
        &mut |_, _| {},
    );
    assert!(!via.notes.is_empty() && via.tempo_bpm == classic.tempo_bpm);

    let sr = 16000.0;
    let mixed: Vec<f32> = (0..32000)
        .map(|i| {
            let t = i as f64 / sr;
            (0.35 * (2.0 * std::f64::consts::PI * 440.0 * t).sin() + if i % 4000 < 40 { 0.8 } else { 0.0 })
                as f32
        })
        .collect();
    let sep = separate_hpss(&mixed, sr, HpssOpts::default());
    assert!(sep.harmonic.len() == 32000 && sep.percussive.len() == 32000 && sep.lead.len() == 32000);
    assert!(
        sep.harmonic.iter().map(|x| x * x).sum::<f32>() > 0.0
            && sep.percussive.iter().map(|x| x * x).sum::<f32>() > 0.0
    );
    assert_eq!(select_stem(&mixed, sr, StemKind::Lead, None, None).len(), 32000);
    let lead = pcm_to_midi(
        &mixed,
        sr,
        &PcmToMidiOpts {
            tempo_bpm: Some(120.0),
            max_sec: Some(1.5),
            stem: Some(StemKind::Lead),
            ..Default::default()
        },
        &mut |_, _| {},
    );
    assert!(lead.warnings.iter().any(|w| w.key.contains("HPSS")));
    let best = pick_best_melody_stem(&mixed, sr, None, None, None);
    assert!(
        matches!(best.stem, StemKind::Lead | StemKind::Harmonic | StemKind::Mix) && best.score.is_finite()
    );
    let auto = pcm_to_midi(
        &mixed,
        sr,
        &PcmToMidiOpts { tempo_bpm: Some(120.0), max_sec: Some(1.5), ..Default::default() },
        &mut |_, _| {},
    );
    assert!(auto.warnings.iter().any(|w| w.key.contains("auto-stem")));
    let harm = harmonic_emphasis(&mixed, sr, 45.0, 0.7);
    assert_eq!(harm.len(), mixed.len());
    let (t, sec) = trim_samples(&mixed, 8000.0, Some(0.5));
    assert_eq!(t.len(), 4000);
    assert!((sec - 0.5).abs() < 0.05);
}

#[test]
fn note_refinement() {
    let jumpy = vec![
        n(40, 0, 120, 60, 0.0, 0.15, 0.35),
        n(88, 200, 80, 50, 0.25, 0.1, 0.3),
        n(45, 400, 100, 55, 0.5, 0.12, 0.32),
    ];
    let solid: Vec<DetectedNote> = [69, 71, 72, 74]
        .iter()
        .enumerate()
        .map(|(i, &p)| n(p, i as i64 * 240, 240, 90, i as f64 * 0.3, 0.3, 0.8))
        .collect();
    let win = race_pitch_engines(&[(Engine::Autocorr, jumpy), (Engine::BasicPitch, solid)]).unwrap();
    assert_eq!((win.engine, win.notes.len()), (Engine::BasicPitch, 4));
    let pcm = synthesize_tone_pcm(&[tone(440.0, 0.2, 0.35)], 22050.0, Some(0.7));
    let snapped = snap_notes_to_onsets(
        &[n(69, 120, 240, 90, 0.15, 0.3, 0.8)],
        &pcm,
        22050.0,
        OnsetSnapOpts { strength: 1.0, search_sec: 0.08, tempo_bpm: 100.0 },
    );
    assert!(snapped[0].time_sec > 0.14 && snapped[0].time_sec < 0.28);
    let spray = vec![
        n(60, 0, 200, 90, 0.0, 0.25, 0.85),
        n(48, 10, 80, 50, 0.01, 0.08, 0.3),
        n(62, 240, 200, 88, 0.3, 0.25, 0.82),
        n(64, 480, 200, 86, 0.6, 0.25, 0.8),
    ];
    let out = refine_detected_notes(&spray, RefineOpts { monophonic: Monophonic::Yes, ..Default::default() });
    assert!(out.len() >= 2 && out.iter().all(|n| n.pitch >= 55));
    let chord = vec![
        n(55, 0, 400, 80, 0.0, 0.4, 0.75),
        n(59, 0, 400, 82, 0.01, 0.4, 0.78),
        n(62, 0, 400, 85, 0.015, 0.4, 0.8),
        n(67, 480, 400, 84, 0.5, 0.4, 0.8),
    ];
    let out = refine_detected_notes(&chord, RefineOpts::default());
    assert!(out.iter().filter(|n| n.time_sec < 0.2).count() >= 2);
    let mut sine: Vec<f32> = (0..22050)
        .map(|i| (0.15 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 22050.0).sin()) as f32)
        .collect();
    for x in &mut sine[11025..11065] {
        *x = 0.95;
    }
    let gated = gate_drum_transients(&sine, 22050.0, 0.7, 50.0);
    let peak = |s: &[f32]| s.iter().fold(0f32, |m, x| m.max(x.abs()));
    assert!(peak(&gated[11025..11065]) < peak(&sine[11025..11065]) * 0.95);
    assert!(gated[4410..8820].iter().map(|x| x.abs()).sum::<f32>() > 50.0);
    let eighths = vec![
        n(60, 0, 240, 80, 0.0, 0.25, 0.8),
        n(62, 240, 240, 80, 0.25, 0.25, 0.8),
        n(64, 480, 240, 80, 0.5, 0.25, 0.8),
    ];
    let qo = |s| QuantizeOpts {
        tempo_bpm: 120.0,
        grid_divisions: 8.0,
        strength: 1.0,
        swing: s,
        ..Default::default()
    };
    assert!(
        quantize_detected_notes(&eighths, qo(SwingFeel::Medium))[1].start
            > quantize_detected_notes(&eighths, qo(SwingFeel::None))[1].start
    );
    let close_notes = vec![
        n(60, 0, 200, 90, 0.0, 0.25, 0.9),
        n(62, 220, 200, 88, 0.27, 0.25, 0.88),
        n(67, 480, 200, 86, 0.55, 0.25, 0.85),
    ];
    let art = detect_articulations(&close_notes, 100.0);
    assert!(matches!(art[0].articulation, Some(Articulation::Hammer | Articulation::Slide)));
}

#[test]
fn basic_pitch_helpers() {
    let s = [0.0f32, 0.5, 1.0, 0.5, 0.0];
    assert!(matches!(bp::resample_mono(&s, 22050.0, 22050.0), std::borrow::Cow::Borrowed(_)));
    let wave: Vec<f32> = (0..22050).map(|i| (i as f32 / 20.0).sin()).collect();
    let half = bp::resample_mono(&wave, 44100.0, 22050.0);
    assert!(half.len() > 10000 && half.len() < 12000);
    let raw = [
        BasicPitchNote { start_time_seconds: 0.0, duration_seconds: 0.5, pitch_midi: 60.0, amplitude: 0.8 },
        BasicPitchNote { start_time_seconds: 0.5, duration_seconds: 0.25, pitch_midi: 64.0, amplitude: 0.6 },
    ];
    let det = bp::basic_pitch_notes_to_detected(&raw, 120.0, 480.0, 440.0);
    assert_eq!(
        det.iter().map(|n| (n.pitch, n.start, n.duration)).collect::<Vec<_>>(),
        vec![(60, 0, 480), (64, 480, 240)]
    );
    assert!(!bp::prefer_basic_pitch_notes(&[]));
    assert!(!bp::prefer_basic_pitch_notes(&[n(60, 0, 100, 80, 0.0, 0.2, 0.1)]));
    let solid: Vec<DetectedNote> =
        (0..8).map(|i| n(60 + i % 5, i as i64 * 240, 200, 80, i as f64 * 0.25, 0.2, 0.55)).collect();
    assert!(bp::prefer_basic_pitch_notes(&solid));
    let six: Vec<DetectedNote> = [40, 45, 50, 55, 60, 64]
        .iter()
        .enumerate()
        .map(|(i, &p)| n(p, 0, 480, 80, 0.0, 0.5, 0.5 + i as f64 * 0.05))
        .collect();
    assert!(bp::thin_to_guitar_lead(&six, 3).len() <= 3);
    let chord = vec![
        n(48, 0, 480, 70, 0.0, 0.5, 0.4),
        n(55, 0, 480, 80, 0.01, 0.5, 0.7),
        n(59, 0, 480, 85, 0.02, 0.5, 0.75),
        n(62, 0, 480, 88, 0.015, 0.5, 0.8),
    ];
    let out = bp::extract_playable_voices(&chord, 4.0, 0.045, 0.22);
    assert!(out.len() >= 3 && out.len() <= 4 && bp::has_multipitch_content(&out, 0.05));
    assert!(out.iter().all(|n| (n.time_sec - out[0].time_sec).abs() < 0.001));
    let spray = vec![
        n(36, 0, 200, 50, 0.0, 0.2, 0.25),
        n(64, 0, 400, 90, 0.01, 0.4, 0.85),
        n(67, 0, 400, 88, 0.012, 0.4, 0.82),
    ];
    let out = bp::extract_playable_voices(&spray, 3.0, 0.045, 0.22);
    assert!(
        out.iter().any(|n| n.pitch >= 60)
            && out.iter().all(|n| n.pitch != 36 || n.confidence.unwrap_or(0.0) > 0.5)
    );
    assert!(bp::bundled().is_ok());
}

#[test]
fn hostile_input_does_not_panic() {
    let weird = [f32::NAN, f32::INFINITY, -1e30, 0.0, 1.0];
    let long: Vec<f32> = (0..5000).map(|i| weird[i % weird.len()]).collect();
    for sr in [0.0, -1.0, f64::NAN, f64::INFINITY, 1.0, 44100.0] {
        for pcm in [&[][..], &weird[..], &long[..]] {
            let _ = pcm_to_midi(
                pcm,
                sr,
                &PcmToMidiOpts { max_sec: Some(f64::NAN), tempo_bpm: Some(f64::NAN), ..Default::default() },
                &mut |_, _| {},
            );
            let _ = track_pitch_frames(pcm, sr, TrackOpts { hop_sec: f64::NAN, ..Default::default() });
            let _ = separate_hpss(pcm, sr, HpssOpts { hop: Some(0), win_frames: Some(-4.0), lead_mix: None });
            let _ = snap_tempo_bpm(1e300, pcm, sr, 60.0, 180.0);
            let _ = bp::resample_mono(pcm, sr, 22050.0);
        }
    }
    let odd = vec![
        DetectedNote {
            time_sec: f64::NAN,
            duration_sec: f64::INFINITY,
            confidence: Some(f64::NAN),
            ..n(60, i64::MIN, i64::MAX, 0, 0.0, 0.0, 0.0)
        };
        20
    ];
    let _ =
        refine_detected_notes(&odd, RefineOpts { voice_mode: Some(VoiceMode::Multi), ..Default::default() });
    let _ = refine_detected_notes(&odd, RefineOpts { monophonic: Monophonic::Yes, ..Default::default() });
    let _ = bp::thin_to_guitar_lead(&odd, 0);
    let _ = quantize_detected_notes(
        &odd,
        QuantizeOpts { grid_divisions: 0.0, ticks_per_quarter: f64::NAN, ..Default::default() },
    );
    let _ = build_beat_grid(1e12, 300.0, Some(f64::NAN), SwingFeel::None);
    assert_eq!(js::to_fixed(0.25, 1), "0.3");
    assert_eq!(js::to_fixed(1.005, 2), "1.00");
    assert_eq!(js::to_fixed(-0.05, 1), "-0.1");
    assert_eq!(js::to_fixed(99.95, 1), "100.0");
    assert_eq!(js::to_fixed(f64::NEG_INFINITY, 1), "-Infinity");
    assert_eq!(js::num(0.1 + 0.2), "0.30000000000000004");
    assert_eq!(js::num(1e21), "1e+21");
    assert_eq!(js::num(5e-7), "5e-7");
}

/// Speed: a three-minute full-band song (stereo mid/side) through the whole engine race.
/// `cargo test --release -p guitar-remedy-core --test audio_to_midi -- --ignored --nocapture`
#[test]
#[ignore]
fn three_minute_song_converts_fast() {
    let sr = 44100.0;
    let mut notes = Vec::new();
    for i in 0..480 {
        let m = [64, 67, 69, 71, 72, 71, 69, 67][i % 8] + if i % 64 < 32 { 0 } else { 5 };
        notes.push(serde_json::json!({ "hz": 440.0 * 2f64.powf((m as f64 - 69.0) / 12.0), "start": 0.1 + i as f64 * 0.37, "dur": 0.34, "amp": 0.25, "harm": [1, 0.5, 0.3, 0.15] }));
    }
    for i in 0..120 {
        let m = [45, 41, 43, 40][i % 4];
        notes.push(serde_json::json!({ "hz": 440.0 * 2f64.powf((m as f64 - 69.0) / 12.0), "start": i as f64 * 1.5, "dur": 1.45, "amp": 0.3, "harm": [1, 0.4] }));
    }
    let left = render(
        &serde_json::json!({ "sr": sr, "seconds": 180, "notes": notes, "clicks": { "every": 22050, "len": 300, "amp": 0.5 }, "noise": { "amp": 0.01, "seed": 3 } }),
    );
    let right = render(
        &serde_json::json!({ "sr": sr, "seconds": 180, "notes": notes[..200], "noise": { "amp": 0.01, "seed": 4 } }),
    );
    let t0 = std::time::Instant::now();
    let r = convert_decoded(&[&left, &right], sr, &ConvertOpts::default(), &mut |_, _| {});
    let elapsed = t0.elapsed().as_secs_f64();
    eprintln!("3-minute song: {} notes, tempo {}, {elapsed:.1} s", r.notes.len(), r.tempo_bpm);
    for w in &r.warnings {
        eprintln!("  {}", w.english());
    }
    assert!(elapsed < 60.0, "took {elapsed:.1} s");
}

/// A stopped conversion ends within moments: the stop check reaches the pitch frames and the
/// Basic Pitch windows on every worker thread, and the stem drafts.
#[test]
fn a_stopped_conversion_ends_promptly() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    let sr = 44100.0;
    let tones: Vec<Tone> = (0..160).map(|i| tone([196.0, 220.0, 247.0, 262.0][i % 4], i as f64 * 0.375, 0.34)).collect();
    let pcm = synthesize_tone_pcm(&tones, sr, Some(60.0));
    let run = |stop_after: Option<Duration>| {
        let flag = Arc::new(AtomicBool::new(false));
        let f = flag.clone();
        let t0 = Instant::now();
        let stopper = stop_after.map(|d| {
            std::thread::spawn(move || {
                std::thread::sleep(d);
                f.store(true, Ordering::Relaxed);
            })
        });
        let check = flag.clone();
        let (r, drafts) = guitar_core::stop::with_stop(Arc::new(move || check.load(Ordering::Relaxed)), || {
            let r = convert_decoded(&[&pcm], sr, &ConvertOpts::default(), &mut |_, _| {});
            (r, convert_stem_drafts(&[&pcm], sr, &StemDraftOpts::default()))
        });
        if let Some(s) = stopper {
            s.join().unwrap();
        }
        (t0.elapsed(), r.notes.len(), drafts.len())
    };
    let (full, notes, drafts) = run(None);
    assert!(notes > 0 && drafts > 0, "the whole run converts");
    let (stopped, _, stopped_drafts) = run(Some(Duration::from_millis(150)));
    eprintln!("full {full:?}, stopped after 150 ms: {stopped:?}");
    assert!(stopped_drafts < drafts, "no stem drafts after the stop");
    assert!(stopped < Duration::from_millis(150) + full / 4, "stopped {stopped:?}, full {full:?}");
    assert!(!guitar_core::stop::stopped(), "no check outside the scope");
}
