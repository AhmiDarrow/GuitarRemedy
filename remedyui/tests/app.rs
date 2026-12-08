//! The app run headless on sound hardware and a clock of the test's own: the frame and its
//! navigation, the stores on disk, every language, the audio session, Home and Profile,
//! the accessibility audit at desktop and phone widths, and pictures for review
//! (`APP_SHOTS=<folder>`).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use guitar_core::Msg;
use guitar_core::app_store::AppState;
use guitar_core::metronome::DEFAULT_METRONOME;
use guitar_core::score::{TabNote, TabScore};
use remedy_ui::a11y::Role;
use remedy_ui::core::Size;
use remedy_ui::devtools::audit;
use remedy_ui::playback::{
    AudioFormat, AudioInput, AudioOutput, Decoder, MediaError, MediaHost, MediaSource,
};
use remedy_ui::testing::TestApp;

use guitar_remedy::audio::{Audio, Owner};
use guitar_remedy::cx::Cx;
use guitar_remedy::i18n::{self, LOCALES, Tr, catalog, detect, match_locale, plural_category};
use guitar_remedy::store::{self, Files};
use guitar_remedy::update::{self as updates, UpdateOptions};
use guitar_remedy::widgets::tab_view::{TabViewProps, tab_view};
use guitar_remedy::{Options, config, open, pages};
use remedy_ui::update::UpdateState;

// ---- sound and time of the test's own ---------------------------------------------------

/// Speakers that take everything at once, and a microphone that hums an A.
struct FakeSound;

struct Speaker(u64);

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

struct Hum(Instant, usize);

impl AudioInput for Hum {
    fn format(&self) -> AudioFormat {
        AudioFormat::new(48_000, 1)
    }
    fn period(&self) -> Duration {
        Duration::from_millis(10)
    }
    fn read(&mut self, into: &mut Vec<f32>) -> Result<usize, MediaError> {
        let due = (self.0.elapsed().as_secs_f64() * 48_000.0) as usize;
        let count = due.saturating_sub(self.1);
        into.extend(
            (self.1..due).map(|i| (0.3 * (std::f64::consts::TAU * 110.0 * i as f64 / 48_000.0).sin()) as f32),
        );
        self.1 = due;
        Ok(count)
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
        Ok(Box::new(Hum(Instant::now(), 0)))
    }
}

/// 2026-11-28 09:00 UTC.
const START_MS: f64 = 1_795_856_400_000.0;

struct Run {
    test: TestApp,
    cx: Cx,
    clock: Rc<Cell<f64>>,
}

type Extra = Box<dyn FnOnce(&Cx)>;

fn start_with(dir: Option<&Path>, extra: Option<Extra>) -> Run {
    start_updating(dir, extra, UpdateOptions { automatic: false, ..UpdateOptions::default() })
}

fn start_updating(dir: Option<&Path>, extra: Option<Extra>, update: UpdateOptions) -> Run {
    let slot: Rc<RefCell<Option<Cx>>> = Rc::default();
    let clock = Rc::new(Cell::new(START_MS));
    let (given, time) = (slot.clone(), clock.clone());
    let config = match dir {
        Some(d) => config().data_dir(d),
        None => config(),
    };
    let mut test = TestApp::new(config, move |app| {
        let options = Options { host: Some(Arc::new(FakeSound)), clock: Rc::new(move || time.get()), update };
        open(app, options, move |cx| {
            if let Some(f) = extra {
                f(cx);
            }
            *given.borrow_mut() = Some(cx.clone());
        });
    });
    test.frames(3);
    let cx = slot.borrow().clone().expect("the window opened");
    Run { test, cx, clock }
}

fn start() -> Run {
    start_with(None, None)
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

fn heading(test: &TestApp) -> Option<String> {
    test.reader_view().into_iter().find(|n| n.role == Role::Heading(1)).and_then(|n| n.name)
}

fn finish_onboarding(r: &mut Run) {
    press(&mut r.test, Role::Button, "Get started");
    press(&mut r.test, Role::Button, "Start learning");
    assert!(r.cx.s.app.with_untracked(|a| a.onboarded).unwrap());
}

/// Lets real time and the headless clock pass together until `done`.
fn wait(test: &mut TestApp, what: &str, done: impl Fn(&TestApp) -> bool) {
    for _ in 0..400 {
        if done(test) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
        test.host().advance(Duration::from_millis(20));
        test.frames(1);
    }
    panic!("never happened: {what}\n{:?}", names(test));
}

fn picture(test: &mut TestApp, file: &str) {
    let Some(dir) = std::env::var_os("APP_SHOTS") else { return };
    // Images decode off the UI thread: give them a moment.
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
    let problems = audit(&test.ui().unwrap());
    assert!(problems.is_empty(), "{what}: {problems:#?}");
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("guitar-remedy-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

// ---- languages --------------------------------------------------------------------------

#[test]
fn every_language_loads_and_counts() {
    for (i, (id, native, _)) in LOCALES.iter().enumerate() {
        let c = catalog(i);
        assert!(c.len() > 500, "{id}: {} strings", c.len());
        if i > 0 {
            assert!(c.contains_key("lesson.1.title"), "{id}: no lesson content");
            assert!(
                c.contains_key("wiki.cat.theory.label") || c.keys().any(|k| k.starts_with("wiki.")),
                "{id}: no wiki"
            );
            assert!(c.keys().any(|k| k.starts_with("lib.")), "{id}: no library");
        }
        assert!(!native.is_empty());
    }
    assert_eq!(match_locale("pt"), i18n::index_of("pt-BR"));
    assert_eq!(match_locale("zh-TW"), None);
    assert_eq!(match_locale("zh-Hans-CN"), i18n::index_of("zh-CN"));
    assert_eq!(detect(&["sv-SE".into(), "de-AT".into()]), 3);
    assert_eq!(detect(&[]), 0);
    for (n, ru, pl) in [
        (1.0, "one", "one"),
        (3.0, "few", "few"),
        (5.0, "many", "many"),
        (21.0, "one", "many"),
        (22.0, "few", "few"),
    ] {
        assert_eq!(plural_category("ru", n), ru, "ru {n}");
        assert_eq!(plural_category("pl", n), pl, "pl {n}");
    }
    assert_eq!(plural_category("fr", 0.0), "one");
    assert_eq!(plural_category("en", 0.0), "other");
    assert_eq!(plural_category("ja", 1.0), "other");

    // Lookups as runtime.ts does them, in a runtime of the test's own.
    let mut test = TestApp::window(|_, _| {});
    let _ = test.ui();
    let tr = Tr::new(0);
    assert_eq!(tr.count("shell.streak", 1.0, &[]), "1 day streak");
    assert_eq!(tr.fx("Day {day}: {title}", &[("day", "3".into())]), "Day 3: {title}");
    let nested = Msg::new("Converter failed: {detail}").with_msg("detail", Msg::new("Unknown format"));
    assert_eq!(tr.msg(&nested), "Converter failed: Unknown format");
    tr.0.set(i18n::index_of("de").unwrap());
    assert_eq!(tr.tx("Learn"), "Lernen");
    assert_ne!(tr.msg(&nested), "Converter failed: Unknown format");
    assert_eq!(tr.tx("A string no catalog has"), "A string no catalog has");
    assert!(tr.tx_key("lesson.1.title", "x", &[]) != "x");
    tr.0.set(i18n::index_of("ru").unwrap());
    assert!(tr.count("favorites", 3.0, &[]).starts_with('3'));
    test.frames(1);
}

/// Every interface string the app looks up is a key of the shipped English catalog, so a
/// typo cannot silently stay untranslated.
#[test]
fn every_interface_string_is_in_the_catalog() {
    fn literals(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        for call in ["tx(", "fx("] {
            let mut rest = text;
            while let Some(at) = rest.find(call) {
                rest = &rest[at + call.len()..];
                let trimmed = rest.trim_start();
                let Some(body) = trimmed.strip_prefix('"') else { continue };
                let mut s = String::new();
                let mut chars = body.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some(o) => s.push(o),
                            None => break,
                        },
                        c => s.push(c),
                    }
                }
                out.push(s);
            }
        }
        out
    }
    fn walk(dir: &Path, found: &mut Vec<(PathBuf, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                found.extend(literals(&text).into_iter().map(|l| (path.clone(), l)));
            }
        }
    }
    let mut found = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    assert!(found.len() > 200, "{}", found.len());
    let en = catalog(0);
    let missing: Vec<_> = found.iter().filter(|(_, k)| !k.is_empty() && !en.contains_key(k)).collect();
    assert!(missing.is_empty(), "not in en.json: {missing:#?}");
}

// ---- the stores -------------------------------------------------------------------------

#[test]
fn stores_survive_restarts_and_damage() {
    let dir = temp_dir("stores");
    {
        let mut r = start_with(Some(&dir), None);
        finish_onboarding(&mut r);
        r.cx.s.app.update(|a| {
            a.set_display_name("Ahmi");
            a.set_a4(432.0);
            a.complete_lesson(1);
        });
        r.cx.s.practice.update(|p| p.configure(Some(30), Some(5), None));
        r.cx.s.lessons.update(|l| l.assess(2, guitar_core::lesson_store::Confidence::Steady, "2026-11-28"));
        r.test.frames(2);
    }
    let files = Files(Some(dir.clone()));
    for key in [store::APP, store::LESSONS, store::PRACTICE, store::USER_TABS] {
        assert!(files.read(key).is_some(), "{key} saved");
        assert!(!dir.join(format!("{key}.json.tmp")).exists(), "{key}: no temporary file left");
    }
    {
        let r = start_with(Some(&dir), None);
        let a = r.cx.s.app.with_untracked(Clone::clone).unwrap();
        assert!(a.onboarded, "no second onboarding");
        assert_eq!((a.display_name.as_str(), a.a4, a.current_day), ("Ahmi", 432.0, 2));
        assert_eq!(r.cx.audio.a4(), 432.0, "playback follows Profile's A4");
        assert_eq!(r.cx.s.practice.with_untracked(|p| (p.minutes, p.days)).unwrap(), (30, 5));
        assert!(r.cx.s.lessons.with_untracked(|l| l.sessions.contains_key(&2)).unwrap());
        assert!(shows(&r.test, "Ahmi"), "{:?}", names(&r.test));
    }
    // Damaged files: the app opens on defaults (and what still reads).
    std::fs::write(dir.join(format!("{}.json", store::APP)), "{\"state\": {\"displayName\": 7, \"bpm\": 120")
        .unwrap();
    std::fs::write(dir.join(format!("{}.json", store::PRACTICE)), [0xff, 0xfe, 0x00]).unwrap();
    std::fs::write(dir.join(format!("{}.json", store::USER_TABS)), "[{\"broken\": true}, 5]").unwrap();
    std::fs::write(
        dir.join(format!("{}.json", store::LESSONS)),
        "{\"state\":{\"sessions\":{\"3\":{\"segment\":2},\"x\":1}}}",
    )
    .unwrap();
    {
        let r = start_with(Some(&dir), None);
        let a = r.cx.s.app.with_untracked(Clone::clone).unwrap();
        assert_eq!(a, AppState { locale: a.locale.clone(), ..AppState::default() });
        assert_eq!(r.cx.s.practice.with_untracked(|p| p.minutes).unwrap(), 20);
        assert!(r.cx.s.tabs.with_untracked(|t| t.tabs.is_empty()).unwrap());
        assert!(r.cx.s.lessons.with_untracked(|l| l.sessions.contains_key(&3)).unwrap());
        assert!(shows(&r.test, "Get started"), "the damaged profile starts over");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- type ---------------------------------------------------------------------------------

/// The face text is drawn in for `families` at `weight`: the bundled file and its weight.
fn drawn_face(families: &[String], weight: f32, text: &str) -> Vec<(&'static str, u16)> {
    use remedy_ui::text::{ParagraphOptions, RichText, TextEngine, TextStyle};
    let mut engine = TextEngine::new((config().fonts)());
    let mut style = TextStyle::default();
    (style.families, style.weight, style.size) = (families.to_vec(), weight, 14.0);
    let p = engine.layout(&RichText::plain(text), &style, ParagraphOptions::default());
    p.glyph_runs()
        .iter()
        .map(|run| {
            remedy_ui_fonts::all()
                .iter()
                .find(|f| f.data == run.font.bytes())
                .map_or(("another face", 0), |f| (f.family, f.weight))
        })
        .collect()
}

/// Every typeface on offer draws body text and headings in its own bundled files at the
/// weights the pages use, the nearest weight a family has where it lacks one (Remedy Sans
/// and Ahmi Pixel come in Regular and Bold); fixed-width text is Ahmi Print.
#[test]
fn every_font_choice_resolves_to_the_bundled_faces() {
    for (id, family, _) in guitar_remedy::fonts::FONTS {
        let t = guitar_remedy::fonts::with_font(guitar_remedy::theme(), id);
        let heavy = |w: u16| remedy_ui_fonts::all().iter().any(|f| f.family == family && f.weight == w);
        for (weight, want) in [(400.0, 400), (600.0, if heavy(600) { 600 } else { 700 }), (700.0, 700)] {
            for families in [t.families(false, false), t.families(false, true)] {
                let faces = drawn_face(&families, weight, "Grab a pick");
                assert!(!faces.is_empty());
                assert!(faces.iter().all(|f| *f == (family, want)), "{family} at {weight}: {faces:?}");
            }
        }
        let mono = drawn_face(&t.families(true, false), 400.0, "0:42 3 5 7");
        assert!(mono.iter().all(|f| *f == ("AhmiPrint", 400)), "{mono:?}");
    }
}

/// The Font setting on Profile applies to every window at once, is kept in the data folder,
/// survives a language switch and comes back on the next start.
#[test]
fn the_font_setting_applies_live_and_is_kept() {
    let dir = std::env::temp_dir().join(format!("gr-font-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    {
        let mut r = start_with(Some(&dir), None);
        finish_onboarding(&mut r);
        r.cx.go("/profile");
        r.test.frames(3);
        let family = |r: &Run| r.test.ui().unwrap().theme().font_families[0].clone();
        assert_eq!(family(&r), "Remedy Sans UI");
        assert!(shows(&r.test, "Font"), "the picker beside the language: {:?}", names(&r.test));
        guitar_remedy::fonts::choose(&r.cx, "ahmi-pixel");
        r.test.frames(3);
        assert_eq!(family(&r), "Ahmi Pixel");
        r.cx.s.app.update(|a| {
            a.set_locale("de");
        });
        r.test.frames(3);
        assert_eq!(family(&r), "Ahmi Pixel", "a language switch keeps it");
        assert!(shows(&r.test, "Schrift"), "the label in German: {:?}", names(&r.test));
    }
    let mut r = start_with(Some(&dir), None);
    r.test.frames(2);
    assert_eq!(r.test.ui().unwrap().theme().font_families[0], "Ahmi Pixel", "kept for the next start");
    drop(r);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every route passes the audit in each of Remedy's faces (Ahmi Pixel is the widest), in
/// English, German, Japanese and Russian, on a desktop and on a phone.
#[test]
fn every_route_in_every_font_passes_the_audit() {
    let mut r = start();
    finish_onboarding(&mut r);
    seed_tab(&r);
    r.cx.s.app.update(|a| a.set_display_name("Maximiliane Wolfeschlegelsteinhausenberger-Rodríguez"));
    r.cx.start_practice("Tune up & settle in", 2.0);
    let id = r.test.host().window_ids()[0];
    for (font, _, _) in guitar_remedy::fonts::FONTS.into_iter().skip(1) {
        guitar_remedy::fonts::choose(&r.cx, font);
        for locale in ["en", "de", "ja", "ru"] {
            r.cx.s.app.update(|a| {
                a.set_locale(locale);
            });
            for (w, h) in [(1280.0, 900.0), (360.0, 760.0)] {
                r.test.host().user_resize(id, Size::new(w, h));
                r.test.frames(3);
                for (route, tool) in ROUTES {
                    match tool {
                        Some(t) => r.cx.go_tool(t),
                        None => r.cx.go(route),
                    }
                    r.test.frames(3);
                    clean(&r.test, &format!("{font} {locale} {w} {route} {tool:?}"));
                }
            }
        }
    }
    // Pictures of the widest face for review.
    guitar_remedy::fonts::choose(&r.cx, "ahmi-pixel");
    for (locale, w) in [("en", 1280.0), ("de", 360.0)] {
        r.cx.s.app.update(|a| {
            a.set_locale(locale);
        });
        r.test.host().user_resize(id, Size::new(w, 3200.0));
        r.cx.go("/");
        r.test.frames(3);
        picture(&mut r.test, &format!("gr-font-pixel-home-{locale}-{w}.png"));
    }
}

// ---- audio --------------------------------------------------------------------------------

fn score() -> TabScore {
    let note = |string, fret, time| TabNote { string, fret, time, duration: 1.0, ..TabNote::default() };
    TabScore {
        title: Some("Test riff".into()),
        tempo: Some(120.0),
        time_sig: Some([4, 4]),
        notes: vec![note(5, 0, 0.0), note(5, 3, 1.0), note(4, 2, 2.0), note(3, 0, 3.0), note(2, 2, 3.0)],
        ..TabScore::default()
    }
}

#[test]
fn a_tab_view_removed_while_playing_stops_cleanly() {
    // Its `on_removed` stop runs after the view's signals are gone: it must not panic.
    let shown = remedy_ui::reactive::Signal::new(0u32);
    let extra: Extra = Box::new(move |cx: &Cx| {
        let c = cx.clone();
        let view = guitar_remedy::view::region(&cx.ui, move || shown.get(), move |k| {
            if *k == 0 { tab_view(&c, &score(), TabViewProps::default()) } else { remedy_ui::widgets::column(&c.ui) }
        });
        cx.ui.root().child(view);
    });
    let mut r = start_with(None, Some(extra));
    finish_onboarding(&mut r);
    // The grid: one focusable grid, the keys walk its hits and it says each hit's notes.
    let value = |r: &Run| r.test.node(Role::Grid, "Test riff").and_then(|n| n.value).unwrap_or_default();
    assert!(value(&r).starts_with("1 / 4: "), "{:?}", value(&r));
    r.test.find(Role::Grid, "Test riff").expect("the tab grid").focus();
    r.test.key(remedy_ui::input::KeyEvent::press(remedy_ui::input::Key::End));
    assert!(value(&r).starts_with("4 / 4: ") && value(&r).contains(", "), "a two-note hit: {:?}", value(&r));
    press(&mut r.test, Role::Button, "Play tab");
    assert_eq!(r.cx.audio.owner_untracked(), Owner::Tabs);
    shown.set(1);
    r.test.frames(2);
    assert_eq!(r.cx.audio.owner_untracked(), Owner::Idle, "removal gave the session back");
    assert!(!shows(&r.test, "Stop playback"));
    // And a stopped view removed after being shown again.
    shown.set(0);
    r.test.frames(2);
    shown.set(1);
    r.test.frames(2);
}

#[test]
fn the_audio_session_has_one_owner() {
    let extra: Extra = Box::new(|cx: &Cx| {
        let view = tab_view(cx, &score(), TabViewProps::default());
        cx.ui.root().child(view);
    });
    let mut r = start_with(None, Some(extra));
    finish_onboarding(&mut r);
    let audio = r.cx.audio.clone();

    // The tab takes the session and lights its hits as the audio clock reaches them.
    press(&mut r.test, Role::Button, "Play tab");
    assert_eq!(audio.owner_untracked(), Owner::Tabs);
    assert!(shows(&r.test, "Stop playback"));
    wait(&mut r.test, "a sounding hit", |_| audio.voices() > 0);

    // A scale takes over: the tab hears it and stops.
    let lit = Rc::new(Cell::new(0));
    let l = lit.clone();
    let length = audio
        .play_scale("A", "minor_pentatonic", 1, false, 240.0, Some(Rc::new(move |_| l.set(l.get() + 1))))
        .unwrap();
    assert!(length > 0.0);
    r.test.frames(2);
    assert_eq!(audio.owner_untracked(), Owner::Scale);
    assert!(shows(&r.test, "Play tab"), "the tab stopped: {:?}", names(&r.test));
    wait(&mut r.test, "scale highlights", |_| lit.get() >= 3);

    // The metronome silences the scale and owns the session until stopped.
    let beats = Rc::new(Cell::new(0));
    let b = beats.clone();
    let generation = audio.generation();
    audio.start_metronome(DEFAULT_METRONOME, move |_| b.set(b.get() + 1)).unwrap();
    assert_eq!(audio.owner_untracked(), Owner::Metronome);
    assert!(audio.generation() > generation, "leaving the scale hard-stopped its notes");
    wait(&mut r.test, "clicks", |_| beats.get() >= 2);

    // Taking the tab back stops the metronome.
    press(&mut r.test, Role::Button, "Play tab");
    assert_eq!(audio.owner_untracked(), Owner::Tabs);
    r.test.frames(1);
    assert!(!audio.metronome_running());
    press(&mut r.test, Role::Button, "Stop playback");
    assert_eq!(audio.owner_untracked(), Owner::Idle);

    // Release only frees the session for its owner.
    audio.claim(Owner::Scale);
    audio.release(Owner::Tabs);
    assert_eq!(audio.owner_untracked(), Owner::Scale);
    audio.release(Owner::Scale);
    assert_eq!(audio.owner_untracked(), Owner::Idle);

    // The microphone gives the tuner its analysis windows.
    let mic = guitar_remedy::audio::Mic::open(&audio.host().unwrap());
    mic.set_fft_size(2048);
    let got = Rc::new(RefCell::new(Vec::new()));
    let g = got.clone();
    wait(&mut r.test, "microphone windows", move |_| {
        g.borrow_mut().extend(mic.windows());
        !g.borrow().is_empty()
    });
    assert!(got.borrow().iter().all(|w| w.len() == 2048 || w.len() == 8192));

    // Without sound hardware, playing says why.
    let silent = Audio::new(None);
    assert_eq!(silent.play_note(60, 0.4, None, None), Err(guitar_remedy::audio::START_FAILED.to_owned()));
    let decoded = guitar_remedy::audio::decode_audio(&audio.host().unwrap(), b"RIFF", "song.wav", &|| false);
    assert!(decoded.is_err());
}

// ---- the frame ----------------------------------------------------------------------------

#[test]
fn navigation_routes_menu_and_languages() {
    let mut r = start();
    assert!(shows(&r.test, "Welcome to GuitarRemedy"), "onboarding first: {:?}", names(&r.test));
    press(&mut r.test, Role::Button, "Get started");
    assert!(shows(&r.test, "Quick setup"));
    press(&mut r.test, Role::Button, "Back");
    press(&mut r.test, Role::Button, "Get started");
    press(&mut r.test, Role::Button, "Start learning");
    assert!(!shows(&r.test, "Quick setup"));
    assert_eq!(r.cx.s.app.with_untracked(|a| a.display_name.clone()).unwrap(), "Player");

    let path = |r: &Run| r.cx.router.route_untracked().path().to_owned();
    for (tab, to, title) in [
        ("Learn", "/learn/1", "Let’s play."),
        ("Library", "/library", "Library"),
        ("Practice", "/practice", "Practice room"),
        ("Upload", "/upload", "Song → tabs"),
        ("Wiki", "/wiki", "GuitarRemedy Wiki"),
        ("About", "/about", "GuitarRemedy"),
        ("You", "/profile", "Player"),
        ("Home", "/", "Your next song starts here."),
    ] {
        press(&mut r.test, Role::Tab, tab);
        assert_eq!(path(&r), to);
        assert_eq!(heading(&r.test).as_deref(), Some(title), "{tab}");
        assert!(r.test.node(Role::Tab, tab).is_some_and(|n| n.selected == Some(true)), "{tab} is current");
    }

    // The logo menu opens Practice on a tool, as route state.
    press(&mut r.test, Role::Tab, "About");
    press(&mut r.test, Role::Button, "Open app menu");
    assert!(shows(&r.test, "Fretboard") && shows(&r.test, "Check for updates"));
    press(&mut r.test, Role::Button, "Tuner");
    assert_eq!(path(&r), "/practice");
    assert_eq!(r.cx.route_tool().as_deref(), Some("tuner"));
    assert!(!shows(&r.test, "Check for updates"), "the menu closed");
    assert!(r.cx.router.back());
    r.test.frames(2);
    assert_eq!(path(&r), "/about");

    // Route parameters and queries, and unknown routes going home.
    r.cx.go("/learn/3");
    r.test.frames(2);
    assert_eq!(pages::param(&r.cx.router.route_untracked(), "/learn/:day", "day").as_deref(), Some("3"));
    r.cx.go("/library?item=a-minor-pentatonic");
    r.test.frames(2);
    assert_eq!(r.cx.router.route_untracked().query("item").as_deref(), Some("a-minor-pentatonic"));
    r.cx.go("/wiki/the-circle-of-fifths");
    r.test.frames(2);
    assert_eq!(heading(&r.test).as_deref(), Some("GuitarRemedy Wiki"));
    r.cx.go("/nowhere/at/all");
    r.test.frames(3);
    assert_eq!(path(&r), "/");

    // A language switch is live, everywhere at once.
    r.cx.s.app.update(|a| {
        a.set_locale("de");
    });
    r.test.frames(3);
    assert!(shows(&r.test, "Lernen"), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Hauptnavigation"));
    assert_eq!(r.cx.tr.id(), "de");

    // Phone width: a bottom bar instead of the rail.
    let id = r.test.host().window_ids()[0];
    r.test.host().user_resize(id, Size::new(360.0, 720.0));
    r.test.frames(3);
    assert!(shows(&r.test, "Mobile Navigation"), "{:?}", names(&r.test));
    assert!(!shows(&r.test, "Hauptnavigation"));
}

// ---- Home and Profile ---------------------------------------------------------------------

#[test]
fn home_plan_timer_and_journal() {
    let mut r = start();
    finish_onboarding(&mut r);
    assert!(shows(&r.test, "Your 20-minute practice"), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Tune up & settle in"));
    assert!(shows_part(&r.test, "Day 1: "));

    // The warm-up starts the timer and opens the tuner.
    press(&mut r.test, Role::Button, "Start warm-up");
    assert_eq!(r.cx.router.route_untracked().path(), "/practice");
    assert_eq!(r.cx.route_tool().as_deref(), Some("tuner"));
    assert!(shows(&r.test, "Practice timer"));
    assert!(shows(&r.test, "Focused practice"));
    r.clock.set(START_MS + 95_000.0);
    r.test.host().advance(Duration::from_millis(1100));
    r.test.frames(2);
    assert!(shows(&r.test, "1 minutes 35 seconds"), "{:?}", names(&r.test));

    // Pausing banks the time; the timer follows to other pages.
    press(&mut r.test, Role::Button, "Pause");
    assert!(shows(&r.test, "Paused"));
    r.clock.set(START_MS + 500_000.0);
    press(&mut r.test, Role::Tab, "Home");
    assert!(shows(&r.test, "A practice timer is already open. Save or discard it before starting another."));
    assert!(r.test.node(Role::Button, "Start lesson").is_some_and(|n| n.disabled));

    // Save it to the journal: a streak day and an entry.
    press(&mut r.test, Role::Button, "Finish & save practice");
    let note = r
        .test
        .find(Role::MultilineTextInput, "What improved? What needs another try?")
        .or_else(|| r.test.find(Role::TextInput, "What improved? What needs another try?"))
        .expect("the note field");
    note.focus();
    r.test.type_text("Cleaner G string");
    press(&mut r.test, Role::Button, "Save practice");
    assert!(shows(&r.test, "Practice saved to your journal."));
    assert_eq!(r.cx.s.app.with_untracked(|a| a.streak).unwrap(), 1);
    assert_eq!(
        r.cx.s.app.with_untracked(|a| a.last_practice_date.clone()).unwrap().as_deref(),
        Some("2026-11-28")
    );
    press(&mut r.test, Role::Button, "Dismiss");
    assert!(shows(&r.test, "A little practice. A little progress."));
    press(&mut r.test, Role::Link, "See your practice journal");
    assert_eq!(r.cx.router.route_untracked().path(), "/profile");
    assert!(shows(&r.test, "1 minutes in the last 7 days"), "{:?}", names(&r.test));
    let id = r.test.host().window_ids()[0];
    r.test.host().user_resize(id, Size::new(1280.0, 3200.0));
    picture(&mut r.test, "gr-journal-en-1280.png");
    let delete = "Delete practice entry: Tune up & settle in on 2026-11-28";
    assert!(shows(&r.test, delete));
    press(&mut r.test, Role::Button, delete);
    assert!(shows(&r.test, "Your first saved practice will appear here."));

    // A review that has come shows on Home and leads to its lesson.
    r.cx.s.lessons.update(|l| l.assess(1, guitar_core::lesson_store::Confidence::Building, "2026-11-26"));
    press(&mut r.test, Role::Tab, "Home");
    assert!(shows_part(&r.test, "Keep what you learned · 1 due for review"));
    assert!(shows_part(&r.test, "Recall: "));
    press(&mut r.test, Role::Button, "Review day 1");
    assert_eq!(r.cx.router.route_untracked().path(), "/learn/1");

    // Short practice cannot be saved.
    press(&mut r.test, Role::Tab, "Home");
    press(&mut r.test, Role::Button, "Start lesson");
    assert_eq!(r.cx.router.route_untracked().path(), "/learn/1");
    press(&mut r.test, Role::Button, "Finish & save practice");
    assert!(r.test.node(Role::Button, "Save practice").is_some_and(|n| n.disabled));
    press(&mut r.test, Role::Button, "Discard timer");
    assert!(!shows(&r.test, "Practice timer"));
}

#[test]
fn profile_settings_follow_the_player() {
    let mut r = start();
    finish_onboarding(&mut r);
    press(&mut r.test, Role::Tab, "You");
    assert!(shows(&r.test, "365-day path"));
    assert!(shows(&r.test, "Up next · Day 1"));
    let field = r.test.find(Role::TextInput, "Display name").expect("the name field");
    field.focus();
    r.test.type_text(" Ahmi");
    r.test.frames(2);
    assert_eq!(r.cx.s.app.with_untracked(|a| a.display_name.clone()).unwrap(), "Player Ahmi");
    press(&mut r.test, Role::Check, "Left-handed fretboard");
    assert!(r.cx.s.app.with_untracked(|a| a.lefty).unwrap());
    r.cx.s.app.update(|a| a.set_tuning_name("custom"));
    r.test.frames(2);
    assert!(shows_part(&r.test, "Custom open-string MIDI"));
    assert!(r.test.find(Role::TextInput, "E").is_some() || r.test.find(Role::SpinButton, "E").is_some());
    r.cx.s.app.update(|a| {
        a.set_a4(442.0);
    });
    r.test.frames(2);
    assert_eq!(r.cx.audio.a4(), 442.0);
    r.cx.s.app.update(|a| a.complete_lesson(1));
    r.test.frames(2);
    assert!(shows(&r.test, "Up next · Day 2"));
    assert!(shows(&r.test, "0 saved tabs") || shows_part(&r.test, "saved tabs"));
    press(&mut r.test, Role::Button, "Open metronome");
    assert_eq!(r.cx.route_tool().as_deref(), Some("metronome"));
}

// ---- accessibility and pictures -------------------------------------------------------------

#[test]
fn every_page_passes_the_audit_wide_and_narrow() {
    let mut r = start();
    picture(&mut r.test, "gr-onboarding.png");
    clean(&r.test, "onboarding");
    press(&mut r.test, Role::Button, "Get started");
    clean(&r.test, "setup");
    picture(&mut r.test, "gr-setup.png");
    press(&mut r.test, Role::Button, "Start learning");
    r.cx.start_practice("Tune up & settle in", 2.0);
    r.test.frames(2);
    let routes = ["/", "/profile", "/learn", "/library", "/practice", "/upload", "/wiki", "/about"];
    let id = r.test.host().window_ids()[0];
    for (locale, sizes) in
        [("en", [(1280.0, 900.0), (360.0, 760.0)]), ("de", [(1280.0, 900.0), (360.0, 760.0)])]
    {
        r.cx.s.app.update(|a| {
            a.set_locale(locale);
        });
        for (w, h) in sizes {
            r.test.host().user_resize(id, Size::new(w, h));
            r.test.frames(3);
            for route in routes {
                r.cx.go(route);
                r.test.frames(3);
                clean(&r.test, &format!("{locale} {w} {route}"));
            }
            // Tall windows, so a picture holds the whole page as the web's full-page shots do.
            r.test.host().user_resize(id, Size::new(w, 3200.0));
            for route in ["/", "/profile"] {
                r.cx.go(route);
                r.test.frames(3);
                let name = if route == "/" { "home" } else { "profile" };
                picture(&mut r.test, &format!("gr-{name}-{locale}-{}.png", w as u32));
            }
        }
    }
    r.test.host().user_resize(id, Size::new(360.0, 760.0));
    r.cx.go("/");
    r.test.frames(2);
    press(&mut r.test, Role::Button, "App-Menü öffnen");
    clean(&r.test, "menu");
    picture(&mut r.test, "gr-menu-de-360.png");
}

// ---- the whole app ------------------------------------------------------------------------

/// `score()` in Your tabs as `user-test-riff`, for the routes that show a saved tab.
fn seed_tab(r: &Run) {
    let file = serde_json::json!({
        "format": "guitar-remedy-tab",
        "version": 1,
        "tab": {
            "id": "user-test-riff", "title": "Test riff",
            "createdAt": "2026-11-27T10:00:00.000Z", "updatedAt": "2026-11-27T10:00:00.000Z",
            "sourceKind": "midi", "tempoBpm": 120,
            "tab": { "title": "Test riff", "tempo": 120, "timeSig": [4, 4], "measures": [] },
            "score": serde_json::to_value(score()).unwrap(), "tags": ["riff"],
        },
    });
    let now = r.cx.iso_now();
    r.cx.s.tabs.update(|t| {
        assert!(t.import_gr_tab_json(&file.to_string(), &now).is_some());
        t.active_tab_id = None;
    });
}

/// Every route and its main states, in all languages, wide and on a phone, with a long name
/// and an open practice timer: nothing off the window, overlapping, unnamed or unreadable.
/// Every route the app has, with Practice's tools, and one it does not.
const ROUTES: [(&str, Option<&str>); 20] = [
    ("/", None),
    ("/learn", None),
    ("/learn/1", None),
    ("/learn/9", None),
    ("/learn/11", None),
    ("/learn/365", None),
    ("/library", None),
    ("/library?mine=1", None),
    ("/library?item=user-test-riff", None),
    ("/practice", Some("tools")),
    ("/practice", Some("metronome")),
    ("/practice", Some("tuner")),
    ("/practice", Some("fretboard")),
    ("/upload", None),
    ("/wiki", None),
    ("/wiki/major-scale", None),
    ("/wiki/no-such-article", None),
    ("/profile", None),
    ("/about", None),
    ("/no-such-page", None),
];

#[test]
fn every_route_in_every_language_passes_the_audit() {
    let mut r = start();
    finish_onboarding(&mut r);
    seed_tab(&r);
    r.cx.s.app.update(|a| a.set_display_name("Maximiliane Wolfeschlegelsteinhausenberger-Rodríguez"));
    r.cx.start_practice("Tune up & settle in", 2.0);
    let id = r.test.host().window_ids()[0];
    for (locale, _, _) in LOCALES {
        r.cx.s.app.update(|a| {
            a.set_locale(locale);
        });
        for (w, h) in [(1280.0, 900.0), (360.0, 760.0)] {
            r.test.host().user_resize(id, Size::new(w, h));
            r.test.frames(3);
            for (route, tool) in ROUTES {
                match tool {
                    Some(t) => r.cx.go_tool(t),
                    None => r.cx.go(route),
                }
                r.test.frames(3);
                clean(&r.test, &format!("{locale} {w} {route} {tool:?}"));
            }
            assert_eq!(r.cx.router.route_untracked().path(), "/", "an unknown route goes home");
            // The open editor.
            r.cx.go("/library?item=user-test-riff");
            r.test.frames(3);
            press(&mut r.test, Role::Button, &r.cx.tr.tx("Edit tab"));
            clean(&r.test, &format!("{locale} {w} editor"));
        }
    }
    // Onboarding (the welcome, then the setup step) in every language, on a phone.
    for (locale, _, _) in LOCALES {
        r.cx.s.app.update(|a| {
            a.set_locale(locale);
            a.onboarded = false;
        });
        r.test.frames(3);
        clean(&r.test, &format!("{locale} onboarding"));
        // The dialog keeps its step while open: the first pass shows the welcome.
        let start = r.cx.tr.tx("Get started");
        if shows(&r.test, &start) {
            press(&mut r.test, Role::Button, &start);
            clean(&r.test, &format!("{locale} setup"));
        }
        press(&mut r.test, Role::Button, &r.cx.tr.tx("Start learning"));
    }
}

/// What crosses pages, as in the web app: Home's links carry their route state, leaving a
/// page stops its sound and microphone and lets go of what it held, and the next page takes
/// the audio session from nothing.
#[test]
fn pages_hand_over_sound_microphone_and_route_state() {
    let mut r = start();
    finish_onboarding(&mut r);
    seed_tab(&r);
    let audio = r.cx.audio.clone();
    let path = |r: &Run| r.cx.router.route_untracked().path().to_owned();
    let home = |r: &mut Run| {
        r.cx.go("/");
        r.test.frames(3);
    };
    let discard = |r: &mut Run| {
        press(&mut r.test, Role::Button, "Finish & save practice");
        press(&mut r.test, Role::Button, "Discard timer");
        assert!(!r.cx.in_progress_untracked());
    };

    // Home → tuner, upload, library, Your tabs, the lesson.
    press(&mut r.test, Role::Button, "Tune up first");
    assert_eq!((path(&r), r.cx.route_tool().as_deref()), ("/practice".to_owned(), Some("tuner")));
    assert!(shows(&r.test, "Press Listen to tune"), "the tuner is the tool shown");
    home(&mut r);
    press(&mut r.test, Role::Button, "Song → tabs");
    assert_eq!(path(&r), "/upload");
    home(&mut r);
    press(&mut r.test, Role::Link, "See all");
    assert_eq!(path(&r), "/library");
    home(&mut r);
    press(&mut r.test, Role::Button, "Your tabs (1)");
    assert_eq!(r.cx.router.route_untracked().query("mine").as_deref(), Some("1"));
    home(&mut r);
    press(&mut r.test, Role::Button, "Open lesson");
    assert_eq!(path(&r), "/learn/1");
    // The plan's steps start the timer and open their pages.
    home(&mut r);
    press(&mut r.test, Role::Button, "Start warm-up");
    assert_eq!((path(&r), r.cx.route_tool().as_deref()), ("/practice".to_owned(), Some("tuner")));
    discard(&mut r);
    home(&mut r);
    press(&mut r.test, Role::Button, "Start lesson");
    assert_eq!(path(&r), "/learn/1");
    discard(&mut r);
    home(&mut r);
    press(&mut r.test, Role::Button, "Start music");
    assert_eq!(path(&r), "/library");
    let item = r.cx.router.route_untracked().query("item").expect("the plan's library item");
    assert!(guitar_core::data::library().iter().any(|i| i.id == item));
    discard(&mut r);

    // The metronome stops when its page is left; the tab on the next page takes the session.
    r.cx.go_tool("metronome");
    r.test.frames(3);
    press(&mut r.test, Role::Button, "Start");
    assert!(audio.metronome_running());
    r.cx.go("/library?item=user-test-riff");
    r.test.frames(3);
    assert!(!audio.metronome_running(), "leaving Practice stopped the click");
    assert_eq!(audio.owner_untracked(), Owner::Idle);
    press(&mut r.test, Role::Button, "Play tab");
    assert_eq!(audio.owner_untracked(), Owner::Tabs);
    wait(&mut r.test, "a sounding hit", |_| audio.voices() > 0);

    // The tab stops when Library is left; the lab's scale takes over, and stops on leaving.
    r.cx.go_tool("fretboard");
    r.test.frames(3);
    assert_eq!(audio.owner_untracked(), Owner::Idle, "leaving Library stopped the tab");
    press(&mut r.test, Role::Button, "Play scale");
    assert_eq!(audio.owner_untracked(), Owner::Scale);
    r.cx.go("/learn/1");
    r.test.frames(3);
    assert_eq!(audio.owner_untracked(), Owner::Idle, "leaving the lab stopped the scale");
    wait(&mut r.test, "silence", |_| audio.voices() == 0);

    // The tuner's microphone closes when Practice is left, and its hold goes with it.
    r.cx.go_tool("tuner");
    r.test.frames(3);
    press(&mut r.test, Role::Button, "Listen");
    wait(&mut r.test, "the microphone", |t| t.node(Role::Button, "Stop").is_some());
    assert!(r.cx.in_progress_untracked(), "a live microphone holds updates");
    r.cx.go("/wiki");
    r.test.frames(3);
    assert!(!r.cx.in_progress_untracked(), "leaving the tuner let go of the microphone");

    // Unsaved edits hold updates until the editor's page is left.
    r.cx.go("/library?item=user-test-riff");
    r.test.frames(3);
    press(&mut r.test, Role::Button, "Edit tab");
    press(&mut r.test, Role::Button, "Delete note 1");
    assert!(r.cx.in_progress_untracked());
    r.cx.go("/upload");
    r.test.frames(3);
    assert!(!r.cx.in_progress_untracked(), "leaving the editor let go of its hold");
    assert_eq!(r.cx.s.tabs.with_untracked(|t| t.tabs[0].score.notes.len()).unwrap(), 5, "nothing saved");
}

// ---- updates --------------------------------------------------------------------------------

/// A tiny HTTP server: routes are `(path, body)`; `{base}` in a body becomes its address. It
/// keeps the paths asked for.
fn serve(routes: Vec<(String, Vec<u8>)>) -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes: Vec<(String, Vec<u8>)> = routes
        .into_iter()
        .map(|(p, b)| (p, String::from_utf8_lossy(&b).replace("{base}", &base).into_bytes()))
        .collect();
    let asked: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let log = asked.clone();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_owned();
            log.lock().unwrap().push(path.clone());
            let (status, body) = match routes.iter().find(|(p, _)| *p == path) {
                Some((_, b)) => ("200 OK", b.clone()),
                None => ("404 Not Found", Vec::new()),
            };
            let head =
                format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&body);
        }
    });
    (base, asked)
}

/// latest.json as `pack/latest_json.py` writes it: Tauri 0.3.x reads `windows-x86_64-nsis`
/// (then `windows-x86_64`) with `url` and a base64 `signature`; this app reads its own
/// platform's entry.
fn tauri_feed(version: &str, file: &str, signature: &str) -> String {
    use base64::Engine as _;
    let entry = serde_json::json!({
        "url": format!("{{base}}/{file}"),
        "signature": base64::engine::general_purpose::STANDARD.encode(signature),
    });
    serde_json::json!({
        "version": version,
        "notes": "test",
        "pub_date": "2026-11-28T09:00:00Z",
        "platforms": {
            "windows-x86_64-nsis": entry, "windows-x86_64": entry, "linux-x86_64": entry,
            "android-aarch64": entry, "android-armv7": entry,
        },
    })
    .to_string()
}

#[test]
fn the_update_key_is_the_shipped_apps() {
    use base64::Engine as _;
    let conf =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../src-tauri/tauri.conf.json"))
            .unwrap();
    let conf: serde_json::Value = serde_json::from_str(&conf).unwrap();
    let boxed = conf["plugins"]["updater"]["pubkey"].as_str().unwrap();
    let text = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(boxed).unwrap()).unwrap();
    assert_eq!(text.lines().nth(1), Some(updates::PUBLIC_KEY));
    let feed = conf["plugins"]["updater"]["endpoints"][0].as_str().unwrap();
    assert_eq!(feed, updates::FEED);
    assert_eq!(updates::next_check(0), Duration::from_secs(4 * 3600));
    assert_eq!(updates::next_check(1), Duration::from_secs(15 * 60));
    assert_eq!(updates::next_check(3), Duration::from_secs(60 * 60));
    assert_eq!(updates::next_check(30), Duration::from_secs(4 * 3600));
    // A silent Setup reopens the app, including when 0.3.x's Tauri updater starts it.
    let toml = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("remedy.toml")).unwrap();
    for line in ["relaunch_after_update = true", "tauri_updater = true"] {
        assert!(toml.lines().any(|l| l.trim() == line), "{line}");
    }
}

#[test]
fn updates_install_only_when_pressed_verified_and_after_work_in_progress() {
    // A throwaway key: never the release key.
    let key = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let setup = b"GuitarRemedy 9.9.9 setup".to_vec();
    let name = "GuitarRemedy_9.9.9_x64-setup.exe";
    let signature = minisign::sign(None, &key.sk, std::io::Cursor::new(setup.clone()), Some(name), None)
        .unwrap()
        .to_string();
    let (base, asked) = serve(vec![
        ("/latest.json".into(), tauri_feed("9.9.9", "setup.exe", &signature).into_bytes()),
        ("/setup.exe".into(), setup.clone()),
        ("/bad/latest.json".into(), tauri_feed("9.9.9", "tampered.exe", &signature).into_bytes()),
        ("/tampered.exe".into(), [setup.clone(), b"changed".to_vec()].concat()),
    ]);
    // The feed has what Tauri 2's updater reads.
    let feed: serde_json::Value =
        serde_json::from_str(&tauri_feed("9.9.9", "setup.exe", &signature)).unwrap();
    for target in ["windows-x86_64-nsis", "windows-x86_64"] {
        let entry = &feed["platforms"][target];
        assert!(entry["url"].is_string() && entry["signature"].is_string(), "{target}");
    }

    let installed: Rc<RefCell<Vec<String>>> = Rc::default();
    let folder = temp_dir("update-downloads");
    let options = |feed: String| UpdateOptions {
        automatic: false,
        feed,
        public_key: key.pk.to_base64(),
        version: "1.0.0".into(),
        folder: Some(folder.clone()),
        installer: Some(Rc::new({
            let got = installed.clone();
            move |file: &Path, release: &remedy_ui::update::Release| {
                assert_eq!(std::fs::read(file).unwrap(), b"GuitarRemedy 9.9.9 setup");
                got.borrow_mut().push(release.version.clone());
                Ok(())
            }
        })),
    };
    let mut r = start_updating(None, None, UpdateOptions { automatic: true, ..options(format!("{base}/latest.json")) });
    finish_onboarding(&mut r);
    let state = r.cx.update.state();

    // The automatic check (20 s after start) finds the release and only offers it: nothing is
    // downloaded or installed until Install is pressed.
    r.test.host().advance(updates::FIRST_CHECK + Duration::from_secs(1));
    wait(&mut r.test, "the offer", |_| matches!(state.get_untracked(), Ok(UpdateState::Available(_))));
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(10));
        r.test.host().advance(Duration::from_millis(500));
        r.test.frames(1);
    }
    assert!(matches!(state.get_untracked(), Ok(UpdateState::Available(_))), "{:?}", state.get_untracked());
    assert_eq!(*asked.lock().unwrap(), ["/latest.json"], "only the feed was read: nothing downloaded");
    assert!(installed.borrow().is_empty(), "nothing installed without a press");
    press(&mut r.test, Role::Tab, "About");
    assert!(shows(&r.test, "Updates") && shows(&r.test, "Check for updates"), "{:?}", names(&r.test));
    assert!(r.test.node(Role::Check, "Install updates automatically").is_none(), "the setting is gone");

    // One press goes all the way: download, verify, install (the real installer is Setup, run
    // silently, which reopens the app).
    press(&mut r.test, Role::Button, "Install 9.9.9 & restart");
    wait(&mut r.test, "the install", |_| !installed.borrow().is_empty());
    assert_eq!(*installed.borrow(), ["9.9.9"]);
    assert!(asked.lock().unwrap().iter().any(|p| p == "/setup.exe"));
    drop(r);

    // Pressed over a running practice timer: it says so, installs nothing yet, and Cancel
    // drops it; pressed again, it installs the moment the timer ends.
    let mut r = start_updating(None, None, options(format!("{base}/latest.json")));
    finish_onboarding(&mut r);
    let state = r.cx.update.state();
    r.cx.start_practice("Tune up & settle in", 5.0);
    updates::check_now(&r.cx);
    wait(&mut r.test, "the offer", |_| matches!(state.get_untracked(), Ok(UpdateState::Available(_))));
    updates::install_now(&r.cx);
    wait(&mut r.test, "downloaded", |_| matches!(state.get_untracked(), Ok(UpdateState::Ready)));
    r.test.frames(2);
    assert_eq!(installed.borrow().len(), 1, "never over a running timer");
    assert!(shows_part(&r.test, "Update downloaded"), "{:?}", names(&r.test));
    updates::cancel(&r.cx);
    r.test.frames(2);
    assert!(matches!(state.get_untracked(), Ok(UpdateState::Available(_))));
    r.cx.s.practice.update(|p| p.discard());
    r.test.frames(3);
    assert_eq!(installed.borrow().len(), 1, "a cancelled update stays uninstalled");
    r.cx.start_practice("Tune up & settle in", 5.0);
    updates::install_now(&r.cx);
    wait(&mut r.test, "downloaded again", |_| matches!(state.get_untracked(), Ok(UpdateState::Ready)));
    assert_eq!(installed.borrow().len(), 1);
    r.cx.s.practice.update(|p| p.discard());
    r.test.frames(2);
    assert_eq!(installed.borrow().len(), 2);
    drop(r);

    // So does work a page holds.
    let mut r = start_updating(None, None, options(format!("{base}/latest.json")));
    finish_onboarding(&mut r);
    r.cx.hold("conversion", true);
    updates::check_now(&r.cx);
    let state = r.cx.update.state();
    wait(&mut r.test, "the offer", |_| matches!(state.get_untracked(), Ok(UpdateState::Available(_))));
    updates::install_now(&r.cx);
    wait(&mut r.test, "downloaded", |_| matches!(state.get_untracked(), Ok(UpdateState::Ready)));
    assert_eq!(installed.borrow().len(), 2);
    r.cx.hold("conversion", false);
    r.test.frames(2);
    assert_eq!(installed.borrow().len(), 3);
    drop(r);

    // A saved choice from the removed "Install updates automatically" setting is ignored.
    let dir = temp_dir("update-setting");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("guitarremedy.update.v1"), r#"{"auto_install":true}"#).unwrap();
    {
        let mut r = start_with(Some(&dir), None);
        finish_onboarding(&mut r);
        r.test.frames(2);
        assert_eq!(r.cx.update.state().get_untracked(), Ok(UpdateState::Idle));
    }
    let _ = std::fs::remove_dir_all(&dir);

    // A download that does not match its signature is refused; Install then retries.
    let mut r = start_updating(None, None, options(format!("{base}/bad/latest.json")));
    finish_onboarding(&mut r);
    updates::check_now(&r.cx);
    let state = r.cx.update.state();
    wait(&mut r.test, "the offer", |_| matches!(state.get_untracked(), Ok(UpdateState::Available(_))));
    updates::install_now(&r.cx);
    wait(&mut r.test, "refused", |_| matches!(state.get_untracked(), Ok(UpdateState::Failed(_))));
    assert_eq!(installed.borrow().len(), 3, "nothing more installed");
    press(&mut r.test, Role::Tab, "About");
    assert!(shows_part(&r.test, "The update could not finish"), "{:?}", names(&r.test));
    press(&mut r.test, Role::Button, "Install 9.9.9 & restart");
    wait(&mut r.test, "refused again", |_| matches!(state.get_untracked(), Ok(UpdateState::Failed(_))));
    assert_eq!(installed.borrow().len(), 3);
    let _ = std::fs::remove_dir_all(&folder);
}
