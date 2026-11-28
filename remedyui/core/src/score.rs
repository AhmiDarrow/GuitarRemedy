//! The timed-tab and song-import types of `src/lib/breakdown.ts`.
//!
//! A [`TabNote`] here is a note on the timeline (display string, 0 = high e; time and length
//! in beats). The library's measure notes are [`crate::data::TabNote`].

use serde::{Deserialize, Serialize};

use crate::Msg;
use crate::theory::FretPositionPrefer;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportKind {
    #[default]
    Midi,
    MusicXml,
    GuitarPro,
    Audio,
    Unknown,
}

impl ImportKind {
    /// The id the shipped app stored.
    pub fn id(self) -> &'static str {
        match self {
            ImportKind::Midi => "midi",
            ImportKind::MusicXml => "musicxml",
            ImportKind::GuitarPro => "guitarpro",
            ImportKind::Audio => "audio",
            ImportKind::Unknown => "unknown",
        }
    }
}

/// A fretted event: `string` is the theory index (0 = low E).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabEvent {
    pub string: i32,
    pub fret: i32,
    pub midi: i32,
    pub start_beat: f64,
    pub duration_beats: f64,
    pub note_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Articulation {
    #[default]
    None,
    Bend,
    Slide,
    Hammer,
    Pull,
}

/// A note on the timeline: `string` is the display index (0 = high e).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabNote {
    pub string: i32,
    pub fret: i32,
    /// Onset in beats.
    pub time: f64,
    /// Length in beats.
    pub duration: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi: Option<i32>,
    /// 0–1 pitch confidence from audio conversion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub articulation: Option<Articulation>,
    /// Target pitch of a bend or slide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend_target: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabScore {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tempo: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strings: Option<u32>,
    /// Meter as `[numerator, denominator]` when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_sig: Option<[u32; 2]>,
    pub notes: Vec<TabNote>,
    /// The fretting zone of the last convert or clean-up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefer_position: Option<FretPositionPrefer>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakdownKey {
    pub root: String,
    pub scale_id: String,
    pub scale_name: String,
}

/// The result of importing a song. Its prose stays translatable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemedyBreakdown {
    pub kind: ImportKind,
    pub title: String,
    pub tempo_bpm: f64,
    /// Tempo estimated from onsets before any override (audio).
    pub detected_tempo_bpm: Option<f64>,
    pub time_sig: Option<[u32; 2]>,
    pub key: BreakdownKey,
    pub key_label: String,
    pub scale_id: String,
    pub pitch_classes: Vec<i32>,
    pub scale_notes: Vec<String>,
    pub tab: Vec<TabEvent>,
    pub tab_notes: Vec<TabNote>,
    pub explanation: Vec<Msg>,
    pub practice_plan: Vec<Msg>,
    /// 0–1, for ranking and the interface only.
    pub confidence: f64,
    pub editable: bool,
    pub warnings: Vec<Msg>,
    pub score: TabScore,
    /// A Standard MIDI File, when the import has one to offer.
    pub midi_bytes: Option<Vec<u8>>,
    pub status_message: Option<Msg>,
    pub analyzed_sec: Option<f64>,
    pub note_confidences: Option<Vec<f64>>,
    /// The notes are a placeholder, not a real parse: never save these to Your tabs.
    pub is_placeholder: bool,
}
