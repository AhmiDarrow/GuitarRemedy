//! A small MusicXML note reader for song import (`src/lib/musicxml.ts`), plus the
//! compressed `.mxl` container.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};
use serde::Serialize;

use crate::Msg;
use crate::js;
use crate::midi::TimeSignature;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicXmlNote {
    /// MIDI pitch; `None` is a rest (or a pitch too broken to read).
    pub pitch: Option<i32>,
    /// In MusicXML duration units.
    pub duration: f64,
    pub measure: i32,
    pub voice: i32,
    /// Shares its onset with the note before it in the voice.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub chord: bool,
    /// Onset in quarter-note beats on the voice's own timeline.
    pub start_beat: f64,
    pub duration_beats: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub string: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fret: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyric: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicXmlParseResult {
    /// `Untitled` (a catalog key) when the score names none.
    pub title: String,
    pub notes: Vec<MusicXmlNote>,
    pub pitch_classes: Vec<i32>,
    pub divisions: i32,
    pub key_fifths: i32,
    pub mode: String,
    /// `None`: the caller picks a default (usually 100).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tempo_bpm: Option<f64>,
    pub time_signature: TimeSignature,
}

/// Deeper than any real score; the XML reader recurses once per level.
const MAX_DEPTH: usize = 200;
/// The most a file inside a compressed score or tab package may unpack to.
pub(crate) const MAX_UNPACKED: u64 = 32 << 20;

fn invalid() -> Msg {
    Msg::new("Invalid MusicXML")
}

fn too_deep(xml: &str) -> bool {
    let b = xml.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    let past = |from: usize, end: &str| xml[from..].find(end).map_or(b.len(), |k| from + k + end.len());
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &b[i..];
        if rest.starts_with(b"<!--") {
            i = past(i, "-->");
        } else if rest.starts_with(b"<![CDATA[") {
            i = past(i, "]]>");
        } else if rest.starts_with(b"<?") {
            i = past(i, "?>");
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            i += 2;
        } else {
            // A start tag: find its end, skipping quoted attribute values.
            let mut quote = None;
            let mut j = i + 1;
            while j < b.len() && (quote.is_some() || b[j] != b'>') {
                match quote {
                    Some(q) if b[j] == q => quote = None,
                    None if matches!(b[j], b'"' | b'\'') => quote = Some(b[j]),
                    _ => {}
                }
                j += 1;
            }
            if j < b.len() && b[j - 1] != b'/' {
                depth += 1;
                if depth > MAX_DEPTH {
                    return true;
                }
            }
            i = j + 1;
        }
    }
    false
}

/// `getElementsByTagName`: every descendant element of that name, in document order.
fn elements<'a, 'd>(node: Node<'a, 'd>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'd>> {
    node.descendants().skip(1).filter(move |n| n.is_element() && n.tag_name().name() == tag)
}

fn first<'a, 'd>(node: Node<'a, 'd>, tag: &'static str) -> Option<Node<'a, 'd>> {
    elements(node, tag).next()
}

/// The trimmed text of the first descendant named `tag`, if it has any.
fn text(node: Node<'_, '_>, tag: &'static str) -> Option<String> {
    let all: String =
        first(node, tag)?.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
    let trimmed = all.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn int(node: Node<'_, '_>, tag: &'static str, fallback: &str) -> Option<i32> {
    let value = text(node, tag);
    js::parse_int(value.as_deref().unwrap_or(fallback)).map(|n| n.clamp(-1_000_000, 1_000_000) as i32)
}

fn tempo_value(value: &str) -> Option<f64> {
    js::parse_float(value).filter(|n| (20.0..=400.0).contains(n)).map(js::round)
}

fn sound_tempo(node: Node<'_, '_>) -> Option<f64> {
    elements(node, "sound").filter_map(|s| s.attribute("tempo")).find_map(tempo_value)
}

fn without_doctype(xml: &str) -> String {
    let lower = xml.to_ascii_lowercase();
    if let Some(start) = lower.find("<!doctype")
        && let Some(len) = xml[start..].find('>')
    {
        return format!("{}{}", &xml[..start], &xml[start + len + 1..]);
    }
    xml.to_owned()
}

pub fn parse_music_xml(xml: &str) -> Result<MusicXmlParseResult, Msg> {
    // External DTDs are not read; the body is fine without one.
    let cleaned = without_doctype(xml.trim_start_matches('\u{feff}'));
    if too_deep(&cleaned) {
        return Err(invalid());
    }
    let doc = Document::parse(&cleaned).map_err(|_| invalid())?;
    let root = doc.root_element();
    // `root` itself counts for the document-wide searches below only as a container.
    let title = text(root, "work-title")
        .or_else(|| text(root, "movement-title"))
        .unwrap_or_else(|| "Untitled".to_owned());
    let divisions = int(root, "divisions", "1").filter(|d| *d != 0).unwrap_or(1);
    let key_fifths = int(root, "fifths", "0").unwrap_or(0);
    let mode = text(root, "mode").unwrap_or_else(|| "major".to_owned());

    // The first <time> wins.
    let mut time_signature = TimeSignature { numerator: 4, denominator: 4 };
    if let Some(time) = first(root, "time") {
        if let Some(beats @ 1..=16) = int(time, "beats", "4") {
            time_signature.numerator = beats as u32;
        }
        if let Some(beat_type @ (1 | 2 | 4 | 8 | 16)) = int(time, "beat-type", "4") {
            time_signature.denominator = beat_type as u32;
        }
    }

    // The first <sound tempo="…"/>, else the metronome mark.
    let tempo_bpm = sound_tempo(root).or_else(|| tempo_value(&text(root, "per-minute")?));

    let mut notes = Vec::new();
    let divisions_safe = f64::from(divisions.max(1));
    // Per voice, in quarter-note beats from the start.
    let mut cursor: HashMap<i32, f64> = HashMap::new();
    let mut last_onset: HashMap<i32, f64> = HashMap::new();
    for (index, measure) in elements(root, "measure").enumerate() {
        let measure_number = measure
            .attribute("number")
            .and_then(js::parse_int)
            .map_or(index as i32 + 1, |n| n.clamp(-1_000_000, 1_000_000) as i32);
        for note in elements(measure, "note") {
            let rest = first(note, "rest").is_some();
            let duration = f64::from(int(note, "duration", "0").unwrap_or(0));
            let voice = int(note, "voice", "1").unwrap_or(i32::MIN);
            let chord = first(note, "chord").is_some();
            let duration_beats = duration / divisions_safe;
            let at_cursor = cursor.get(&voice).copied();
            let onset = if chord { last_onset.get(&voice).copied().or(at_cursor) } else { at_cursor };
            let onset = onset.unwrap_or(0.0);
            let (mut pitch, mut string, mut fret) = (None, None, None);
            if !rest {
                if let Some(p) = first(note, "pitch") {
                    let step = match text(p, "step").as_deref().unwrap_or("C") {
                        "C" => Some(0),
                        "D" => Some(2),
                        "E" => Some(4),
                        "F" => Some(5),
                        "G" => Some(7),
                        "A" => Some(9),
                        "B" => Some(11),
                        _ => None,
                    };
                    pitch = (|| Some((int(p, "octave", "4")? + 1) * 12 + step? + int(p, "alter", "0")?))();
                }
                if let Some(technical) = first(note, "technical") {
                    let value = |tag| text(technical, tag).and_then(|_| int(technical, tag, ""));
                    string = value("string");
                    fret = value("fret");
                }
            }
            notes.push(MusicXmlNote {
                pitch,
                duration,
                measure: measure_number,
                voice,
                chord,
                start_beat: onset,
                duration_beats,
                string,
                fret,
                lyric: text(note, "text"),
            });
            last_onset.insert(voice, onset);
            if !chord {
                cursor.insert(voice, onset + duration_beats);
            }
        }
    }

    let mut pitch_classes: Vec<i32> = notes.iter().filter_map(|n| n.pitch).map(|p| p % 12).collect();
    pitch_classes.sort_unstable();
    pitch_classes.dedup();

    Ok(MusicXmlParseResult {
        title,
        notes,
        pitch_classes,
        divisions,
        key_fifths,
        mode,
        tempo_bpm,
        time_signature,
    })
}

/// One file of a zip archive, unless it unpacks to more than [`MAX_UNPACKED`].
pub(crate) fn zip_entry(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let file = archive.by_name(name).ok()?;
    let mut out = Vec::new();
    file.take(MAX_UNPACKED + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= MAX_UNPACKED).then_some(out)
}

/// A compressed score (`.mxl`): the score the container names, else the first XML file
/// outside `META-INF`.
pub fn parse_mxl(bytes: &[u8]) -> Result<MusicXmlParseResult, Msg> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| invalid())?;
    let named = zip_entry(&mut archive, "META-INF/container.xml").and_then(|container| {
        let container = String::from_utf8_lossy(&container);
        let container = without_doctype(container.trim_start_matches('\u{feff}'));
        if too_deep(&container) {
            return None;
        }
        let doc = Document::parse(&container).ok()?;
        first(doc.root_element(), "rootfile")?.attribute("full-path").map(str::to_owned)
    });
    let name = named
        .or_else(|| {
            archive
                .file_names()
                .filter(|n| !n.starts_with("META-INF/"))
                .filter(|n| n.ends_with(".musicxml") || n.ends_with(".xml"))
                .min()
                .map(str::to_owned)
        })
        .ok_or_else(invalid)?;
    let score = zip_entry(&mut archive, &name).ok_or_else(invalid)?;
    parse_music_xml(&String::from_utf8_lossy(&score))
}

#[derive(Clone, Copy, Debug)]
pub struct SimpleXmlNote<'a> {
    pub step: &'a str,
    pub octave: i32,
    pub duration: i32,
    pub alter: i32,
    /// `(string, fret)`.
    pub technical: Option<(i32, i32)>,
    pub chord: bool,
    pub voice: i32,
}

impl Default for SimpleXmlNote<'_> {
    fn default() -> Self {
        Self { step: "C", octave: 4, duration: 1, alter: 0, technical: None, chord: false, voice: 1 }
    }
}

/// A very small MusicXML writer for tests and demos. Text is not escaped.
pub fn build_simple_music_xml(
    title: &str,
    notes: &[SimpleXmlNote<'_>],
    divisions: u32,
    tempo_bpm: Option<f64>,
) -> String {
    let tempo = tempo_bpm.filter(|t| *t > 0.0).map(js::round).map_or(String::new(), |t| {
        format!(
            "<direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{t}</per-minute></metronome></direction-type><sound tempo=\"{t}\"/></direction>"
        )
    });
    let body: String = notes
        .iter()
        .map(|n| {
            let alter = if n.alter == 0 { String::new() } else { format!("<alter>{}</alter>", n.alter) };
            let technical = n.technical.map_or(String::new(), |(s, f)| {
                format!("<technical><string>{s}</string><fret>{f}</fret></technical>")
            });
            let chord = if n.chord { "<chord/>" } else { "" };
            let SimpleXmlNote { step, octave, duration, voice, .. } = n;
            format!(
                "<note>{chord}<pitch><step>{step}</step>{alter}<octave>{octave}</octave></pitch><duration>{duration}</duration><voice>{voice}</voice>{technical}</note>"
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="3.1">
  <work><work-title>{title}</work-title></work>
  <part-list><score-part id="P1"><part-name>Guitar</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes><divisions>{divisions}</divisions><key><fifths>0</fifths><mode>major</mode></key><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
      {tempo}
      {body}
    </measure>
  </part>
</score-partwise>"#
    )
}
