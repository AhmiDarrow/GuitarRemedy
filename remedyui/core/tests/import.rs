//! Parity with `midi.ts`, `musicxml.ts` and `guitarpro.ts` (`tools/gen-import.ts`), their
//! test cases, compressed scores, and a mutation pass over every reader.

mod common;

use std::io::{Cursor, Write};

use common::*;
use guitar_core::Msg;
use guitar_core::guitarpro::*;
use guitar_core::midi::*;
use guitar_core::musicxml::*;
use guitar_core::theory::STANDARD_TUNING;
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/import.json")).unwrap()
}

#[test]
fn midi_reading_matches() {
    let f = fixture();
    for (n, c) in list(&f["midis"]).iter().enumerate() {
        let data: Vec<u8> = from(&c["data"]);
        let parsed = parse_midi(&data).ok();
        same(&c["parsed"], &parsed, &format!("midi {n}"));
        let Some(p) = parsed else { continue };
        for t in list(&c["seconds"]) {
            let tick = num(&t[0]);
            same(&t[1], ticks_to_seconds(tick, p.ticks_per_quarter, &p.tempo_map), "seconds");
            same(&t[2], ticks_to_beats_warped(tick, p.ticks_per_quarter, &p.tempo_map, 90.0), "beats");
        }
    }
    for c in list(&f["badMidi"]) {
        let data: Vec<u8> = from(&c[0]);
        same(&c[1], parse_midi(&data).ok(), "bad midi");
    }
    for c in list(&f["looseMaps"]) {
        let map: Vec<MidiTempoEvent> = from(&c[0]);
        let ours = [0.0, 480.0, 2000.0].map(|t| ticks_to_seconds(t, 0, &map));
        same(&c[1], ours, "loose tempo map");
    }
}

#[test]
fn midi_writing_matches() {
    for (n, c) in list(&fixture()["built"]).iter().enumerate() {
        let notes: Vec<SimpleNote> = list(&c["notes"])
            .iter()
            .map(|v| SimpleNote {
                pitch: num(&v["pitch"]),
                start: num(&v["start"]),
                duration: num(&v["duration"]),
                velocity: v.get("velocity").map(num),
            })
            .collect();
        let o = &c["opts"];
        let opts = BuildMidiOptions {
            ticks_per_quarter: Some(int(&o["ticksPerQuarter"]) as u16),
            tempo_bpm: o.get("tempoBpm").map(num),
            time_sig: o.get("timeSig").map(from),
        };
        same(&c["out"], build_simple_midi(&notes, opts), &format!("built {n}"));
    }
}

fn demo_xml() -> String {
    let notes = [
        SimpleXmlNote { step: "E", technical: Some((1, 0)), ..Default::default() },
        SimpleXmlNote { step: "F", duration: 2, alter: 1, chord: true, voice: 2, ..Default::default() },
    ];
    build_simple_music_xml("Demo", &notes, 1, Some(132.0))
}

#[test]
fn music_xml_matches() {
    let f = fixture();
    same(&f["demoXml"], demo_xml(), "builder");
    for (n, c) in list(&f["xmls"]).iter().enumerate() {
        let out = parse_music_xml(text(&c[0]));
        if let Err(e) = &out {
            assert_eq!(e, &Msg::new("Invalid MusicXML"));
        }
        same(&c[1], out.ok(), &format!("xml {n}: {}", text(&c[0])));
    }
}

fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in files {
        writer.start_file(*name, opts).unwrap();
        writer.write_all(body.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn compressed_scores_open() {
    let xml = demo_xml();
    let container = r#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="score/a.xml"/></rootfiles></container>"#;
    let named = zipped(&[("META-INF/container.xml", container), ("b.xml", "<bad"), ("score/a.xml", &xml)]);
    assert_eq!(parse_mxl(&named).unwrap(), parse_music_xml(&xml).unwrap());
    let bare = zipped(&[("score.musicxml", &xml)]);
    assert_eq!(parse_mxl(&bare).unwrap().title, "Demo");
    for broken in [b"not a zip".to_vec(), zipped(&[("readme.txt", "x")]), named[..40].to_vec()] {
        assert!(parse_mxl(&broken).is_err());
    }
    // A bomb is refused rather than unpacked.
    let huge = " ".repeat(33 << 20);
    assert!(parse_mxl(&zipped(&[("score.xml", &huge)])).is_err());
}

#[test]
fn absurdly_nested_xml_is_refused() {
    let deep = format!("{}{}", "<a b='>'>".repeat(100_000), "</a>".repeat(100_000));
    assert!(parse_music_xml(&deep).is_err());
    assert!(parse_mxl(&zipped(&[("META-INF/container.xml", &deep), ("s.xml", &deep)])).is_err());
}

/// A result in the shipped shape, its messages in English.
fn shipped_shape(r: &GuitarProParseResult) -> Value {
    json!({
        "title": r.title, "tempoBpm": r.tempo_bpm, "timeSignature": r.time_signature,
        "notes": r.notes, "source": r.source, "versionHint": r.version_hint,
        "warnings": r.warnings.iter().map(Msg::english).collect::<Vec<_>>(),
        "musicXml": r.music_xml,
    })
}

#[test]
fn guitar_pro_matches() {
    let f = fixture();
    for (n, c) in list(&f["gpif"]).iter().enumerate() {
        let tuning: Vec<i32> = from::<Option<Vec<i32>>>(&c["tuning"]).unwrap_or(STANDARD_TUNING.to_vec());
        let out = parse_gpif(text(&c["xml"]), &tuning);
        same(&c["out"], shipped_shape(&out), &format!("gpif {n}: {}", text(&c["xml"])));
    }
    for c in list(&f["gp"]) {
        let data: Vec<u8> = from(&c["data"]);
        let name = text(&c["name"]);
        same(&c["out"], shipped_shape(&parse_guitar_pro(&data, name, &STANDARD_TUNING)), name);
    }
    for c in list(&f["gpNames"]) {
        same(&c[1], is_guitar_pro_name(text(&c[0])), text(&c[0]));
    }
}

#[test]
fn guitar_pro_packages_open() {
    let gpif = "<GPIF><title>Zip</title><note><string>6</string><fret>0</fret></note></GPIF>";
    let drop_d = [38, 45, 50, 55, 59, 64];
    let out = parse_guitar_pro(&zipped(&[("Content/score.gpif", gpif)]), "a.gp", &drop_d);
    assert_eq!((out.source, out.notes[0].midi), (GuitarProSource::GpifZip, 38));
    assert_eq!(out.version_hint.as_deref(), Some("zip:Content/score.gpif"));
    let out = parse_guitar_pro(&zipped(&[("score.xml", &demo_xml())]), "a.gpx", &STANDARD_TUNING);
    assert_eq!((out.source, out.title.as_str()), (GuitarProSource::MusicXmlZip, "Demo"));
    let out = parse_guitar_pro(&zipped(&[("x.bin", "y")]), "a.gp7", &STANDARD_TUNING);
    assert_eq!((out.source, out.version_hint.as_deref()), (GuitarProSource::Stub, Some("zip-package")));
}

#[test]
fn mutated_files_never_panic() {
    let f = fixture();
    let mut seeds: Vec<Vec<u8>> = list(&f["midis"]).iter().take(30).map(|c| from(&c["data"])).collect();
    let texts = list(&f["xmls"]).iter().take(20).map(|c| text(&c[0]));
    seeds.extend(texts.map(|t| t.as_bytes().to_vec()));
    seeds.extend(list(&f["gpif"]).iter().take(20).map(|c| text(&c["xml"]).as_bytes().to_vec()));
    seeds.push(zipped(&[("score.gpif", "<GPIF><note></note></GPIF>"), ("a.musicxml", &demo_xml())]));
    let mut state = 7u64;
    let mut random = move |below: usize| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (state >> 33) as usize % below.max(1)
    };
    const NASTY: [&[u8]; 8] =
        [b"<", b">", b"\xff\xff\xff\xff", b"<note", b"\"", "é♯".as_bytes(), b"name=\"midi\">", b"figure='"];
    for round in 0..6000 {
        let mut data = seeds[round % seeds.len()].clone();
        for _ in 0..=random(6) {
            let at = random(data.len() + 1);
            match random(4) {
                0 => data.truncate(at),
                1 if at < data.len() => data[at] = random(256) as u8,
                2 => drop(data.splice(at..at, NASTY[random(NASTY.len())].iter().copied())),
                _ => data.truncate(data.len() - random(data.len() / 4 + 1)),
            }
        }
        if let Ok(midi) = parse_midi(&data) {
            ticks_to_seconds(1e18, midi.ticks_per_quarter, &midi.tempo_map);
        }
        let as_text = String::from_utf8_lossy(&data);
        let _ = parse_music_xml(&as_text);
        let _ = parse_mxl(&data);
        parse_gpif(&as_text, &STANDARD_TUNING);
        for name in ["f.gpif", "f.gpx", "f.bin"] {
            parse_guitar_pro(&data, name, &STANDARD_TUNING);
        }
    }
}
