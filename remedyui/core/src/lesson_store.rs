//! Lesson drafts, self-checks and spaced review (`src/store/lessonStore.ts`). Dates are
//! local calendar days as `YYYY-MM-DD`; the caller says what today is.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::persist;

pub const STORAGE_KEY: &str = "guitar-remedy-lessons-v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Building,
    Steady,
    Ready,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LessonSession {
    pub segment: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub practice_step: Option<u32>,
    pub checked: BTreeMap<String, bool>,
    pub note: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<Confidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_due: Option<String>,
}

/// The fields of a session to change; `None` leaves a field alone.
#[derive(Clone, Debug, Default)]
pub struct LessonPatch {
    pub segment: Option<u32>,
    pub practice_step: Option<u32>,
    pub checked: Option<BTreeMap<String, bool>>,
    pub note: Option<String>,
}

/// Days from 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

fn epoch_day(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    let sane = (0..=9999).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    (sane && parts.next().is_none()).then(|| days_from_civil(year, month, day))
}

pub fn format_date(year: i64, month: i64, day: i64) -> String {
    format!("{year}-{month:02}-{day:02}")
}

/// A `YYYY-MM-DD` date moved by some days; `None` for text that is no such date.
pub fn add_days(date: &str, days: i32) -> Option<String> {
    let (y, m, d) = civil_from_days(epoch_day(date)? + i64::from(days));
    Some(format_date(y, m, d))
}

/// 0 = Sunday.
pub fn weekday(date: &str) -> Option<u32> {
    Some((epoch_day(date)? + 4).rem_euclid(7) as u32)
}

/// When to review next: 1, 3 or 7 days on. A malformed `today` is returned as is.
pub fn next_review(confidence: Confidence, today: &str) -> String {
    let days = match confidence {
        Confidence::Building => 1,
        Confidence::Steady => 3,
        Confidence::Ready => 7,
    };
    add_days(today, days).unwrap_or_else(|| today.to_owned())
}

/// Lessons whose review has come, the longest waiting first.
pub fn due_lessons(sessions: &BTreeMap<u32, LessonSession>, today: &str) -> Vec<u32> {
    let mut due: Vec<(&str, u32)> = sessions
        .iter()
        .filter(|(day, _)| (1..=365).contains(*day))
        .filter_map(|(day, s)| Some((s.review_due.as_deref()?, *day)))
        .filter(|(when, _)| !when.is_empty() && *when <= today)
        .collect();
    due.sort_unstable();
    due.into_iter().map(|(_, day)| day).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LessonState {
    pub sessions: BTreeMap<u32, LessonSession>,
}

impl LessonState {
    /// Loads a save; a session that cannot be read is left out.
    pub fn from_saved(text: &str) -> Self {
        let mut raw: BTreeMap<String, serde_json::Value> = BTreeMap::new();
        persist::take(&persist::load(text), "sessions", &mut raw);
        let sessions = raw
            .into_iter()
            .filter_map(|(day, v)| Some((day.parse().ok()?, serde_json::from_value(v).ok()?)))
            .collect();
        LessonState { sessions }
    }

    pub fn to_saved(&self) -> String {
        persist::save(self)
    }

    pub fn update(&mut self, day: u32, patch: LessonPatch) {
        let s = self.sessions.entry(day).or_default();
        s.segment = patch.segment.unwrap_or(s.segment);
        s.practice_step = patch.practice_step.or(s.practice_step);
        if let Some(checked) = patch.checked {
            s.checked = checked;
        }
        if let Some(note) = patch.note {
            s.note = note;
        }
    }

    pub fn assess(&mut self, day: u32, confidence: Confidence, today: &str) {
        let s = self.sessions.entry(day).or_default();
        s.confidence = Some(confidence);
        s.reviewed_at = Some(today.to_owned());
        s.review_due = Some(next_review(confidence, today));
    }
}
