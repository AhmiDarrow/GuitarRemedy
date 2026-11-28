//! Play-along scheduling parity with the shipped `src/lib/audio.ts` (fixture from
//! `tools/gen-synth-plan.ts`, which runs it with a recording stand-in for Tone.js), and the
//! meaning of `audio.a4.test.ts` / `audio.playback.test.ts`.
mod common;

use common::audio::*;
use guitar_core::synth_plan::*;
use serde_json::Value;

const TOL: f64 = 1e-12;

#[track_caller]
fn check_plan(p: &Plan, case: &Value, ctx: &str) {
    let notes = case["notes"].as_array().unwrap();
    assert_eq!(p.notes.len(), notes.len(), "{ctx}: notes");
    for (g, w) in p.notes.iter().zip(notes) {
        close(g.hz, num(&w["hz"]), TOL, &format!("{ctx} hz"));
        close(g.hold, num(&w["dur"]), TOL, &format!("{ctx} hold"));
        close(g.time, num(&w["time"]), TOL, &format!("{ctx} time"));
    }
    let hl = case["highlights"].as_array().unwrap();
    assert_eq!(p.highlights.len(), hl.len(), "{ctx}: highlights");
    for (g, w) in p.highlights.iter().zip(hl) {
        assert_eq!(g.midis, ints(&w["midis"]), "{ctx}");
        assert_eq!(g.index as f64, num(&w["index"]), "{ctx}");
        close(g.time, num(&w["time"]), TOL, &format!("{ctx} highlight time"));
    }
}

fn o(v: &Value, k: &str, d: f64) -> f64 {
    v.get(k).map(num).unwrap_or(d)
}

#[test]
fn schedules_match_the_shipped_player() {
    let fx = fixture("synth_plan.json.gz");
    let env = &fx["synth"][0]["options"];
    assert_eq!(env["oscillator"]["type"], "triangle");
    let e = &env["envelope"];
    assert_eq!(
        (num(&e["attack"]), num(&e["decay"]), num(&e["sustain"]), num(&e["release"])),
        (ATTACK_SEC, DECAY_SEC, SUSTAIN, RELEASE_SEC)
    );
    for c in fx["scales"].as_array().unwrap() {
        let opts = &c["opts"];
        let p = scale_plan(
            num(&c["rootMidi"]) as i32,
            &ints(&c["pcs"]),
            o(opts, "octaves", 1.0) as i32,
            opts.get("reverse").and_then(Value::as_bool).unwrap_or(false),
            o(opts, "bpm", 80.0),
            o(opts, "a4", 440.0),
        );
        check_plan(&p, c, &format!("scale {} {}", c["root"], c["id"]));
        let by_name = play_scale_plan(
            c["root"].as_str().unwrap(),
            c["id"].as_str().unwrap(),
            o(opts, "octaves", 1.0) as i32,
            opts.get("reverse").and_then(Value::as_bool).unwrap_or(false),
            o(opts, "bpm", 80.0),
            o(opts, "a4", 440.0),
        );
        assert_eq!(by_name.as_ref(), Some(&p), "scale by name {}", c["root"]);
        close(p.duration_sec, num(&c["ret"]), TOL, "scale duration");
    }
    for c in fx["chords"].as_array().unwrap() {
        let opts = &c["opts"];
        let p = chord_plan(
            &ints(&c["midis"]),
            opts.get("arpeggio").and_then(Value::as_bool).unwrap_or(false),
            o(opts, "bpm", 90.0),
            o(opts, "a4", 440.0),
        );
        check_plan(&p, c, &format!("chord {} {}", c["root"], c["q"]));
        let by_name = play_chord_plan(
            c["root"].as_str().unwrap(),
            c["q"].as_str().unwrap(),
            opts.get("arpeggio").and_then(Value::as_bool).unwrap_or(false),
            o(opts, "bpm", 90.0),
            o(opts, "a4", 440.0),
        );
        assert_eq!(by_name.as_ref(), Some(&p), "chord by name {}", c["root"]);
        close(p.duration_sec, num(&c["ret"]), TOL, "chord duration");
    }
    for c in fx["progressions"].as_array().unwrap() {
        let opts = &c["opts"];
        let chords: Vec<Option<ProgressionChord>> = c["resolved"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (!r.is_null()).then(|| ProgressionChord {
                    root_midi: num(&r["rootMidi"]) as i32,
                    root_pc: num(&r["rootPc"]) as i32,
                    intervals: ints(&r["intervals"]),
                })
            })
            .collect();
        let symbols: Vec<&str> = c["symbols"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(progression_chords(&symbols), chords, "progression symbols {}", c["symbols"]);
        let p = progression_plan(
            &chords,
            o(opts, "bpm", 80.0),
            o(opts, "beatsPerChord", 2.0),
            o(opts, "a4", 440.0),
        );
        check_plan(&p, c, &format!("progression {}", c["symbols"]));
        close(p.duration_sec, num(&c["ret"]), TOL, "progression duration");
    }
    for c in fx["sequences"].as_array().unwrap() {
        let opts = &c["opts"];
        let p = sequence_plan(
            &ints(&c["midis"]),
            SequenceOpts {
                bpm: o(opts, "bpm", 80.0),
                note_beats: o(opts, "noteBeats", 0.5),
                gap_beats: opts.get("gapBeats").map(num),
                hold_sec: opts.get("holdSec").map(num),
                a4: o(opts, "a4", 440.0),
            },
        );
        check_plan(&p, c, &format!("sequence {}", c["midis"]));
        close(p.duration_sec, num(&c["ret"]["durationSec"]), TOL, "sequence duration");
    }
    let singles = fx["singles"].as_array().unwrap();
    let hz = |k: usize| num(&singles[k]["notes"][0]["hz"]);
    let dur = |k: usize| num(&singles[k]["notes"][0]["dur"]);
    close(hz(0), midi_note_hz(64.0, 440.0), TOL, "playNote hz");
    assert_eq!(dur(0), note_duration(0.01));
    assert_eq!(dur(1), note_duration(0.4));
    close(
        hz(2),
        midi_note_hz(fret_midi(5, 3, Some(&[38, 45, 50, 55, 59, 64])).unwrap() as f64, 440.0),
        TOL,
        "fret",
    );
    close(hz(3), midi_note_hz(fret_midi(0, 5, None).unwrap() as f64, 440.0), TOL, "fret std");
    close(hz(4), midi_note_hz(69.0, 432.0), TOL, "a4 432");
    for c in fx["a4"].as_array().unwrap() {
        let a4 = clamp_playback_a4(num(&c["hz"]));
        assert_eq!(a4, num(&c["r"]), "{c}");
        close(midi_note_hz(69.0, a4), num(&c["hz69"]), TOL, "hz69");
        close(midi_note_hz(60.0, 0.0), num(&c["hz60at0"]), TOL, "fallback");
    }
    for c in fx["pcs"].as_array().unwrap() {
        assert_eq!(midis_to_pitch_classes(&ints(&c["m"])), ints(&c["r"]), "{c}");
    }
}

#[test]
fn concert_pitch_and_pitch_classes() {
    assert!((midi_note_hz(69.0, clamp_playback_a4(440.0)) - 440.0).abs() < 1e-9);
    assert!((midi_note_hz(69.0, clamp_playback_a4(432.0)) - 432.0).abs() < 1e-9);
    assert_eq!(clamp_playback_a4(300.0), 440.0);
    assert!(midis_to_pitch_classes(&[]).is_empty());
    assert_eq!(midis_to_pitch_classes(&[60, 64, 67, 72]), vec![0, 4, 7]);
    assert_eq!(midis_to_pitch_classes(&[-1, 13]), vec![1, 11]);
    assert_eq!(midis_to_pitch_classes(&[13, 25]), vec![1]);
    assert_eq!(scale_root_name("C"), "C3");
    assert_eq!(scale_root_name("E2"), "E2");
    assert_eq!(scale_notes(48, &[0, 4, 7], 1, true), vec![48, 52, 55, 60, 55, 52, 48]);
    assert_eq!(fret_midi(9, 0, None), None);
}

#[test]
fn envelope_follows_tone_curves() {
    assert_eq!(envelope_level(0.0, 1.0), 0.0);
    assert!((envelope_level(ATTACK_SEC / 2.0, 1.0) - 0.5).abs() < 1e-12);
    assert!((envelope_level(ATTACK_SEC, 1.0) - 1.0).abs() < 1e-12);
    assert!((envelope_level(0.5, 1.0) - SUSTAIN).abs() < 1e-12);
    let mut last = 1.0;
    for k in 1..100 {
        let v = envelope_level(ATTACK_SEC + k as f64 * DECAY_SEC / 100.0, 1.0);
        assert!(v <= last + 1e-12 && v >= SUSTAIN - 1e-12);
        last = v;
    }
    let at_release = envelope_level(1.0, 1.0);
    assert!((at_release - SUSTAIN).abs() < 1e-12);
    assert!(envelope_level(1.3, 1.0) < at_release && envelope_level(1.3, 1.0) > 0.0);
    assert_eq!(envelope_level(1.0 + RELEASE_SEC, 1.0), 0.0);
    assert!(envelope_level(0.07, 0.05) < envelope_level(0.05, 0.05));
    assert!((volume_gain() - 0.501_187_233_627_272_2).abs() < 1e-12);
    assert_eq!(sounding_sec(0.4), 0.4 + RELEASE_SEC);
}
