//! The practice goal, timer and journal (`src/store/practiceStore.ts`). The caller passes
//! the clock (`now_ms`), today's local date and new entry ids.

use serde::{Deserialize, Serialize};

use crate::lesson_store::{add_days, weekday};
use crate::persist;

pub const STORAGE_KEY: &str = "guitar-remedy-practice-v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PracticeFocus {
    #[default]
    Balanced,
    Chords,
    Rhythm,
    Lead,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PracticeEntry {
    pub id: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    pub title: String,
    pub seconds: f64,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePractice {
    pub title: String,
    pub seconds: f64,
    pub target_minutes: f64,
}

/// Whole seconds practised: what is banked plus the running stretch.
pub fn elapsed_seconds(active: Option<&ActivePractice>, running_since: Option<f64>, now_ms: f64) -> f64 {
    let running = running_since.map_or(0.0, |since| ((now_ms - since) / 1000.0).max(0.0));
    (active.map_or(0.0, |a| a.seconds) + running).floor()
}

#[derive(Clone, Debug, PartialEq)]
pub struct PracticeDay {
    pub date: String,
    /// 0 = Sunday, for the interface's short day name.
    pub weekday: u32,
    pub seconds: f64,
}

/// The seven days ending today; empty if `today` is not a date.
pub fn practice_week(entries: &[PracticeEntry], today: &str) -> Vec<PracticeDay> {
    (-6..=0)
        .filter_map(|back| {
            let date = add_days(today, back)?;
            let seconds = entries.iter().filter(|e| e.date == date).map(|e| e.seconds).sum();
            Some(PracticeDay { weekday: weekday(&date)?, date, seconds })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PracticeState {
    pub minutes: u32,
    pub days: u32,
    pub focus: PracticeFocus,
    pub entries: Vec<PracticeEntry>,
    pub active: Option<ActivePractice>,
    /// Never saved: a restored timer is paused, so closed time is never credited.
    #[serde(skip_serializing)]
    pub running_since: Option<f64>,
}

impl Default for PracticeState {
    fn default() -> Self {
        PracticeState {
            minutes: 20,
            days: 4,
            focus: PracticeFocus::Balanced,
            entries: Vec::new(),
            active: None,
            running_since: None,
        }
    }
}

impl PracticeState {
    /// Loads a save over the defaults; unreadable journal entries are left out.
    pub fn from_saved(text: &str) -> Self {
        let saved = persist::load(text);
        let mut s = PracticeState::default();
        persist::take(&saved, "minutes", &mut s.minutes);
        persist::take(&saved, "days", &mut s.days);
        persist::take(&saved, "focus", &mut s.focus);
        persist::take(&saved, "active", &mut s.active);
        let mut entries: Vec<serde_json::Value> = Vec::new();
        persist::take(&saved, "entries", &mut entries);
        s.entries = entries.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
        s
    }

    pub fn to_saved(&self) -> String {
        persist::save(self)
    }

    /// Sets the goal; values outside the choices on offer are ignored.
    pub fn configure(&mut self, minutes: Option<u32>, days: Option<u32>, focus: Option<PracticeFocus>) {
        if let Some(m @ (10 | 20 | 30)) = minutes {
            self.minutes = m;
        }
        if let Some(d @ 1..=7) = days {
            self.days = d;
        }
        self.focus = focus.unwrap_or(self.focus);
    }

    /// Starts a timer, unless one is already unfinished.
    pub fn start(&mut self, title: &str, target_minutes: f64, now_ms: f64) {
        if self.active.is_some() {
            return;
        }
        let target = if target_minutes == 0.0 || target_minutes.is_nan() { 5.0 } else { target_minutes };
        self.active = Some(ActivePractice {
            title: title.chars().take(160).collect(),
            seconds: 0.0,
            target_minutes: target.clamp(1.0, 60.0),
        });
        self.running_since = Some(now_ms);
    }

    /// Banks the running stretch (fractions included) and keeps running.
    pub fn checkpoint(&mut self, now_ms: f64) {
        if let (Some(active), Some(since)) = (&mut self.active, self.running_since) {
            active.seconds += ((now_ms - since) / 1000.0).max(0.0);
            self.running_since = Some(now_ms);
        }
    }

    pub fn pause(&mut self, now_ms: f64) {
        self.checkpoint(now_ms);
        if self.active.is_some() {
            self.running_since = None;
        }
    }

    pub fn resume(&mut self, now_ms: f64) {
        if self.active.is_some() && self.running_since.is_none() {
            self.running_since = Some(now_ms);
        }
    }

    /// Logs the timer as an entry; `false` (and nothing changes) under a minute.
    pub fn save(&mut self, note: &str, id: &str, today: &str, now_ms: f64) -> bool {
        let seconds = elapsed_seconds(self.active.as_ref(), self.running_since, now_ms);
        if seconds < 60.0 {
            return false;
        }
        let Some(active) = self.active.take() else { return false };
        let entry = PracticeEntry {
            id: id.to_owned(),
            date: today.to_owned(),
            title: active.title,
            seconds,
            note: note.trim().chars().take(500).collect(),
        };
        self.entries.insert(0, entry);
        self.running_since = None;
        true
    }

    pub fn discard(&mut self) {
        self.active = None;
        self.running_since = None;
    }

    pub fn remove(&mut self, id: &str) {
        self.entries.retain(|e| e.id != id);
    }
}
