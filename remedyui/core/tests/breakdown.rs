//! Parity with `src/lib/breakdown.ts` (`tools/gen-breakdown.ts`), the meaning of
//! `breakdown.test.ts`, and hostile input.

mod common;

use common::*;
use guitar_core::Msg;
use guitar_core::audio_to_midi::{
    AudioToMidiResult, ConvertOpts, PitchEngine, Tone, convert_decoded, synthesize_tone_pcm,
};
use guitar_core::breakdown::*;
use guitar_core::midi::{
    BuildMidiOptions, MidiNote, MidiParseResult, SimpleNote, TimeSignature, build_simple_midi, parse_midi,
};
use guitar_core::score::{ImportKind, RemedyBreakdown, TabEvent};
use guitar_core::theory::{FretPositionPrefer, sanitize_tuning, tuning_preset};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/breakdown.json")).unwrap()
}

/// A catalog key read from the fixture (the shipped strings carry no placeholders there).
fn key(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

fn settings(v: &Value) -> ImportSettings {
    let tuning: Vec<f64> = from(&v["tuning"]);
    ImportSettings { tuning: sanitize_tuning(Some(tuning.as_slice())), prefer_position: from(&v["prefer"]) }
}

fn english(m: &[Msg]) -> Vec<String> {
    m.iter().map(Msg::english).collect()
}

/// The breakdown as the fixture holds it: prose in English.
fn view(b: &RemedyBreakdown) -> Value {
    json!({
        "kind": b.kind, "title": b.title, "tempoBpm": b.tempo_bpm, "detectedTempoBpm": b.detected_tempo_bpm,
        "timeSig": b.time_sig, "key": b.key, "keyLabel": b.key_label, "scaleId": b.scale_id,
        "pitchClasses": b.pitch_classes, "scaleNotes": b.scale_notes, "tab": b.tab, "tabNotes": b.tab_notes,
        "explanation": english(&b.explanation), "practicePlan": english(&b.practice_plan),
        "confidence": b.confidence, "editable": b.editable, "warnings": english(&b.warnings),
        "score": b.score, "midiBytes": b.midi_bytes, "statusMessage": b.status_message.as_ref().map(Msg::english),
        "analyzedSec": b.analyzed_sec, "noteConfidences": b.note_confidences, "isPlaceholder": b.is_placeholder,
    })
}

fn opt_num(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn source(v: &Value) -> Option<ConfidenceSource> {
    Some(match v.as_str()? {
        "midi" => ConfidenceSource::Midi,
        "audio" => ConfidenceSource::Audio,
        "musicxml" => ConfidenceSource::MusicXml,
        _ => ConfidenceSource::GuitarPro,
    })
}

fn parse_result(p: &Value) -> MidiParseResult {
    MidiParseResult {
        format: int(&p["format"]) as u16,
        ticks_per_quarter: int(&p["ticksPerQuarter"]) as u32,
        track_count: int(&p["trackCount"]) as u16,
        notes: list(&p["notes"])
            .iter()
            .map(|n| MidiNote {
                pitch: int(&n["pitch"]),
                start_tick: int(&n["startTick"]).into(),
                duration_ticks: int(&n["durationTicks"]).into(),
                velocity: int(&n["velocity"]),
                channel: 0,
                track: 0,
            })
            .collect(),
        tempo_bpm: num(&p["tempoBpm"]),
        tempo_map: from(&p["tempoMap"]),
        has_tempo_changes: p["hasTempoChanges"].as_bool().unwrap(),
        time_signature: TimeSignature {
            numerator: int(&p["timeSignature"]["numerator"]) as u32,
            denominator: int(&p["timeSignature"]["denominator"]) as u32,
        },
        pitch_classes: from(&p["pitchClasses"]),
        smpte_division: p["smpteDivision"].as_bool().unwrap_or(false),
    }
}

fn msgs(v: &Value) -> Vec<Msg> {
    v.as_array().map_or_else(Vec::new, |a| a.iter().map(|m| Msg::new(key(text(m)))).collect())
}

#[test]
fn analysis_and_confidence_match() {
    let f = fixture();
    for (n, c) in list(&f["analyze"]).iter().enumerate() {
        let midis: Vec<i32> = from(&c["midis"]);
        let opts =
            AnalyzeOpts { tempo_bpm: opt_num(&c["opts"]["tempoBpm"]), time_sig: from(&c["opts"]["timeSig"]) };
        let b = analyze_notes(&midis, c["title"].as_str(), opts, &settings(&c["s"]));
        same(&c["out"], view(&b), &format!("analyze {n}"));
    }
    for (n, c) in list(&f["confidence"]).iter().enumerate() {
        let midis: Vec<i32> = from(&c["midis"]);
        let got = estimate_note_confidence(
            &midis,
            opt_num(&c["opts"]["avgFrameConf"]),
            source(&c["opts"]["source"]),
        );
        same(&c["out"], got, &format!("confidence {n}"));
    }
    let triad =
        analyze_notes(&[60, 64, 67], Some("Triad"), AnalyzeOpts::default(), &ImportSettings::default());
    same(&f["explained"], remedy_explanation(&triad, Msg::english), "remedyExplanation");
}

#[test]
fn midi_imports_match() {
    let f = fixture();
    for (n, c) in list(&f["parsedCases"]).iter().enumerate() {
        let parsed = parse_result(&c["parsed"]);
        let clean_up = c["cleanUp"].as_bool().unwrap();
        let b = midi_to_breakdown(&parsed, text(&c["title"]), None, clean_up, &settings(&c["s"]));
        same(&c["out"], view(&b), &format!("parsed {n}"));
    }
    for (n, c) in list(&f["midiFiles"]).iter().enumerate() {
        let data: Vec<u8> = from(&c["data"]);
        let e = &c["extra"];
        let extra = MidiTabsExtra {
            warnings: msgs(&e["warnings"]),
            kind: from(&e["kind"]),
            status_message: e["statusMessage"].as_str().map(|m| Msg::new(key(m))),
            confidence: opt_num(&e["confidence"]),
            clean_up: e["cleanUp"].as_bool().unwrap_or(false),
        };
        let got = midi_bytes_to_guitar_tabs(&data, text(&c["name"]), extra, &settings(&c["s"]));
        match got {
            Ok(b) => same(&c["out"]["ok"], view(&b), &format!("midi file {n}")),
            Err(e) => same(&c["out"]["err"], e.english(), &format!("midi file {n} error")),
        }
    }
}

fn converted(v: &Value) -> AudioToMidiResult {
    AudioToMidiResult {
        notes: from(&v["notes"]),
        tempo_bpm: num(&v["tempoBpm"]),
        detected_tempo_bpm: num(&v["detectedTempoBpm"]),
        duration_sec: num(&v["durationSec"]),
        sample_rate: num(&v["sampleRate"]),
        warnings: msgs(&v["warnings"]),
        analyzed_sec: num(&v["analyzedSec"]),
        trim_sec: num(&v["trimSec"]),
    }
}

#[test]
fn audio_conversions_match() {
    for (n, c) in list(&fixture()["audio"]).iter().enumerate() {
        let conv = converted(&c["converted"]);
        same(&c["converted"]["midiBytes"], conv.midi_bytes(), &format!("audio {n} midi"));
        let b = audio_midi_to_breakdown(&conv, text(&c["name"]), &settings(&c["s"])).unwrap();
        same(&c["out"], view(&b), &format!("audio {n}"));
    }
}

#[test]
fn uploaded_files_match() {
    for (n, c) in list(&fixture()["fileCases"]).iter().enumerate() {
        let data: Vec<u8> = from(&c["data"]);
        let mut progress: Vec<(&str, String)> = Vec::new();
        let got = breakdown_file(
            text(&c["name"]),
            c["type"].as_str(),
            &data,
            |_| Err(Msg::new("Unable to decode audio data")),
            &ConvertOpts::default(),
            &settings(&c["s"]),
            &mut |stage, m| progress.push((stage.id(), m.english())),
        );
        let what = format!("file {n} {}", c["name"]);
        match got {
            Ok(b) => same(&c["out"]["ok"], view(&b), &what),
            Err(e) => same(&c["out"]["err"], e.english(), &what),
        }
        same(&c["progress"], &progress, &format!("{what} progress"));
    }
}

#[test]
fn helpers_match() {
    let f = fixture();
    for c in list(&f["stubs"]) {
        let b = breakdown_guitar_pro_stub(text(&c["name"]), &ImportSettings::default());
        same(&c["out"], view(&b), &format!("stub {}", c["name"]));
    }
    for (n, c) in list(&f["ascii"]).iter().enumerate() {
        let tab: Vec<TabEvent> = from(&c["tab"]);
        let o = &c["opts"];
        let got = tab_to_ascii(
            &tab,
            int(&c["measures"]) as usize,
            o["beatsPerMeasure"].as_i64().map(|x| x as i32),
            o["colsPerBeat"].as_i64().map(|x| x as i32),
        );
        same(&c["out"], got, &format!("ascii {n}"));
    }
    for c in list(&f["uploads"]) {
        same(&c[1], is_audio_upload_name(text(&c[0])), &format!("name {}", c[0]));
    }
    for c in list(&f["mimes"]) {
        same(&c[1], is_audio_upload_mime(Some(text(&c[0]))), &format!("mime {}", c[0]));
    }
    for c in list(&f["strings"]) {
        let s = int(&c["s"]);
        same(&c["toDisplay"], theory_string_to_display(s), "theoryStringToDisplay");
        same(&c["toTheory"], display_string_to_theory(s), "displayStringToTheory");
        same(&c["xmlTheory"], music_xml_string_to_theory(s), "musicXmlStringToTheory");
        same(&c["xmlDisplay"], music_xml_string_to_display(s), "musicXmlStringToDisplay");
    }
    let outcome = |r: Result<i32, String>| match r {
        Ok(v) => json!({ "ok": v }),
        Err(e) => json!({ "err": e }),
    };
    for c in list(&f["asserts"]) {
        let s = num(&c["s"]);
        same(&c["theory"], outcome(assert_theory_string(s, "string")), "assertTheoryString");
        same(&c["display"], outcome(assert_display_string(s, "row")), "assertDisplayString");
    }
    same(&f["uploadAccept"], UPLOAD_ACCEPT, "UPLOAD_ACCEPT");
    same(&f["audioExtensions"], AUDIO_EXTENSIONS, "AUDIO_EXTENSIONS");
    same(&f["audioFormats"], AUDIO_FORMATS_LABEL, "AUDIO_FORMATS_LABEL");
}

fn simple(notes: &[(f64, f64, f64)], tempo: Option<f64>) -> Vec<u8> {
    let notes: Vec<SimpleNote> = notes
        .iter()
        .map(|&(pitch, start, duration)| SimpleNote { pitch, start, duration, velocity: None })
        .collect();
    build_simple_midi(
        &notes,
        BuildMidiOptions { ticks_per_quarter: Some(480), tempo_bpm: tempo, time_sig: None },
    )
}

/// The cases of `breakdown.test.ts`.
#[test]
fn the_shipped_breakdown_cases() {
    let std = ImportSettings::default();
    let parsed = parse_midi(&simple(
        &[(64.0, 0.0, 240.0), (67.0, 240.0, 240.0), (71.0, 480.0, 240.0), (74.0, 720.0, 480.0)],
        None,
    ))
    .unwrap();
    let r = midi_to_breakdown(&parsed, "Em sketch", None, false, &std);
    assert!(!r.tab.is_empty() && r.tab_notes.len() == r.tab.len() && !r.score.notes.is_empty());
    assert!(
        !r.explanation.is_empty()
            && !r.practice_plan.is_empty()
            && r.confidence > 0.0
            && !r.key.root.is_empty()
    );

    let parsed =
        parse_midi(&simple(&[(60.0, 0.0, 480.0), (64.0, 480.0, 480.0), (67.0, 960.0, 480.0)], None)).unwrap();
    let r = midi_to_breakdown(&parsed, "beat grid", None, false, &std);
    let times: Vec<f64> = r.score.notes.iter().map(|n| n.time).collect();
    assert_eq!(times, [0.0, 1.0, 2.0]);
    assert!(r.score.notes.iter().all(|n| (0..=5).contains(&n.string) && n.duration > 0.0));

    let r = breakdown_audio_assist("jam.wav", &[57, 60, 62, 64], &std);
    assert!(r.kind == ImportKind::Audio && r.editable && r.confidence < 0.6);
    assert!(english(&r.warnings).iter().any(|w| w.contains("assist")));

    assert!(estimate_note_confidence(&[], None, None) < 0.2);
    let melody = [60, 62, 64, 65, 67, 69, 71, 72];
    let noise: Vec<i32> = (0..200).map(|i| 40 + i % 48).collect();
    let m = estimate_note_confidence(&melody, None, Some(ConfidenceSource::Midi));
    assert!(m > 0.7 && estimate_note_confidence(&noise, Some(0.2), Some(ConfidenceSource::Audio)) < m);
    assert!(estimate_note_confidence(&melody, Some(0.9), Some(ConfidenceSource::Audio)) <= 0.82);

    let event = |fret, start_beat| TabEvent {
        string: 5,
        fret,
        midi: 64,
        start_beat,
        duration_beats: 1.0,
        ..TabEvent::default()
    };
    let ascii = tab_to_ascii(&[event(0, 0.0), event(3, 2.0)], 1, Some(4), Some(2));
    let e = ascii.lines().find(|l| l.starts_with("e|")).unwrap();
    let body = &e[2..e.len() - 1];
    assert_eq!(body.len(), 16);
    assert!(body.find('3').unwrap() > body.find('0').unwrap() + 2);
    assert!(ascii.contains("E|"));

    let b = analyze_notes(
        &[60, 64, 67],
        Some("waltz"),
        AnalyzeOpts { tempo_bpm: Some(90.0), time_sig: Some([3.0, 4.0]) },
        &std,
    );
    assert_eq!((b.time_sig, b.tempo_bpm, b.score.time_sig), (Some([3, 4]), 90.0, Some([3, 4])));

    let r = breakdown_guitar_pro(&[], "empty.gp", &std);
    assert!(r.kind == ImportKind::GuitarPro && r.editable && !r.tab.is_empty() && r.is_placeholder);
    let prose: Vec<String> = english(&r.warnings).into_iter().chain(english(&r.explanation)).collect();
    assert!(prose.iter().any(|t| t.contains("MIDI") || t.contains("placeholder")));

    // Tempo maps: a change at the second note's tick, then a speed-up mid-file.
    let warped = |bpm0: f64, change: (i64, f64), second: i64| {
        let note = |pitch, start_tick| MidiNote {
            pitch,
            start_tick,
            duration_ticks: 480,
            velocity: 80,
            channel: 0,
            track: 0,
        };
        let parsed = MidiParseResult {
            format: 0,
            ticks_per_quarter: 480,
            track_count: 1,
            notes: vec![note(60, 0), note(64, second)],
            tempo_bpm: bpm0,
            tempo_map: serde_json::from_value(
                json!([{ "tick": 0, "bpm": bpm0 }, { "tick": change.0, "bpm": change.1 }]),
            )
            .unwrap(),
            has_tempo_changes: true,
            time_signature: TimeSignature { numerator: 4, denominator: 4 },
            pitch_classes: vec![0, 4],
            smpte_division: false,
        };
        midi_to_breakdown(&parsed, "tempo map", None, false, &std)
    };
    let r = warped(100.0, (480, 140.0), 480);
    assert_eq!(r.tempo_bpm, 100.0);
    assert!(english(&r.warnings).iter().any(|w| w.contains("multiple tempos")));
    assert!((r.score.notes[1].time - 1.0).abs() < 1e-9);
    let r = warped(60.0, (480, 120.0), 960);
    assert!((r.score.notes[1].time - 1.5).abs() < 1e-9);

    for t in 0..=5 {
        assert_eq!(display_string_to_theory(theory_string_to_display(t)), t);
        assert_eq!(assert_theory_string(f64::from(t), "string"), Ok(t));
        assert_eq!(assert_display_string(f64::from(t), "string"), Ok(t));
    }
    assert!(assert_theory_string(-1.0, "string").unwrap_err().contains("theory string"));
    assert!(assert_display_string(6.0, "string").unwrap_err().contains("display string"));

    // Drop D: low D2 is the open low string.
    let drop_d = ImportSettings { tuning: tuning_preset("drop_d").unwrap().midi, ..std };
    let r = midi_bytes_to_guitar_tabs(
        &simple(&[(38.0, 0.0, 480.0)], Some(100.0)),
        "drop-d.mid",
        MidiTabsExtra::default(),
        &drop_d,
    )
    .unwrap();
    let low = r.tab.iter().find(|n| n.midi == 38).unwrap();
    assert_eq!((low.string, low.fret), (0, 0));

    let r = midi_bytes_to_guitar_tabs(
        &simple(&[(60.0, 0.0, 480.0), (64.0, 480.0, 480.0)], Some(88.0)),
        "tempo-truth.mid",
        MidiTabsExtra::default(),
        &std,
    )
    .unwrap();
    assert_eq!((r.tempo_bpm, r.score.tempo), (88.0, Some(88.0)));

    for ext in ["mp3", "wav", "m4a", "ogg", "flac", "webm", "aiff", "caf", "wma", "opus", "aac"] {
        assert!(AUDIO_EXTENSIONS.contains(&ext));
    }
    assert!(AUDIO_FORMATS_LABEL.contains("CAF") && AUDIO_FORMATS_LABEL.contains("WMA"));
    for token in [".mp3", ".wav", ".mid", ".musicxml", ".mxl", ".gp5", ".gpx", ".gpif", ".grtab", "audio/*"] {
        assert!(UPLOAD_ACCEPT.contains(token));
    }
    assert!(is_audio_upload("song.mp3", None) && is_audio_upload("clip.CAF", None));
    assert!(is_audio_upload("x.bin", Some("audio/mpeg")) && !is_audio_upload("tab.mid", None));
}

/// The audio path end to end on a synthetic melody: what the converter gives, as tabs.
#[test]
fn audio_files_convert_to_tabs() {
    let tones: Vec<Tone> = [220.0, 246.94, 261.63, 293.66]
        .iter()
        .enumerate()
        .map(|(i, &hz)| Tone { hz, start_sec: 0.1 + i as f64 * 0.4, duration_sec: 0.35 })
        .collect();
    let sr = 16000.0;
    let pcm = synthesize_tone_pcm(&tones, sr, None);
    let opts = ConvertOpts { pitch_engine: PitchEngine::Autocorr, ..ConvertOpts::default() };
    let s = ImportSettings::default();
    let mut stages = Vec::new();
    let got = convert_audio_to_guitar_tabs(
        "melody.wav",
        || Ok(DecodedAudio { channels: vec![pcm.clone()], sample_rate: sr }),
        &opts,
        &s,
        &mut |stage, m| stages.push((stage, m)),
    );
    let direct = convert_decoded(&[&pcm], sr, &opts, &mut |_, _| {});
    assert!(!direct.notes.is_empty());
    assert_eq!(got, audio_midi_to_breakdown(&direct, "melody.wav", &s).unwrap());
    assert_eq!(got.kind, ImportKind::Audio);
    assert!(!got.tab.is_empty() && got.midi_bytes.is_some());
    let first = stages.iter().position(|(st, _)| *st == ConvertStage::AudioToMidi).unwrap();
    assert_eq!(stages[0].0, ConvertStage::Decode);
    assert_eq!(stages[first + 1].1.english(), "2/3 Decoding audio… (2%)");
    assert_eq!(stages.iter().rev().nth(1).unwrap().0, ConvertStage::MidiToTabs);
    assert_eq!(stages.last().unwrap(), &(ConvertStage::Done, got.status_message.clone().unwrap()));
    // A translatable message inside another keeps its own key.
    let step = &stages[first + 1].1;
    assert_eq!((step.key, step.nested[0].1.key), ("2/3 {message} ({pct}%)", "Decoding audio…"));
}

#[test]
fn hostile_input_does_not_panic() {
    let s = ImportSettings {
        tuning: sanitize_tuning(Some(&[0.0, 127.0, 1e9, -5.0, 64.0, 64.0][..])),
        prefer_position: FretPositionPrefer::Open,
    };
    let extremes = [i32::MIN, i32::MAX, -1, 0, 127, 128, 1000];
    analyze_notes(
        &extremes,
        None,
        AnalyzeOpts { tempo_bpm: Some(f64::INFINITY), time_sig: Some([f64::NAN, -1e300]) },
        &s,
    );
    estimate_note_confidence(&extremes, Some(f64::NAN), Some(ConfidenceSource::Audio));
    let event = |string, fret, start_beat| TabEvent {
        string,
        fret,
        midi: 0,
        start_beat,
        duration_beats: f64::NAN,
        ..TabEvent::default()
    };
    tab_to_ascii(
        &[event(i32::MIN, i32::MAX, f64::NAN), event(i32::MAX, i32::MIN, 1e300), event(2, 3, -0.0)],
        3,
        Some(i32::MIN),
        Some(i32::MAX),
    );
    let _ = assert_theory_string(f64::NAN, "string");
    let _ = assert_display_string(f64::INFINITY, "string");
    let mut seed = 7u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 24) as u8
    };
    let midi = simple(&[(60.0, 0.0, 480.0), (64.0, 0.0, 480.0), (67.0, 480.0, 960.0)], Some(90.0));
    let xml = br#"<?xml version="1.0"?><score-partwise><part id="P1"><measure><attributes><divisions>0</divisions><key><fifths>99</fifths></key></attributes><note><pitch><step>C</step><octave>9</octave></pitch><duration>0</duration></note></measure></part></score-partwise>"#;
    for (name, base) in [
        ("a.mid", &midi[..]),
        ("b.xml", &xml[..]),
        ("c.gp", &xml[..]),
        ("d.gpx", &b"PK\x03\x04"[..]),
        ("e.txt", &midi[..]),
        ("f.mp3", &midi[..]),
    ] {
        for round in 0..60 {
            let mut data = base.to_vec();
            for _ in 0..=round % 7 {
                if data.is_empty() {
                    break;
                }
                let at = usize::from(next()) * data.len() / 256;
                match next() % 3 {
                    0 => data[at] = next(),
                    1 => data.truncate(at),
                    _ => data.insert(at, next()),
                }
            }
            let _ = breakdown_file(
                name,
                Some("audio/ogg"),
                &data,
                |_| Err(Msg::new("x")),
                &ConvertOpts::default(),
                &s,
                &mut |_, _| {},
            );
        }
    }
    let empty = AudioToMidiResult {
        notes: Vec::new(),
        tempo_bpm: f64::NAN,
        detected_tempo_bpm: f64::INFINITY,
        duration_sec: -1.0,
        sample_rate: 0.0,
        warnings: Vec::new(),
        analyzed_sec: f64::NAN,
        trim_sec: 0.0,
    };
    audio_midi_to_breakdown(&empty, "", &s).unwrap();
}
