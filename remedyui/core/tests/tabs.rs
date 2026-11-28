//! Parity with `tabScore.ts`, `tabEdit.ts`, `userTabs.ts` and `tabPhrase.ts`
//! (`tools/gen-tabs.ts`), and their test cases.

mod common;

use common::*;
use guitar_core::Msg;
use guitar_core::data::{TabMeasure, TabNote as MeasureNote, TabSong, library_item};
use guitar_core::score::{ImportKind, RemedyBreakdown, TabEvent, TabNote, TabScore};
use guitar_core::tab_edit::*;
use guitar_core::tab_phrase::tab_phrase;
use guitar_core::tab_score::*;
use guitar_core::theory::{FretPositionPrefer, STANDARD_TUNING};
use guitar_core::user_tabs::*;
use guitar_core::user_tabs_store::{PERSIST_ERROR, UserTabsStore};
use serde_json::{Value, json};

const DROP_D: [i32; 6] = [38, 45, 50, 55, 59, 64];

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/tabs.json")).unwrap()
}

#[test]
fn library_tabs_and_tempos_match() {
    let f = fixture();
    for c in list(&f["songs"]) {
        let id = text(&c["id"]);
        let song = library_item(id).and_then(|i| i.tab.as_ref()).expect(id);
        let tuning = if c["tuning"].is_null() { STANDARD_TUNING } else { DROP_D };
        same(&c["score"], tab_song_to_score(song, &tuning), id);
    }
    for c in list(&f["bpm"]) {
        let n = num(&c[0]);
        let ours = [
            clamp_practice_bpm(n, BPM_DEFAULT),
            clamp_import_bpm(n),
            beat_duration_sec(n, 1.0),
            beats_to_seconds(3.0, n, 0.0),
            beat_duration_sec(n, 9.0),
        ];
        same(&json!(&c.as_array().unwrap()[1..]), ours, "bpm");
    }
}

fn patch(v: &Value) -> NotePatch {
    let int_at = |k: &str| v.get(k).map(int);
    let num_at = |k: &str| v.get(k).map(num);
    NotePatch {
        string: int_at("string"),
        fret: int_at("fret"),
        time: num_at("time"),
        duration: num_at("duration"),
        midi: int_at("midi"),
        confidence: num_at("confidence"),
        articulation: v.get("articulation").map(from),
        bend_target: int_at("bendTarget"),
    }
}

#[test]
fn edits_match() {
    for (n, c) in list(&fixture()["edits"]).iter().enumerate() {
        let t: [i32; 6] = from(&c["tuning"]);
        let score: TabScore = from(&c["score"]);
        let index = c["index"].as_u64().unwrap() as usize;
        let check = |key: &str, got: Value| same(&c[key], got, &format!("edit {n} {key}"));
        check("sorted", json(&sort_score_notes(&score.notes, &t)));
        check("drop", json(&drop_low_confidence_notes(&score, 0.35, &t)));
        check("strongest", json(&keep_strongest_bars(&score, 2, 4.0, &t)));
        check("mono", json(&lock_lead_mono(&score, 0.08, &t)));
        let prefer = [FretPositionPrefer::Auto, FretPositionPrefer::Open, FretPositionPrefer::Mid][n % 3];
        check("refret", json(&re_fret_score(&score, prefer, &t)));
        let (tracked, at) = update_score_note_tracked(&score, index, &patch(&c["patch"]), &t);
        check("tracked", json!({"score": tracked, "index": at}));
        check("deleted", json(&delete_score_note(&score, index, &t)));
        check("inserted", json(&insert_score_note(&score, &patch(&c["insert"]), &t)));
        check("tempo", json(&set_score_tempo(&score, n as f64 * 7.0)));
        check("cleaned", json(&clean_up_score(&score, &CleanUpOptions::default(), &t)));
        check("converted", json(&clean_up_after_convert(&score, &t)));
        let custom = CleanUpOptions {
            grid_divisions: Some(16),
            min_confidence: Some(0.4),
            max_notes: Some(5),
            keep_frets: true,
            ..Default::default()
        };
        check("custom", json(&clean_up_score(&score, &custom, &t)));
        let import = RemedyBreakdown {
            title: "Import".into(),
            tempo_bpm: 96.0,
            key_label: "C major".into(),
            ..Default::default()
        };
        let applied = apply_score_to_breakdown(&import, &score, &t);
        check(
            "applied",
            json!({"tab": applied.tab, "tabNotes": applied.tab_notes, "score": applied.score,
                   "tempoBpm": applied.tempo_bpm}),
        );
    }
}

fn breakdown(v: &Value) -> RemedyBreakdown {
    RemedyBreakdown {
        kind: from(&v["kind"]),
        title: text(&v["title"]).into(),
        tempo_bpm: num(&v["tempoBpm"]),
        key_label: text(&v["keyLabel"]).into(),
        confidence: num(&v["confidence"]),
        time_sig: from(&v["timeSig"]),
        score: serde_json::from_value(v["score"].clone()).unwrap(),
        tab_notes: from::<Vec<TabNote>>(&v["tabNotes"]),
        tab: from::<Vec<TabEvent>>(&v["tab"]),
        midi_bytes: from(&v["midiBytes"]),
        ..Default::default()
    }
}

#[test]
fn saved_tabs_and_exports_match() {
    for (n, c) in list(&fixture()["imports"]).iter().enumerate() {
        let b = breakdown(&c["breakdown"]);
        let check = |key: &str, got: Value| same(&c[key], got, &format!("import {n} {key}"));
        check("song", json(&breakdown_to_tab_song(&b)));
        // The fixture converts the raw random score, which only most imports carry.
        if !b.score.notes.is_empty() {
            check("fromScore", json(&score_to_tab_song(&b.score, None, None, None)));
        }
        let made = breakdown_to_user_tab(&b, Some("in.mid"), Some("user-fixed"), "", "NOW");
        check("userTab", json(&made));
        let Some(tab) = made else { continue };
        let edited = update_score_note(
            &tab.score,
            0,
            &NotePatch { fret: Some(3), ..Default::default() },
            &STANDARD_TUNING,
        );
        check("edited", json(&edited));
        check("saved", json(&apply_score_to_user_tab(&tab, &edited, "NOW")));
        check("ascii", json(&user_tab_to_ascii(&tab, 2, Msg::english)));
        check("asciiWide", json(&user_tab_to_ascii(&tab, 4, Msg::english)));
        check("midi", json(&user_tab_to_midi_bytes(&tab)));
        let empty = UserTab { score: TabScore::default(), ..tab.clone() };
        check("midiEmpty", json(&user_tab_to_midi_bytes(&empty)));
        let exported = user_tab_file(&tab, None, "NOW");
        let read = parse_imported_tab_file(std::str::from_utf8(&exported.bytes).unwrap(), "NOW");
        check("roundTrip", json(&read));
    }
}

#[test]
fn imported_files_match() {
    for c in list(&fixture()["files"]) {
        let mut want = c[1].clone();
        // The shipped code keeps a partial tab body as it came; ours is a typed one.
        if let Some(body) = want.get_mut("tab").and_then(Value::as_object_mut) {
            for (key, value) in [("title", json!("")), ("tempo", json!(0)), ("timeSig", json!([4, 4]))] {
                body.entry(key).or_insert(value);
            }
        }
        if let Some(score) = want.get_mut("score").and_then(Value::as_object_mut) {
            score.entry("title").or_insert(json!(""));
        }
        same(&want, parse_imported_tab_file(text(&c[0]), "NOW"), text(&c[0]));
    }
}

#[test]
fn phrases_match() {
    for (n, c) in list(&fixture()["phrases"]).iter().enumerate() {
        let columns: Vec<Vec<TabNote>> = from(&c["columns"]);
        let (start, end) = (c["start"].as_i64().unwrap(), c["end"].as_i64().unwrap());
        let out = tab_phrase(&columns, start, end);
        let ours = json!({"first": out.first, "count": out.columns.len(), "beats": out.beats});
        let want = json!({"first": c["first"], "count": c["count"], "beats": c["beats"]});
        same(&want, ours, &format!("phrase {n}"));
    }
}

fn melody() -> RemedyBreakdown {
    let note =
        |fret, time, midi| TabNote { fret, time, duration: 1.0, midi: Some(midi), ..Default::default() };
    RemedyBreakdown {
        kind: ImportKind::Midi,
        title: "Test Melody".into(),
        key_label: "C major".into(),
        tempo_bpm: 100.0,
        score: TabScore {
            notes: vec![note(0, 0.0, 64), note(2, 1.0, 66)],
            tempo: Some(100.0),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn the_shipped_user_tab_cases() {
    let tab = breakdown_to_user_tab(&melody(), Some("Test Melody.mid"), None, "abc12345", "T").unwrap();
    assert_eq!(tab.id, "user-test-melody-abc12345");
    let placeholder = RemedyBreakdown { is_placeholder: true, ..melody() };
    assert!(breakdown_to_user_tab(&placeholder, None, None, "x", "T").is_none());
    assert!(breakdown_to_user_tab(&RemedyBreakdown::default(), None, None, "x", "T").is_none());

    // Rests stay as columns rather than packing left.
    let notes = [(0, 0.0), (3, 2.5)].map(|(fret, start)| MeasureNote {
        string: 0,
        fret,
        duration: Some(0.5),
        start: Some(start),
    });
    let groove = UserTab {
        tab: TabSong {
            title: "Groove".into(),
            tempo: 100.0,
            time_sig: [4, 4],
            measures: vec![TabMeasure { notes: notes.to_vec() }],
            tuning: None,
        },
        ..tab.clone()
    };
    let ascii = user_tab_to_ascii(&groove, 2, Msg::english);
    assert!(ascii.contains("Tempo: 100 · 4/4 · C major"));
    assert!(ascii.contains("e|-0---------3----|"), "{ascii}");

    // MIDI export follows the edited score.
    let mut waltz = tab.clone();
    waltz.tempo_bpm = 96.0;
    waltz.score.time_sig = Some([3, 4]);
    let midi = guitar_core::midi::parse_midi(&user_tab_to_midi_bytes(&waltz)).unwrap();
    assert_eq!((midi.tempo_bpm, midi.time_signature.numerator), (96.0, 3));
    assert_eq!(midi.notes[0].pitch, 64);

    assert!(normalize_user_tab(&json!({"id": "x"}), "T").is_none());
    let loaded = load_user_tabs(
        r#"[{"id":"user-old","tab":{"title":"Old","tempo":80,"timeSig":[3,4],"measures":[]}},7]"#,
        "T",
    );
    assert_eq!((loaded.len(), loaded[0].title.as_str()), (1, "Old"));

    let shown = user_tab_to_library_item(&tab, "today");
    assert_eq!(shown.item.description, "Saved midi convert · 2 notes · today");
    let mine = merge_library_with_user_tabs(guitar_core::data::library(), std::slice::from_ref(&tab), |_| {
        String::new()
    });
    assert_eq!(mine.len(), guitar_core::data::library().len() + 1);
    assert_eq!(user_tab_file(&tab, None, "T").name, "Test_Melody.grtab.json");
    assert_eq!(ascii_tab_file(&tab, Some("a b/c"), Msg::english).name, "a_b_c.txt");
    assert_eq!(user_tab_midi_file(&tab, Some("x.mid")).name, "x_mid.mid");
    assert_eq!(base64_decode("TVRo ZA=="), Some(b"MThd".to_vec()));
    assert_eq!(base64_decode("!!"), None);
}

#[test]
fn the_store_tracks_saves() {
    let mut store = UserTabsStore::default();
    let tab = store.save_from_breakdown(&melody(), None, None, "r", "T1").unwrap();
    assert_eq!(store.active_tab_id.as_deref(), Some(tab.id.as_str()));
    store.upsert_tab(tab.clone(), "T2");
    assert_eq!((store.tabs.len(), store.tabs[0].updated_at.as_str()), (1, "T2"));
    store.persisted(false);
    assert_eq!(store.persist_error, Some(PERSIST_ERROR));
    store.persisted(true);
    assert_eq!(store.persist_error, None);
    let reread = UserTabsStore::from_saved(&store.to_saved(), "T3");
    assert_eq!(reread.tabs, store.tabs);
    assert!(store.import_gr_tab_json("nope", "T").is_none());
    store.remove_tab(&tab.id);
    assert!(store.get(&tab.id).is_none() && store.active_tab_id.is_none());
}

#[test]
fn hostile_tab_files_do_not_panic() {
    let wild = r#"{"id":"w","tempoBpm":1e308,"tab":{"tempo":-1e308,"timeSig":[1e308,0],
        "measures":[7,{"notes":[null,{"string":1e99,"fret":1e99,"duration":-1e308,"start":1e308}]}]},
        "score":{"timeSig":[0,0],"notes":[{"time":1e308,"duration":1e308,"midi":1e99,"string":-1e99}]}}"#;
    for raw in [wild.to_owned(), wild.replace("\"score\"", "\"other\""), "[".repeat(100_000)] {
        let Some(tab) = parse_imported_tab_file(&raw, "T") else { continue };
        user_tab_to_ascii(&tab, 8, Msg::english);
        user_tab_to_midi_bytes(&tab);
        let saved = apply_score_to_user_tab(&tab, &tab.score, "T");
        assert!(saved.tab.measures.len() <= 20_000);
        tab_song_to_score(&tab.tab, &STANDARD_TUNING);
        clean_up_score(&tab.score, &CleanUpOptions::default(), &STANDARD_TUNING);
        keep_strongest_bars(&tab.score, 8, 4.0, &STANDARD_TUNING);
        insert_score_note(&tab.score, &NotePatch::default(), &STANDARD_TUNING);
    }
}
