//! The player's own converted tabs and their export formats (`src/lib/userTabs.ts`).
//!
//! Timestamps are ISO 8601 strings the caller passes in; "downloads" come back as
//! [`ExportFile`]s for the interface to write.

use serde::Serialize;
use serde_json::Value;

use crate::Msg;
use crate::data::{LibraryItem, LibraryKind, SkillLevel, TabMeasure, TabNote as MeasureNote, TabSong};
use crate::js;
use crate::midi::{BuildMidiOptions, SimpleNote, build_simple_midi};
use crate::score::{ImportKind, RemedyBreakdown, TabNote, TabScore};
use crate::tab_score::tab_song_to_score;
use crate::theory::{FretPositionPrefer, STANDARD_TUNING};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserTab {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub source_kind: ImportKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_label: Option<String>,
    pub tempo_bpm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    pub tab: TabSong,
    pub score: TabScore,
    /// The converted file's MIDI, kept for provenance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub midi_base64: Option<String>,
    pub tags: Vec<String>,
}

/// A file for the interface to save.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportFile {
    pub name: String,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

const BEATS_PER_MEASURE: u32 = 4;
/// Titles used where a source names none (catalog keys).
const CONVERTED_TAB: &str = "Converted tab";
const UNTITLED_TAB: &str = "Untitled tab";
// shortcut: a score reaching past this many bars (a broken import) is cut off here.
const MAX_MEASURES: i64 = 20_000;
/// The longest bar read from a file or drawn as text.
const MAX_BEATS_PER_MEASURE: u32 = 64;

fn slug_id(title: &str, random: &str) -> String {
    let mut base = String::new();
    for c in js::strip_extension(&title.to_lowercase()).chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            base.push(c);
        } else if !base.ends_with('-') {
            base.push('-');
        }
    }
    let base = base.strip_prefix('-').unwrap_or(&base);
    let base: String = base.strip_suffix('-').unwrap_or(base).chars().take(40).collect();
    let base = if base.is_empty() { "tab" } else { &base };
    format!("user-{base}-{random}")
}

fn normalize_time_sig(time_sig: Option<[u32; 2]>) -> [u32; 2] {
    time_sig.unwrap_or([4, 4]).map(|n| if n == 0 { 4 } else { n.min(16) })
}

/// The meter an import states, if it states one.
fn import_time_sig(time_sig: Option<[u32; 2]>) -> Option<[u32; 2]> {
    time_sig.map(|t| t.map(|n| if n == 0 { 4 } else { n }))
}

fn non_zero(n: f64) -> Option<f64> {
    (n != 0.0 && !n.is_nan()).then_some(n)
}

fn non_empty(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

/// A note placed on the timeline, in the library's display-string terms.
struct Placed {
    string: i32,
    fret: i32,
    start: f64,
    duration: f64,
}

/// Cuts notes ordered by onset into bars, from the bar of the first one.
fn measures_of(notes: &[Placed], beats_per: f64) -> Vec<TabMeasure> {
    let Some(head) = notes.first() else { return vec![TabMeasure::default()] };
    let bar = |beat: f64| (beat / beats_per).floor() as i64;
    let first = bar(head.start).max(0);
    let end = notes.iter().map(|n| n.start + non_zero(n.duration).unwrap_or(0.0)).fold(0.0, f64::max);
    let last = bar((end - 1e-9).max(0.0)).max(first).min(first.saturating_add(MAX_MEASURES - 1));
    (first..=last)
        .map(|m| {
            let from = m as f64 * beats_per;
            let low = notes.partition_point(|n| n.start + 1e-9 < from);
            let high = notes.partition_point(|n| n.start < from + beats_per - 1e-9);
            let inside = notes.get(low..high).unwrap_or_default();
            TabMeasure {
                notes: inside
                    .iter()
                    .map(|n| MeasureNote {
                        string: n.string.clamp(0, 5) as u8,
                        fret: n.fret.max(0),
                        duration: Some(non_zero(n.duration).unwrap_or(1.0).max(0.125)),
                        start: Some((n.start - from).max(0.0)),
                    })
                    .collect(),
            }
        })
        .collect()
}

/// A timed score as a measure tab. Options left out come from the score; a known meter is
/// never silently replaced by 4/4.
pub fn score_to_tab_song(
    score: &TabScore,
    title: Option<&str>,
    tempo: Option<f64>,
    time_sig: Option<[u32; 2]>,
) -> TabSong {
    let tempo = tempo.or(score.tempo).unwrap_or(100.0);
    let title = title.or(score.title.as_deref()).unwrap_or(CONVERTED_TAB).to_owned();
    let time_sig = normalize_time_sig(time_sig.or(score.time_sig));
    let mut notes: Vec<Placed> = score
        .notes
        .iter()
        .map(|n| Placed { string: n.string, fret: n.fret, start: n.time, duration: n.duration })
        .collect();
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.string.cmp(&b.string)));
    let measures = measures_of(&notes, f64::from(time_sig[0]));
    TabSong { title, tempo, time_sig, measures, tuning: None }
}

pub fn breakdown_to_tab_song(b: &RemedyBreakdown) -> TabSong {
    let tempo = non_zero(b.tempo_bpm).or(b.score.tempo.and_then(non_zero)).unwrap_or(100.0);
    let title = non_empty(&b.title).unwrap_or(CONVERTED_TAB).to_owned();
    let time_sig = import_time_sig(b.time_sig).unwrap_or([4, 4]);
    if !b.tab.is_empty() {
        let mut events: Vec<_> = b.tab.iter().collect();
        events.sort_by(|a, c| a.start_beat.total_cmp(&c.start_beat).then(a.string.cmp(&c.string)));
        let notes: Vec<Placed> = events
            .into_iter()
            .map(|e| Placed {
                // Events count strings from low E; the library from high e.
                string: 5i32.saturating_sub(e.string),
                fret: e.fret,
                start: e.start_beat,
                duration: e.duration_beats,
            })
            .collect();
        let measures = measures_of(&notes, f64::from(time_sig[0].max(1)));
        return TabSong { title, tempo, time_sig, measures, tuning: None };
    }
    score_to_tab_song(&b.score, Some(&title), Some(tempo), Some(time_sig))
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut group = [0u8; 4];
        group[1..=chunk.len()].copy_from_slice(chunk);
        let word = u32::from_be_bytes(group);
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(char::from(BASE64[(word >> (18 - 6 * k) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `atob`: whitespace is ignored and padding optional; anything else off is `None`.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut data = clean.as_slice();
    if data.len().is_multiple_of(4) {
        data = data.strip_suffix(b"==").or_else(|| data.strip_suffix(b"=")).unwrap_or(data);
    }
    if data.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let (mut word, mut bits) = (0u32, 0);
    for &c in data {
        let value = BASE64.iter().position(|&a| a == c)? as u32;
        word = (word << 6 | value) & 0xff_ffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((word >> bits) as u8);
        }
    }
    Some(out)
}

/// A savable tab from an import, or `None` for placeholders and empty results.
/// `random` makes the new id unique (the shipped app used 8 characters of a UUID) and is
/// unused when `id` is given.
pub fn breakdown_to_user_tab(
    b: &RemedyBreakdown,
    source_name: Option<&str>,
    id: Option<&str>,
    random: &str,
    now: &str,
) -> Option<UserTab> {
    if b.is_placeholder {
        return None;
    }
    let notes = if b.score.notes.is_empty() { &b.tab_notes } else { &b.score.notes };
    if notes.is_empty() && b.tab.is_empty() {
        return None;
    }
    let tab = breakdown_to_tab_song(b);
    let time_sig =
        import_time_sig(b.time_sig).or_else(|| import_time_sig(b.score.time_sig)).unwrap_or(tab.time_sig);
    let key = || b.score.key.clone().filter(|k| !k.is_empty()).or_else(|| Some(b.key_label.clone()));
    let score = if b.score.notes.is_empty() {
        TabScore {
            title: Some(b.title.clone()),
            tempo: Some(non_zero(b.tempo_bpm).unwrap_or(100.0)),
            key: Some(b.key_label.clone()),
            strings: Some(6),
            time_sig: Some(time_sig),
            notes: notes.clone(),
            prefer_position: None,
        }
    } else {
        TabScore {
            title: Some(b.title.clone()),
            tempo: non_zero(b.tempo_bpm).or(b.score.tempo),
            time_sig: b.score.time_sig.or(Some(time_sig)),
            key: key(),
            ..b.score.clone()
        }
    };
    let name = source_name.and_then(non_empty);
    let title = non_empty(&b.title).or(name);
    let mut tags = vec!["user".to_owned(), "converted".to_owned(), b.kind.id().to_owned()];
    if b.kind == ImportKind::Audio {
        tags.push("mp3-to-midi".to_owned());
    }
    Some(UserTab {
        id: id.map_or_else(|| slug_id(title.unwrap_or("tab"), random), str::to_owned),
        title: title.unwrap_or(CONVERTED_TAB).to_owned(),
        created_at: now.to_owned(),
        updated_at: now.to_owned(),
        source_kind: b.kind,
        source_name: source_name.map(str::to_owned),
        key_label: Some(b.key_label.clone()),
        tempo_bpm: non_zero(b.tempo_bpm).or(score.tempo.and_then(non_zero)).unwrap_or(100.0),
        confidence: Some(b.confidence),
        tab,
        score,
        midi_base64: b.midi_bytes.as_deref().map(base64_encode),
        tags,
    })
}

/// The `.grtab.json` document.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrTabFile<'a> {
    pub format: &'static str,
    pub version: u32,
    pub exported_at: &'a str,
    pub tab: &'a UserTab,
}

pub fn user_tab_to_export_payload<'a>(tab: &'a UserTab, now: &'a str) -> GrTabFile<'a> {
    GrTabFile { format: "guitar-remedy-tab", version: 1, exported_at: now, tab }
}

/// A safe file stem from `filename`, else the title.
fn file_stem(tab: &UserTab, filename: Option<&str>) -> String {
    let chosen = filename.and_then(non_empty).or_else(|| non_empty(&tab.title)).unwrap_or("tab");
    let mut out = String::new();
    let mut gap = false;
    for c in chosen.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
            gap = false;
        } else if !gap {
            out.push('_');
            gap = true;
        }
    }
    out.truncate(48);
    out
}

fn with_suffix(stem: String, suffix: &str) -> String {
    if stem.ends_with(suffix) { stem } else { stem + suffix }
}

pub fn user_tab_file(tab: &UserTab, filename: Option<&str>, now: &str) -> ExportFile {
    // A struct of strings and finite numbers always serializes.
    let bytes = serde_json::to_vec_pretty(&user_tab_to_export_payload(tab, now)).unwrap_or_default();
    ExportFile { name: with_suffix(file_stem(tab, filename), ".grtab.json"), mime: "application/json", bytes }
}

/// ASCII tab, strings e B G D A E; rests stay as dashes at their onsets. `translate` renders
/// the header line (pass [`Msg::english`] for English).
pub fn user_tab_to_ascii(tab: &UserTab, cols_per_beat: u32, translate: impl Fn(&Msg) -> String) -> String {
    let cols_per_beat = cols_per_beat.clamp(1, 8);
    let stated = tab.tab.time_sig[0];
    let beats_per = if stated == 0 { BEATS_PER_MEASURE } else { stated.min(MAX_BEATS_PER_MEASURE) };
    let cols = (beats_per * cols_per_beat).max(cols_per_beat) as usize;
    let mut lines = ["e|", "B|", "G|", "D|", "A|", "E|"].map(str::to_owned);
    for measure in &tab.tab.measures {
        // One cell per subdivision and string; `None` is a rest.
        let mut grid: [Vec<Option<i32>>; 6] = std::array::from_fn(|_| vec![None; cols]);
        let mut ordered: Vec<&MeasureNote> = measure.notes.iter().collect();
        ordered.sort_by(|a, b| {
            let onset = |n: &MeasureNote| n.start.unwrap_or(0.0);
            onset(a).total_cmp(&onset(b)).then(a.string.cmp(&b.string))
        });
        for n in ordered {
            let start = n.start.filter(|s| s.is_finite()).unwrap_or(0.0);
            let col = js::round(start * f64::from(cols_per_beat)).clamp(0.0, (cols - 1) as f64) as usize;
            // The earlier note keeps a shared cell.
            grid[usize::from(n.string.min(5))][col].get_or_insert(n.fret.clamp(0, 24));
        }
        for (line, row) in lines.iter_mut().zip(&grid) {
            for cell in row {
                match cell {
                    Some(fret) => line.push_str(&format!("{fret:->2}")),
                    None => line.push_str("--"),
                }
            }
            line.push('|');
        }
    }
    let meter = format!("{}/{}", tab.tab.time_sig[0], tab.tab.time_sig[1]);
    let tempo =
        translate(&Msg::new("Tempo: {bpm} · {meter}").with("bpm", tab.tempo_bpm).with("meter", meter));
    let key = tab.key_label.as_deref().and_then(non_empty).map_or(String::new(), |k| format!(" · {k}"));
    format!("{}\n{tempo}{key}\n\n{}\n", tab.title, lines.join("\n"))
}

pub fn ascii_tab_file(
    tab: &UserTab,
    filename: Option<&str>,
    translate: impl Fn(&Msg) -> String,
) -> ExportFile {
    ExportFile {
        name: file_stem(tab, filename) + ".txt",
        mime: "text/plain",
        bytes: user_tab_to_ascii(tab, 2, translate).into_bytes(),
    }
}

const EXPORT_TICKS_PER_QUARTER: u16 = 480;

/// MIDI for a tab, always rebuilt from its current score (the stored convert is only used
/// when the score is empty), with tempo and meter embedded.
pub fn user_tab_to_midi_bytes(tab: &UserTab) -> Vec<u8> {
    let tempo = non_zero(tab.tempo_bpm).or(tab.score.tempo.and_then(non_zero)).unwrap_or(100.0);
    let tempo = js::round(tempo).clamp(20.0, 400.0);
    let tpq = f64::from(EXPORT_TICKS_PER_QUARTER);
    let notes: Vec<SimpleNote> = tab
        .score
        .notes
        .iter()
        .filter_map(|n| n.midi.filter(|m| *m > 0).map(|m| (n, m)))
        .map(|(n, midi)| SimpleNote {
            pitch: f64::from(midi),
            start: js::round(non_zero(n.time).unwrap_or(0.0) * tpq).max(0.0),
            duration: js::round(non_zero(n.duration).unwrap_or(1.0) * tpq).max(1.0),
            velocity: Some(80.0),
        })
        .collect();
    if notes.is_empty()
        && let Some(stored) = tab.midi_base64.as_deref().and_then(non_empty).and_then(base64_decode)
    {
        return stored;
    }
    let opts = BuildMidiOptions {
        ticks_per_quarter: Some(EXPORT_TICKS_PER_QUARTER),
        tempo_bpm: Some(tempo),
        time_sig: Some(tab.score.time_sig.unwrap_or(tab.tab.time_sig)),
    };
    build_simple_midi(&notes, opts)
}

pub fn user_tab_midi_file(tab: &UserTab, filename: Option<&str>) -> ExportFile {
    ExportFile {
        name: with_suffix(file_stem(tab, filename), ".mid"),
        mime: "audio/midi",
        bytes: user_tab_to_midi_bytes(tab),
    }
}

// Untrusted files are read value by value: a bad field falls back, it never rejects or panics.

fn string_of(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_owned)
}

fn number_of(v: &Value, key: &str) -> Option<f64> {
    v.get(key)?.as_f64()
}

fn int_of(v: &Value, key: &str) -> Option<i32> {
    number_of(v, key).map(js::round_i32)
}

fn list_of<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn time_sig_of(v: &Value) -> Option<[u32; 2]> {
    let list = list_of(v, "timeSig");
    let part = |i: usize| {
        let n = list.get(i)?.as_f64().map_or(0.0, js::round);
        Some(if n == 0.0 { 4 } else { n.clamp(1.0, f64::from(MAX_BEATS_PER_MEASURE)) as u32 })
    };
    Some([part(0)?, part(1)?])
}

fn tab_song_of(v: &Value) -> TabSong {
    let measure = |m: &Value| TabMeasure {
        notes: list_of(m, "notes")
            .iter()
            .filter(|n| n.is_object())
            .map(|n| MeasureNote {
                string: int_of(n, "string").unwrap_or(0).clamp(0, 5) as u8,
                fret: int_of(n, "fret").unwrap_or(0).max(0),
                duration: number_of(n, "duration"),
                start: number_of(n, "start"),
            })
            .collect(),
    };
    TabSong {
        title: string_of(v, "title").unwrap_or_default(),
        tempo: number_of(v, "tempo").unwrap_or(0.0),
        time_sig: time_sig_of(v).unwrap_or([4, 4]),
        measures: list_of(v, "measures").iter().map(measure).collect(),
        tuning: v
            .get("tuning")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_f64).map(js::round_i32).collect()),
    }
}

fn tab_score_of(v: &Value) -> TabScore {
    let field = |n: &Value, key: &str| n.get(key).cloned().unwrap_or(Value::Null);
    let note = |n: &Value| TabNote {
        string: int_of(n, "string").unwrap_or(0),
        fret: int_of(n, "fret").unwrap_or(0),
        time: number_of(n, "time").unwrap_or(0.0),
        duration: number_of(n, "duration").unwrap_or(1.0),
        midi: int_of(n, "midi"),
        confidence: number_of(n, "confidence"),
        articulation: serde_json::from_value(field(n, "articulation")).ok(),
        bend_target: int_of(n, "bendTarget"),
    };
    TabScore {
        title: string_of(v, "title"),
        tempo: number_of(v, "tempo"),
        key: string_of(v, "key"),
        strings: int_of(v, "strings").and_then(|n| u32::try_from(n).ok()),
        time_sig: time_sig_of(v),
        notes: list_of(v, "notes").iter().filter(|n| n.is_object()).map(note).collect(),
        prefer_position: serde_json::from_value::<FretPositionPrefer>(field(v, "preferPosition")).ok(),
    }
}

/// Fills in what hand-made or older `.grtab.json` files leave out; `None` without an id and
/// a tab body.
pub fn normalize_user_tab(raw: &Value, now: &str) -> Option<UserTab> {
    let id = string_of(raw, "id").filter(|id| !id.trim().is_empty())?;
    let body = raw.get("tab")?;
    body.get("measures")?.as_array()?;
    let tab = tab_song_of(body);
    let named = |s: String| (!s.trim().is_empty()).then_some(s);
    let title = string_of(raw, "title")
        .and_then(named)
        .or_else(|| named(tab.title.clone()))
        .unwrap_or_else(|| UNTITLED_TAB.to_owned());
    let tempo_bpm = number_of(raw, "tempoBpm")
        .filter(|t| *t > 0.0)
        .or(Some(tab.tempo).filter(|t| *t > 0.0))
        .unwrap_or(100.0);
    let score = match raw.get("score").filter(|s| s.get("notes").is_some_and(Value::is_array)) {
        Some(score) => tab_score_of(score),
        None => tab_song_to_score(&tab, &STANDARD_TUNING),
    };
    let stamp = |key| string_of(raw, key).filter(|s| !s.is_empty()).unwrap_or_else(|| now.to_owned());
    let source_kind = match raw.get("sourceKind") {
        None | Some(Value::Null) => ImportKind::Midi,
        Some(kind) => serde_json::from_value(kind.clone()).unwrap_or(ImportKind::Unknown),
    };
    Some(UserTab {
        id,
        title,
        created_at: stamp("createdAt"),
        updated_at: stamp("updatedAt"),
        source_kind,
        source_name: string_of(raw, "sourceName"),
        key_label: string_of(raw, "keyLabel"),
        tempo_bpm,
        confidence: number_of(raw, "confidence"),
        tab,
        score,
        midi_base64: string_of(raw, "midiBase64"),
        tags: list_of(raw, "tags").iter().filter_map(Value::as_str).map(str::to_owned).collect(),
    })
}

/// A `.grtab.json` export, or a bare tab object.
pub fn parse_imported_tab_file(text: &str, now: &str) -> Option<UserTab> {
    let data: Value = serde_json::from_str(text).ok()?;
    if data.get("format").and_then(Value::as_str) == Some("guitar-remedy-tab") {
        normalize_user_tab(data.get("tab")?, now)
    } else {
        normalize_user_tab(&data, now)
    }
}

/// The stored "Your tabs" list; unreadable entries are left out.
pub fn load_user_tabs(raw: &str, now: &str) -> Vec<UserTab> {
    let Ok(Value::Array(list)) = serde_json::from_str(raw) else { return Vec::new() };
    list.iter().filter_map(|t| normalize_user_tab(t, now)).collect()
}

/// Replaces the tab with the same id, else puts it first.
pub fn upsert_user_tab(tabs: &mut Vec<UserTab>, tab: UserTab, now: &str) {
    match tabs.iter_mut().find(|t| t.id == tab.id) {
        Some(slot) => *slot = UserTab { updated_at: now.to_owned(), ..tab },
        None => tabs.insert(0, tab),
    }
}

pub fn remove_user_tab(tabs: &mut Vec<UserTab>, id: &str) {
    tabs.retain(|t| t.id != id);
}

/// A user tab shown among the library items.
#[derive(Clone, Debug, PartialEq)]
pub struct UserLibraryItem {
    /// Its `description` is the English text of `description` below; `genre` is a key.
    pub item: LibraryItem,
    pub description: Msg,
}

/// `when` is the creation time as the interface formats dates.
pub fn user_tab_to_library_item(tab: &UserTab, when: &str) -> UserLibraryItem {
    let description = Msg::new("Saved {kind} convert · {count} notes · {when}")
        .with("kind", tab.source_kind.id())
        .with("count", score_notes_count(Some(&tab.score)))
        .with("when", when);
    let item = LibraryItem {
        id: tab.id.clone(),
        title: tab.title.clone(),
        kind: LibraryKind::Song,
        skill: SkillLevel::Beginner,
        key: tab.key_label.clone(),
        genre: Some("User convert".to_owned()),
        tags: tab.tags.clone(),
        description: description.english(),
        theory_id: None,
        scale_id: None,
        chords: None,
        tab: Some(tab.tab.clone()),
        open_license: true,
    };
    UserLibraryItem { item, description }
}

/// The player's tabs first, then the built-in items whose ids they don't take.
pub fn merge_library_with_user_tabs(
    builtin: &[LibraryItem],
    user_tabs: &[UserTab],
    when: impl Fn(&UserTab) -> String,
) -> Vec<LibraryItem> {
    let mine = user_tabs.iter().map(|t| user_tab_to_library_item(t, &when(t)).item);
    let rest = builtin.iter().filter(|b| !user_tabs.iter().any(|t| t.id == b.id)).cloned();
    mine.chain(rest).collect()
}

pub fn score_notes_count(score: Option<&TabScore>) -> usize {
    score.map_or(0, |s| s.notes.len())
}

pub fn is_playable_score(score: Option<&TabScore>) -> bool {
    score_notes_count(score) > 0
}
