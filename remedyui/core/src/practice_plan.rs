//! The daily practice plan (`src/lib/practicePlan.ts`).

use std::collections::BTreeMap;

use crate::Msg;
use crate::data::{LibraryItem, LibraryKind, lesson, library};
use crate::lesson_store::{LessonSession, due_lessons};
use crate::practice_store::PracticeFocus;

#[derive(Clone, Debug, PartialEq)]
pub struct PlanStep {
    /// A lesson or library title is its own key (built-in content). The recall step's
    /// `{title}` is the English title of lesson `lesson_day`.
    pub title: Msg,
    /// The lesson the title comes from, for translating it.
    pub lesson_day: Option<u32>,
    /// The library item the title comes from, for translating it.
    pub item_id: Option<&'static str>,
    pub minutes: i64,
    pub detail: Msg,
    /// The shipped app's route: `/practice`, `/learn/3`, `/library?item=…`.
    pub to: String,
    /// The practice tool to open, if any.
    pub tool: Option<&'static str>,
    /// `Prepare`, `Learn` or `Make music`.
    pub kind: &'static str,
}

/// `encodeURIComponent`.
fn encode_component(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Recall (or tune up), today's lesson, then something musical, adding up to `minutes`.
/// `today` is the local date as `YYYY-MM-DD`.
pub fn practice_plan(
    day: u32,
    minutes: i64,
    focus: PracticeFocus,
    sessions: &BTreeMap<u32, LessonSession>,
    favorites: &[String],
    today: &str,
) -> Vec<PlanStep> {
    let Some(today_lesson) = lesson(day).or_else(|| lesson(1)) else { return Vec::new() };
    let review = due_lessons(sessions, today).first().and_then(|&d| lesson(d));
    let warmup = ((minutes as f64 * 0.2 + 0.5).floor() as i64).max(2);
    let learn = (minutes as f64 * 0.5 + 0.5).floor() as i64;
    let kind = match focus {
        PracticeFocus::Balanced => LibraryKind::Song,
        PracticeFocus::Chords => LibraryKind::Progression,
        PracticeFocus::Rhythm => LibraryKind::Riff,
        PracticeFocus::Lead => LibraryKind::Scale,
    };
    let candidates: Vec<&'static LibraryItem> =
        library().iter().filter(|i| i.kind == kind && i.skill <= today_lesson.skill).collect();
    let pick = |wanted: &dyn Fn(&LibraryItem) -> bool| candidates.iter().copied().find(|i| wanted(i));
    let item = pick(&|i| favorites.contains(&i.id))
        .or_else(|| pick(&|i| today_lesson.library_ids.contains(&i.id)))
        .or_else(|| pick(&|i| i.skill == today_lesson.skill))
        .or_else(|| candidates.first().copied());
    vec![
        PlanStep {
            title: match review {
                Some(r) => Msg::new("Recall: {title}").with("title", &r.title),
                None => Msg::new("Tune up & settle in"),
            },
            lesson_day: review.map(|r| r.day),
            item_id: None,
            minutes: warmup,
            detail: Msg::new(if review.is_some() {
                "Try the target from memory, then save a fresh self-check."
            } else {
                "Tune each string, then play a few relaxed notes. Listen for a clear, even sound."
            }),
            to: review.map_or_else(|| "/practice".to_owned(), |r| format!("/learn/{}", r.day)),
            tool: review.is_none().then_some("tuner"),
            kind: "Prepare",
        },
        PlanStep {
            title: Msg::new(&today_lesson.title),
            lesson_day: Some(today_lesson.day),
            item_id: None,
            minutes: learn,
            detail: Msg::new(
                "Work through one small step. Stop at a comfortable point; a session need not finish a lesson.",
            ),
            to: format!("/learn/{}", today_lesson.day),
            tool: None,
            kind: "Learn",
        },
        PlanStep {
            title: Msg::new(item.map_or("Choose a song", |i| &i.title)),
            lesson_day: None,
            item_id: item.map(|i| i.id.as_str()),
            minutes: minutes - warmup - learn,
            detail: Msg::new(
                "Apply the skill slowly. Repeat a short phrase until you can play it comfortably three times.",
            ),
            to: item.map_or_else(
                || "/library".to_owned(),
                |i| format!("/library?item={}", encode_component(&i.id)),
            ),
            tool: None,
            kind: "Make music",
        },
    ]
}
