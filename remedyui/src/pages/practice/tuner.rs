//! The chromatic tuner (`components/TunerPanel.tsx`): the microphone through
//! `guitar_core::tuner::LiveTuner`, the arc gauge, strobe, meters and cents history, open
//! strings to hear and focus, a quiet-room calibration, and settings of its own (its A4,
//! open strings, steel-string bias and noise gate) kept apart from Profile.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use guitar_core::theory::{STANDARD_TUNING, TUNINGS, tuning_preset};
use guitar_core::tuner::{
    DEFAULT_RMS_GATE, LiveTuner, LiveTunerOptions, MicErrorText, TunerReading, format_mic_permission_error,
    mic_unavailable, open_string_labels, open_string_midis, push_history,
};
use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::core::{Color, CornerRadii, Insets, Point, Rect};
use remedy_ui::host::Permission;
use remedy_ui::layout::{Align, Display, Justify, Length};
use remedy_ui::paint::{Brush, Item, Path, Stop, Stroke, StrokeCap, StrokeJoin};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::style::{ColorRole, Dp, States, Style, TextTransform};
use remedy_ui::widgets::{self as w, Icon};
use remedy_ui::{El, Ui};
use serde_json::Value;

use super::{LIME, MINT, ROSE, TEAL, icon_action, toggle};
use crate::audio::Mic;
use crate::cx::Cx;
use crate::i18n::Tr;
use crate::present;
use crate::view::{card, checkbox, choice, eyebrow, region, small, visible_when, whole_number};
use crate::widgets::spell_note_token;

/// Where the tuner keeps its settings (the web app's `guitar-remedy-tuner-v1`).
pub const STORAGE_KEY: &str = "guitar-remedy-tuner-v1";

/// The tuner's own settings (`tunerStore`): not Profile's, not the fretboard's.
#[derive(Clone, Debug, PartialEq)]
pub struct TunerPrefs {
    /// Concert A for detection and the reference tones (Hz).
    pub a4: f64,
    pub tuning_name: String,
    pub custom_tuning: Vec<i32>,
    /// A slight sharp bias for steel-string inharmonicity.
    pub steel_strings: bool,
    /// The noise gate, from a quiet-room calibration or the default.
    pub rms_gate: f64,
}

impl Default for TunerPrefs {
    fn default() -> Self {
        TunerPrefs {
            a4: 440.0,
            tuning_name: "standard".to_owned(),
            custom_tuning: STANDARD_TUNING.to_vec(),
            steel_strings: true,
            rms_gate: DEFAULT_RMS_GATE,
        }
    }
}

impl TunerPrefs {
    /// The saved settings; what does not read keeps its default.
    pub fn from_saved(text: &str) -> TunerPrefs {
        let mut p = TunerPrefs::default();
        let Ok(v) = serde_json::from_str::<Value>(text) else { return p };
        let Some(st) = v.get("state") else { return p };
        if let Some(n) = st.get("a4").and_then(Value::as_f64) {
            p.set_a4(n);
        }
        if let Some(list) = st.get("customTuning").and_then(Value::as_array) {
            let notes: Vec<f64> = list.iter().filter_map(Value::as_f64).collect();
            if notes.len() == 6 && list.len() == 6 {
                p.custom_tuning = notes.iter().map(|n| n.round().clamp(0.0, 127.0) as i32).collect();
            }
        }
        if let Some(t) = st.get("tuningName").and_then(Value::as_str).filter(|t| tuning_preset(t).is_some()) {
            p.tuning_name = t.to_owned();
        }
        if let Some(on) = st.get("steelStrings").and_then(Value::as_bool) {
            p.steel_strings = on;
        }
        if let Some(g) = st.get("rmsGate").and_then(Value::as_f64) {
            p.set_rms_gate(g);
        }
        p
    }

    /// The stored form, as the persist middleware wrote it.
    pub fn to_saved(&self) -> String {
        serde_json::json!({
            "state": {
                "a4": self.a4,
                "tuningName": self.tuning_name,
                "customTuning": self.custom_tuning,
                "steelStrings": self.steel_strings,
                "rmsGate": self.rms_gate,
            },
            "version": 0,
        })
        .to_string()
    }

    /// 400–480 Hz (rounded), else 440.
    pub fn set_a4(&mut self, hz: f64) {
        self.a4 = if hz.is_finite() && (400.0..=480.0).contains(&hz) { hz.round() } else { 440.0 };
    }

    /// Six notes select the custom tuning; any other count is ignored.
    pub fn set_custom_tuning(&mut self, notes: &[f64]) {
        if notes.len() != 6 {
            return;
        }
        self.custom_tuning =
            notes.iter().map(|n| if n.is_finite() { n.round().clamp(0.0, 127.0) as i32 } else { 0 }).collect();
        self.tuning_name = "custom".to_owned();
    }

    pub fn set_rms_gate(&mut self, g: f64) {
        self.rms_gate = if g.is_finite() { g.clamp(0.0005, 0.05) } else { DEFAULT_RMS_GATE };
    }

    /// Open strings, low E to high e (`getTuning`).
    pub fn tuning(&self) -> [i32; 6] {
        if self.tuning_name == "custom" && self.custom_tuning.len() == 6 {
            return std::array::from_fn(|i| self.custom_tuning[i]);
        }
        match tuning_preset(&self.tuning_name) {
            Some(t) if t.id != "custom" => t.midi,
            _ if self.custom_tuning.len() == 6 => std::array::from_fn(|i| self.custom_tuning[i]),
            _ => STANDARD_TUNING,
        }
    }

    fn tuning_f64(&self) -> Vec<f64> {
        self.tuning().iter().map(|&m| f64::from(m)).collect()
    }
}

/// The reading shown with nothing heard (`empty`).
pub fn empty_reading() -> TunerReading {
    TunerReading {
        hz: 0.0,
        confidence: 0.0,
        midi: -1,
        note_name: "—",
        octave: 0,
        cents: 0.0,
        target_hz: 0.0,
        in_tune: false,
        string_index: None,
        level: Some(0.0),
        lock: 0.0,
        phase: 0.0,
        clarity: 0.0,
    }
}

/// Player-facing text for a microphone failure: the device's error read the way
/// `formatMicPermissionError` reads a `DOMException`.
pub fn mic_failure_text(tr: Tr, detail: &str) -> String {
    let (name, message) = if let Some(m) = detail.strip_prefix("not allowed: ") {
        ("NotAllowedError", m)
    } else if let Some(m) = detail.strip_prefix("not found: ") {
        ("NotFoundError", m)
    } else if let Some(m) = detail.strip_prefix("sound device: ") {
        ("NotReadableError", m)
    } else if detail.starts_with("not supported here") {
        return tr.msg(&mic_unavailable());
    } else {
        ("", detail)
    };
    match format_mic_permission_error(name, message) {
        MicErrorText::Catalog(m) => tr.msg(&m),
        MicErrorText::Raw(s) => s,
    }
}

/// Cents (−50..+50) to the needle's angle (−48..+48 degrees).
pub fn cents_to_angle(cents: f64) -> f64 {
    cents.clamp(-50.0, 50.0) / 50.0 * 48.0
}

/// Room audio sampled by a quiet-room calibration: one second at the microphone's rate.
const ROOM_SAMPLES: usize = 48_000;
/// A calibration that cannot fill its second ends with what it has after this long.
const ROOM_WAIT_MS: f64 = 3_500.0;
/// The gauge and display follow the reading at the web's animation-frame pace.
const FRAME: Duration = Duration::from_millis(16);

#[derive(Default)]
struct Session {
    generation: u64,
    /// A permission prompt or device open is under way (`opening`).
    opening: bool,
    mic: Option<Mic>,
    tuner: Option<LiveTuner>,
    /// Where the shown cents head (`targetCents`).
    target: f64,
    /// A calibration's room samples and when it started.
    room: Option<(Vec<f32>, f64)>,
    timer: Option<u64>,
}

#[derive(Clone)]
struct Tuner {
    cx: Cx,
    prefs: Signal<TunerPrefs>,
    reading: Signal<TunerReading>,
    live: Signal<bool>,
    starting: Signal<bool>,
    error: Signal<Option<String>>,
    history: Signal<Vec<f64>>,
    display: Signal<f64>,
    focus: Signal<Option<usize>>,
    calibrating: Signal<bool>,
    cal_note: Signal<Option<String>>,
    st: Rc<RefCell<Session>>,
}

fn put<T: PartialEq + Clone + 'static>(s: Signal<T>, v: T) {
    if s.with_untracked(|cur| *cur != v).unwrap_or(false) {
        s.set(v);
    }
}

impl Tuner {
    fn new(cx: &Cx) -> Tuner {
        Tuner {
            cx: cx.clone(),
            prefs: Signal::new(TunerPrefs::from_saved(&cx.files.read(STORAGE_KEY).unwrap_or_default())),
            reading: Signal::new(empty_reading()),
            live: Signal::new(false),
            starting: Signal::new(false),
            error: Signal::new(None),
            history: Signal::new(Vec::new()),
            display: Signal::new(0.0),
            focus: Signal::new(None),
            calibrating: Signal::new(false),
            cal_note: Signal::new(None),
            st: Rc::default(),
        }
    }

    /// `start`: ask for the microphone (one request at a time), then open it.
    fn start(&self) {
        let generation = {
            let mut st = self.st.borrow_mut();
            if st.opening {
                return;
            }
            st.opening = true;
            st.generation += 1;
            st.generation
        };
        put(self.starting, true);
        put(self.error, None);
        put(self.cal_note, None);
        self.cx.hold("microphone", true);
        let me = self.clone();
        self.cx.app.request_permission(Permission::Microphone, move |granted| me.permitted(generation, granted));
    }

    fn current(&self, generation: u64) -> bool {
        self.st.borrow().generation == generation
    }

    /// The answer to the prompt. One that arrives after a cancel or the panel left opens
    /// nothing.
    fn permitted(&self, generation: u64, granted: bool) {
        if !self.current(generation) {
            return;
        }
        let tr = self.cx.tr;
        if !granted {
            return self.fail(mic_failure_text(tr, "not allowed: "));
        }
        let Some(host) = self.cx.audio.host() else { return self.fail(tr.msg(&mic_unavailable())) };
        let prefs = self.prefs.get_untracked().unwrap_or_default();
        let tuner = LiveTuner::new(&LiveTunerOptions {
            a4: Some(prefs.a4),
            in_tune_cents: None,
            focus_string: self.focus.get_untracked().ok().flatten().map(|i| i as i32),
            rms_gate: Some(prefs.rms_gate),
            guitar_temperament: Some(prefs.steel_strings),
            tuning: Some(prefs.tuning_f64()),
        });
        let mic = Mic::open(&host);
        mic.set_fft_size(tuner.wanted_fft_size());
        {
            let mut st = self.st.borrow_mut();
            st.mic = Some(mic);
            st.tuner = Some(tuner);
        }
        self.run();
    }

    fn close(&self) {
        let mut st = self.st.borrow_mut();
        st.opening = false;
        st.mic = None;
        st.tuner = None;
        st.room = None;
    }

    fn fail(&self, text: String) {
        self.close();
        put(self.starting, false);
        put(self.live, false);
        put(self.calibrating, false);
        self.error.set(Some(text));
        self.cx.hold("microphone", false);
    }

    /// `stop`: the microphone closes and the display empties.
    fn stop(&self) {
        self.st.borrow_mut().generation += 1;
        self.close();
        self.st.borrow_mut().target = 0.0;
        put(self.starting, false);
        put(self.live, false);
        put(self.calibrating, false);
        put(self.reading, empty_reading());
        put(self.history, Vec::new());
        put(self.cal_note, None);
        self.cx.hold("microphone", false);
        self.run();
    }

    /// `calibrateNoiseFloor(1)`: a second of the room sets the noise gate.
    fn calibrate(&self) {
        if !self.live.get_untracked().unwrap_or(false) {
            self.error.set(Some(self.cx.tr.tx("Start the mic first, then calibrate in a quiet room.")));
            return;
        }
        put(self.calibrating, true);
        put(self.cal_note, None);
        put(self.error, None);
        self.st.borrow_mut().room = Some((Vec::new(), self.cx.now_ms()));
    }

    fn on_reading(&self, r: TunerReading) {
        let target = if r.hz > 0.0 || r.lock > 0.2 { r.cents } else { 0.0 };
        self.st.borrow_mut().target = target;
        if r.hz > 0.0 || r.lock > 0.15 {
            self.history.update(|h| *h = push_history(h, r.cents, 72));
        }
        put(self.reading, r);
    }

    /// Keeps the frame loop going while the microphone is open or the display still moves.
    fn run(&self) {
        if self.st.borrow().timer.is_some() {
            return;
        }
        let me = self.clone();
        let id = self.cx.ui.after(FRAME, move || me.tick());
        self.st.borrow_mut().timer = Some(id);
    }

    fn tick(&self) {
        self.st.borrow_mut().timer = None;
        let now = self.cx.now_ms();
        let (mut readings, mut failed, mut listening, mut room_gate) = (Vec::new(), None, false, None);
        {
            let mut guard = self.st.borrow_mut();
            let st = &mut *guard;
            if let (Some(mic), Some(tuner)) = (st.mic.as_ref(), st.tuner.as_mut()) {
                if let Some(why) = mic.failure() {
                    failed = Some(why);
                } else {
                    listening = mic.is_listening();
                    for window in mic.windows() {
                        readings.push(tuner.handle_frame(&window, mic.sample_rate()));
                        if let Some((room, _)) = st.room.as_mut() {
                            room.extend_from_slice(&window);
                        }
                    }
                    mic.set_fft_size(tuner.wanted_fft_size());
                    if let Some((room, since)) = &st.room
                        && (room.len() >= ROOM_SAMPLES || now - since > ROOM_WAIT_MS)
                    {
                        room_gate = Some(tuner.calibrate_noise_floor(&room[..room.len().min(ROOM_SAMPLES)]));
                    }
                    if room_gate.is_some() {
                        st.room = None;
                    }
                }
            }
        }
        if let Some(why) = failed {
            self.fail(mic_failure_text(self.cx.tr, &why));
        }
        if listening && !self.live.get_untracked().unwrap_or(false) {
            self.st.borrow_mut().opening = false;
            put(self.starting, false);
            put(self.live, true);
            self.cx.record_practice();
        }
        for r in readings {
            self.on_reading(r);
        }
        if let Some(gate) = room_gate {
            self.prefs.update(|p| p.set_rms_gate(gate));
            self.cal_note.set(Some(self.cx.tr.fx("Quiet-room level set · {gate}", &[("gate", format!("{gate:.4}"))])));
            put(self.calibrating, false);
        }
        let target = self.st.borrow().target;
        let prev = self.display.get_untracked().unwrap_or(0.0);
        let next = prev + (target - prev) * 0.22;
        let next = if (next - target).abs() < 0.05 { target } else { next };
        put(self.display, next);
        if self.st.borrow().mic.is_some() || next != target {
            self.run();
        }
    }

    fn in_tune(&self) -> bool {
        let r = self.reading.with(|r| r.hz > 0.0 || r.lock > 0.25);
        self.display.get().abs() <= 5.0 && r
    }
}

/// The panel.
pub fn panel(cx: &Cx) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let t = Tuner::new(cx);
    let show_settings = Signal::new(false);
    let prefs = t.prefs;
    let spelling = move || s.app.with(|a| a.note_spelling);
    let labels = move || open_string_labels(Some(&prefs.with(TunerPrefs::tuning_f64)));
    let spelled = move || labels().iter().map(|l| spell_note_token(l, spelling())).collect::<Vec<_>>();
    let tuning_label = move || {
        let name = prefs.with(|p| p.tuning_name.clone());
        if name == "custom" {
            tr.fx("Custom · {notes}", &[("notes", spelled().join(" "))])
        } else {
            let base = tuning_preset(&name).map_or(name.clone(), |t| t.name.to_owned());
            present::tuning_name(tr, &name, &base)
        }
    };

    // The header and its three buttons.
    let a4_text = move || guitar_core::js::num(prefs.with(|p| p.a4));
    let settings = toggle(ui, move || tr.tx("Settings"), move || show_settings.get(), move || {
        show_settings.update(|v| *v = !*v)
    });
    w::tooltip(&settings, tr.tx("Tuner-only settings (not Profile)"));
    let (live, starting, calibrating) = (t.live, t.starting, t.calibrating);
    let t1 = t.clone();
    let quiet = w::button(ui, move || if calibrating.get() { tr.tx("Sampling…") } else { tr.tx("Quiet room") }, move || {
        t1.calibrate()
    })
    .disabled(move || !live.get() || calibrating.get());
    w::tooltip(&quiet, tr.tx("Sample a quiet room for one second so the mic ignores background noise"));
    let t2 = t.clone();
    let listen = icon_action(
        ui,
        move || if live.get() { Icon::Stop } else { Icon::Mic },
        move || {
            if starting.get() {
                tr.tx("Cancel request")
            } else if live.get() {
                tr.tx("Stop")
            } else {
                tr.tx("Listen")
            }
        },
        move || !live.get(),
        move || {
            if t2.live.get_untracked().unwrap_or(false) || t2.starting.get_untracked().unwrap_or(false) {
                t2.stop()
            } else {
                t2.start()
            }
        },
    )
    .layout(|l| l.min_width = Length::Px(112.0));
    w::tooltip(&listen, move || {
        if live.get() {
            tr.tx("Stop listening")
        } else {
            tr.tx("Start tuner — your device will ask for microphone permission if needed")
        }
    });
    // Title and buttons side by side; on a phone the buttons go under the title, since beside
    // it (the web's `flex-col sm:flex-row`) the title had to break inside a word ("Chromatische|s").
    let buttons = w::wrap(ui).gap(u * 2.0).layout(|l| l.shrink = 0.0).child(settings).child(quiet).child(listen);
    let head = w::row(ui)
        .gap(u * 3.0)
        .fill_width()
        .justify(Justify::SpaceBetween)
        .align(Align::Start)
        .child(
            w::column(ui)
                .gap(u * 0.5)
                .grow(1.0)
                .layout(|l| l.min_width = Length::Px(0.0))
                .child(eyebrow(ui, tr.tx("Tuner")))
                .child(w::heading(ui, 2, tr.tx("Chromatic tuner")))
                .child(small(ui, move || tr.fx("{tuning} · A4={a4}", &[("tuning", tuning_label()), ("a4", a4_text())]))),
        )
        .child(buttons);
    let (hd, wui) = (head.clone(), ui.clone());
    let head = head.bind(move || {
        let narrow = wui.window_size().width < 640.0;
        let _ = if narrow { hd.clone().column() } else { hd.clone().row() };
    });

    // Settings of the tuner's own.
    let tuning_names: Vec<String> = TUNINGS.iter().map(|t| present::tuning_name(tr, t.id, t.name)).collect();
    let tuning_choice = choice(
        ui,
        tr.tx("Open-string tuning"),
        tuning_names,
        move || prefs.with(|p| TUNINGS.iter().position(|t| t.id == p.tuning_name).unwrap_or(0)),
        move |i| prefs.update(|p| p.tuning_name = TUNINGS[i.min(TUNINGS.len() - 1)].id.to_owned()),
    );
    let c = cx.clone();
    let custom = region(ui, move || prefs.with(|p| p.tuning_name == "custom"), move |&on| {
        let ui = &c.ui;
        if !on {
            return w::column(ui);
        }
        let grid = w::column(ui).fill_width().layout(move |l| {
            l.display = Display::Grid;
            l.gap = (u * 2.0, u * 2.0);
        });
        let grid = ["E", "A", "D", "G", "B", "e"].iter().enumerate().fold(grid, |g, (i, label)| {
            let read = move || {
                prefs.with(|p| f64::from(p.custom_tuning.get(i).copied().unwrap_or_else(|| p.tuning()[i])))
            };
            let write = move |n: f64| {
                prefs.update(|p| {
                    let mut next: Vec<f64> = if p.custom_tuning.len() == 6 {
                        p.custom_tuning.iter().map(|&m| f64::from(m)).collect()
                    } else {
                        p.tuning_f64()
                    };
                    next[i] = n;
                    p.set_custom_tuning(&next);
                })
            };
            g.child(whole_number(ui, *label, 28, 88, read, write))
        });
        let (g, wui) = (grid.clone(), ui.clone());
        grid.bind(move || {
            let n = if wui.window_size().width >= 640.0 { 6 } else { 3 };
            let _ = g.clone().layout(move |l| l.columns = vec![crate::view::share(); n]);
        })
    });
    let settings_box = w::column(ui)
        .gap(u * 3.0)
        .padding(Insets::all(u * 4.0))
        .fill_width()
        .style(Style::new().border(MINT.with_alpha(0.25)).radius(Dp::Px(16.0)).background(Color::rgb8(3, 12, 8).with_alpha(0.55)))
        .child(
            w::column(ui)
                .gap(u * 0.5)
                .child(eyebrow(ui, tr.tx("Tuner settings")))
                .child(small(ui, tr.tx("Standalone — does not change Profile, fretboard, or song convert."))),
        )
        .child(tuning_choice)
        .child(custom)
        .child(
            w::wrap(ui)
                .gap(u * 3.0)
                .align(Align::Center)
                .fill_width()
                .child(
                    whole_number(ui, tr.tx("A4 (Hz)"), 400, 480, move || prefs.with(|p| p.a4), move |hz| {
                        prefs.update(|p| p.set_a4(hz))
                    })
                    .width(112.0),
                )
                .child(checkbox(ui, tr.tx("Steel strings"), move || prefs.with(|p| p.steel_strings), move |on| {
                    prefs.update(|p| p.steel_strings = on)
                }))
                .child(small(ui, move || tr.fx("noise {level}", &[("level", format!("{:.4}", prefs.with(|p| p.rms_gate)))]))),
        );
    let settings_box = visible_when(settings_box, move || show_settings.get());

    // Error and calibration lines.
    let (error, cal_note) = (t.error, t.cal_note);
    let error_line = visible_when(
        w::text(ui, move || error.get().unwrap_or_default())
            .padding(Insets::symmetric(u * 2.0, u * 3.0))
            .fill_width()
            .style(Style::new().foreground(ROSE).background(ROSE.with_alpha(0.1)).border(ROSE.with_alpha(0.25)).radius(Dp::Px(12.0))),
        move || error.with(Option::is_some),
    );
    let cal_line = visible_when(
        w::text(ui, move || cal_note.get().unwrap_or_default())
            .padding(Insets::symmetric(u * 2.0, u * 3.0))
            .fill_width()
            .style(
                Style::new()
                    .foreground(MINT)
                    .text_size(Dp::Px(12.0))
                    .background(MINT.with_alpha(0.1))
                    .border(MINT.with_alpha(0.25))
                    .radius(Dp::Px(12.0)),
            ),
        move || cal_note.with(Option::is_some),
    );

    // The gauge, the note and its line.
    let (reading, display) = (t.reading, t.display);
    let ti = t.clone();
    let in_tune = move || ti.in_tune();
    let gauge = gauge(ui, reading, display, in_tune.clone());
    let it = in_tune.clone();
    let note = w::text(ui, move || reading.with(|r| spell_note_token(r.note_name, spelling()))).style(move || {
        Style::new().text_size(Dp::Px(64.0)).weight(700.0).foreground(if it() { LIME } else { Color::rgb8(0xe8, 0xf7, 0xee) })
    });
    let octave = visible_when(
        w::text(ui, move || reading.with(|r| r.octave.to_string()))
            .style(Style::new().text_size(Dp::Px(28.0)).weight(600.0).foreground(ColorRole::Muted)),
        move || reading.with(|r| r.midi >= 0),
    );
    let ts = t.clone();
    let status = move || {
        let r = ts.reading.with(|r| r.note_name == "—");
        if r {
            if ts.live.get() {
                if ts.calibrating.get() { tr.tx("Stay quiet — sampling room…") } else { tr.tx("Play a sustained note…") }
            } else {
                tr.tx("Start mic to tune")
            }
        } else if ts.in_tune() {
            tr.tx("In tune")
        } else if ts.display.get() > 0.0 {
            tr.tx("Sharp — ease tension")
        } else {
            tr.tx("Flat — tighten up")
        }
    };
    let st2 = status.clone();
    let line = move || {
        if reading.with(|r| r.note_name == "—") {
            return st2();
        }
        let d = display.get();
        let mut text = format!("{}{d:.1} ¢", if d > 0.0 { "+" } else { "" });
        let hz = reading.with(|r| r.hz);
        if hz > 0.0 {
            text.push_str(&format!(" · {hz:.1} Hz"));
        }
        text
    };
    let it = in_tune.clone();
    let cents_line = w::text(ui, line).style(move || {
        let d = display.get();
        let color: remedy_ui::style::ColorRef = if it() {
            LIME.into()
        } else if d > 3.0 {
            ROSE.into()
        } else if d < -3.0 {
            TEAL.into()
        } else {
            ColorRole::Muted.into()
        };
        Style::new().foreground(color).weight(500.0)
    });
    let status_line = visible_when(small(ui, status), move || reading.with(|r| r.note_name != "—"));
    let readout = w::column(ui)
        .gap(u)
        .align(Align::Center)
        .fill_width()
        .child(w::row(ui).align(Align::End).gap(u).child(note).child(octave))
        .child(cents_line)
        .child(status_line);
    let gauge_block = w::column(ui).align(Align::Center).fill_width().child(gauge).child(readout);

    // The strobe.
    let tl = t.clone();
    let strobe_active = move || tl.live.get() && reading.with(|r| r.hz > 0.0 || r.lock > 0.2);
    let (sa, it) = (strobe_active, in_tune.clone());
    let strobe_state = move || {
        if !sa() {
            return tr.tx("idle");
        }
        if it() {
            return tr.tx("locked");
        }
        let phase = reading.with(|r| r.phase);
        tr.fx("phase {pct}%", &[("pct", format!("{}{:.0}", if phase >= 0.0 { "+" } else { "" }, phase * 100.0))])
    };
    let caption = |ui: &Ui, text: String| {
        w::text(ui, text).style(
            Style::new().text_size(Dp::Px(10.0)).text_transform(TextTransform::Upper).foreground(ColorRole::Muted),
        )
    };
    let strobe = w::column(ui)
        .gap(u * 1.5)
        .fill_width()
        .child(
            w::row(ui)
                .fill_width()
                .justify(Justify::SpaceBetween)
                .child(
                    w::row(ui)
                        .gap(u)
                        .align(Align::Center)
                        .child(w::icon(ui, Icon::AudioLines, 12.0))
                        .child(caption(ui, tr.tx("Strobe"))),
                )
                .child(small(ui, strobe_state)),
        )
        .child(strobe_canvas(ui, tr.tx("Tuner strobe display"), reading, display, strobe_active, in_tune.clone()));

    // Signal, clarity, lock.
    let meter = |label: String, value: Rc<dyn Fn() -> f64>, color: Color| {
        let v2 = value.clone();
        let bar = w::canvas(ui, move |p| {
            let v = v2().clamp(0.0, 1.0) as f32;
            let (wd, h) = (p.size.width, p.size.height);
            p.list.push(Item::FillRect {
                rect: Rect::new(0.0, 0.0, wd, h),
                radii: CornerRadii::all(h / 2.0),
                brush: Brush::Solid(Color::rgb8(26, 58, 44).with_alpha(0.85)),
            });
            if v > 0.0 {
                p.list.push(Item::FillRect {
                    rect: Rect::new(0.0, 0.0, wd * v, h),
                    radii: CornerRadii::all(h / 2.0),
                    brush: Brush::Solid(color),
                });
            }
        })
        .height(6.0)
        .fill_width();
        w::column(ui)
            .gap(u)
            .fill_width()
            .child(
                w::row(ui)
                    .fill_width()
                    .justify(Justify::SpaceBetween)
                    .child(caption(ui, label))
                    .child(w::text(ui, move || format!("{}", (value().clamp(0.0, 1.0) * 100.0).round())).style(
                        Style::new().text_size(Dp::Px(10.0)).foreground(ColorRole::Muted),
                    )),
            )
            .child(bar)
    };
    let meters = w::column(ui)
        .fill_width()
        .layout(move |l| {
            l.display = Display::Grid;
            l.columns = vec![crate::view::share(); 3];
            l.gap = (u * 2.0, u * 2.0);
            l.max_width = Length::Px(448.0);
        })
        .child(meter(tr.tx("Signal"), Rc::new(move || reading.with(|r| r.level.unwrap_or(0.0))), MINT))
        .child(meter(tr.tx("Clarity"), Rc::new(move || reading.with(|r| r.clarity)), TEAL))
        .child(meter(tr.tx("Lock"), Rc::new(move || reading.with(|r| r.lock)), LIME));
    let meters = w::row(ui).fill_width().justify(Justify::Center).child(meters);

    // Cents history.
    let history = t.history;
    let it = in_tune.clone();
    let spark = w::canvas(ui, move |p| {
        let k = (p.size.width / 280.0).min(p.size.height / 48.0);
        let (ox, oy) = ((p.size.width - 280.0 * k) / 2.0, (p.size.height - 48.0 * k) / 2.0);
        let at = |x: f32, y: f32| Point::new(ox + x * k, oy + y * k);
        let mut mid = Path::new();
        mid.move_to(at(0.0, 24.0)).line_to(at(280.0, 24.0));
        p.list.push(Item::StrokePath {
            path: mid,
            stroke: Stroke { width: k, cap: StrokeCap::Butt, join: StrokeJoin::Miter, dashes: vec![4.0 * k, 4.0 * k] },
            brush: Brush::Solid(LIME.with_alpha(0.25)),
        });
        let hist = history.get();
        if hist.len() < 2 {
            return;
        }
        let step = 280.0 / (hist.len() - 1).max(1) as f32;
        let mut line = Path::new();
        for (i, c) in hist.iter().enumerate() {
            let y = 24.0 - (c.clamp(-50.0, 50.0) / 50.0) as f32 * (48.0 * 0.42);
            let pt = at(i as f32 * step, y);
            if i == 0 {
                line.move_to(pt);
            } else {
                line.line_to(pt);
            }
        }
        p.list.push(Item::StrokePath {
            path: line,
            stroke: Stroke { width: 2.0 * k, cap: StrokeCap::Round, join: StrokeJoin::Round, dashes: Vec::new() },
            brush: Brush::Solid(if it() { LIME } else { MINT }),
        });
    })
    .height(48.0)
    .fill_width();
    let history_box = w::column(ui)
        .gap(u * 1.5)
        .padding(Insets::all(u * 2.5))
        .fill_width()
        .style(Style::new().border(ColorRole::Line).radius(Dp::Px(12.0)).background(Color::rgb8(3, 12, 8).with_alpha(0.45)))
        .child(caption(ui, tr.tx("Cents history")))
        .child(spark);

    // Open strings: tap to hear, again to focus.
    let focus = t.focus;
    let chromatic = toggle(ui, move || tr.tx("Chromatic"), move || focus.get().is_none(), move || focus.set(None));
    let grid = w::column(ui).fill_width().layout(move |l| {
        l.display = Display::Grid;
        l.columns = vec![crate::view::share(); 6];
        l.gap = (u * 1.5, u * 1.5);
    });
    let strings = (0..6).fold(grid, |g, i| {
        let sp = spelled;
        let sp2 = spelled;
        let sp3 = spelled;
        let shown = move || sp().get(i).cloned().unwrap_or_default();
        let (c, it) = (cx.clone(), in_tune.clone());
        let press = move || {
            focus.update(|f| *f = if *f == Some(i) { None } else { Some(i) });
            let p = prefs.get_untracked().unwrap_or_default();
            let midi = open_string_midis(Some(&p.tuning_f64()))[i];
            let _ = c.audio.play_note(midi, 0.45, None, Some(p.a4));
        };
        let title = move || {
            tr.fx(
                "Focus {note} (± band) · play reference at A4={a4}",
                &[("note", sp3().get(i).cloned().unwrap_or_default()), ("a4", a4_text())],
            )
        };
        let t2 = title;
        let b = ui
            .el("button")
            .column()
            .align(Align::Center)
            .gap(u * 0.5)
            .padding(Insets::symmetric(u * 2.0, u))
            .child(w::text(ui, move || sp2().get(i).cloned().unwrap_or_default()).style(Style::new().weight(600.0).text_size(Dp::Px(12.0))))
            .child(w::text(ui, (i + 1).to_string()).style(Style::new().text_size(Dp::Px(9.0)).foreground(ColorRole::Muted)))
            .on_click(press)
            .style(move || {
                let sounding = reading.with(|r| r.string_index == Some(i));
                let focused = focus.get() == Some(i);
                let border = if focused {
                    LIME.with_alpha(0.7)
                } else if sounding && it() {
                    LIME.with_alpha(0.5)
                } else if sounding {
                    MINT.with_alpha(0.4)
                } else {
                    Color::rgb8(0x1a, 0x3a, 0x2c)
                };
                let style = Style::new().border(border).radius(Dp::Px(12.0));
                match (focused, sounding) {
                    (true, _) => style.background(LIME.with_alpha(0.1)).border_width(Dp::Px(2.0)),
                    (false, true) => style.foreground(if it() { LIME } else { MINT }),
                    _ => style,
                }
            })
            .semantics(move || {
                Semantics::new(Role::Button)
                    .label(shown())
                    .description(t2())
                    .checked(focus.get() == Some(i))
                    .action(Action::Click)
            });
        w::tooltip(&b, title);
        let target = b.clone();
        g.child(b.bind(move || target.state(States::CHECKED, focus.get() == Some(i))))
    });
    let open = w::column(ui)
        .gap(u * 2.0)
        .fill_width()
        .child(
            w::row(ui)
                .fill_width()
                .gap(u * 2.0)
                .justify(Justify::SpaceBetween)
                .align(Align::Center)
                .child(caption(ui, tr.tx("Open strings · tap to hear · tap again to focus")).grow(1.0))
                .child(chromatic),
        )
        .child(strings);

    // The foot: a note and the A4 tone.
    let c = cx.clone();
    let tone = icon_action(ui, || Icon::Volume, move || tr.tx("A4 tone"), || false, move || {
        let a4 = prefs.with_untracked(|p| p.a4).unwrap_or(440.0);
        let _ = c.audio.play_note(69, 0.6, None, Some(a4));
    });
    w::tooltip(&tone, move || tr.fx("Play concert A at {hz} Hz", &[("hz", a4_text())]));
    let foot = w::column(ui).gap(u * 2.0).fill_width().child(w::divider(ui, false)).child(
        w::wrap(ui)
            .gap(u * 3.0)
            .fill_width()
            .justify(Justify::SpaceBetween)
            .align(Align::Center)
            .child(caption(ui, tr.tx("Tuner prefs live here only · Profile lefty/fretboard is separate")))
            .child(tone),
    );

    let panel = card(ui)
        .gap(u * 4.0)
        .clip()
        .child(head)
        .child(settings_box)
        .child(error_line)
        .child(cal_line)
        .child(gauge_block)
        .child(strobe)
        .child(meters)
        .child(history_box)
        .child(open)
        .child(foot);

    // Focus and the noise gate reach a live session as they change.
    let st = t.st.clone();
    let panel = panel.bind(move || {
        let f = focus.get().map(|i| i as i32);
        if let Some(tuner) = st.borrow_mut().tuner.as_mut() {
            tuner.set_focus_string(f);
        }
    });
    let st = t.st.clone();
    let panel = panel.bind(move || {
        let g = prefs.with(|p| p.rms_gate);
        if let Some(tuner) = st.borrow_mut().tuner.as_mut() {
            tuner.set_rms_gate(g);
        }
    });
    // A4, steel strings or the open strings changed while listening: start again on them.
    let (t3, last) = (t.clone(), RefCell::new(None));
    let panel = panel.bind(move || {
        let key = prefs.with(|p| (p.a4.to_bits(), p.steel_strings, p.tuning_name.clone(), p.custom_tuning.clone()));
        let before = last.replace(Some(key.clone()));
        if before.is_some_and(|b| b != key) {
            untrack(|| {
                let busy = t3.live.get_untracked().unwrap_or(false) || t3.st.borrow().opening;
                if busy {
                    t3.stop();
                    t3.start();
                }
            });
        }
    });
    // The app went out of sight: stop listening (`visibilitychange`).
    let (t4, seen) = (t.clone(), Cell::new(false));
    let left = cx.left;
    let panel = panel.bind(move || {
        left.get();
        if seen.replace(true) {
            untrack(|| t4.stop());
        }
    });
    // The settings are saved as they change.
    let (files, saved) = (cx.files.clone(), RefCell::new(cx.files.read(STORAGE_KEY).unwrap_or_default()));
    let panel = panel.bind(move || {
        let text = prefs.with(TunerPrefs::to_saved);
        if *saved.borrow() != text {
            let _ = files.write(STORAGE_KEY, &text);
            *saved.borrow_mut() = text;
        }
    });
    let (t5, ui2) = (t.clone(), ui.clone());
    panel.on_removed(move || {
        t5.stop();
        if let Some(id) = t5.st.borrow_mut().timer.take() {
            ui2.cancel_timer(id);
        }
    })
}

/// The arc gauge (the web's 240 × 140 SVG): cents −50..+50 on a coloured arc, the needle, a
/// level glow at its hub and a ring when in tune.
fn gauge(
    ui: &Ui,
    reading: Signal<TunerReading>,
    display: Signal<f64>,
    in_tune: impl Fn() -> bool + 'static,
) -> El {
    let el = w::canvas(ui, move |p| {
        // viewBox 0 0 240 140, shown down to y = 124 (the note overlaps the rest on the web).
        let k = (p.size.width / 240.0).min(p.size.height / 124.0);
        let ox = (p.size.width - 240.0 * k) / 2.0;
        let at = |x: f32, y: f32| Point::new(ox + x * k, y * k);
        let (conf, level) = reading.with(|r| (r.confidence as f32, r.level.unwrap_or(0.0) as f32));
        let tune = in_tune();
        let arc = || {
            let mut path = Path::new();
            for i in 0..=64 {
                let a = std::f32::consts::PI * (1.0 - i as f32 / 64.0);
                let pt = at(120.0 + 92.0 * a.cos(), 118.0 - 92.0 * a.sin());
                if i == 0 {
                    path.move_to(pt);
                } else {
                    path.line_to(pt);
                }
            }
            path
        };
        let round = |width: f32| Stroke { width: width * k, cap: StrokeCap::Round, join: StrokeJoin::Round, dashes: Vec::new() };
        p.list.push(Item::StrokePath { path: arc(), stroke: round(14.0), brush: Brush::Solid(Color::rgb8(26, 58, 44).with_alpha(0.95)) });
        let alpha = 0.55 + conf * 0.35;
        let stop = |offset: f32, c: Color| Stop { offset, color: c.with_alpha(alpha) };
        p.list.push(Item::StrokePath {
            path: arc(),
            stroke: round(10.0),
            brush: Brush::Linear {
                start: at(28.0, 0.0),
                end: at(212.0, 0.0),
                stops: vec![stop(0.0, ROSE), stop(0.35, MINT), stop(0.5, LIME), stop(0.65, MINT), stop(1.0, ROSE)],
            },
        });
        let turn = |deg: f32, x: f32, y: f32| {
            let (s, c) = deg.to_radians().sin_cos();
            let (dx, dy) = (x - 120.0, y - 118.0);
            at(120.0 + dx * c - dy * s, 118.0 + dx * s + dy * c)
        };
        for cents in [-40.0f32, -20.0, -10.0, 0.0, 10.0, 20.0, 40.0] {
            let deg = cents / 50.0 * 48.0;
            let centre = cents == 0.0;
            let (y1, y2) = if centre { (28.0, 42.0) } else { (32.0, 38.0) };
            let mut tick = Path::new();
            tick.move_to(turn(deg, 120.0, y1)).line_to(turn(deg, 120.0, y2));
            let color = if centre { LIME } else { Color::rgb8(184, 212, 196).with_alpha(0.45) };
            let mut s = Stroke::new(if centre { 2.5 * k } else { 1.5 * k });
            s.cap = StrokeCap::Butt;
            p.list.push(Item::StrokePath { path: tick, stroke: s, brush: Brush::Solid(color) });
        }
        let glow = if tune { LIME.with_alpha(0.12) } else { MINT.with_alpha(0.08) };
        p.list.push(Item::FillPath { path: Path::circle(at(120.0, 118.0), (18.0 + level * 22.0) * k), brush: Brush::Solid(glow), even_odd: false });
        let angle = cents_to_angle(display.get()) as f32;
        let needle_color = if tune { LIME } else { MINT };
        let mut needle = Path::new();
        needle.move_to(at(120.0, 118.0)).line_to(turn(angle, 120.0, 36.0));
        p.list.push(Item::StrokePath { path: needle, stroke: round(3.5), brush: Brush::Solid(needle_color) });
        p.list.push(Item::FillPath { path: Path::circle(at(120.0, 118.0), 8.0 * k), brush: Brush::Solid(needle_color), even_odd: false });
        p.list.push(Item::FillPath {
            path: Path::circle(at(120.0, 118.0), 3.5 * k),
            brush: Brush::Solid(Color::rgb8(3, 7, 5)),
            even_odd: false,
        });
        if tune {
            p.list.push(Item::StrokePath {
                path: Path::circle(at(120.0, 70.0), 26.0 * k),
                stroke: Stroke::new(2.0 * k),
                brush: Brush::Solid(LIME.with_alpha(0.7)),
            });
        }
    })
    .fill_width()
    .layout(|l| l.max_width = Length::Px(384.0));
    // `w-full max-w-sm`: 384 px at most, the height following the width.
    let (target, wui) = (el.clone(), ui.clone());
    el.bind(move || {
        let width = (wui.window_size().width - 96.0).clamp(200.0, 384.0);
        let _ = target.clone().height(width * 124.0 / 240.0);
    })
}

/// The strobe (`StrobeDisplay`): bands drifting with the phase error, frozen when in tune.
fn strobe_canvas(
    ui: &Ui,
    label: String,
    reading: Signal<TunerReading>,
    display: Signal<f64>,
    active: impl Fn() -> bool + 'static,
    in_tune: impl Fn() -> bool + 'static,
) -> El {
    let motion: Rc<Cell<(Option<Duration>, f32)>> = Rc::new(Cell::new((None, 0.0)));
    w::canvas(ui, move |p| {
        let (w, h) = (p.size.width, p.size.height);
        let (last, mut offset) = motion.get();
        let dt = last.map_or(0.0, |l| p.time.saturating_sub(l).as_secs_f32().min(0.05));
        let on = active();
        let tune = in_tune();
        let err = if on { reading.with(|r| r.phase) as f32 + display.get() as f32 / 200.0 } else { 0.0 };
        let speed = if tune { 0.0 } else { err * 420.0 };
        let band = 10.0f32;
        // Wrapped on two bands, so the pattern never jumps.
        offset = (offset + speed * dt).rem_euclid(band * 2.0);
        motion.set((Some(p.time), offset));
        let radii = CornerRadii::all(12.0);
        p.list.push(Item::FillRect {
            rect: Rect::new(0.0, 0.0, w, h),
            radii,
            brush: Brush::Linear {
                start: Point::new(0.0, 0.0),
                end: Point::new(0.0, h),
                stops: vec![
                    Stop { offset: 0.0, color: Color::rgb8(3, 12, 8).with_alpha(0.95) },
                    Stop { offset: 1.0, color: Color::rgb8(6, 22, 14).with_alpha(0.98) },
                ],
            },
        });
        p.list.push_clip(Rect::new(0.0, 0.0, w, h), radii);
        let (edge, middle) = if tune { (LIME.with_alpha(0.05), LIME.with_alpha(0.55)) } else { (MINT.with_alpha(0.04), MINT.with_alpha(0.42)) };
        let mut x = -band * 2.0;
        let mut n = 0;
        while x < w + band * 2.0 {
            if n % 2 == 0 {
                let px = x + offset;
                p.list.push(Item::FillRect {
                    rect: Rect::new(px, 0.0, px + band * 0.72, h),
                    radii: CornerRadii::ZERO,
                    brush: Brush::Linear {
                        start: Point::new(px, 0.0),
                        end: Point::new(px + band, 0.0),
                        stops: vec![
                            Stop { offset: 0.0, color: edge },
                            Stop { offset: 0.5, color: middle },
                            Stop { offset: 1.0, color: edge },
                        ],
                    },
                });
            }
            x += band;
            n += 1;
        }
        let centre = if tune { LIME.with_alpha(0.85) } else { Color::rgb8(184, 212, 196).with_alpha(0.35) };
        p.list.push(Item::FillRect {
            rect: Rect::new(w / 2.0 - 1.0, 0.0, w / 2.0 + 1.0, h),
            radii: CornerRadii::ZERO,
            brush: Brush::Solid(centre),
        });
        p.list.pop_clip();
        p.list.border(Rect::new(0.0, 0.0, w, h), radii, 1.0, MINT.with_alpha(0.2));
        if on && !tune && speed != 0.0 && !p.reduced_motion {
            p.request_next_frame();
        }
    })
    .height(56.0)
    .fill_width()
    .semantics(Semantics::new(Role::Image).label(label))
}
