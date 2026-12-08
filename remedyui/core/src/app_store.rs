//! The player's profile and preferences (`src/store/appStore.ts`). Applying `a4` to
//! playback and loading a locale's strings are the caller's.

use serde::{Deserialize, Serialize};

use crate::js;
use crate::lesson_store::add_days;
use crate::persist;
use crate::tab_score::{BPM_DEFAULT, clamp_practice_bpm};
use crate::theory::{STANDARD_TUNING, tuning_preset};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Handedness {
    #[default]
    Right,
    Left,
}

/// How the fretboard and tuner spell pitches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteSpelling {
    #[default]
    Letters,
    Solfege,
    German,
}

/// The shipped UI languages (`i18n/locales.ts`).
pub const LOCALE_IDS: [&str; 11] = ["en", "es", "fr", "de", "pt-BR", "it", "ru", "pl", "ja", "ko", "zh-CN"];

/// The storage key the shipped app used.
pub const STORAGE_KEY: &str = "guitar-remedy-v1";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub display_name: String,
    pub lefty: bool,
    pub handedness: Handedness,
    pub tuning_name: String,
    pub custom_tuning: Vec<i32>,
    pub a4: f64,
    pub show_degrees: bool,
    #[serde(skip_serializing)]
    pub metronome_on: bool,
    pub bpm: f64,
    /// 2–8.
    pub time_signature_beats: u32,
    /// 1 quarter, 2 eighth, 3 triplet, 4 sixteenth.
    pub metronome_subdivision: u32,
    pub metronome_accent: bool,
    /// 0–4.
    pub metronome_count_in_bars: u32,
    pub onboarded: bool,
    pub favorites: Vec<String>,
    pub completed_lessons: Vec<u32>,
    pub current_day: u32,
    pub streak: u32,
    /// `YYYY-MM-DD`.
    pub last_practice_date: Option<String>,
    pub locale: String,
    pub note_spelling: NoteSpelling,
}

impl Default for AppState {
    fn default() -> Self {
        AppState {
            display_name: "Player".to_owned(),
            lefty: false,
            handedness: Handedness::Right,
            tuning_name: "standard".to_owned(),
            custom_tuning: STANDARD_TUNING.to_vec(),
            a4: 440.0,
            show_degrees: true,
            metronome_on: false,
            bpm: BPM_DEFAULT,
            time_signature_beats: 4,
            metronome_subdivision: 1,
            metronome_accent: true,
            metronome_count_in_bars: 1,
            onboarded: false,
            favorites: Vec::new(),
            completed_lessons: Vec::new(),
            current_day: 1,
            streak: 0,
            last_practice_date: None,
            locale: "en".to_owned(),
            note_spelling: NoteSpelling::Letters,
        }
    }
}

/// `Math.round(n) || fallback`, clamped.
fn whole(n: f64, fallback: f64, min: f64, max: f64) -> u32 {
    let n = js::round(n);
    let n = if n == 0.0 || n.is_nan() { fallback } else { n };
    n.clamp(min, max) as u32
}

impl AppState {
    /// Loads a save over the defaults; missing or badly typed fields keep them.
    pub fn from_saved(text: &str) -> Self {
        let saved = persist::load(text);
        let mut s = AppState::default();
        macro_rules! load {
            ($($key:literal => $field:ident),* $(,)?) => {
                $(persist::take(&saved, $key, &mut s.$field);)*
            };
        }
        load!(
            "displayName" => display_name, "lefty" => lefty, "handedness" => handedness,
            "tuningName" => tuning_name, "customTuning" => custom_tuning, "a4" => a4,
            "showDegrees" => show_degrees, "bpm" => bpm,
            "timeSignatureBeats" => time_signature_beats,
            "metronomeSubdivision" => metronome_subdivision,
            "metronomeAccent" => metronome_accent,
            "metronomeCountInBars" => metronome_count_in_bars, "onboarded" => onboarded,
            "favorites" => favorites, "completedLessons" => completed_lessons,
            "currentDay" => current_day, "streak" => streak,
            "lastPracticeDate" => last_practice_date, "noteSpelling" => note_spelling,
        );
        // Older saves had a second onboarding flag.
        s.onboarded |= saved.get("onboardingDone").and_then(serde_json::Value::as_bool).unwrap_or(false);
        let name = s.display_name.trim();
        s.display_name = if name.is_empty() { "Player" } else { name }.to_owned();
        if let Some(locale) = saved.get("locale").and_then(serde_json::Value::as_str) {
            s.set_locale(locale);
        }
        s
    }

    pub fn to_saved(&self) -> String {
        persist::save(self)
    }

    pub fn set_display_name(&mut self, name: &str) {
        self.display_name = if name.is_empty() { "Player" } else { name }.to_owned();
    }

    pub fn set_lefty(&mut self, lefty: bool) {
        self.lefty = lefty;
        self.handedness = if lefty { Handedness::Left } else { Handedness::Right };
    }

    pub fn set_handedness(&mut self, handedness: Handedness) {
        self.handedness = handedness;
        self.lefty = handedness == Handedness::Left;
    }

    pub fn set_tuning_name(&mut self, name: &str) {
        self.tuning_name = name.to_owned();
    }

    /// Six notes select the custom tuning; any other count is ignored.
    pub fn set_custom_tuning(&mut self, notes: &[f64]) {
        if notes.len() != 6 {
            return;
        }
        let midi = |n: &f64| if n.is_nan() { 0 } else { js::round(*n).clamp(0.0, 127.0) as i32 };
        self.custom_tuning = notes.iter().map(midi).collect();
        self.tuning_name = "custom".to_owned();
    }

    /// 400–480 Hz, else 440. Returns the value to tune playback to.
    pub fn set_a4(&mut self, hz: f64) -> f64 {
        self.a4 = if (400.0..=480.0).contains(&hz) { js::round(hz) } else { 440.0 };
        self.a4
    }

    pub fn set_bpm(&mut self, bpm: f64) {
        self.bpm = clamp_practice_bpm(bpm, BPM_DEFAULT);
    }

    pub fn set_time_signature_beats(&mut self, n: f64) {
        self.time_signature_beats = whole(n, 4.0, 2.0, 8.0);
    }

    pub fn set_metronome_subdivision(&mut self, n: u32) {
        self.metronome_subdivision = if (1..=4).contains(&n) { n } else { 1 };
    }

    pub fn set_metronome_count_in_bars(&mut self, n: f64) {
        self.metronome_count_in_bars = whole(n, 0.0, 0.0, 4.0);
    }

    /// Restores tempo, meter, subdivision, accent and count-in; stops the click.
    pub fn reset_metronome_defaults(&mut self) {
        let d = AppState::default();
        self.bpm = d.bpm;
        self.time_signature_beats = d.time_signature_beats;
        self.metronome_subdivision = d.metronome_subdivision;
        self.metronome_accent = d.metronome_accent;
        self.metronome_count_in_bars = d.metronome_count_in_bars;
        self.metronome_on = d.metronome_on;
    }

    pub fn complete_onboarding(&mut self, name: Option<&str>, lefty: Option<bool>) {
        self.onboarded = true;
        if let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) {
            self.display_name = name.to_owned();
        } else if self.display_name.is_empty() {
            self.display_name = "Player".to_owned();
        }
        self.set_lefty(lefty.unwrap_or(self.lefty));
    }

    pub fn toggle_favorite(&mut self, id: &str) {
        match self.favorites.iter().position(|f| f == id) {
            Some(_) => self.favorites.retain(|f| f != id),
            None => self.favorites.push(id.to_owned()),
        }
    }

    pub fn complete_lesson(&mut self, day: u32) {
        if self.completed_lessons.contains(&day) {
            return;
        }
        self.completed_lessons.push(day);
        self.completed_lessons.sort_unstable();
        self.current_day = self.current_day.max(day.saturating_add(1)).min(365);
    }

    /// Takes a completion back (a self-check saved lower than "ready").
    pub fn uncomplete_lesson(&mut self, day: u32) {
        self.completed_lessons.retain(|d| *d != day);
    }

    /// The streak as it stands today: over once a day went by without practice.
    pub fn streak_on(&self, today: &str) -> u32 {
        let last = self.last_practice_date.as_deref();
        let alive = last == Some(today) || (last.is_some() && self.last_practice_date == add_days(today, -1));
        if alive { self.streak } else { 0 }
    }

    pub fn set_current_day(&mut self, day: u32) {
        self.current_day = day.clamp(1, 365);
    }

    /// Switches language; `false` for an unknown or unchanged one (nothing to load).
    pub fn set_locale(&mut self, id: &str) -> bool {
        if !LOCALE_IDS.contains(&id) || id == self.locale {
            return false;
        }
        self.locale = id.to_owned();
        true
    }

    /// Counts today (`YYYY-MM-DD`, local) towards the streak, once.
    pub fn record_practice(&mut self, today: &str) {
        if self.last_practice_date.as_deref() == Some(today) {
            return;
        }
        let followed = self.last_practice_date.is_some() && self.last_practice_date == add_days(today, -1);
        self.streak = if followed { self.streak.saturating_add(1) } else { 1 };
        self.last_practice_date = Some(today.to_owned());
    }

    /// The open strings in use, low E first.
    pub fn tuning(&self) -> [i32; 6] {
        let custom: Option<[i32; 6]> = self.custom_tuning.as_slice().try_into().ok();
        if self.tuning_name == "custom"
            && let Some(custom) = custom
        {
            return custom;
        }
        tuning_preset(&self.tuning_name).map(|t| t.midi).or(custom).unwrap_or(STANDARD_TUNING)
    }
}
