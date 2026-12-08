//! Practice (metronome, tuner, fretboard lab) and Library (search, filters, favorites, Your
//! tabs, import and export, the tab editor) run headless on sound of the test's own: a
//! speaker that plays in real time, so the metronome's audio clock can be timed, and a
//! microphone that sings whatever tone the test sets, so the tuner can lock on it.
//! Pictures for the side-by-side review come out with `APP_SHOTS=<folder>`.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use guitar_core::score::{TabNote, TabScore};
use guitar_core::user_tabs::UserTab;
use remedy_ui::a11y::Role;
use remedy_ui::core::Size;
use remedy_ui::devtools::audit;
use remedy_ui::host::{HostEvent, PermissionId};
use remedy_ui::playback::{AudioFormat, AudioInput, AudioOutput, Decoder, MediaError, MediaHost, MediaSource};
use remedy_ui::testing::TestApp;

use guitar_remedy::audio::Owner;
use guitar_remedy::cx::Cx;
use guitar_remedy::pages::practice::tuner::{TunerPrefs, cents_to_angle, mic_failure_text};
use guitar_remedy::update::UpdateOptions;
use guitar_remedy::{Options, config, open};

// ---- sound of the test's own -------------------------------------------------------------

/// What the microphone hears: a sine at `hz` and `amp`, or a device that refuses.
#[derive(Default)]
struct Room {
    hz: f64,
    amp: f64,
    deny: bool,
}

#[derive(Clone, Default)]
struct Sound {
    room: Arc<Mutex<Room>>,
    opened: Arc<AtomicUsize>,
}

impl Sound {
    fn tone(&self, hz: f64, amp: f64) {
        let mut r = self.room.lock().unwrap();
        r.hz = hz;
        r.amp = amp;
    }
}

/// A speaker that takes samples as fast as real time plays them.
struct Speaker {
    start: Instant,
    written: u64,
}

impl AudioOutput for Speaker {
    fn format(&self) -> AudioFormat {
        AudioFormat::new(48_000, 1)
    }
    fn buffer(&self) -> Duration {
        Duration::from_millis(40)
    }
    fn room(&mut self) -> Result<usize, MediaError> {
        let due = ((self.start.elapsed().as_secs_f64() + 0.04) * 48_000.0) as u64;
        Ok(due.saturating_sub(self.written) as usize)
    }
    fn write(&mut self, samples: &[f32]) -> Result<(), MediaError> {
        self.written += samples.len() as u64;
        Ok(())
    }
    fn played(&mut self) -> Result<u64, MediaError> {
        Ok(((self.start.elapsed().as_secs_f64()) * 48_000.0) as u64)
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

struct Singer {
    room: Arc<Mutex<Room>>,
    start: Instant,
    read: usize,
    phase: f64,
}

impl AudioInput for Singer {
    fn format(&self) -> AudioFormat {
        AudioFormat::new(48_000, 1)
    }
    fn period(&self) -> Duration {
        Duration::from_millis(10)
    }
    fn read(&mut self, into: &mut Vec<f32>) -> Result<usize, MediaError> {
        let due = (self.start.elapsed().as_secs_f64() * 48_000.0) as usize;
        let count = due.saturating_sub(self.read);
        let (hz, amp) = {
            let r = self.room.lock().unwrap();
            (r.hz, r.amp)
        };
        for _ in 0..count {
            into.push((amp * (std::f64::consts::TAU * self.phase).sin()) as f32);
            self.phase = (self.phase + hz / 48_000.0).fract();
        }
        self.read = due;
        Ok(count)
    }
}

impl MediaHost for Sound {
    fn name(&self) -> &str {
        "practice test sound"
    }
    fn open(&self, _: &MediaSource) -> Result<Box<dyn Decoder>, MediaError> {
        Err(MediaError::Unsupported("no decoder in this test".into()))
    }
    fn audio_output(&self, _: AudioFormat) -> Result<Box<dyn AudioOutput>, MediaError> {
        Ok(Box::new(Speaker { start: Instant::now(), written: 0 }))
    }
    fn audio_input(&self, _: AudioFormat) -> Result<Box<dyn AudioInput>, MediaError> {
        self.opened.fetch_add(1, Ordering::Relaxed);
        if self.room.lock().unwrap().deny {
            return Err(MediaError::Denied("the system's privacy settings".into()));
        }
        Ok(Box::new(Singer { room: self.room.clone(), start: Instant::now(), read: 0, phase: 0.0 }))
    }
}

/// 2026-11-28 09:00 UTC.
const START_MS: f64 = 1_795_856_400_000.0;

struct Run {
    test: TestApp,
    cx: Cx,
    clock: Rc<Cell<f64>>,
    sound: Sound,
}

fn start_in(dir: Option<&Path>) -> Run {
    let slot: Rc<RefCell<Option<Cx>>> = Rc::default();
    let clock = Rc::new(Cell::new(START_MS));
    let sound = Sound::default();
    let (given, time, host) = (slot.clone(), clock.clone(), sound.clone());
    let config = match dir {
        Some(d) => config().data_dir(d),
        None => config(),
    };
    let mut test = TestApp::new(config, move |app| {
        let options = Options {
            host: Some(Arc::new(host)),
            clock: Rc::new(move || time.get()),
            update: UpdateOptions { automatic: false, ..UpdateOptions::default() },
        };
        open(app, options, move |cx| *given.borrow_mut() = Some(cx.clone()));
    });
    test.frames(3);
    let cx = slot.borrow().clone().expect("the window opened");
    let mut r = Run { test, cx, clock, sound };
    if shows(&r.test, "Get started") {
        press(&mut r.test, Role::Button, "Get started");
        press(&mut r.test, Role::Button, "Start learning");
    }
    r
}

fn start() -> Run {
    start_in(None)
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

fn checked(test: &TestApp, role: Role, name: &str) -> bool {
    test.node(role, name).and_then(|n| n.checked).unwrap_or(false)
}

/// Lets real time and the headless clock pass together until `done` (up to ten seconds).
fn wait(test: &mut TestApp, what: &str, done: impl Fn(&TestApp) -> bool) {
    for _ in 0..1000 {
        if done(test) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
        test.host().advance(Duration::from_millis(16));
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

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("guitar-remedy-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// ---- Practice ----------------------------------------------------------------------------

#[test]
fn the_room_switches_tools_and_the_lab_plays_along() {
    let mut r = start();
    r.cx.go("/practice");
    r.test.frames(3);
    assert!(shows(&r.test, "Practice room"));
    assert!(shows(&r.test, "Metronome, chromatic tuner, and fretboard lab. Left-handed: off (Profile)."));
    assert!(shows(&r.test, "Keep time") && shows(&r.test, "Chromatic tuner"), "both tools: {:?}", names(&r.test));

    // A tool from the route state; the other tool goes.
    r.cx.go_tool("metronome");
    r.test.frames(3);
    assert!(shows(&r.test, "Keep time") && !shows(&r.test, "Chromatic tuner"));
    assert!(r.test.node(Role::Tab, "Metronome").is_some_and(|n| n.selected == Some(true)));
    press(&mut r.test, Role::Tab, "Tuner");
    assert!(!shows(&r.test, "Keep time") && shows(&r.test, "Chromatic tuner"));

    // The lab: heading, degrees and open strings follow the choices.
    press(&mut r.test, Role::Tab, "Fretboard lab");
    assert!(shows(&r.test, "A Minor Pentatonic"), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Degrees: 1 · b3 · 4 · 5 · b7"));
    assert!(shows(&r.test, "Open (high→low): E B G D A E"));
    assert!(shows(&r.test, "A Minor Pentatonic fretboard"));
    // Each fret is a button named as the web names it; scale notes play, others are off.
    assert!(r.test.node(Role::Button, "Empty fret 1").is_some_and(|n| n.states.contains(&"disabled")));
    press(&mut r.test, Role::Button, "A fret 5");
    press(&mut r.test, Role::Button, "5");
    assert!(checked(&r.test, Role::Button, "5"));
    assert!(shows_part(&r.test, "box 5–9"));
    press(&mut r.test, Role::Button, "C");
    assert!(shows(&r.test, "C Minor Pentatonic"));

    // Play walks the scale with the neck lit, until the phrase ends or Stop.
    r.cx.s.app.update(|a| a.set_bpm(300.0));
    press(&mut r.test, Role::Button, "Play scale");
    assert_eq!(r.cx.audio.owner_untracked(), Owner::Scale);
    assert!(shows(&r.test, "Stop"));
    assert_eq!(r.cx.s.app.with_untracked(|a| a.streak).unwrap(), 1, "playing counts as practice");
    wait(&mut r.test, "the phrase ends", |t| shows(t, "Play scale"));
    assert_eq!(r.cx.audio.owner_untracked(), Owner::Idle);
    press(&mut r.test, Role::Button, "Play scale");
    press(&mut r.test, Role::Button, "Stop");
    assert!(shows(&r.test, "Play scale"));

    // A new choice mid-play stops it; Defaults restores the lab.
    press(&mut r.test, Role::Button, "Play scale");
    press(&mut r.test, Role::Button, "All");
    assert!(shows(&r.test, "Play scale"), "a new box stopped the scale");
    press(&mut r.test, Role::Button, "Defaults");
    assert!(shows(&r.test, "A Minor Pentatonic"));
    assert!(checked(&r.test, Role::Button, "All"));

    // The lab spells notes in the chosen spelling and follows Profile's hand.
    r.cx.s.app.update(|a| a.set_lefty(true));
    r.test.frames(3);
    assert!(shows_part(&r.test, "Lefty · frets 0–15"));
    resize(&mut r, 1280.0, 2400.0);
    picture(&mut r.test, "gr-practice-lab-en-1280.png");
}

#[test]
fn the_metronome_counts_in_and_keeps_time() {
    let mut r = start();
    r.cx.go_tool("metronome");
    r.test.frames(3);
    r.cx.s.app.update(|a| {
        a.set_bpm(240.0);
        a.set_metronome_count_in_bars(1.0);
    });
    r.test.frames(2);

    // One bar of count-in at 240 BPM: four clicks of 0.25 s after the 50 ms lead.
    press(&mut r.test, Role::Button, "Start");
    let audio = r.cx.audio.clone();
    assert_eq!(audio.owner_untracked(), Owner::Metronome);
    assert!(r.cx.s.app.with_untracked(|a| a.metronome_on).unwrap());
    assert!(shows(&r.test, "Stop"));
    let counting = |t: &TestApp| t.node(Role::Status, "Count-in").is_some();
    wait(&mut r.test, "the count-in", counting);
    let begun = audio.now();
    wait(&mut r.test, "the bar after the count-in", |t| !counting(t));
    let main = audio.now();
    assert!(begun < 1.05, "the count-in showed from the first clicks ({begun:.3} s)");
    assert!((1.0..1.4).contains(&main), "the main loop began at {main:.3} s, expected 1.05 s");

    // A new tempo while running starts the click again on it.
    r.cx.s.app.update(|a| a.set_bpm(120.0));
    r.test.frames(2);
    assert!(audio.metronome_running());
    press(&mut r.test, Role::Button, "Faster");
    assert_eq!(r.cx.s.app.with_untracked(|a| a.bpm).unwrap(), 121.0);
    press(&mut r.test, Role::Button, "Slower");
    assert_eq!(r.cx.s.app.with_untracked(|a| a.bpm).unwrap(), 120.0);

    // Another player taking the session stops the click, and the panel says so.
    let _ = audio.play_scale("A", "minor_pentatonic", 1, false, 240.0, None).unwrap();
    r.test.frames(3);
    assert!(shows(&r.test, "Start"), "{:?}", names(&r.test));
    assert!(!r.cx.s.app.with_untracked(|a| a.metronome_on).unwrap());
    audio.stop_all_notes();
    audio.release(Owner::Scale);

    // Tap tempo: four taps half a second apart are 120 BPM.
    r.cx.s.app.update(|a| a.set_bpm(80.0));
    for i in 0..4 {
        r.clock.set(START_MS + 10_000.0 + f64::from(i) * 500.0);
        press(&mut r.test, Role::Button, "Tap tempo");
    }
    assert_eq!(r.cx.s.app.with_untracked(|a| a.bpm).unwrap(), 120.0);

    // Defaults: 80 BPM, 4/4, quarters, accent, one bar of count-in; the click stops.
    press(&mut r.test, Role::Button, "Start");
    press(&mut r.test, Role::Button, "Reset metronome to defaults");
    let a = r.cx.s.app.with_untracked(Clone::clone).unwrap();
    assert_eq!((a.bpm, a.time_signature_beats, a.metronome_subdivision, a.metronome_accent), (80.0, 4, 1, true));
    assert!(!audio.metronome_running());

    // Leaving the page stops the click.
    press(&mut r.test, Role::Button, "Start");
    r.cx.go("/");
    r.test.frames(3);
    assert!(!audio.metronome_running());
    assert_eq!(audio.owner_untracked(), Owner::Idle);
}

#[test]
fn the_tuner_locks_on_a_tone() {
    let mut r = start();
    r.sound.tone(110.0, 0.3);
    r.cx.go_tool("tuner");
    r.test.frames(3);
    assert!(shows(&r.test, "Press Listen to tune"));
    assert!(shows(&r.test, "Standard (EADGBE) · A4=440"));
    resize(&mut r, 1280.0, 2400.0);
    picture(&mut r.test, "gr-practice-tuner-en-1280.png");

    press(&mut r.test, Role::Button, "Listen");
    assert_eq!(r.test.host().permission_requests(), [remedy_ui::host::Permission::Microphone]);
    wait(&mut r.test, "in tune on A2", |t| shows(t, "In tune"));
    assert!(shows(&r.test, "A") && shows(&r.test, "2"), "{:?}", names(&r.test));
    assert!(shows_part(&r.test, "· 110.0 Hz"));
    assert!(shows(&r.test, "locked"));
    assert!(r.cx.in_progress_untracked(), "a listening microphone holds updates back");
    assert_eq!(r.cx.s.app.with_untracked(|a| a.streak).unwrap(), 1);
    picture(&mut r.test, "gr-practice-tuner-live-en-1280.png");

    // 25 cents sharp, then flat; the needle's angle follows (±48° at ±50 ¢).
    r.sound.tone(110.0 * 2f64.powf(25.0 / 1200.0), 0.3);
    wait(&mut r.test, "sharp", |t| shows(t, "Sharp — ease tension"));
    r.sound.tone(110.0 * 2f64.powf(-25.0 / 1200.0), 0.3);
    wait(&mut r.test, "flat", |t| shows(t, "Flat — tighten up"));
    assert_eq!(cents_to_angle(25.0), 24.0);
    assert_eq!(cents_to_angle(-80.0), -48.0);

    // Silence: the note lets go, then a quiet-room calibration sets the gate.
    r.sound.tone(110.0, 0.0);
    wait(&mut r.test, "the note lets go", |t| shows(t, "Play a sustained note…"));
    press(&mut r.test, Role::Button, "Quiet room");
    assert!(shows(&r.test, "Sampling…"));
    wait(&mut r.test, "the gate", |t| shows_part(t, "Quiet-room level set · "));
    press(&mut r.test, Role::Button, "Settings");
    assert!(shows(&r.test, "Tuner settings"));
    assert!(shows(&r.test, "noise 0.0020"), "a silent room sets the lowest gate: {:?}", names(&r.test));

    // Strings: a tap plays the reference and focuses the string; Chromatic lets go.
    r.sound.tone(110.0, 0.3);
    press(&mut r.test, Role::Button, "A2");
    assert!(checked(&r.test, Role::Button, "A2") && !checked(&r.test, Role::Button, "Chromatic"));
    wait(&mut r.test, "A2 again", |t| shows(t, "In tune"));
    press(&mut r.test, Role::Button, "Chromatic");
    assert!(checked(&r.test, Role::Button, "Chromatic"));
    press(&mut r.test, Role::Button, "A4 tone");

    // The app put away: the microphone stops (`visibilitychange`).
    r.cx.left.update(|n| *n += 1);
    r.test.frames(3);
    assert!(shows(&r.test, "Press Listen to tune") && shows(&r.test, "Listen"));
    assert!(!r.cx.in_progress_untracked());
}

#[test]
fn a_lesson_listens_to_the_open_strings() {
    let mut r = start();
    r.cx.go("/learn/1");
    r.test.frames(3);
    assert!(shows(&r.test, "Let me hear you play."), "{:?}", names(&r.test));
    r.sound.tone(82.41, 0.3);
    press(&mut r.test, Role::Button, "Start listening");
    wait(&mut r.test, "the low E rang", |t| shows_part(t, "That rang clear. Play the open A string (string 5)."));
    assert!(r.cx.in_progress_untracked(), "a listening microphone holds updates back");
    // A fret too high on the way to A, then each string in turn.
    r.sound.tone(116.54, 0.3);
    wait(&mut r.test, "a wrong note", |t| shows_part(t, "Move one fret toward the headstock."));
    for (hz, next) in [(110.0, "D string (string 4)"), (146.83, "G string (string 3)"), (196.0, "B string (string 2)"), (246.94, "E string (string 1)")] {
        r.sound.tone(hz, 0.3);
        wait(&mut r.test, "the next string", |t| shows_part(t, &format!("Play the open {next}.")));
    }
    r.sound.tone(329.63, 0.3);
    wait(&mut r.test, "the count", |t| shows_part(t, "Clear on the first try: 5 of 6."));
    assert!(shows_part(&r.test, "Open string 5: the first try was a different note."), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Listen again"));
    assert!(!r.cx.in_progress_untracked(), "the microphone is let go");
}

#[test]
fn tuner_settings_are_its_own_and_restart_a_live_tuner() {
    let dir = temp_dir("tuner-prefs");
    {
        let mut r = start_in(Some(&dir));
        r.sound.tone(110.0, 0.3);
        r.cx.go_tool("tuner");
        r.test.frames(3);
        press(&mut r.test, Role::Button, "Settings");
        let profile_a4 = r.cx.s.app.with_untracked(|a| a.a4).unwrap();
        press(&mut r.test, Role::Button, "Listen");
        wait(&mut r.test, "listening", |t| shows(t, "In tune"));
        let opened = r.sound.opened.load(Ordering::Relaxed);

        // A new A4: the session starts again on it; Profile's A4 stays.
        let field = r
            .test
            .find(Role::SpinButton, "A4 (Hz)")
            .or_else(|| r.test.find(Role::TextInput, "A4 (Hz)"))
            .expect("the A4 field");
        field.focus();
        for _ in 0..3 {
            r.test.key(remedy_ui::input::KeyEvent::press(remedy_ui::input::Key::Backspace));
        }
        r.test.type_text("432");
        r.test.frames(2);
        wait(&mut r.test, "a new session", |_| true);
        assert!(shows(&r.test, "Standard (EADGBE) · A4=432"), "{:?}", names(&r.test));
        assert!(r.sound.opened.load(Ordering::Relaxed) > opened, "the microphone opened again");
        assert_eq!(r.cx.s.app.with_untracked(|a| a.a4).unwrap(), profile_a4);
        wait(&mut r.test, "110 Hz is sharp at 432", |t| shows(t, "Sharp — ease tension"));
        press(&mut r.test, Role::Button, "Stop");
        r.test.frames(2);
    }
    let saved = std::fs::read_to_string(dir.join("guitar-remedy-tuner-v1.json")).expect("saved");
    let prefs = TunerPrefs::from_saved(&saved);
    assert_eq!(prefs.a4, 432.0);
    assert!(prefs.steel_strings);
    {
        let mut r = start_in(Some(&dir));
        r.cx.go_tool("tuner");
        r.test.frames(3);
        assert!(shows(&r.test, "Standard (EADGBE) · A4=432"), "kept: {:?}", names(&r.test));
    }
    // Damaged or odd saves read as defaults, field by field.
    let p = TunerPrefs::from_saved(r#"{"state":{"a4":999,"tuningName":"nope","rmsGate":5,"customTuning":[1,2]}}"#);
    assert_eq!((p.a4, p.tuning_name.as_str(), p.rms_gate), (440.0, "standard", 0.05));
    let mut p = TunerPrefs::default();
    p.set_custom_tuning(&[38.0, 45.0, 50.0, 55.0, 59.0, 64.0]);
    assert_eq!((p.tuning_name.as_str(), p.tuning()[0]), ("custom", 38));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_microphone_request_is_cancelled_refused_or_released() {
    let mut r = start();
    r.cx.go_tool("tuner");
    r.test.frames(3);

    // A pending request can be cancelled; its late answer opens nothing.
    r.test.host().permissions_answer_later(true);
    press(&mut r.test, Role::Button, "Listen");
    assert!(shows(&r.test, "Cancel request"));
    assert!(r.cx.in_progress_untracked());
    press(&mut r.test, Role::Button, "Cancel request");
    assert!(shows(&r.test, "Listen"));
    r.test.host().send(HostEvent::Permission(PermissionId(1), true));
    r.test.frames(3);
    assert_eq!(r.sound.opened.load(Ordering::Relaxed), 0, "no microphone after a cancel");
    assert!(!r.cx.in_progress_untracked());

    // A grant arriving after the panel left opens nothing either.
    press(&mut r.test, Role::Button, "Listen");
    r.cx.go("/");
    r.test.frames(3);
    r.test.host().send(HostEvent::Permission(PermissionId(2), true));
    r.test.frames(3);
    assert_eq!(r.sound.opened.load(Ordering::Relaxed), 0, "no microphone after the page left");
    assert!(!r.cx.in_progress_untracked(), "nothing held after the page left");

    // Two presses before anything renders make one request.
    r.cx.go_tool("tuner");
    r.test.frames(3);
    let before = r.test.host().permission_requests().len();
    let listen = r.test.find(Role::Button, "Listen").expect("Listen");
    let ui = r.test.ui().unwrap();
    ui.accessibility_action(listen.node_id(), remedy_ui::a11y::Action::Click);
    ui.accessibility_action(listen.node_id(), remedy_ui::a11y::Action::Click);
    r.test.frames(2);
    assert_eq!(r.test.host().permission_requests().len(), before + 1);
    r.test.host().permissions_answer_later(false);
    if shows(&r.test, "Cancel request") {
        press(&mut r.test, Role::Button, "Cancel request");
    }

    // Refused: the player is told how to allow it.
    r.test.host().answer_permission(false);
    press(&mut r.test, Role::Button, "Listen");
    r.test.frames(3);
    assert!(shows_part(&r.test, "Microphone blocked for the tuner."), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Listen"));

    // The device itself refuses (privacy settings): the same advice, and nothing held.
    r.sound.room.lock().unwrap().deny = true;
    press(&mut r.test, Role::Button, "Listen");
    wait(&mut r.test, "the device's refusal", |t| shows_part(t, "Microphone blocked for the tuner.") && shows(t, "Listen"));
    assert!(!r.cx.in_progress_untracked());
    let tr = r.cx.tr;
    assert!(mic_failure_text(tr, "not found: no input").starts_with("No microphone found."));
    assert!(mic_failure_text(tr, "sound device: busy").starts_with("Microphone is busy"));
    assert!(mic_failure_text(tr, "not supported here: web").starts_with("Microphone not available here."));
    assert_eq!(mic_failure_text(tr, "odd failure"), "odd failure");
}

// ---- Library -----------------------------------------------------------------------------

fn riff() -> TabScore {
    let note = |string, fret, time, confidence| TabNote {
        string,
        fret,
        time,
        duration: 1.0,
        confidence: Some(confidence),
        ..TabNote::default()
    };
    TabScore {
        title: Some("Test riff".into()),
        tempo: Some(120.0),
        time_sig: Some([4, 4]),
        notes: vec![note(5, 0, 0.0, 0.9), note(5, 3, 1.0, 0.5), note(4, 2, 2.0, 0.2), note(3, 0, 3.0, 0.8)],
        ..TabScore::default()
    }
}

/// A saved `.grtab.json` holding [`riff`].
fn grtab(dir: &Path) -> PathBuf {
    let score = serde_json::to_value(riff()).unwrap();
    let file = serde_json::json!({
        "format": "guitar-remedy-tab",
        "version": 1,
        "tab": {
            "id": "user-test-riff",
            "title": "Test riff",
            "createdAt": "2026-11-27T10:00:00.000Z",
            "updatedAt": "2026-11-27T10:00:00.000Z",
            "sourceKind": "midi",
            "tempoBpm": 120,
            "tab": { "title": "Test riff", "tempo": 120, "timeSig": [4, 4], "measures": [] },
            "score": score,
            "tags": ["riff"],
        },
    });
    let path = dir.join("riff.grtab.json");
    std::fs::write(&path, file.to_string()).unwrap();
    path
}

#[test]
fn the_library_searches_filters_and_plays_theory() {
    let mut r = start();
    r.cx.go("/library");
    r.test.frames(3);
    assert!(shows(&r.test, "Library"));
    assert!(shows_part(&r.test, "0 saved converts · "));
    resize(&mut r, 1280.0, 2400.0);
    picture(&mut r.test, "gr-practice-library-en-1280.png");

    // Kinds and skills filter; a search narrows by title, key or tag.
    press(&mut r.test, Role::Button, "Chord");
    assert!(checked(&r.test, Role::Button, "Chord"));
    let rows = |t: &TestApp| {
        t.reader_view().into_iter().filter(|n| n.role == Role::Button && n.description.as_deref().is_some_and(|d| d.contains(" · "))).count()
    };
    let chords = rows(&r.test);
    assert!(chords > 0);
    assert!(r.test.reader_view().iter().filter(|n| n.description.as_deref().is_some_and(|d| d.contains(" · "))).all(|n| n.description.as_deref().unwrap().starts_with("Chord")));
    let field = r.test.find(Role::TextInput, "Search library").or_else(|| r.test.find(Role::SearchInput, "Search library")).expect("search");
    field.focus();
    r.test.type_text("zzzz-nothing");
    r.test.frames(2);
    assert!(shows(&r.test, "No matches."));
    assert!(shows(&r.test, "Select an item"));
    for _ in 0.."zzzz-nothing".len() {
        r.test.key(remedy_ui::input::KeyEvent::press(remedy_ui::input::Key::Backspace));
    }
    press(&mut r.test, Role::Button, "All");
    assert!(rows(&r.test) > chords);

    // The first chord: its tones on the neck, Play and Stop, a switch stops it.
    press(&mut r.test, Role::Button, "Chord");
    let first = r
        .test
        .reader_view()
        .into_iter()
        .find(|n| n.role == Role::Button && n.description.as_deref().is_some_and(|d| d.starts_with("Chord · ")))
        .and_then(|n| n.name)
        .expect("a chord");
    press(&mut r.test, Role::Button, &first);
    assert!(checked(&r.test, Role::Button, &first));
    assert!(shows_part(&r.test, " fretboard"));
    assert!(shows(&r.test, "to hear this chord."));
    press(&mut r.test, Role::Button, "Play");
    assert_eq!(r.cx.audio.owner_untracked(), Owner::Scale);
    assert!(shows(&r.test, "Stop playback"));
    wait(&mut r.test, "the chord ends", |t| t.node(Role::Button, "Play").is_some());
    press(&mut r.test, Role::Button, "Play");
    press(&mut r.test, Role::Button, "Stop playback");
    assert_eq!(r.cx.audio.owner_untracked(), Owner::Idle);

    // Favorites: a heart, and Favorites shows only those.
    press(&mut r.test, Role::Button, &format!("Add {first} to favorites"));
    assert!(r.cx.s.app.with_untracked(|a| a.favorites.len()).unwrap() == 1);
    press(&mut r.test, Role::Button, "Favorites");
    assert_eq!(rows(&r.test), 1);
    press(&mut r.test, Role::Button, &format!("Remove {first} from favorites"));
    assert!(shows(&r.test, "No matches."));
    press(&mut r.test, Role::Button, "Favorites");

    // A deep link opens its item; a song shows its tab.
    let song = guitar_core::data::library().iter().find(|i| i.tab.is_some()).unwrap();
    r.cx.go(&format!("/library?item={}", song.id));
    r.test.frames(3);
    assert!(checked(&r.test, Role::Button, &song.title), "{:?}", names(&r.test));
    assert!(shows(&r.test, "Play tab"));
    press(&mut r.test, Role::Button, "Play tab");
    assert_eq!(r.cx.audio.owner_untracked(), Owner::Tabs);
    let other = guitar_core::data::library().iter().find(|i| i.kind == guitar_core::data::LibraryKind::Scale).unwrap();
    press(&mut r.test, Role::Button, &other.title);
    assert_eq!(r.cx.audio.owner_untracked(), Owner::Idle, "a switch stopped the tab");

    // German: the list and its text follow the language.
    r.cx.s.app.update(|a| {
        a.set_locale("de");
    });
    r.test.frames(3);
    assert!(shows(&r.test, "Bibliothek"), "{:?}", names(&r.test));
}

#[test]
fn your_tabs_import_edit_export_and_delete() {
    let dir = temp_dir("library-tabs");
    let mut r = start_in(Some(&dir));
    r.cx.go("/library?mine=1");
    r.test.frames(3);
    assert!(checked(&r.test, Role::Button, "Your tabs"));
    assert!(shows(&r.test, "No saved converts yet."));
    assert!(shows(&r.test, "Drop an MP3 to convert"));

    // A damaged file says so; a good one lands in Your tabs, selected.
    let bad = dir.join("bad.json");
    std::fs::write(&bad, "{ not json").unwrap();
    r.test.host().answer_dialog(vec![bad]);
    press(&mut r.test, Role::Button, "Import .grtab");
    r.test.frames(3);
    assert!(shows(&r.test, "Not a valid .grtab.json file."), "{:?}", names(&r.test));
    let file = grtab(&dir);
    r.test.host().answer_dialog(vec![file]);
    press(&mut r.test, Role::Button, "Import .grtab");
    r.test.frames(3);
    assert!(shows(&r.test, "Imported \"Test riff\" into Your tabs."), "{:?}", names(&r.test));
    assert_eq!(r.cx.router.route_untracked().query("mine").as_deref(), Some("1"));
    let tab: UserTab = r.cx.s.tabs.with_untracked(|t| t.tabs[0].clone()).unwrap();
    assert_eq!(tab.id, "user-test-riff");
    assert!(tab.tags.iter().any(|t| t == "imported") && tab.tags.iter().any(|t| t == "user"));
    assert!(checked(&r.test, Role::Button, "Test riff"));
    assert!(shows(&r.test, "Play tab"));
    assert!(shows_part(&r.test, "1 saved converts · "));

    // The editor: edit a fret, drop weak notes, save.
    press(&mut r.test, Role::Button, "Edit tab");
    assert!(shows(&r.test, "Edit tab · Test riff"));
    assert!(!r.cx.in_progress_untracked(), "an untouched editor holds nothing");
    resize(&mut r, 1280.0, 3000.0);
    picture(&mut r.test, "gr-practice-editor-en-1280.png");
    press(&mut r.test, Role::Button, "Weak notes");
    assert!(shows(&r.test, "Delete note 3") && !shows(&r.test, "Delete note 4"));
    press(&mut r.test, Role::Button, "Delete note 1");
    assert!(r.cx.in_progress_untracked(), "unsaved edits hold updates back");
    assert!(!shows(&r.test, "Delete note 3"));
    press(&mut r.test, Role::Button, "Note");
    assert!(shows(&r.test, "Delete note 3"));
    press(&mut r.test, Role::Button, "Save edits");
    assert!(shows(&r.test, "Saved edits · \"Test riff\""), "{:?}", names(&r.test));
    let saved = r.cx.s.tabs.with_untracked(|t| t.tabs[0].score.notes.len()).unwrap();
    assert_eq!(saved, 3);
    assert!(!r.cx.in_progress_untracked());

    // Exports go where the save dialog says.
    for (button, file) in [(".grtab", "out.grtab.json"), ("ASCII", "out.txt"), ("MIDI", "out.mid")] {
        let path = dir.join(file);
        r.test.host().answer_dialog(vec![path.clone()]);
        press(&mut r.test, Role::Button, button);
        r.test.frames(3);
        let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("{button} saved"));
        assert!(!bytes.is_empty(), "{button}");
    }
    let ascii = std::fs::read_to_string(dir.join("out.txt")).unwrap();
    assert!(ascii.starts_with("Test riff\n") && ascii.contains("e|"));
    assert_eq!(&std::fs::read(dir.join("out.mid")).unwrap()[..4], b"MThd");
    let round: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("out.grtab.json")).unwrap()).unwrap();
    assert_eq!(round["format"], "guitar-remedy-tab");

    // Search within Your tabs; Built-in leaves them; delete one.
    press(&mut r.test, Role::Button, "Built-in");
    assert_eq!(r.cx.router.route_untracked().query("mine"), None);
    assert!(shows(&r.test, "Test riff"), "Your tabs lead the built-in list");
    press(&mut r.test, Role::Button, "Your tabs");
    press(&mut r.test, Role::Button, "Test riff");
    press(&mut r.test, Role::Button, "Delete");
    assert!(shows(&r.test, "Press again to delete"));
    assert_eq!(r.cx.s.tabs.with_untracked(|t| t.tabs.len()).unwrap(), 1);
    press(&mut r.test, Role::Button, "Press again to delete");
    assert!(shows(&r.test, "Removed from Your tabs."));
    assert!(shows(&r.test, "No saved converts yet."));
    assert!(r.cx.s.tabs.with_untracked(|t| t.tabs.is_empty()).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the audit and pictures --------------------------------------------------------------

#[test]
fn practice_and_library_pass_the_audit_wide_and_narrow() {
    let dir = temp_dir("library-audit");
    let mut r = start_in(Some(&dir));
    let file = grtab(&dir);
    let text = std::fs::read_to_string(&file).unwrap();
    let now = r.cx.iso_now();
    r.cx.s.tabs.update(|t| {
        t.import_gr_tab_json(&text, &now);
        t.active_tab_id = None;
    });
    for locale in ["en", "de"] {
        r.cx.s.app.update(|a| {
            a.set_locale(locale);
        });
        for (w, h) in [(1280.0, 900.0), (360.0, 760.0)] {
            resize(&mut r, w, h);
            for (route, tool) in [
                ("/practice", Some("tools")),
                ("/practice", Some("fretboard")),
                ("/library", None),
                ("/library?mine=1", None),
            ] {
                match tool {
                    Some(t) => r.cx.go_tool(t),
                    None => r.cx.go(route),
                }
                r.test.frames(3);
                clean(&r.test, &format!("{locale} {w} {route} {tool:?}"));
            }
            // Tuner settings open, and the editor.
            r.cx.go_tool("tuner");
            r.test.frames(3);
            let settings = r.cx.tr.tx("Settings");
            press(&mut r.test, Role::Button, &settings);
            clean(&r.test, &format!("{locale} {w} tuner settings"));
            r.cx.go("/library?item=user-test-riff");
            r.test.frames(3);
            let edit = r.cx.tr.tx("Edit tab");
            press(&mut r.test, Role::Button, &edit);
            clean(&r.test, &format!("{locale} {w} editor"));

            // Tall windows, so a picture holds the whole page as the web's full-page shots do;
            // nothing chosen, as the web's fresh page.
            r.cx.s.tabs.update(|t| t.active_tab_id = None);
            resize(&mut r, w, 3200.0);
            for (name, go) in [("tools", "tools"), ("lab", "fretboard"), ("metronome", "metronome"), ("tuner", "tuner")] {
                r.cx.go_tool(go);
                r.test.frames(3);
                picture(&mut r.test, &format!("gr-practice-{name}-{locale}-{}.png", w as u32));
            }
            for (name, route) in [("library", "/library"), ("mine", "/library?mine=1")] {
                r.cx.go(route);
                r.test.frames(3);
                picture(&mut r.test, &format!("gr-practice-{name}-{locale}-{}.png", w as u32));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
