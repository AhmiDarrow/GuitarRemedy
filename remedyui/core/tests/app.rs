//! Parity with `wikiMarkdown.ts`, `practicePlan.ts`, `metronome.ts` and the stores
//! (`tools/gen-app.ts`), and their test cases.

mod common;

use std::collections::BTreeMap;

use common::*;
use guitar_core::Msg;
use guitar_core::app_store::AppState;
use guitar_core::data::{library_item, wiki_article, wiki_articles};
use guitar_core::lesson_store::*;
use guitar_core::metronome::*;
use guitar_core::practice_plan::practice_plan;
use guitar_core::practice_store::*;
use guitar_core::wiki_markdown::*;
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/app.json")).unwrap()
}

#[test]
fn wiki_parsing_matches() {
    for (n, c) in list(&fixture()["wiki"]).iter().enumerate() {
        let body = match c["article"].as_str() {
            Some(id) => &wiki_article(id).expect(id).body,
            None => text(&c["body"]),
        };
        same(&c["nodes"], parse_wiki_body(body), &format!("wiki {n}: {body:?}"));
        same(&c["headings"], section_headings_from_body(body), &format!("headings {n}"));
        if !c["plain"].is_null() {
            same(&c["plain"], wiki_body_plain_text(body), &format!("plain {n}"));
        }
    }
}

#[test]
fn no_live_article_loses_its_body() {
    for article in wiki_articles() {
        let heads = section_headings_from_body(&article.body);
        assert!(!heads.is_empty(), "{}", article.id);
        let titles: usize = heads.iter().map(|h| h.text.len()).sum();
        assert!(wiki_body_plain_text(&article.body).len() > titles + 80, "{}", article.id);
    }
}

#[test]
fn practice_plans_match() {
    for (n, c) in list(&fixture()["plans"]).iter().enumerate() {
        let sessions: BTreeMap<u32, LessonSession> = list_map(&c["sessions"]);
        let favorites: Vec<String> = from(&c["favorites"]);
        let plan = practice_plan(
            c["day"].as_u64().unwrap() as u32,
            c["minutes"].as_i64().unwrap(),
            from(&c["focus"]),
            &sessions,
            &favorites,
            "2026-09-27",
        );
        let ours: Vec<Value> = plan
            .iter()
            .map(|s| {
                assert!(s.item_id.is_none_or(|id| library_item(id).is_some()));
                json!({
                    "title": s.title.english(), "minutes": s.minutes, "detail": s.detail.english(),
                    "to": s.to, "state": s.tool.map(|t| json!({"tool": t})), "kind": s.kind,
                })
            })
            .collect();
        same(&c["out"], ours, &format!("plan {n}"));
    }
}

fn list_map(v: &Value) -> BTreeMap<u32, LessonSession> {
    v.as_object().unwrap().iter().map(|(k, v)| (k.parse().unwrap(), from(v))).collect()
}

#[test]
fn metronome_matches() {
    let f = fixture();
    for c in list(&f["metronome"]["clicks"]) {
        let click = c["click"].as_u64().unwrap();
        let (beats, sub) = (int(&c["beatsPerBar"]) as u32, int(&c["subdivision"]) as u32);
        let cfg = MetronomeConfig {
            beats_per_bar: beats,
            subdivision: sub,
            accent: c["accent"].as_bool().unwrap(),
            ..DEFAULT_METRONOME
        };
        same(&c["barBeat"], beat_in_bar(click, beats, sub), "barBeat");
        same(&c["down"], is_downbeat(click, beats, sub), "down");
        same(&c["kind"], click_kind(click, &cfg, c["countingIn"].as_bool().unwrap()), &c.to_string());
        same(&c["countIn"], count_in_click_count(click as u32 % 5, beats, sub), "countIn");
        same(&c["step"], sub_beat_duration_sec(click as f64 * 3.0, sub), "step");
    }
    for c in list(&f["metronome"]["taps"]) {
        let taps: Vec<f64> = from(&c[0]);
        same(&c[1], bpm_from_taps(&taps), &c[0].to_string());
    }
}

#[test]
fn the_clock_counts_in_then_accents() {
    let cfg = MetronomeConfig { subdivision: 2, count_in_bars: 1, ..DEFAULT_METRONOME };
    let mut clock = MetronomeClock::new(cfg);
    let kinds: Vec<ClickKind> = (0..10).map(|_| clock.tick().kind).collect();
    use ClickKind::*;
    assert_eq!(kinds, [Count, Sub, Beat, Sub, Beat, Sub, Beat, Sub, Accent, Sub]);
    assert_eq!(clock.step_sec(), 0.375);
    // A zeroed config from a bad save cannot divide by zero.
    let zero = MetronomeConfig { subdivision: 0, beats_per_bar: 0, ..cfg };
    MetronomeClock::new(zero).tick();
    assert_eq!(bpm_from_taps(&[f64::NAN, 1.0]), None);
}

fn apply(s: &mut AppState, op: &str, args: &[Value]) {
    let flag = || args[0].as_bool().unwrap();
    let n = || num(&args[0]);
    match op {
        "setDisplayName" => s.set_display_name(text(&args[0])),
        "setLefty" => s.set_lefty(flag()),
        "setHandedness" => s.set_handedness(from(&args[0])),
        "setTuningName" => s.set_tuning_name(text(&args[0])),
        "setCustomTuning" => s.set_custom_tuning(&from::<Vec<f64>>(&args[0])),
        "setA4" => drop(s.set_a4(n())),
        "setBpm" => s.set_bpm(n()),
        "setTimeSignatureBeats" => s.set_time_signature_beats(n()),
        "setMetronomeSubdivision" => s.set_metronome_subdivision(n() as u32),
        "setMetronomeCountInBars" => s.set_metronome_count_in_bars(n()),
        "setMetronomeAccent" => s.metronome_accent = flag(),
        "setMetronomeOn" => s.metronome_on = flag(),
        "resetMetronomeDefaults" => s.reset_metronome_defaults(),
        "completeOnboarding" => s.complete_onboarding(Some(text(&args[0])), args.get(1).map(from)),
        "toggleFavorite" => s.toggle_favorite(text(&args[0])),
        "completeLesson" => s.complete_lesson(n() as u32),
        "setCurrentDay" => s.set_current_day(n() as u32),
        "setLocale" => drop(s.set_locale(text(&args[0]))),
        "setNoteSpelling" => s.note_spelling = from(&args[0]),
        other => panic!("unknown step {other}"),
    }
}

#[test]
fn the_app_store_matches() {
    let f = fixture();
    let mut state = AppState::default();
    for (n, c) in list(&f["appSteps"]).iter().enumerate() {
        let op = text(&c["op"]);
        apply(&mut state, op, list(&c["args"]));
        let what = format!("step {n} {op}");
        same(&c["state"], &state, &what);
        same(&c["tuning"], state.tuning(), &what);
        same(&c["metronomeOn"], state.metronome_on, &what);
    }
    // The saved form is the shipped one and loads back.
    state.metronome_on = false;
    assert_eq!(AppState::from_saved(&state.to_saved()), state);
    for c in list(&f["merges"]) {
        same(&c["state"], AppState::from_saved(text(&c["text"])), text(&c["text"]));
    }
    assert_eq!(AppState::from_saved("garbage"), AppState::default());
    let odd = AppState::from_saved(r#"{"state":{"bpm":"fast","streak":-1,"currentDay":9}}"#);
    assert_eq!((odd.bpm, odd.streak, odd.current_day), (80.0, 0, 9));
}

#[test]
fn the_streak_follows_the_calendar() {
    let mut s = AppState::default();
    for (day, streak) in
        [("2026-02-27", 1), ("2026-02-27", 1), ("2026-02-28", 2), ("2026-03-01", 3), ("2026-03-03", 1)]
    {
        s.record_practice(day);
        assert_eq!(s.streak, streak, "{day}");
    }
}

#[test]
fn review_dates_and_weeks_match() {
    let f = fixture();
    for c in list(&f["reviews"]) {
        let today = text(&c[0]);
        let ours =
            [Confidence::Building, Confidence::Steady, Confidence::Ready].map(|k| next_review(k, today));
        same(&c[1], ours, today);
        let entry = PracticeEntry {
            id: "1".into(),
            date: today.into(),
            title: String::new(),
            seconds: 90.0,
            note: String::new(),
        };
        let names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let week: Vec<Value> = practice_week(&[entry], today)
            .into_iter()
            .map(|d| json!({"date": d.date, "label": names[d.weekday as usize], "seconds": d.seconds}))
            .collect();
        same(&c[2], week, today);
    }
    assert!(practice_week(&[], "soon").is_empty());
    assert_eq!(add_days("99999999999-01-01", 1), None);
}

#[test]
fn lesson_memory_matches_and_reloads() {
    let mut s = LessonState::default();
    let checked = BTreeMap::from([("teach-0".to_owned(), true)]);
    s.update(
        3,
        LessonPatch {
            segment: Some(2),
            checked: Some(checked),
            note: Some("Clear Em".into()),
            ..Default::default()
        },
    );
    s.update(3, LessonPatch { practice_step: Some(1), ..Default::default() });
    s.update(4, LessonPatch { note: Some("Slow G changes".into()), ..Default::default() });
    let shipped = fixture()["lessonSaved"].as_str().unwrap().to_owned();
    let want: Value = serde_json::from_str(&shipped).unwrap();
    same(&want, serde_json::from_str::<Value>(&s.to_saved()).unwrap(), "saved lessons");
    assert_eq!(LessonState::from_saved(&shipped), s);
    s.assess(3, Confidence::Steady, "2026-09-30");
    assert_eq!(s.sessions[&3].review_due.as_deref(), Some("2026-10-03"));
    assert_eq!(s.sessions[&3].note, "Clear Em");
    let base = |due: &str| LessonSession { review_due: Some(due.into()), ..Default::default() };
    let due = BTreeMap::from([
        (1, base("2026-09-26")),
        (2, base("2026-09-25")),
        (3, base("2026-09-27")),
        (4, LessonSession::default()),
    ]);
    assert_eq!(due_lessons(&due, "2026-09-26"), [2, 1]);
}

#[test]
fn the_practice_timer() {
    let mut s = PracticeState::default();
    s.start("Chord changes", 5.0, 0.0);
    s.pause(30_500.0);
    s.resume(630_500.0);
    assert!(s.save("  Clear changes  ", "a", "2026-09-27", 661_000.0));
    assert!(!s.save("duplicate", "b", "2026-09-27", 661_000.0));
    assert_eq!((s.entries[0].seconds, s.entries[0].note.as_str()), (61.0, "Clear changes"));

    s.start("Timing", 2.0, 0.0);
    for i in 1..=80 {
        s.checkpoint(f64::from(i) * 750.0);
    }
    assert_eq!(elapsed_seconds(s.active.as_ref(), s.running_since, 60_000.0), 60.0);
    s.discard();
    s.start("Keep me", 500.0, 0.0);
    s.pause(20_000.0);
    s.start("Replacement", 5.0, 0.0);
    assert!(!s.save("", "c", "2026-09-27", 20_000.0));
    s.resume(30_000.0);
    // A restored timer is paused.
    let restored = PracticeState::from_saved(&s.to_saved());
    assert!(!s.to_saved().contains("runningSince"));
    assert_eq!(restored.running_since, None);
    assert_eq!(restored.active.as_ref().map(|a| (a.title.as_str(), a.seconds)), Some(("Keep me", 20.0)));
    assert_eq!(restored.entries, s.entries);

    s.configure(Some(25), Some(8), None);
    assert_eq!((s.minutes, s.days), (20, 4));
    s.configure(Some(30), Some(7), Some(PracticeFocus::Lead));
    assert_eq!((s.minutes, s.days, s.focus), (30, 7, PracticeFocus::Lead));
    s.remove("a");
    assert!(s.entries.is_empty());
}

#[test]
fn messages_fill_their_placeholders() {
    let m = Msg::new("a {x} {missing} {x} {").with("x", "{y}");
    assert_eq!(m.english(), "a {y} {missing} {y} {");
}
