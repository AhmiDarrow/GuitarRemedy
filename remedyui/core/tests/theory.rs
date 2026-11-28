//! Parity with `src/lib/theory.ts` (`tools/gen-theory.ts`), and its test cases.

mod common;

use common::*;
use guitar_core::theory::*;
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/theory.json")).unwrap()
}

#[test]
fn tables_match() {
    let f = fixture();
    same(&f["scales"], SCALE_LIST.iter().collect::<Vec<_>>(), "scales");
    let mut chords: Vec<Value> = list(&f["chords"]).to_vec();
    chords.sort_by_key(|c| text(&c["id"]).to_owned());
    let mut ours: Vec<&ChordDef> = CHORDS.iter().collect();
    ours.sort_by_key(|c| c.id);
    same(&Value::Array(chords), ours, "chords");
    let tunings: Vec<Value> =
        TUNINGS.iter().map(|t| json!({"id": t.id, "name": t.name, "midi": t.midi})).collect();
    same(&f["tunings"], tunings, "tunings");
}

#[test]
fn names_symbols_and_spelling_match() {
    let f = fixture();
    for case in list(&f["resolveScale"]) {
        same(&case[1], resolve_scale_id(text(&case[0])), text(&case[0]));
    }
    for case in list(&f["notes"]) {
        same(&case[1], note_to_pc(text(&case[0])), text(&case[0]));
    }
    for case in list(&f["names"]) {
        let name = text(&case[0]);
        same(&case[1], name_to_midi(name, 4), name);
        same(&case[2], note_to_midi(name, 2), name);
    }
    for case in list(&f["qualities"]) {
        let q = text(&case[0]);
        same(&case[1], resolve_chord_id(q), q);
        same(&case[2], chord_notes(4, q), q);
    }
    for case in list(&f["symbols"]) {
        same(&case[1], parse_chord_symbol(text(&case[0])), text(&case[0]));
    }
    for c in list(&f["spelled"]) {
        same(&c[3], midi_to_name_in_key(int(&c[0]), int(&c[1]), text(&c[2])), &c.to_string());
        same(&c[4], midi_to_name(int(&c[0])), "midiToName");
    }
}

#[test]
fn scales_boards_and_shapes_match() {
    let f = fixture();
    for c in list(&f["perScale"]) {
        let (id, root) = (text(&c["id"]), int(&c["root"]));
        same(&c["pcs"], scale_pitch_classes(root, id), id);
        same(&c["names"], scale_note_names(root, id), id);
        same(&c["degrees"], (0..12).map(|pc| degree_label(root, pc, id)).collect::<Vec<_>>(), id);
    }
    for c in list(&f["chordPcs"]) {
        same(&c[2], chord_pitch_classes(int(&c[0]), text(&c[1])), text(&c[1]));
    }
    for c in list(&f["boards"]) {
        let tuning: Vec<i32> = from(&c["tuning"]);
        let board = build_fretboard(
            &tuning,
            int(&c["frets"]),
            int(&c["root"]),
            text(&c["scale"]),
            c["lefty"].as_bool().unwrap(),
        );
        same(&c["out"], board, "board");
    }
    for c in list(&f["positions"]) {
        let (pcs, tuning): (Vec<i32>, Vec<i32>) = (from(&c[0]), from(&c[1]));
        same(&c[4], scale_positions(&pcs, &tuning, int(&c[2]), int(&c[3])), "positions");
    }
    for c in list(&f["caged"]) {
        same(&c[1], caged_shapes(int(&c[0]), true), "caged");
    }
    for c in list(&f["intervals"]) {
        same(&c[1], interval_name(int(&c[0])), "interval");
        same(&c[2], transpose_pc(5, int(&c[0])), "transpose");
    }
}

#[test]
fn fretting_matches() {
    let f = fixture();
    for (n, c) in list(&f["runs"]).iter().enumerate() {
        let tuning: Vec<i32> = from(&c["tuning"]);
        let midis: Vec<i32> = from(&c["midis"]);
        let onsets: Vec<f64> = from(&c["onsets"]);
        let prefer_position: FretPositionPrefer = from(&c["preferPosition"]);
        let opts = SequenceOptions { prefer_position, ..Default::default() };
        let plain = fretting_sequence(&midis, &tuning, opts);
        let chordal = fretting_sequence(&midis, &tuning, SequenceOptions { onsets: Some(&onsets), ..opts });
        same(&c["plain"], &plain, &format!("run {n} plain"));
        same(&c["chordal"], &chordal, &format!("run {n} chordal"));
        same(&c["smoothPlain"], smooth_fretting_run(&plain, &tuning), &format!("run {n} smooth"));
        same(&c["smoothChordal"], smooth_fretting_run(&chordal, &tuning), &format!("run {n} smooth"));
        let voices = &midis[..midis.len().min(9)];
        same(&c["grip"], fret_chord_voices(voices, &tuning, 5, 17), &format!("run {n} grip"));
    }
    for (n, c) in list(&f["singles"]).iter().enumerate() {
        let tuning: Vec<i32> = from(&c["tuning"]);
        let opts = FrettingOptions {
            prefer_string: from(&c["preferString"]),
            max_fret: from(&c["maxFret"]),
            position_center: from(&c["positionCenter"]),
        };
        let out = fretting_for_midi(int(&c["midi"]), &tuning, int(&c["preferFret"]), opts);
        same(&c["out"], out, &format!("single {n}"));
    }
    for c in list(&f["keys"]) {
        let pcs: Vec<i32> = from(&c["pcs"]);
        same(&c["key"], detect_key_from_pcs(&pcs), &c["pcs"].to_string());
        let some = &pcs[..pcs.len().min(5)];
        let found = fretting_for_pcs(some, &STANDARD_TUNING, int(&c["prefer"]), int(&c["window"]));
        same(&c["forPcs"], found, "forPcs");
    }
}

#[test]
fn the_shipped_theory_cases() {
    assert_eq!(note_to_pc("Cb"), Some(11));
    assert_eq!(note_to_pc("Fb"), Some(4));
    assert_eq!(scale_note_names(9, "natural_minor"), ["A", "B", "C", "D", "E", "F", "G"]);
    assert_eq!(get_scale("whole_tone").degrees, ["1", "2", "3", "#4", "#5", "#6"]);
    assert_eq!(scale_pitch_classes(9, "minorPentatonic"), [9, 0, 2, 4, 7]);
    let board = build_fretboard(&STANDARD_TUNING, 12, 4, "minor_pentatonic", false);
    assert_eq!((board.len(), board[0].len()), (6, 13));
    assert!(board.iter().flatten().filter(|c| c.is_root).all(|c| c.pc == 4));
    assert_eq!(degree_label(0, 1, "major"), None);
    assert_eq!(parse_chord_symbol("Bm7b5").unwrap().chord_id, "m7b5");
    assert!(midi_to_name_in_key(70, 10, "major").starts_with("Bb"));
    assert!(midi_to_name_in_key(70, 9, "major").starts_with("A#"));
    let grip = fret_chord_voices(&[40, 47, 52, 56], &STANDARD_TUNING, 5, 17);
    assert_eq!(grip.iter().map(|g| g.midi).collect::<Vec<_>>(), [40, 47, 52, 56]);
    let mut strings: Vec<i32> = grip.iter().map(|g| g.string).collect();
    strings.sort_unstable();
    strings.dedup();
    assert_eq!(strings.len(), 4);
    assert_eq!(sanitize_tuning(Some(&[1.4, -3.0, 999.0, f64::NAN, 5.5, 6.0])), [1, 0, 127, 0, 6, 6]);
    assert_eq!(sanitize_tuning(Some(&[1.0])), STANDARD_TUNING);
}

#[test]
fn extreme_input_does_not_panic() {
    let midis = [i32::MIN, i32::MAX, 0, 60, -5];
    for onsets in [[0.0; 5], [f64::NAN, 0.0, f64::INFINITY, -1.0, 2.0]] {
        let run = fretting_sequence(
            &midis,
            &STANDARD_TUNING,
            SequenceOptions { onsets: Some(&onsets), ..Default::default() },
        );
        assert_eq!(smooth_fretting_run(&run, &STANDARD_TUNING).len(), 5);
    }
    assert_eq!(fretting_sequence(&midis, &[], SequenceOptions::default()).len(), 5);
    assert_eq!(name_to_midi("C99999999999999999999", 4), None);
    assert_eq!(name_to_midi("C2147483647", 4), None);
    assert_eq!(fret_chord_voices(&[60; 20_000], &STANDARD_TUNING, 5, 17).len(), 20_000);
}
