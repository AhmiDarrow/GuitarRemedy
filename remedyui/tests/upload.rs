//! Song → tabs, the tab editor and About, run headless: real fixture files (made by the
//! shipped 0.3.x code, `fixtures/upload/make-fixtures.ts`) chosen in the open dialog or
//! dropped on the page, converted, saved, edited and exported; audio decoded by the
//! platform's own decoders; and the accessibility audit at desktop and phone widths in
//! English and German, with pictures for review (`APP_SHOTS=<folder>`, `gr-upload-*.png`).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use guitar_core::breakdown::{ImportSettings, breakdown_file};
use guitar_core::midi::parse_midi;
use guitar_core::score::ImportKind;
use guitar_core::user_tabs::parse_imported_tab_file;
use remedy_ui::a11y::Role;
use remedy_ui::core::Size;
use remedy_ui::devtools::audit;
use remedy_ui::host::{DragData, DragEvent, HostEvent};
use remedy_ui::input::{Key, KeyEvent, Modifiers};
use remedy_ui::playback::{AudioFormat, AudioInput, AudioOutput, Decoder, MediaError, MediaHost, MediaSource};
use remedy_ui::testing::TestApp;

use guitar_remedy::cx::Cx;
use guitar_remedy::update::UpdateOptions;
use guitar_remedy::{Options, config, open};

// ---- the app on a host of the test's own ------------------------------------------------

/// Speakers that take everything at once, no microphone, and the platform's own decoders.
struct Sound(Option<Arc<dyn MediaHost>>);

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

impl MediaHost for Sound {
    fn name(&self) -> &str {
        "test sound with the platform's decoders"
    }
    fn open(&self, source: &MediaSource) -> Result<Box<dyn Decoder>, MediaError> {
        match &self.0 {
            Some(h) => h.open(source),
            None => Err(MediaError::Unsupported("no decoder in this test".into())),
        }
    }
    fn audio_output(&self, _: AudioFormat) -> Result<Box<dyn AudioOutput>, MediaError> {
        Ok(Box::new(Speaker(0)))
    }
    fn audio_input(&self, _: AudioFormat) -> Result<Box<dyn AudioInput>, MediaError> {
        Err(MediaError::Unsupported("no microphone in this test".into()))
    }
}

/// 2026-11-28 09:00 UTC.
const START_MS: f64 = 1_795_856_400_000.0;

struct Run {
    test: TestApp,
    cx: Cx,
}

fn start() -> Run {
    let slot: Rc<RefCell<Option<Cx>>> = Rc::default();
    let given = slot.clone();
    let host = remedy_ui::playback::platform_host().ok();
    let mut test = TestApp::new(config(), move |app| {
        let options = Options {
            host: Some(Arc::new(Sound(host))),
            clock: Rc::new(|| START_MS),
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

/// Lets real time pass (the conversion thread) until `done`.
fn wait(test: &mut TestApp, what: &str, seconds: u64, done: impl Fn(&TestApp) -> bool) {
    let until = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < until {
        if done(test) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
        test.host().advance(Duration::from_millis(20));
        test.frames(1);
    }
    panic!("never happened: {what}\n{:?}", names(test));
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
    let problems = audit(&test.ui().unwrap());
    assert!(problems.is_empty(), "{what}: {problems:#?}");
}

fn resize(r: &mut Run, w: f32, h: f32) {
    let id = r.test.host().window_ids()[0];
    r.test.host().user_resize(id, Size::new(w, h));
    r.test.frames(3);
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/upload").join(name)
}

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../public/samples").join(name)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gr-upload-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Whether the conversion started on a fresh page has ended: nothing held, and a status
/// line or an error shown.
fn ended(t: &TestApp, cx: &Cx) -> bool {
    if cx.in_progress_untracked() {
        return false;
    }
    // The mobile header also has a Status, so only look inside the page.
    let mut nodes = t.reader_view().into_iter();
    let Some(main) = nodes.find(|n| n.role == Role::Main) else { return false };
    nodes.take_while(|n| n.depth > main.depth).any(|n| matches!(n.role, Role::Status | Role::Alert))
}

/// A fresh Upload page (as after navigating there).
fn fresh(r: &mut Run) {
    r.cx.go("/");
    r.test.frames(2);
    r.cx.go("/upload");
    r.test.frames(3);
}

/// Chooses `path` in the open dialog on a fresh page and waits for the conversion to end.
fn upload(r: &mut Run, path: &Path) {
    fresh(r);
    r.test.host().answer_dialog(vec![path.to_path_buf()]);
    let choose = r.cx.tr.tx("Choose audio or MIDI");
    press(&mut r.test, Role::Button, &choose);
    let cx = r.cx.clone();
    wait(&mut r.test, &format!("{} converted", path.display()), 120, move |t| ended(t, &cx));
    r.test.frames(3);
}

fn tab_count(r: &Run) -> usize {
    r.cx.s.tabs.with_untracked(|t| t.tabs.len()).unwrap()
}

// ---- Song → tabs ----------------------------------------------------------------------------

#[test]
fn structured_files_convert_save_and_export() {
    let mut r = start();
    r.cx.go("/upload");
    r.test.frames(3);
    for text in ["Song → tabs", "Converter pipeline", "1. Decode audio", "2. Audio to MIDI", "3. MIDI to tabs", "Drop audio here to convert"] {
        assert!(shows(&r.test, text), "{text}: {:?}", names(&r.test));
    }
    assert!(r.test.find(Role::Button, "Choose audio or MIDI").is_some());

    // MIDI: the tab, its key, saved to Your tabs, counted as practice.
    upload(&mut r, &fixture("riff.mid"));
    assert!(shows_part(&r.test, "MIDI → tabs · ready · saved to Your tabs"), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Saved to Your tabs · riff"), "{:?}", names(&r.test));
    assert!(shows(&r.test, "What Remedy did") && shows(&r.test, "Practice plan"));
    assert!(shows_part(&r.test, "Scale map — A "), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Play tab"), "the tab view");
    assert_eq!(tab_count(&r), 1);
    assert_eq!(r.cx.s.app.with_untracked(|a| a.streak).unwrap(), 1, "an import counts as practice");
    let first = r.cx.s.tabs.with_untracked(|t| t.tabs[0].clone()).unwrap();
    assert_eq!(first.score.notes.len(), 8);
    assert_eq!(first.source_name.as_deref(), Some("riff.mid"));
    assert!(!r.cx.in_progress_untracked(), "nothing held once it is done");

    // Save copy replaces the saved tab.
    press(&mut r.test, Role::Button, "Save copy");
    assert!(shows(&r.test, "Saved “riff” to Your tabs"), "{:?}", names(&r.test));
    assert_eq!(tab_count(&r), 1);

    // Exports through save dialogs.
    let out = scratch("exports");
    for (button, file) in [("MIDI", "riff.mid"), ("Export .grtab", "riff.grtab.json"), ("ASCII tab", "riff.txt")] {
        r.test.host().answer_dialog(vec![out.join(file)]);
        press(&mut r.test, Role::Button, button);
        let dialog = r.test.host().dialogs().last().cloned().unwrap();
        assert!(dialog.save, "{button}: a save dialog");
        assert!(dialog.file_name.as_deref().is_some_and(|n| n.starts_with("riff")), "{button}: {dialog:?}");
    }
    let midi = std::fs::read(out.join("riff.mid")).unwrap();
    assert_eq!(parse_midi(&midi).unwrap().notes.len(), 8);
    let grtab = std::fs::read_to_string(out.join("riff.grtab.json")).unwrap();
    assert_eq!(parse_imported_tab_file(&grtab, "now").unwrap().score.notes.len(), 8);
    let ascii = std::fs::read_to_string(out.join("riff.txt")).unwrap();
    assert!(ascii.starts_with("riff\n") && ascii.contains("e|"), "{ascii}");
    std::fs::remove_dir_all(out).unwrap();

    // MusicXML, compressed MusicXML (.mxl), Guitar Pro packages and GPIF, and a Your tabs export.
    for (file, title) in [
        ("riff.musicxml", "Test riff (MusicXML)"),
        ("riff.mxl", "Test riff (MXL)"),
        // The core's GPIF reader names Guitar Pro imports itself.
        ("riff.gp", "Guitar Pro import"),
        ("riff.gpif", "Guitar Pro import"),
        ("riff.grtab.json", "Test riff (grtab)"),
    ] {
        upload(&mut r, &fixture(file));
        assert!(shows(&r.test, &format!("Saved to Your tabs · {title}")), "{file}: {:?}", names(&r.test));
        let saved = r.cx.s.tabs.with_untracked(|t| t.tabs.iter().find(|x| x.title == title).cloned()).unwrap().unwrap();
        assert!(!saved.score.notes.is_empty(), "{file}");
    }
    // The export came back under its own id, its frets as they were.
    let original: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("riff.grtab.json")).unwrap()).unwrap();
    let id = original["tab"]["id"].as_str().unwrap();
    let imported = r.cx.s.tabs.with_untracked(|t| t.get(id).cloned()).unwrap().expect("the export's id");
    let frets: Vec<i64> = original["tab"]["score"]["notes"].as_array().unwrap().iter().map(|n| n["fret"].as_i64().unwrap()).collect();
    assert_eq!(imported.score.notes.iter().map(|n| i64::from(n.fret)).collect::<Vec<_>>(), frets);
    let saved_before = tab_count(&r);

    // Classic Guitar Pro binary: a placeholder with its warning, never saved.
    upload(&mut r, &fixture("classic.gp5"));
    assert!(shows_part(&r.test, "placeholder notes are never auto-saved"), "{:?}", names(&r.test));
    assert!(!shows_part(&r.test, "Saved to Your tabs ·"));
    assert_eq!(tab_count(&r), saved_before);

    // Something else: an honest "Unknown format"; a broken .mid: the error card.
    let dir = scratch("odd");
    std::fs::write(dir.join("notes.txt"), "not music").unwrap();
    std::fs::write(dir.join("broken.mid"), "not a midi file").unwrap();
    std::fs::write(dir.join("broken.grtab.json"), "{\"format\": 5}").unwrap();
    upload(&mut r, &dir.join("notes.txt"));
    assert!(shows_part(&r.test, "Unknown format"), "{:?}", names(&r.test));
    assert!(shows_part(&r.test, "Could not detect format for “notes.txt”."));
    upload(&mut r, &dir.join("broken.mid"));
    assert!(r.test.reader_view().iter().any(|n| n.role == Role::Alert), "{:?}", names(&r.test));
    assert!(!shows(&r.test, "What Remedy did"));
    upload(&mut r, &dir.join("broken.grtab.json"));
    assert!(shows(&r.test, "Not a valid .grtab.json file."), "{:?}", names(&r.test));
    assert_eq!(tab_count(&r), saved_before);

    // A file dropped on the page converts the same way.
    fresh(&mut r);
    let id = r.test.host().window_ids()[0];
    let data = DragData::files(vec![fixture("riff.mid")]);
    r.test.host().send(HostEvent::Drag(id, DragEvent::Enter { position: None, data: data.clone() }));
    r.test.host().send(HostEvent::Drag(id, DragEvent::Drop { position: None, data }));
    r.test.frames(2);
    let cx = r.cx.clone();
    wait(&mut r.test, "the dropped file", 60, move |t| ended(t, &cx));
    assert!(shows(&r.test, "Saved to Your tabs · riff"), "{:?}", names(&r.test));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_tab_editor_edits_holds_and_saves() {
    let mut r = start();
    r.cx.go("/upload");
    r.test.frames(3);
    upload(&mut r, &fixture("riff.mid"));
    let id = r.cx.s.tabs.with_untracked(|t| t.tabs[0].id.clone()).unwrap();

    press(&mut r.test, Role::Button, "Edit tab");
    for text in ["Selected note", "Preview", "Close editor", "Save edits", "Clean up", "Lock lead", "Weak notes", "Best bars"] {
        assert!(shows(&r.test, text), "{text}: {:?}", names(&r.test));
    }
    assert!(!r.cx.in_progress_untracked(), "an unchanged draft holds nothing");

    // A note added (it is selected) holds updates back until the edits are saved or dropped.
    press(&mut r.test, Role::Button, "Note");
    assert!(r.cx.in_progress_untracked(), "unsaved edits hold updates back");

    // The selected note's fret, typed.
    let field = r
        .test
        .find(Role::SpinButton, "Fret")
        .or_else(|| r.test.find(Role::TextInput, "Fret"))
        .expect("the fret field");
    field.focus();
    let all = KeyEvent::press(Key::Character("a".into())).with_modifiers(Modifiers { ctrl: true, ..Modifiers::default() });
    r.test.key(all);
    r.test.type_text("12");
    r.test.key(KeyEvent::press(Key::Enter));
    r.test.frames(2);

    // The first note deleted: back to eight.
    press(&mut r.test, Role::Button, "Delete note 1");
    press(&mut r.test, Role::Button, "Save edits");
    assert!(shows(&r.test, "Edits saved · “riff” · 8 notes"), "{:?}", names(&r.test));
    assert!(!r.cx.in_progress_untracked(), "saved: nothing held");
    assert!(!shows(&r.test, "Selected note"), "the editor closed");
    let tab = r.cx.s.tabs.with_untracked(|t| t.get(&id).cloned()).unwrap().expect("the same tab");
    assert_eq!(tab_count(&r), 1);
    assert_eq!(tab.score.notes.len(), 8);
    assert!(tab.score.notes.iter().any(|n| n.fret == 12), "the typed fret was saved: {:?}", tab.score.notes);

    // The one-click tools change the draft; Cancel drops it and lets updates go.
    press(&mut r.test, Role::Button, "Edit tab");
    for tool in ["Lock lead", "Best bars", "Weak notes", "Clean up"] {
        press(&mut r.test, Role::Button, tool);
    }
    press(&mut r.test, Role::Button, "Note");
    assert!(r.cx.in_progress_untracked());
    press(&mut r.test, Role::Button, "Cancel");
    assert!(!r.cx.in_progress_untracked());
    assert!(shows(&r.test, "Play tab"));
    assert_eq!(r.cx.s.tabs.with_untracked(|t| t.get(&id).map(|t| t.score.notes.len())).unwrap(), Some(8));

    // Leaving the page with a draft open lets updates go too.
    press(&mut r.test, Role::Button, "Edit tab");
    press(&mut r.test, Role::Button, "Note");
    assert!(r.cx.in_progress_untracked());
    r.cx.go("/");
    r.test.frames(3);
    assert!(!r.cx.in_progress_untracked(), "the page released what it held");
}

/// The platform's decoders: a WAV and an MP3 (made with Windows' own encoder) convert
/// through the whole audio path, with per-stem drafts, and a conversion can be cancelled.
#[test]
fn audio_converts_through_the_platform_decoder_and_cancels() {
    let host = remedy_ui::playback::platform_host().unwrap_or_else(|e| panic!("no platform media host: {e}"));
    // Straight through the core with the app's decoder: the melody's notes come out.
    for path in [sample("twinkle_melody.wav"), fixture("twinkle_melody.mp3")] {
        let bytes = std::fs::read(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let decoded = guitar_remedy::audio::decode_audio(&host, &bytes, &name, &|| false)
            .unwrap_or_else(|e| panic!("{name}: {}", e.english()));
        let seconds = decoded.channels[0].len() as f64 / decoded.sample_rate;
        assert!(seconds > 3.0, "{name}: {seconds} s");
        let b = breakdown_file(
            &name,
            None,
            &bytes,
            |b| guitar_remedy::audio::decode_audio(&host, b, &name, &|| false),
            &Default::default(),
            &ImportSettings::default(),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(b.kind, ImportKind::Audio, "{name}");
        assert!(b.tab_notes.len() >= 6, "{name}: {} notes", b.tab_notes.len());
        eprintln!("{name}: {seconds:.1} s, {} notes, {}", b.tab_notes.len(), b.key_label);
    }

    let mut r = start();
    r.cx.go("/upload");
    r.test.frames(3);
    // Cancelled while it runs: nothing shown, nothing held.
    r.test.host().answer_dialog(vec![sample("ode_to_joy_melody.wav")]);
    press(&mut r.test, Role::Button, "Choose audio or MIDI");
    wait(&mut r.test, "converting", 30, |t| shows(t, "Cancel"));
    assert!(r.cx.in_progress_untracked(), "a conversion holds updates back");
    picture(&mut r.test, "gr-upload-busy-en-1280.png");
    press(&mut r.test, Role::Button, "Cancel");
    assert!(!r.cx.in_progress_untracked());
    assert!(shows(&r.test, "Choose audio or MIDI") && !shows(&r.test, "What Remedy did"));
    std::thread::sleep(Duration::from_millis(300));
    r.test.frames(3);
    assert!(!shows(&r.test, "What Remedy did"), "a cancelled result never arrives");

    // The WAV and the MP3, all the way.
    for path in [sample("twinkle_melody.wav"), fixture("twinkle_melody.mp3")] {
        upload(&mut r, &path);
        assert!(shows_part(&r.test, "audio→MIDI→tabs (draft)"), "{:?}", names(&r.test));
        assert!(shows(&r.test, "Per-stem drafts (compare)"), "{:?}", names(&r.test));
        assert!(shows_part(&r.test, "Saved to Your tabs · twinkle_melody"), "{:?}", names(&r.test));
    }
    // The editor offers the recording for A/B listening.
    press(&mut r.test, Role::Button, "Edit tab");
    assert!(shows(&r.test, "A/B original audio") && shows(&r.test, "Scrub to note"), "{:?}", names(&r.test));
    press(&mut r.test, Role::Button, "Close editor");
}

// ---- About ------------------------------------------------------------------------------------

#[test]
fn about_links_and_shortcuts() {
    let mut r = start();
    r.cx.go("/about");
    r.test.frames(3);
    for text in [
        "Hi I'm Ahmi, hope this helps!",
        "\"Hope this helps\" - Ahmi",
        "Connect",
        "Updates",
        "How song → tabs works",
        "In the app",
        "https://github.com/AhmiDarrow/GuitarRemedy",
    ] {
        assert!(shows(&r.test, text), "{text}: {:?}", names(&r.test));
    }
    assert!(shows_part(&r.test, &format!("v{} · ", env!("CARGO_PKG_VERSION"))));
    for (button, url) in [
        ("GitHub", "https://github.com/AhmiDarrow"),
        ("Patreon", "https://www.patreon.com/AhmiDarrow"),
        ("Releases", "https://github.com/AhmiDarrow/GuitarRemedy/releases"),
    ] {
        press(&mut r.test, Role::Button, button);
        assert_eq!(r.test.host().opened_urls().last().map(String::as_str), Some(url), "{button}");
    }
    press(&mut r.test, Role::Link, "https://github.com/AhmiDarrow/GuitarRemedy");
    assert_eq!(r.test.host().opened_urls().last().map(String::as_str), Some("https://github.com/AhmiDarrow/GuitarRemedy"));
    let path = |r: &Run| r.cx.router.route_untracked().path().to_owned();
    for (button, to) in [("Upload a song", "/upload"), ("Your tabs", "/library"), ("Lessons", "/learn/1"), ("Wiki", "/wiki"), ("You", "/profile")] {
        r.cx.go("/about");
        r.test.frames(3);
        let found = r.test.press(Role::Button, button);
        assert!(found, "{button}: {:?}", names(&r.test));
        r.test.frames(2);
        assert_eq!(path(&r), to, "{button}");
    }
}

// ---- audit and pictures -------------------------------------------------------------------------

#[test]
fn upload_and_about_pass_the_audit_wide_and_narrow() {
    let mut r = start();
    for locale in ["en", "de"] {
        r.cx.s.app.update(|a| {
            a.set_locale(locale);
        });
        for (w, h) in [(1280.0, 900.0), (360.0, 760.0)] {
            resize(&mut r, w, h);
            let width = w as u32;
            for route in ["/upload", "/about"] {
                r.cx.go(route);
                r.test.frames(3);
                clean(&r.test, &format!("{locale} {w} {route}"));
            }
            // Whole pages for the side-by-side look, as the web's full-page shots.
            resize(&mut r, w, 3200.0);
            r.cx.go("/about");
            r.test.frames(3);
            picture(&mut r.test, &format!("gr-upload-about-{locale}-{width}.png"));
            r.cx.go("/upload");
            r.test.frames(3);
            picture(&mut r.test, &format!("gr-upload-page-{locale}-{width}.png"));
            upload(&mut r, &fixture("riff.mid"));
            clean(&r.test, &format!("{locale} {w} result"));
            picture(&mut r.test, &format!("gr-upload-result-{locale}-{width}.png"));
            let edit = r.cx.tr.tx("Edit tab");
            press(&mut r.test, Role::Button, &edit);
            clean(&r.test, &format!("{locale} {w} editor"));
            picture(&mut r.test, &format!("gr-upload-editor-{locale}-{width}.png"));
            r.cx.go("/");
            r.test.frames(2);
            resize(&mut r, w, h);
        }
    }
}
