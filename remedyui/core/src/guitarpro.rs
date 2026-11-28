//! Best-effort Guitar Pro import (`src/lib/guitarpro.ts`): GPIF and zip packages where
//! possible; binary GP3–5 files are detected and answered with an honest placeholder that
//! points at MIDI or MusicXML export.

use std::io::Cursor;

use serde::Serialize;

use crate::Msg;
use crate::js;
use crate::midi::TimeSignature;
use crate::musicxml::{MusicXmlParseResult, parse_music_xml, zip_entry};
use crate::tab_score::open_midi_high_to_low;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum GuitarProSource {
    Gpif,
    GpifZip,
    #[serde(rename = "musicxml-zip")]
    MusicXmlZip,
    BinaryHeader,
    /// Placeholder notes, not a parse: never save them.
    Stub,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuitarProNote {
    pub midi: i32,
    pub start_beat: f64,
    pub duration_beats: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub string: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fret: Option<i32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuitarProParseResult {
    pub title: String,
    pub tempo_bpm: f64,
    /// When the GPIF or the embedded MusicXML says.
    pub time_signature: Option<TimeSignature>,
    pub notes: Vec<GuitarProNote>,
    pub source: GuitarProSource,
    pub version_hint: Option<String>,
    pub warnings: Vec<Msg>,
    pub music_xml: Option<MusicXmlParseResult>,
}

pub const GP_EXPORT_HINT: &str = "For accurate tabs, open the file in Guitar Pro / TuxGuitar and export MIDI or MusicXML, then re-upload here.";

pub fn gp_export_hint() -> Msg {
    Msg::new(GP_EXPORT_HINT)
}

/// More notes than this are not read from one GPIF.
const MAX_NOTES: usize = 2400;

fn looks_like_xml(text: &str) -> bool {
    text.trim_start().starts_with('<')
}

/// The trimmed inside of the first `<tag…>…</tag>`, by the same prefix match as shipped.
fn tag_text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut i = 0;
    loop {
        let a = i + xml[i..].find(&open)?;
        let gt = a + xml[a..].find('>')?;
        if xml.as_bytes()[gt - 1] == b'/' {
            i = gt + 1;
            continue;
        }
        let b = gt + 1 + xml[gt + 1..].find(&close)?;
        return Some(xml[gt + 1..b].trim());
    }
}

/// `tag_text`, with empty content counting as absent.
fn tag_value<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    tag_text(xml, tag).filter(|t| !t.is_empty())
}

/// Calls `f(inner, whole)` for each `<tag…>…</tag>`, case-insensitively.
fn each_block<'a>(xml: &'a str, tag: &str, mut f: impl FnMut(&'a str, &'a str) -> bool) {
    // ASCII lowercasing keeps every byte offset.
    let lower = xml.to_ascii_lowercase();
    let open = format!("<{}", tag.to_ascii_lowercase());
    let close = format!("</{}>", tag.to_ascii_lowercase());
    let mut i = 0;
    while let Some(a) = lower[i..].find(&open).map(|k| i + k) {
        let Some(gt) = lower[a..].find('>').map(|k| a + k) else { return };
        if lower.as_bytes()[gt - 1] == b'/' {
            i = gt + 1;
            continue;
        }
        let Some(b) = lower[gt + 1..].find(&close).map(|k| gt + 1 + k) else { return };
        i = b + close.len();
        if !f(&xml[gt + 1..b], &xml[a..i]) {
            return;
        }
    }
}

fn read_duration_beats(note: &str) -> f64 {
    const KEY: &str = "figure=";
    if let Some(found) = note.to_ascii_lowercase().find(KEY) {
        let rest = &note[found + KEY.len()..];
        if let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\''))
            && let Some(end) = rest[1..].find(quote).filter(|end| *end > 0)
        {
            match js::parse_int(&rest[1..=end]) {
                Some(6) => return 4.0,
                Some(5) => return 2.0,
                Some(4) => return 1.0,
                Some(3) => return 0.5,
                Some(2) => return 0.25,
                Some(1) => return 0.125,
                _ => {}
            }
        }
    }
    match tag_value(note, "duration").and_then(js::parse_float) {
        Some(n) if n > 0.0 && n <= 16.0 => {
            if n >= 8.0 {
                n / 480.0
            } else {
                n
            }
        }
        _ => 1.0,
    }
}

/// A `<step>`/`<octave>` block's pitch. `Some(None)`: it has both but they make no number.
fn midi_from_pitch(inner: &str) -> Option<Option<i64>> {
    let step = tag_value(inner, "step")?;
    let octave = tag_value(inner, "octave")?;
    let pc: i64 = match step.to_uppercase().as_str() {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        "B" => 11,
        _ => return None,
    };
    let mut alter = tag_value(inner, "alter").and_then(js::parse_int).unwrap_or(0);
    let accidental = tag_text(inner, "accidental").unwrap_or("").to_lowercase();
    if accidental.contains("sharp") {
        alter = 1;
    }
    if accidental.contains("flat") {
        alter = -1;
    }
    Some(js::parse_int(octave).map(|o| (o + 1) * 12 + pc + alter))
}

fn midi_from_note(note: &str) -> Option<i64> {
    for tag in ["concertPitch", "pitch"] {
        let mut found = None;
        each_block(note, tag, |inner, _| {
            found = midi_from_pitch(inner);
            found.is_none()
        });
        if let Some(midi) = found {
            // An unreadable pitch is out of range, so the note is passed over.
            return Some(midi.unwrap_or(-1));
        }
    }
    // property name="midi"
    let start = note.to_ascii_lowercase().find("name=\"midi\"")?;
    let window = &note.as_bytes()[start..note.len().min(start + 120)];
    let value = window.split(|b| *b == b'>').skip(1).find_map(|rest| {
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        if !(2..=3).contains(&digits) || rest.get(digits) != Some(&b'<') {
            return None;
        }
        std::str::from_utf8(&rest[..digits]).ok()?.parse::<i64>().ok()
    })?;
    (12..=127).contains(&value).then_some(value)
}

fn meter(numerator: i64, denominator: i64) -> Option<TimeSignature> {
    ((1..=16).contains(&numerator) && (1..=16).contains(&denominator))
        .then_some(TimeSignature { numerator: numerator as u32, denominator: denominator as u32 })
}

/// `^(\d+)\s*/\s*(\d+)`.
fn fraction(text: &str) -> Option<(i64, i64)> {
    let (num, den) = text.trim().split_once('/')?;
    let num = num.trim_end();
    let den = den.trim_start();
    let digit = |c: char| c.is_ascii_digit();
    if num.is_empty() || !num.chars().all(digit) || !den.starts_with(digit) {
        return None;
    }
    Some((js::parse_int(num)?, js::parse_int(den)?))
}

/// Reads a GPIF document. `tuning` (theory order, low E first) supplies the open strings
/// for notes that only give a string and a fret; anything but six strings is standard.
pub fn parse_gpif(xml: &str, tuning: &[i32]) -> GuitarProParseResult {
    let open = open_midi_high_to_low(tuning);
    let mut title = "Guitar Pro import".to_owned();
    if let Some(found) = tag_value(xml, "title").or_else(|| tag_value(xml, "WorkName")) {
        title = found.to_owned();
    } else if let Some(at) = xml.to_ascii_lowercase().find("<score")
        && let Some(gt) = xml[at..].find('>')
        && let Some((_, value)) = xml[at..=at + gt].split_once("title=\"")
        && let Some((value, _)) = value.split_once('"')
        && !value.is_empty()
    {
        title = value.to_owned();
    }

    let tempo_bpm = tag_value(xml, "tempo")
        .and_then(js::parse_int)
        .filter(|n| (40..=280).contains(n))
        .map_or(120.0, |n| n as f64);

    // <time>4/4</time>, or separate numerator and denominator tags.
    let time_signature = tag_value(xml, "time")
        .or_else(|| tag_value(xml, "TimeSignature"))
        .and_then(fraction)
        .and_then(|(n, d)| meter(n, d))
        .or_else(|| {
            let num = tag_value(xml, "numerator").or_else(|| tag_value(xml, "beats"))?;
            let den = tag_value(xml, "denominator")
                .or_else(|| tag_value(xml, "beat-type"))
                .or_else(|| tag_value(xml, "beatValue"))?;
            meter(js::parse_int(num)?, js::parse_int(den)?)
        });

    let mut notes: Vec<GuitarProNote> = Vec::new();
    let mut beat = 0.0;
    each_block(xml, "note", |_, whole| {
        let lower = whole.to_ascii_lowercase();
        let duration = read_duration_beats(whole);
        if lower.contains("<rest") && !lower.contains("<fret") {
            beat += duration;
            return true;
        }
        let number = |tag| {
            tag_value(whole, tag).and_then(js::parse_int).map(|n| n.clamp(-1_000_000, 1_000_000) as i32)
        };
        let (string, fret) = (number("string"), number("fret"));
        let midi = midi_from_note(whole).or_else(|| {
            // GP string 1 = high e … 6 = low E.
            let at = string?.clamp(1, 6) as usize - 1;
            Some(i64::from(open[at]) + i64::from(fret?.max(0)))
        });
        let Some(midi) = midi.filter(|m| (12..=127).contains(m)) else {
            beat += duration * 0.25;
            return true;
        };
        notes.push(GuitarProNote {
            midi: midi as i32,
            start_beat: beat,
            duration_beats: duration.max(0.125),
            string,
            fret,
        });
        beat += duration;
        notes.len() < MAX_NOTES
    });

    let warnings = vec![if notes.is_empty() {
        Msg::new("GPIF contained no readable pitched notes.")
    } else {
        Msg::new(
            "Parsed {count} notes from GPIF (best-effort — complex multi-voice GP may need MIDI/MusicXML export).",
        )
        .with("count", notes.len())
    }];

    GuitarProParseResult {
        title,
        tempo_bpm,
        time_signature,
        notes,
        source: GuitarProSource::Gpif,
        version_hint: None,
        warnings,
        music_xml: None,
    }
}

fn ascii_at(bytes: &[u8], start: usize, len: usize) -> String {
    bytes
        .iter()
        .skip(start)
        .take(len)
        .take_while(|c| **c != 0)
        .map(|&c| if (32..127).contains(&c) { char::from(c) } else { '.' })
        .collect()
}

fn detect_binary_version(bytes: &[u8]) -> Option<String> {
    let head = ascii_at(bytes, 0, 64);
    let upper = head.to_ascii_uppercase();
    if upper.contains("FICHIER GUITARE PRO") || upper.contains("GUITAR PRO") {
        return Some(head.trim().to_owned());
    }
    if bytes.len() > 30 {
        let len = usize::from(bytes[1]);
        if (1..40).contains(&len) {
            let s = ascii_at(bytes, 2, len);
            let lower = s.to_ascii_lowercase();
            if ["guitar", "pro", "fichier"].iter().any(|w| lower.contains(w)) {
                return Some(s.trim().to_owned());
            }
        }
    }
    None
}

/// The placeholder answer: a stand-in melody so the interface still works, marked so it is
/// never saved.
fn placeholder(
    file_name: &str,
    source: GuitarProSource,
    version_hint: Option<String>,
    warnings: Vec<Msg>,
) -> GuitarProParseResult {
    let base = js::strip_extension(file_name);
    let notes = [64, 67, 69, 71, 72, 71, 69, 67]
        .into_iter()
        .enumerate()
        .map(|(i, midi)| GuitarProNote {
            midi,
            start_beat: i as f64,
            duration_beats: 1.0,
            string: None,
            fret: None,
        })
        .collect();
    GuitarProParseResult {
        title: if base.is_empty() { "GP import" } else { base }.to_owned(),
        tempo_bpm: 100.0,
        time_signature: None,
        notes,
        source,
        version_hint,
        warnings,
        music_xml: None,
    }
}

fn embedded(file_name: &str, mx: MusicXmlParseResult, warning: &'static str) -> GuitarProParseResult {
    GuitarProParseResult {
        title: if mx.title.is_empty() { file_name.to_owned() } else { mx.title.clone() },
        tempo_bpm: 120.0,
        time_signature: None,
        notes: Vec::new(),
        source: GuitarProSource::MusicXmlZip,
        version_hint: None,
        warnings: vec![Msg::new(warning)],
        music_xml: Some(mx),
    }
}

/// A zip package's answer, or `None` when it is no readable zip at all.
fn from_zip(bytes: &[u8], file_name: &str, tuning: &[i32]) -> Option<GuitarProParseResult> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let names: Vec<String> =
        (0..archive.len()).filter_map(|i| archive.name_for_index(i).map(str::to_owned)).collect();
    if names.is_empty() {
        return None;
    }
    let find = |suffix: &str| names.iter().find(|n| n.replace('\\', "/").to_lowercase().ends_with(suffix));
    if let Some(name) = find("score.gpif").or_else(|| find(".gpif"))
        && let Some(data) = zip_entry(&mut archive, name)
    {
        let mut parsed = parse_gpif(&String::from_utf8_lossy(&data), tuning);
        if !parsed.notes.is_empty() {
            parsed.source = GuitarProSource::GpifZip;
            parsed.version_hint = Some(format!("zip:{}", name.replace('\\', "/")));
            return Some(parsed);
        }
    }
    if let Some(name) = find(".musicxml").or_else(|| find("score.xml"))
        && let Some(data) = zip_entry(&mut archive, name)
        && let Ok(mx) = parse_music_xml(&String::from_utf8_lossy(&data))
    {
        let mut result = embedded(file_name, mx, "Found MusicXML inside Guitar Pro package.");
        result.version_hint = Some(format!("zip:{}", name.replace('\\', "/")));
        return Some(result);
    }
    Some(placeholder(
        file_name,
        GuitarProSource::Stub,
        Some("zip-package".to_owned()),
        vec![
            Msg::new("Guitar Pro zip package opened but no score.gpif / MusicXML notes were readable."),
            gp_export_hint(),
        ],
    ))
}

/// Imports any Guitar Pro file; it never fails, it degrades to a marked placeholder.
pub fn parse_guitar_pro(bytes: &[u8], file_name: &str, tuning: &[i32]) -> GuitarProParseResult {
    let lower = file_name.to_lowercase();
    if bytes.is_empty() {
        let warnings = vec![Msg::new("Empty Guitar Pro file."), gp_export_hint()];
        return placeholder(file_name, GuitarProSource::Stub, None, warnings);
    }
    // Raw GPIF or XML.
    if lower.ends_with(".gpif") || lower.ends_with(".xml") {
        let text = String::from_utf8_lossy(bytes);
        if looks_like_xml(&text) {
            if (text.contains("score-partwise") || text.contains("score-timewise"))
                && let Ok(mx) = parse_music_xml(&text)
            {
                return embedded(file_name, mx, "Embedded MusicXML detected.");
            }
            let parsed = parse_gpif(&text, tuning);
            if !parsed.notes.is_empty() {
                return parsed;
            }
        }
    }
    // Zip packages (.gpx, .gp7, some .gp).
    let packaged =
        (bytes.starts_with(b"PK") && bytes.len() >= 4) || lower.ends_with(".gpx") || lower.ends_with(".gp7");
    if packaged && let Some(result) = from_zip(bytes, file_name, tuning) {
        return result;
    }
    // Classic binary GP3–5.
    let version = detect_binary_version(bytes);
    if version.is_some() || [".gp3", ".gp4", ".gp5", ".gp"].iter().any(|e| lower.ends_with(e)) {
        let warning = match &version {
            Some(ver) => Msg::new("Detected Guitar Pro binary ({ver}). Full binary decode is not in v1.")
                .with("ver", ver),
            None => Msg::new("Guitar Pro binary format — full decode not in v1."),
        };
        let hint = version.filter(|v| !v.is_empty()).or_else(|| lower.rsplit('.').next().map(str::to_owned));
        return placeholder(file_name, GuitarProSource::BinaryHeader, hint, vec![warning, gp_export_hint()]);
    }
    // Last chance: GPIF text under another name.
    let text = String::from_utf8_lossy(bytes);
    if looks_like_xml(&text) && ["<note", "GPIF", "gpif"].iter().any(|w| text.contains(w)) {
        let parsed = parse_gpif(&text, tuning);
        if !parsed.notes.is_empty() {
            return parsed;
        }
    }
    let warnings = vec![
        Msg::new(
            "Guitar Pro binary could not be fully decoded in-browser — showing a placeholder melody so the UI still works.",
        ),
        gp_export_hint(),
    ];
    placeholder(file_name, GuitarProSource::Stub, None, warnings)
}

pub fn is_guitar_pro_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".gp", ".gp3", ".gp4", ".gp5", ".gpx", ".gp7", ".gpif"].iter().any(|e| lower.ends_with(e))
}
