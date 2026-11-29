//! Learn and Wiki run headless: the lesson flow of `LearnPage.test.tsx` and every control of
//! `LessonCoach`, the diagrams, the wiki's search, chapters and articles, and the
//! accessibility audit at desktop and phone widths in English and German, with pictures for
//! the side-by-side look (`APP_SHOTS=<folder>`, `gr-learn-*.png`).

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use guitar_core::data::wiki_article;
use guitar_core::lesson_store::Confidence;
use remedy_ui::a11y::Role;
use remedy_ui::core::Size;
use remedy_ui::devtools::audit;
use remedy_ui::playback::{AudioFormat, AudioInput, AudioOutput, Decoder, MediaError, MediaHost, MediaSource};
use remedy_ui::testing::TestApp;

use guitar_remedy::cx::Cx;
use guitar_remedy::update::UpdateOptions;
use guitar_remedy::{Options, config, open};

// ---- the app on sound of the test's own ------------------------------------------------------

struct FakeSound;
struct Speaker(u64);
struct Silence;

impl AudioOutput for Speaker {
    fn format(&self) -> AudioFormat {
        AudioFormat::new(48_000, 1)
    }
    fn buffer(&self) -> Duration {
        Duration::from_millis(40)
    }
    fn room(&mut self) -> Result<usize, MediaError> {
        Ok(1_920)
    }
    fn write(&mut self, samples: &[f32]) -> Result<(), MediaError> {
        self.0 += samples.len() as u64;
        Ok(())
    }
    fn played(&mut self) -> Result<u64, MediaError> {
        Ok(self.0)
    }
    fn pause(&mut self) -> Result<(), MediaError> {
        Ok(())
    }
    fn resume(&mut self) -> Result<(), MediaError> {
        Ok(())
    }
    fn flush(&mut self) -> Result<(), MediaError> {
        Ok(())
    }
}

impl AudioInput for Silence {
    fn format(&self) -> AudioFormat {
        AudioFormat::new(48_000, 1)
    }
    fn period(&self) -> Duration {
        Duration::from_millis(10)
    }
    fn read(&mut self, _: &mut Vec<f32>) -> Result<usize, MediaError> {
        Ok(0)
    }
}

impl MediaHost for FakeSound {
    fn name(&self) -> &str {
        "test sound"
    }
    fn open(&self, _: &MediaSource) -> Result<Box<dyn Decoder>, MediaError> {
        Err(MediaError::Unsupported("no decoder in this test".into()))
    }
    fn audio_output(&self, _: AudioFormat) -> Result<Box<dyn AudioOutput>, MediaError> {
        Ok(Box::new(Speaker(0)))
    }
    fn audio_input(&self, _: AudioFormat) -> Result<Box<dyn AudioInput>, MediaError> {
        Ok(Box::new(Silence))
    }
}

/// 2026-11-28 09:00 UTC.
const START_MS: f64 = 1_795_856_400_000.0;

struct Run {
    test: TestApp,
    cx: Cx,
}

/// The app, onboarded.
fn start() -> Run {
    let slot: Rc<RefCell<Option<Cx>>> = Rc::default();
    let clock = Rc::new(Cell::new(START_MS));
    let given = slot.clone();
    let mut test = TestApp::new(config(), move |app| {
        let options = Options {
            host: Some(Arc::new(FakeSound)),
            clock: Rc::new(move || clock.get()),
            update: UpdateOptions { automatic: false, ..UpdateOptions::default() },
        };
        open(app, options, move |cx| *given.borrow_mut() = Some(cx.clone()));
    });
    test.frames(3);
    let cx = slot.borrow().clone().expect("the window opened");
    let mut r = Run { test, cx };
    press(&mut r.test, Role::Button, "Get started");
    press(&mut r.test, Role::Button, "Start learning");
    r
}

fn names(test: &TestApp) -> Vec<String> {
    test.reader_view().into_iter().filter_map(|n| n.name).collect()
}

fn shows(test: &TestApp, text: &str) -> bool {
    names(test).iter().any(|n| n == text)
}

fn shows_part(test: &TestApp, text: &str) -> bool {
    names(test).iter().any(|n| n.contains(text))
}

fn press(test: &mut TestApp, role: Role, name: &str) {
    assert!(test.press(role, name), "no {role:?} {name}: {:?}", names(test));
    test.frames(2);
}

/// Presses the first `role` whose name starts with `prefix`.
fn press_part(test: &mut TestApp, role: Role, prefix: &str) {
    let name = test
        .reader_view()
        .into_iter()
        .filter(|n| n.role == role)
        .find_map(|n| n.name.filter(|t| t.starts_with(prefix)))
        .unwrap_or_else(|| panic!("no {role:?} {prefix}…: {:?}", names(test)));
    press(test, role, &name);
}

fn heading(test: &TestApp, level: u8) -> Option<String> {
    test.reader_view().into_iter().find(|n| n.role == Role::Heading(level)).and_then(|n| n.name)
}

fn has_state(test: &TestApp, role: Role, name: &str, state: &str) -> bool {
    test.node(role, name).is_some_and(|n| n.states.contains(&state))
}

fn route(r: &Run) -> String {
    r.cx.router.route_untracked().to_string()
}

fn go(r: &mut Run, path: &str) {
    r.cx.go(path);
    r.test.frames(3);
}

/// Opens every closed disclosure on the page, nested ones too.
fn open_all(test: &mut TestApp) {
    for _ in 0..4 {
        let closed: Vec<String> = test
            .reader_view()
            .into_iter()
            .filter(|n| n.role == Role::Button && n.expanded == Some(false))
            .filter_map(|n| n.name)
            .filter(|n| !n.starts_with("Stuck?") && !n.starts_with("Reveal") && !n.contains("menu") && !n.contains("Menü"))
            .collect();
        if closed.is_empty() {
            return;
        }
        for name in closed {
            let _ = test.press(Role::Button, &name);
            test.frames(1);
        }
        test.frames(2);
    }
}

fn picture(test: &mut TestApp, file: &str) {
    let Some(dir) = std::env::var_os("APP_SHOTS") else { return };
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(10));
        test.frames(1);
    }
    let window = test.runner().app().windows()[0].clone();
    let path = Path::new(&dir).join(file);
    std::fs::create_dir_all(&dir).unwrap();
    window.snapshot_png(move |png| std::fs::write(path, png.expect("a picture")).unwrap());
    test.frames(3);
}

fn clean(test: &TestApp, what: &str) {
    let ui = test.ui().unwrap();
    let problems = audit(&ui);
    let texts: Vec<String> = problems.iter().map(|p| ui.element(p.element)).map(|e| format!("{:?} {:?}", e.composed_semantics().and_then(|s| s.name().map(str::to_owned)), e.bounds())).collect();
    assert!(problems.is_empty(), "{what}: {problems:#?} {texts:?}");
}

fn session_of(r: &Run, day: u32) -> guitar_core::lesson_store::LessonSession {
    r.cx.s.lessons.with_untracked(|l| l.sessions.get(&day).cloned().unwrap_or_default()).unwrap()
}

// ---- Learn (LearnPage.test.tsx) ----------------------------------------------------------------

#[test]
fn a_developing_skill_is_logged_without_completing_the_lesson() {
    let mut r = start();
    go(&mut r, "/learn");
    assert_eq!(route(&r), "/learn/1", "the current day");
    assert!(has_state(&r.test, Role::Button, "Save practice", "disabled"));
    press(&mut r.test, Role::Radio, "Still building");
    assert!(r.test.node(Role::Radio, "Still building").is_some_and(|n| n.checked == Some(true)));
    press(&mut r.test, Role::Button, "Save practice");
    let app = r.cx.s.app.with_untracked(Clone::clone).unwrap();
    assert!(app.completed_lessons.is_empty());
    assert_eq!(app.current_day, 1);
    assert!(app.last_practice_date.is_some());
    assert_eq!(session_of(&r, 1).confidence, Some(Confidence::Building));
    assert!(shows_part(&r.test, "Review scheduled"), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Practice saved") && has_state(&r.test, Role::Button, "Practice saved", "disabled"));
    // Choosing again offers another save.
    press(&mut r.test, Role::Radio, "Getting steady");
    assert!(shows(&r.test, "Save practice") && !shows_part(&r.test, "Review scheduled"));
    assert!(shows_part(&r.test, "Last check: Still building · Next review:"));
}

#[test]
fn the_assessed_lesson_completes_and_the_page_stays_until_continue() {
    let mut r = start();
    go(&mut r, "/learn");
    assert!(!shows(&r.test, "Continue to day 2"));
    press(&mut r.test, Role::Radio, "Ready to move on");
    press(&mut r.test, Role::Button, "Save & complete lesson");
    let app = r.cx.s.app.with_untracked(Clone::clone).unwrap();
    assert_eq!(app.completed_lessons, vec![1]);
    assert_eq!(app.current_day, 2);
    assert!(heading(&r.test, 2).is_some_and(|h| h.contains("Meet the Guitar")), "{:?}", heading(&r.test, 2));
    assert!(shows(&r.test, "Completed · practice again anytime"));
    assert!(shows_part(&r.test, "Target achieved."));
    press(&mut r.test, Role::Button, "Continue to day 2");
    assert_eq!(route(&r), "/learn/2");
    assert!(heading(&r.test, 2).is_some_and(|h| h.contains("Fretting Hand")));
    assert!(r.test.node(Role::Radio, "Ready to move on").is_some_and(|n| n.checked == Some(false)));
}

#[test]
fn checkboxes_come_back_with_the_lesson_and_help_resets() {
    let mut r = start();
    go(&mut r, "/learn/3");
    press_part(&mut r.test, Role::Button, "Want more practice?");
    let label = r.test.reader_view().into_iter().find(|n| n.role == Role::Check).and_then(|n| n.name).expect("a checkbox");
    press(&mut r.test, Role::Check, &label);
    assert!(r.test.node(Role::Check, &label).is_some_and(|n| n.checked == Some(true)));
    press(&mut r.test, Role::Button, "Stuck? Make it smaller");
    assert!(shows(&r.test, "Hide smaller step"));
    press(&mut r.test, Role::Button, "Next lesson");
    assert_eq!(route(&r), "/learn/4");
    assert_eq!(r.cx.s.app.with_untracked(|a| a.current_day).unwrap(), 4);
    press_part(&mut r.test, Role::Button, "Want more practice?");
    assert!(r.test.reader_view().into_iter().find(|n| n.role == Role::Check).is_some_and(|n| n.checked == Some(false)));
    press(&mut r.test, Role::Button, "Previous lesson");
    press_part(&mut r.test, Role::Button, "Want more practice?");
    assert!(r.test.node(Role::Check, &label).is_some_and(|n| n.checked == Some(true)));
    assert!(shows(&r.test, "Stuck? Make it smaller"), "help starts hidden again");
}

#[test]
fn fractional_days_round_down_and_completion_is_real() {
    let mut r = start();
    go(&mut r, "/learn/3.5");
    assert_eq!(route(&r), "/learn/3");
    assert!(heading(&r.test, 2).is_some_and(|h| h.contains("E Minor")), "{:?}", heading(&r.test, 2));
    press_part(&mut r.test, Role::Button, "Your progress & other lessons · 0 completed");
    let bar = r.test.node(Role::Progress, "Phase completion").expect("the phase bar");
    assert!(bar.value.as_deref().is_some_and(|v| v.starts_with('0')), "{:?}", bar.value);
    for (path, to) in [("/learn/0", "/learn/1"), ("/learn/999", "/learn/365"), ("/learn/abc", "/learn/1")] {
        go(&mut r, path);
        assert_eq!(route(&r), to, "{path}");
    }
    assert!(has_state(&r.test, Role::Button, "Previous lesson", "disabled"));
    go(&mut r, "/learn/365");
    assert!(has_state(&r.test, Role::Button, "Next lesson", "disabled"));
}

#[test]
fn one_practice_step_at_a_time_with_its_place_saved() {
    let mut r = start();
    go(&mut r, "/learn/3");
    assert!(shows_part(&r.test, "middle fingertip"), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Step 1 of 4"), "{:?}", names(&r.test));
    assert!(has_state(&r.test, Role::Button, "Go to practice step 1", "current step"));
    assert!(has_state(&r.test, Role::Button, "Previous step", "disabled"));
    press(&mut r.test, Role::Button, "Next step");
    assert!(shows_part(&r.test, "ring fingertip"));
    assert!(r.test.node(Role::Heading(4), "Place the second finger").is_some_and(|n| n.focused), "focus on the step");
    assert_eq!(session_of(&r, 3).practice_step, Some(1));
    press(&mut r.test, Role::Button, "Next lesson");
    assert_eq!(heading(&r.test, 4).as_deref(), Some("Build G"));
    press(&mut r.test, Role::Button, "Previous lesson");
    assert_eq!(heading(&r.test, 4).as_deref(), Some("Place the second finger"));
    assert!(r.cx.s.app.with_untracked(|a| a.completed_lessons.is_empty()).unwrap());
    // The dots jump; the last step hands over to the self-check.
    press(&mut r.test, Role::Button, "Go to practice step 1");
    assert_eq!(session_of(&r, 3).practice_step, Some(0));
    let last = r.test.reader_view().into_iter().filter(|n| n.name.as_deref().is_some_and(|t| t.starts_with("Go to practice step"))).count();
    press(&mut r.test, Role::Button, &format!("Go to practice step {last}"));
    press(&mut r.test, Role::Button, "Try the self-check");
    r.test.frames(2);
    assert!(r.test.node(Role::Heading(3), "Try it on your own.").is_some_and(|n| n.focused));
}

#[test]
fn optional_reading_starts_closed_and_the_self_check_comes_first() {
    let mut r = start();
    go(&mut r, "/learn/9");
    let disclosures: Vec<_> =
        r.test.reader_view().into_iter().filter(|n| n.role == Role::Button && n.expanded.is_some()).collect();
    assert!(disclosures.iter().all(|n| n.expanded == Some(false) || n.name.as_deref() == Some("Open app menu")));
    let y = |name: &str| {
        r.test
            .reader_view()
            .into_iter()
            .find(|n| n.name.as_deref().is_some_and(|t| t.starts_with(name)))
            .and_then(|n| n.bounds)
            .map(|b| b.min.y)
            .unwrap_or_else(|| panic!("no {name}"))
    };
    assert!(y("Try it on your own.") < y("Want more practice?"));
    press(&mut r.test, Role::Button, "Go to practice step 3");
    assert!(r.test.node(Role::Table, "Strum pattern: down, down up, down, down up").is_some());
    assert!(shows(&r.test, "Count") && shows(&r.test, "Strum"));
    press(&mut r.test, Role::Button, "Go to practice step 1");
    assert!(r.test.node(Role::Table, "Strum pattern: down, down up, down, down up").is_none());
}

#[test]
fn the_coach_helps_names_words_and_recalls_yesterday() {
    let mut r = start();
    go(&mut r, "/learn/3");
    press(&mut r.test, Role::Button, "Stuck? Make it smaller");
    assert!(has_state(&r.test, Role::Button, "Hide smaller step", "expanded"));
    assert!(r.test.reader_view().into_iter().any(|n| n.role == Role::Status));
    press(&mut r.test, Role::Button, "Hide smaller step");
    assert!(!shows(&r.test, "Open string"));
    press(&mut r.test, Role::Button, "What do these words mean?");
    assert!(shows(&r.test, "Fret") && shows(&r.test, "Open string"), "{:?}", names(&r.test));
    press(&mut r.test, Role::Button, "Optional warm-up: revisit the previous lesson");
    assert!(shows_part(&r.test, "If you have practiced lesson 2"));
    press(&mut r.test, Role::Button, "Reveal recall target");
    assert!(has_state(&r.test, Role::Button, "Hide recall target", "expanded"));
    press(&mut r.test, Role::Link, "Revisit lesson");
    assert_eq!(route(&r), "/learn/2");
    // Day 1 has no day before it.
    go(&mut r, "/learn/1");
    assert!(!shows(&r.test, "Optional warm-up: revisit the previous lesson"));
    press(&mut r.test, Role::Button, "Tune up first");
    assert_eq!(r.cx.router.route_untracked().path(), "/practice");
    assert_eq!(r.cx.route_tool().as_deref(), Some("tuner"));
    go(&mut r, "/learn/1");
    press(&mut r.test, Role::Button, "Open metronome");
    assert_eq!(r.cx.route_tool().as_deref(), Some("metronome"));
    go(&mut r, "/learn/1");
    press(&mut r.test, Role::Button, "Jump to self-check");
    r.test.frames(2);
    assert!(r.test.node(Role::Heading(3), "Try it on your own.").is_some_and(|n| n.focused));
}

#[test]
fn the_full_session_goes_section_by_section() {
    let mut r = start();
    go(&mut r, "/learn/5");
    press_part(&mut r.test, Role::Button, "Want more practice?");
    assert!(shows(&r.test, "Full session sections"));
    assert!(has_state(&r.test, Role::Button, "Previous section", "disabled"));
    let sections: Vec<String> = r
        .test
        .reader_view()
        .into_iter()
        .filter(|n| n.role == Role::Button)
        .filter_map(|n| n.name)
        .filter(|n| n.ends_with(" min") && n.contains(" · "))
        .collect();
    assert_eq!(sections.len(), 6, "{sections:?}");
    assert!(r.test.node(Role::Button, &sections[0]).is_some_and(|n| n.checked == Some(true)));
    press(&mut r.test, Role::Button, "Next section");
    assert_eq!(session_of(&r, 5).segment, 1);
    assert!(shows(&r.test, "Warm up"));
    press(&mut r.test, Role::Button, &sections[5]);
    assert_eq!(session_of(&r, 5).segment, 5);
    press(&mut r.test, Role::Button, "Return to self-check");
    r.test.frames(2);
    assert!(r.test.node(Role::Heading(3), "Try it on your own.").is_some_and(|n| n.focused));
    press(&mut r.test, Role::Button, "Previous section");
    assert_eq!(session_of(&r, 5).segment, 4);
    // The note is saved as typed.
    let note = r.test.find(Role::MultilineTextInput, "A note for your next practice (optional · saved as you type)").expect("the note");
    note.focus();
    r.test.frames(1);
    r.test.type_text("slow G");
    r.test.frames(2);
    assert_eq!(session_of(&r, 5).note, "slow G");
}

#[test]
fn diagrams_materials_and_the_progress_drawer() {
    let mut r = start();
    go(&mut r, "/learn/3");
    assert!(shows(&r.test, "Your guitar map"));
    assert!(!r.test.find_all(Role::Image).is_empty());
    assert!(shows_part(&r.test, "Open Em"), "{:?}", names(&r.test));
    go(&mut r, "/learn/11");
    assert!(shows_part(&r.test, "fretboard"), "the scale board: {:?}", names(&r.test));
    go(&mut r, "/learn/14");
    assert!(shows_part(&r.test, "Power chord E5") && shows_part(&r.test, "Perfect 5th"));
    // Day 12 opens its materials.
    go(&mut r, "/learn/12");
    assert!(has_state(&r.test, Role::Button, "Lesson materials · diagrams, tabs, and playback", "expanded"));
    let item = r
        .test
        .reader_view()
        .into_iter()
        .find(|n| n.role == Role::Link && n.description.as_deref().is_some_and(|d| d.ends_with("Open in library")))
        .and_then(|n| n.name)
        .expect("a material");
    press(&mut r.test, Role::Link, &item);
    assert!(route(&r).starts_with("/library?item="), "{}", route(&r));
    // Phases and nearby days.
    go(&mut r, "/learn/3");
    press_part(&mut r.test, Role::Button, "Your progress & other lessons");
    assert!(has_state(&r.test, Role::Button, "Lesson 3", "current page"));
    press(&mut r.test, Role::Button, "Lesson 5");
    assert_eq!(route(&r), "/learn/5");
    assert_eq!(r.cx.s.app.with_untracked(|a| a.current_day).unwrap(), 5);
    press_part(&mut r.test, Role::Button, "Your progress & other lessons");
    let phase = r
        .test
        .reader_view()
        .into_iter()
        .filter_map(|n| n.name)
        .find(|n| n.contains(" · ") && n.contains('–') && !n.starts_with("Lesson") && !n.starts_with("Basics"))
        .expect("a later phase");
    press(&mut r.test, Role::Button, &phase);
    let start = phase.rsplit(" · ").next().unwrap().split('–').next().unwrap().to_owned();
    assert_eq!(route(&r), format!("/learn/{start}"));
}

#[test]
fn lessons_follow_the_language() {
    let mut r = start();
    r.cx.s.app.update(|a| {
        a.set_locale("de");
    });
    go(&mut r, "/learn/3");
    assert!(!shows(&r.test, "Let’s play."), "{:?}", heading(&r.test, 1));
    assert!(!shows(&r.test, "One step at a time."));
    assert!(heading(&r.test, 2).is_some_and(|h| !h.is_empty()));
}

// ---- Wiki -------------------------------------------------------------------------------------

#[test]
fn the_wiki_searches_and_filters_by_chapter() {
    let mut r = start();
    go(&mut r, "/wiki");
    assert_eq!(heading(&r.test, 1).as_deref(), Some("GuitarRemedy Wiki"));
    let total = guitar_core::data::wiki_articles().len();
    assert!(shows(&r.test, &format!("{total} articles")), "{:?}", names(&r.test));
    assert!(shows(&r.test, "All chapters"));
    // Chapter cards, then a chip.
    let (chapter, _) = guitar_remedy::present::category(r.cx.tr, "music", "", "");
    let chapter = if chapter.is_empty() {
        guitar_core::data::wiki_categories().iter().find(|c| c.id == "music").unwrap().label.clone()
    } else {
        chapter
    };
    let in_music = guitar_core::data::wiki_by_category(Some("music")).len();
    let cards = r.test.reader_view().into_iter().filter(|n| n.role == Role::Button && n.name.as_deref() == Some(&chapter)).count();
    assert_eq!(cards, 2, "chip and card");
    press(&mut r.test, Role::Button, &chapter);
    assert!(shows(&r.test, &format!("{in_music} articles in {chapter}")), "{:?}", names(&r.test));
    assert!(r.test.node(Role::Button, &chapter).is_some_and(|n| n.selected == Some(true)));
    press(&mut r.test, Role::Button, "All chapters");
    // Search.
    let field = r.test.find(Role::TextInput, "Search wiki").or_else(|| r.test.find(Role::SearchInput, "Search wiki")).expect("search");
    field.focus();
    r.test.frames(1);
    r.test.type_text("caged");
    r.test.frames(3);
    assert!(shows_part(&r.test, "matching “caged”"), "{:?}", names(&r.test));
    assert!(shows(&r.test, "The CAGED system") || shows_part(&r.test, "CAGED"));
    r.test.type_text("zzzq");
    r.test.frames(3);
    assert!(shows(&r.test, "No articles matched. Try “scale”, “CAGED”, “capo”, or “practice”."));
    assert!(shows_part(&r.test, "0 articles matching"));
}

#[test]
fn an_article_reads_with_contents_related_and_neighbours() {
    let mut r = start();
    let article = wiki_article("major-scale").unwrap();
    go(&mut r, "/wiki/major-scale");
    assert_eq!(heading(&r.test, 1).as_deref(), Some(article.title.as_str()));
    assert!(shows(&r.test, "On this page"));
    assert!(!r.test.find_all(Role::Table).is_empty(), "the article's table");
    let first = guitar_core::wiki_markdown::section_headings_from_body(&article.body)[1].clone();
    press(&mut r.test, Role::Link, &first.text);
    r.test.frames(2);
    assert!(r.test.node(Role::Heading(2), &first.text).is_some_and(|n| n.focused));
    assert!(shows(&r.test, "Keep reading"));
    // The next one in the chapter.
    let same = guitar_core::data::wiki_by_category(Some(&article.category));
    let at = same.iter().position(|a| a.id == article.id).unwrap();
    press(&mut r.test, Role::Button, &format!("{} →", same[at + 1].title));
    assert_eq!(route(&r), format!("/wiki/{}", same[at + 1].id));
    press(&mut r.test, Role::Button, &format!("← {}", article.title));
    assert_eq!(route(&r), "/wiki/major-scale");
    // Related articles open; the footer links lead on.
    let related = guitar_remedy::pages::wiki::related(article, 6);
    press(&mut r.test, Role::Link, &related[0].title);
    assert_eq!(route(&r), format!("/wiki/{}", related[0].id));
    press(&mut r.test, Role::Link, "Practice");
    assert_eq!(r.cx.router.route_untracked().path(), "/practice");
    go(&mut r, "/wiki/major-scale");
    press(&mut r.test, Role::Button, "Encyclopedia home");
    assert_eq!(route(&r), "/wiki");
    // A slug of the title finds it; an unknown one shows the home.
    go(&mut r, "/wiki/the-major-scale");
    assert_eq!(heading(&r.test, 1).as_deref(), Some(article.title.as_str()));
    go(&mut r, "/wiki/no-such-page");
    assert_eq!(heading(&r.test, 1).as_deref(), Some("GuitarRemedy Wiki"));
}

#[test]
fn the_wiki_follows_the_language() {
    let mut r = start();
    r.cx.s.app.update(|a| {
        a.set_locale("de");
    });
    go(&mut r, "/wiki/major-scale");
    let title = heading(&r.test, 1).unwrap();
    assert_ne!(title, "The major scale");
    assert!(!shows(&r.test, "On this page"));
}

// ---- audit and pictures ------------------------------------------------------------------------

#[test]
fn learn_and_wiki_pass_the_audit_wide_and_narrow() {
    let mut r = start();
    let id = r.test.host().window_ids()[0];
    let routes = ["/learn/1", "/learn/3", "/learn/9", "/learn/11", "/learn/12", "/learn/14", "/wiki", "/wiki/major-scale"];
    for locale in ["en", "de"] {
        r.cx.s.app.update(|a| {
            a.set_locale(locale);
            a.set_current_day(3);
        });
        for (w, h) in [(1280.0, 900.0), (360.0, 760.0)] {
            r.test.host().user_resize(id, Size::new(w, h));
            r.test.frames(3);
            for path in routes {
                go(&mut r, path);
                clean(&r.test, &format!("{locale} {w} {path}"));
                open_all(&mut r.test);
                clean(&r.test, &format!("{locale} {w} {path} opened"));
            }
            // Whole pages for the side-by-side look.
            r.test.host().user_resize(id, Size::new(w, 4000.0));
            let w = w as u32;
            for (path, name) in [("/learn/3", "learn-3"), ("/wiki", "wiki"), ("/wiki/major-scale", "wiki-article")] {
                go(&mut r, path);
                picture(&mut r.test, &format!("gr-learn-{name}-{locale}-{w}.png"));
            }
            if locale == "en" {
                r.test.host().user_resize(id, Size::new(w as f32, 7000.0));
                go(&mut r, "/learn/3");
                open_all(&mut r.test);
                picture(&mut r.test, &format!("gr-learn-learn-3-open-en-{w}.png"));
                for day in [11, 14] {
                    go(&mut r, &format!("/learn/{day}"));
                    picture(&mut r.test, &format!("gr-learn-learn-{day}-en-{w}.png"));
                }
                go(&mut r, "/learn/9");
                press(&mut r.test, Role::Button, "Go to practice step 3");
                picture(&mut r.test, &format!("gr-learn-learn-9-step3-en-{w}.png"));
                go(&mut r, "/learn/1");
                press(&mut r.test, Role::Radio, "Ready to move on");
                press(&mut r.test, Role::Button, "Save & complete lesson");
                picture(&mut r.test, &format!("gr-learn-learn-1-saved-en-{w}.png"));
                r.cx.s.app.update(|a| a.completed_lessons.clear());
                r.cx.s.lessons.update(|l| l.sessions.clear());
            }
            r.test.host().user_resize(id, Size::new(w as f32, h));
            r.test.frames(2);
        }
    }
}
