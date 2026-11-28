//! Edits to timed tab scores before saving or re-exporting (`src/lib/tabEdit.ts`).
//!
//! The shipped module kept the editor's tuning in a global; here every function that needs
//! it takes it (theory order, low E first; see [`crate::theory::sanitize_tuning`]).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::js;
use crate::score::{Articulation, RemedyBreakdown, TabEvent, TabNote, TabScore};
use crate::tab_score::{clamp_practice_bpm, midi_from_display_string_fret, open_midi_high_to_low};
use crate::theory::{FretPositionPrefer, SequenceOptions, fretting_sequence, smooth_fretting_run};
use crate::user_tabs::{UserTab, score_to_tab_song};

pub fn clamp_string(s: i32) -> i32 {
    s.clamp(0, 5)
}

pub fn clamp_fret(f: i32) -> i32 {
    f.clamp(0, 24)
}

pub fn midi_from_string_fret(string: i32, fret: i32, tuning: &[i32; 6]) -> i32 {
    midi_from_display_string_fret(string, fret, tuning)
}

fn finite_or(x: f64, fallback: f64) -> f64 {
    if x.is_finite() { x } else { fallback }
}

pub fn normalize_note(n: &TabNote, tuning: &[i32; 6]) -> TabNote {
    let string = clamp_string(n.string);
    let fret = clamp_fret(n.fret);
    let midi = n.midi.filter(|m| *m > 0).unwrap_or_else(|| midi_from_string_fret(string, fret, tuning));
    TabNote {
        string,
        fret,
        time: finite_or(n.time, 0.0).max(0.0),
        duration: finite_or(n.duration, 1.0).max(0.05),
        midi: Some(midi),
        confidence: n.confidence.map(|c| if c.is_finite() { c.clamp(0.0, 1.0) } else { c }),
        articulation: n.articulation,
        bend_target: n.bend_target,
    }
}

fn by_time_then_string(a: &TabNote, b: &TabNote) -> Ordering {
    a.time.total_cmp(&b.time).then(a.string.cmp(&b.string))
}

/// Normalized notes ordered by onset, then string.
pub fn sort_score_notes(notes: &[TabNote], tuning: &[i32; 6]) -> Vec<TabNote> {
    let mut out: Vec<TabNote> = notes.iter().map(|n| normalize_note(n, tuning)).collect();
    out.sort_by(by_time_then_string);
    out
}

fn with_notes(score: &TabScore, notes: Vec<TabNote>) -> TabScore {
    TabScore { notes, ..score.clone() }
}

/// Drops notes below a confidence floor (the shipped default is 0.35).
pub fn drop_low_confidence_notes(score: &TabScore, min_conf: f64, tuning: &[i32; 6]) -> TabScore {
    let mut notes = sort_score_notes(&score.notes, tuning);
    notes.retain(|n| n.confidence.is_none_or(|c| c >= min_conf));
    with_notes(score, notes)
}

/// Keeps the N bars with the highest average confidence.
pub fn keep_strongest_bars(
    score: &TabScore,
    bar_count: usize,
    beats_per_bar: f64,
    tuning: &[i32; 6],
) -> TabScore {
    if score.notes.is_empty() {
        return score.clone();
    }
    let bpb = beats_per_bar.max(1.0);
    let bar_of = |time: f64| (time / bpb).floor() as i64;
    // First-seen order breaks ties, as the shipped map did.
    let mut bars: Vec<(i64, f64, u32)> = Vec::new();
    let mut index = HashMap::new();
    for note in &score.notes {
        let bar = bar_of(note.time);
        let at = *index.entry(bar).or_insert_with(|| {
            bars.push((bar, 0.0, 0));
            bars.len() - 1
        });
        bars[at].1 += note.confidence.unwrap_or(0.5);
        bars[at].2 += 1;
    }
    let mut ranked: Vec<(i64, f64)> =
        bars.iter().map(|&(bar, conf, n)| (bar, conf / f64::from(n.max(1)))).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let keep: HashSet<i64> = ranked.iter().take(bar_count.max(1)).map(|r| r.0).collect();
    let kept: Vec<TabNote> = score.notes.iter().filter(|n| keep.contains(&bar_of(n.time))).cloned().collect();
    with_notes(score, sort_score_notes(&kept, tuning))
}

/// One lead note per onset cluster: the most confident, then the highest.
pub fn lock_lead_mono(score: &TabScore, cluster_beats: f64, tuning: &[i32; 6]) -> TabScore {
    let notes = sort_score_notes(&score.notes, tuning);
    if notes.is_empty() {
        return score.clone();
    }
    let rank = |a: &TabNote, b: &TabNote| {
        let conf = b.confidence.unwrap_or(0.0).total_cmp(&a.confidence.unwrap_or(0.0));
        conf.then(b.midi.unwrap_or(0).cmp(&a.midi.unwrap_or(0)))
    };
    let mut kept = Vec::new();
    let mut start = 0;
    for i in 1..=notes.len() {
        if i == notes.len() || (notes[i].time - notes[i - 1].time).abs() > cluster_beats {
            // `min_by` keeps the first of equals, like the stable sort it replaces.
            kept.extend(notes[start..i].iter().min_by(|a, b| rank(a, b)).cloned());
            start = i;
        }
    }
    with_notes(score, sort_score_notes(&kept, tuning))
}

/// The notes moved to the frets a hand-continuity pass picks for their pitches.
fn re_fretted(notes: &[TabNote], tuning: &[i32; 6], prefer: FretPositionPrefer) -> Vec<TabNote> {
    let midis: Vec<i32> = notes
        .iter()
        .map(|n| n.midi.unwrap_or_else(|| midi_from_string_fret(n.string, n.fret, tuning)))
        .collect();
    let onsets: Vec<f64> = notes.iter().map(|n| n.time).collect();
    let opts = SequenceOptions { onsets: Some(&onsets), onset_eps: None, prefer_position: prefer };
    let run = smooth_fretting_run(&fretting_sequence(&midis, tuning, opts), tuning);
    notes
        .iter()
        .zip(run)
        .map(|(n, f)| {
            let moved = TabNote {
                string: clamp_string(5 - f.string),
                fret: clamp_fret(f.fret),
                midi: Some(f.midi),
                ..n.clone()
            };
            normalize_note(&moved, tuning)
        })
        .collect()
}

/// Re-frets with an open, mid or continuity-only position preference.
pub fn re_fret_score(score: &TabScore, prefer: FretPositionPrefer, tuning: &[i32; 6]) -> TabScore {
    if score.notes.is_empty() {
        return score.clone();
    }
    let notes = sort_score_notes(&re_fretted(&score.notes, tuning, prefer), tuning);
    TabScore { notes, prefer_position: Some(prefer), ..score.clone() }
}

/// The fields of a note to change; `None` leaves a field alone.
#[derive(Clone, Copy, Debug, Default)]
pub struct NotePatch {
    pub string: Option<i32>,
    pub fret: Option<i32>,
    pub time: Option<f64>,
    pub duration: Option<f64>,
    pub midi: Option<i32>,
    pub confidence: Option<f64>,
    pub articulation: Option<Articulation>,
    pub bend_target: Option<i32>,
}

/// A new string or fret recomputes the pitch; a new pitch alone moves to the nearest fret.
pub fn apply_note_patch(note: &TabNote, patch: &NotePatch, tuning: &[i32; 6]) -> TabNote {
    let mut next = TabNote {
        string: patch.string.unwrap_or(note.string),
        fret: patch.fret.unwrap_or(note.fret),
        time: patch.time.unwrap_or(note.time),
        duration: patch.duration.unwrap_or(note.duration),
        midi: patch.midi.or(note.midi),
        confidence: patch.confidence.or(note.confidence),
        articulation: patch.articulation.or(note.articulation),
        bend_target: patch.bend_target.or(note.bend_target),
    };
    let moved = patch.string.is_some() || patch.fret.is_some();
    if moved && patch.midi.is_none() {
        next.midi = Some(midi_from_string_fret(next.string, next.fret, tuning));
    } else if let Some(m) = patch.midi.filter(|_| !moved) {
        let mut best = (0, 0);
        let mut best_dist = i64::MAX;
        for (s, open) in (0..).zip(open_midi_high_to_low(tuning)) {
            let f = m.saturating_sub(open);
            if !(0..=24).contains(&f) {
                continue;
            }
            let from = if note.string == s { note.fret } else { 5 };
            let dist = (i64::from(f) - i64::from(from)).abs();
            if dist < best_dist {
                best_dist = dist;
                best = (s, f);
            }
        }
        (next.string, next.fret) = best;
    }
    normalize_note(&next, tuning)
}

/// Patches one note and says where it lands after re-sorting, so an editor can keep it
/// selected.
pub fn update_score_note_tracked(
    score: &TabScore,
    index: usize,
    patch: &NotePatch,
    tuning: &[i32; 6],
) -> (TabScore, usize) {
    if index >= score.notes.len() {
        return (score.clone(), index);
    }
    let mut tagged: Vec<(TabNote, bool)> = score
        .notes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let note = if i == index { apply_note_patch(n, patch, tuning) } else { n.clone() };
            (normalize_note(&note, tuning), i == index)
        })
        .collect();
    tagged.sort_by(|a, b| by_time_then_string(&a.0, &b.0));
    let at = tagged.iter().position(|t| t.1).unwrap_or(index);
    (with_notes(score, tagged.into_iter().map(|t| t.0).collect()), at)
}

pub fn update_score_note(score: &TabScore, index: usize, patch: &NotePatch, tuning: &[i32; 6]) -> TabScore {
    update_score_note_tracked(score, index, patch, tuning).0
}

pub fn delete_score_note(score: &TabScore, index: usize, tuning: &[i32; 6]) -> TabScore {
    if index >= score.notes.len() {
        return score.clone();
    }
    let mut notes = score.notes.clone();
    notes.remove(index);
    with_notes(score, sort_score_notes(&notes, tuning))
}

/// Adds a note; what the patch leaves out follows the last note.
pub fn insert_score_note(score: &TabScore, note: &NotePatch, tuning: &[i32; 6]) -> TabScore {
    let last = score.notes.last();
    let after_last = || last.map_or(0.0, |n| n.time + if n.duration == 0.0 { 1.0 } else { n.duration });
    let base = TabNote {
        string: note.string.or(last.map(|n| n.string)).unwrap_or(0),
        fret: note.fret.or(last.map(|n| n.fret)).unwrap_or(0),
        time: note.time.unwrap_or_else(after_last),
        duration: note.duration.unwrap_or(1.0),
        midi: note.midi,
        ..TabNote::default()
    };
    let mut notes = score.notes.clone();
    notes.push(normalize_note(&base, tuning));
    with_notes(score, sort_score_notes(&notes, tuning))
}

pub fn set_score_tempo(score: &TabScore, tempo: f64) -> TabScore {
    TabScore { tempo: Some(clamp_practice_bpm(tempo, 100.0)), ..score.clone() }
}

fn non_empty(s: Option<&String>) -> Option<&String> {
    s.filter(|s| !s.is_empty())
}

/// Rebuilds a user tab's measures and score after edits. `now` is an ISO 8601 timestamp.
pub fn apply_score_to_user_tab(tab: &UserTab, score: &TabScore, now: &str) -> UserTab {
    let tempo = score.tempo.unwrap_or(tab.tempo_bpm);
    // The score's meter, then the saved tab's, so waltz and odd meters survive edits.
    let time_sig = score.time_sig.unwrap_or(tab.tab.time_sig);
    let key = non_empty(score.key.as_ref()).or(tab.key_label.as_ref()).cloned();
    let titled = TabScore {
        title: Some(non_empty(score.title.as_ref()).unwrap_or(&tab.title).clone()),
        tempo: Some(tempo),
        key: key.clone(),
        time_sig: Some(time_sig),
        ..score.clone()
    };
    let song = score_to_tab_song(&titled, Some(&tab.title), Some(tempo), Some(time_sig));
    UserTab {
        tempo_bpm: tempo,
        key_label: non_empty(key.as_ref()).or(tab.key_label.as_ref()).cloned(),
        score: titled,
        tab: song,
        updated_at: now.to_owned(),
        ..tab.clone()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CleanUpOptions {
    /// Grid divisions of a whole note (4 = quarter, 16 = sixteenth). Default 8.
    pub grid_divisions: Option<u32>,
    /// Notes shorter than this many beats are dropped. Default 0.12.
    pub min_duration_beats: Option<f64>,
    /// Same-pitch notes within this gap merge. Default 0.12.
    pub merge_gap_beats: Option<f64>,
    /// Leave the frets as they are instead of re-fretting.
    pub keep_frets: bool,
    /// Keeps the earliest notes.
    pub max_notes: Option<usize>,
    pub prefer_position: Option<FretPositionPrefer>,
    pub min_confidence: Option<f64>,
}

/// One-click cleanup of messy audio scores: drop ghosts, quantize, merge, re-fret.
pub fn clean_up_score(score: &TabScore, opts: &CleanUpOptions, tuning: &[i32; 6]) -> TabScore {
    let grid_div = opts.grid_divisions.unwrap_or(8).max(1);
    let min_dur = opts.min_duration_beats.unwrap_or(0.12);
    let merge_gap = opts.merge_gap_beats.unwrap_or(0.12);
    let prefer = opts.prefer_position.or(score.prefer_position).unwrap_or_default();
    let grid = 4.0 / f64::from(grid_div);
    let snap = |t: f64| (js::round(t / grid) * grid).max(0.0);

    let mut merged: Vec<TabNote> = Vec::new();
    for raw in sort_score_notes(&score.notes, tuning) {
        if raw.duration < min_dur * 0.85 {
            continue;
        }
        let unsure =
            |c: f64, min: f64| !matches!(c.partial_cmp(&min), Some(Ordering::Greater | Ordering::Equal));
        if opts.min_confidence.zip(raw.confidence).is_some_and(|(min, c)| unsure(c, min)) {
            continue;
        }
        let snapped = snap(raw.duration);
        let quantized = TabNote {
            time: snap(raw.time),
            duration: if snapped == 0.0 { grid } else { snapped.max(grid) },
            ..raw
        };
        let n = normalize_note(&quantized, tuning);
        if let Some(prev) = merged.last_mut() {
            // Back-to-back same pitch on the same string.
            if prev.midi == n.midi
                && prev.string == n.string
                && n.time <= prev.time + prev.duration + merge_gap
            {
                let end = (prev.time + prev.duration).max(n.time + n.duration);
                prev.duration = (end - prev.time).max(grid);
                continue;
            }
            // Exact time and pitch duplicates.
            if prev.midi == n.midi && (prev.time - n.time).abs() < grid * 0.5 {
                prev.duration = prev.duration.max(n.duration);
                continue;
            }
        }
        merged.push(n);
    }
    let mut notes = merged;
    if !opts.keep_frets && !notes.is_empty() {
        notes = re_fretted(&notes, tuning, prefer);
    }
    if let Some(max) = opts.max_notes {
        notes.truncate(max);
    }
    TabScore {
        notes: sort_score_notes(&notes, tuning),
        tempo: score.tempo.or(Some(100.0)),
        prefer_position: Some(prefer),
        ..score.clone()
    }
}

/// The cleanup run right after audio → MIDI → tabs.
pub fn clean_up_after_convert(score: &TabScore, tuning: &[i32; 6]) -> TabScore {
    let opts = CleanUpOptions {
        min_duration_beats: Some(0.14),
        merge_gap_beats: Some(0.15),
        ..CleanUpOptions::default()
    };
    clean_up_score(score, &opts, tuning)
}

/// Puts an edited score back onto an import.
pub fn apply_score_to_breakdown(b: &RemedyBreakdown, score: &TabScore, tuning: &[i32; 6]) -> RemedyBreakdown {
    let tempo = score.tempo.unwrap_or(b.tempo_bpm);
    let notes = sort_score_notes(&score.notes, tuning);
    let tab = notes
        .iter()
        .map(|n| TabEvent {
            // The fretting engine counts from low E.
            string: 5 - n.string,
            fret: n.fret,
            midi: n.midi.unwrap_or_else(|| midi_from_string_fret(n.string, n.fret, tuning)),
            start_beat: n.time,
            duration_beats: n.duration,
            note_name: String::new(),
            time: Some(n.time),
            duration: Some(n.duration),
        })
        .collect();
    RemedyBreakdown {
        tempo_bpm: tempo,
        tab_notes: notes.clone(),
        tab,
        score: TabScore {
            notes,
            tempo: Some(tempo),
            title: Some(non_empty(score.title.as_ref()).unwrap_or(&b.title).clone()),
            key: Some(non_empty(score.key.as_ref()).unwrap_or(&b.key_label).clone()),
            strings: Some(6),
            ..score.clone()
        },
        editable: true,
        ..b.clone()
    }
}
