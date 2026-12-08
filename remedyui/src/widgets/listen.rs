//! "Play it for me": the lesson listens through the microphone and says which note or
//! string went wrong (`guitar_core::listen`). Optional, and nothing is recorded: each
//! analysis window is read for its pitch and dropped.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use guitar_core::app_store::NoteSpelling;
use guitar_core::data::{Lesson, library_item};
use guitar_core::listen::{self, Event, Exercise, Fix, Kind, Listener, Slip, Target, WINDOW};
use guitar_core::tuner::mic_unavailable;
use remedy_ui::El;
use remedy_ui::a11y::{Live, Role, Semantics};
use remedy_ui::core::Insets;
use remedy_ui::host::Permission;
use remedy_ui::layout::Align;
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::style::{ColorRole, Style};
use remedy_ui::widgets as w;

use crate::audio::Mic;
use crate::cx::Cx;
use crate::pages::practice::tuner::{STORAGE_KEY, TunerPrefs, mic_failure_text};
use crate::present;
use crate::view::{choice, coach_card, eyebrow, muted, region, small, type_role, visible_when};
use crate::widgets::spell_pitch_class;

const FRAME: Duration = Duration::from_millis(30);

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Starting,
    Live,
    Done,
}

/// How a note stands on the page: waiting, clear, needed another try, skipped.
const WAITING: u8 = 0;
const CLEAR: u8 = 1;
const TROUBLE: u8 = 2;
const SKIPPED: u8 = 3;

#[derive(Default)]
struct Session {
    generation: u64,
    mic: Option<Mic>,
    listener: Option<Listener>,
    timer: Option<u64>,
    /// The app's own note is sounding until then (ms): the ear does not count it.
    deaf_until: f64,
    gate: f64,
    /// The tuner's concert A: what the guitar was tuned to.
    a4: f64,
}

#[derive(Clone)]
struct Ear {
    cx: Cx,
    exercises: Rc<Vec<Exercise>>,
    pick: Signal<usize>,
    phase: Signal<Phase>,
    marks: Signal<(Vec<u8>, Option<usize>)>,
    said: Signal<String>,
    error: Signal<Option<String>>,
    st: Rc<RefCell<Session>>,
}

/// A guitarist's string number: 6 is the thickest.
fn string_number(string: usize) -> String {
    (6 - string.min(5)).to_string()
}

impl Ear {
    fn exercise(&self) -> Exercise {
        let i = self.pick.get_untracked().unwrap_or(0);
        self.exercises[i.min(self.exercises.len() - 1)].clone()
    }

    fn note(&self, midi: i32) -> String {
        let spelling = self.cx.s.app.with_untracked(|a| a.note_spelling).unwrap_or(NoteSpelling::Letters);
        spell_pitch_class(midi, spelling).to_owned()
    }

    fn place(&self, t: Target) -> String {
        let tr = self.cx.tr;
        if t.fret == 0 {
            tr.fx("Open string {n}", &[("n", string_number(t.string))])
        } else {
            tr.fx("String {n}, fret {fret}", &[("n", string_number(t.string)), ("fret", t.fret.to_string())])
        }
    }

    fn prompt(&self, t: Target) -> String {
        let tr = self.cx.tr;
        let vars = [("n", string_number(t.string)), ("fret", t.fret.to_string()), ("note", self.note(t.midi))];
        if t.fret == 0 {
            tr.fx("Play the open {note} string (string {n}).", &vars)
        } else {
            tr.fx("Play string {n} at fret {fret}. That note is {note}.", &vars)
        }
    }

    fn start(&self) {
        let generation = {
            let mut st = self.st.borrow_mut();
            st.generation += 1;
            st.generation
        };
        self.phase.set(Phase::Starting);
        self.error.set(None);
        self.said.set(String::new());
        self.marks.set((vec![WAITING; self.exercise().targets.len()], None));
        self.cx.hold("microphone", true);
        let me = self.clone();
        self.cx.app.request_permission(Permission::Microphone, move |granted| me.permitted(generation, granted));
    }

    fn permitted(&self, generation: u64, granted: bool) {
        if self.st.borrow().generation != generation {
            return;
        }
        let tr = self.cx.tr;
        if !granted {
            return self.fail(mic_failure_text(tr, "not allowed: "));
        }
        let Some(host) = self.cx.audio.host() else { return self.fail(tr.msg(&mic_unavailable())) };
        let exercise = self.exercise();
        let mic = Mic::open(&host);
        mic.set_fft_size(WINDOW);
        {
            let mut st = self.st.borrow_mut();
            let prefs = TunerPrefs::from_saved(&self.cx.files.read(STORAGE_KEY).unwrap_or_default());
            (st.gate, st.a4) = (prefs.rms_gate, prefs.a4);
            st.mic = Some(mic);
            st.listener = Some(Listener::new(&exercise));
        }
        self.said.set(self.prompt(exercise.targets[0]));
        self.sync();
        self.run();
    }

    /// Closes the microphone and leaves the page in `phase`.
    fn close(&self, phase: Phase) {
        {
            let mut st = self.st.borrow_mut();
            st.generation += 1;
            st.mic = None;
            if let Some(id) = st.timer.take() {
                self.cx.ui.cancel_timer(id);
            }
        }
        // Also called as the page goes, when its signals are already gone.
        if self.phase.get_untracked().is_ok_and(|p| p != phase) {
            self.phase.set(phase);
        }
        self.cx.hold("microphone", false);
    }

    fn fail(&self, text: String) {
        self.stop();
        self.error.set(Some(text));
    }

    fn stop(&self) {
        self.close(Phase::Idle);
        self.st.borrow_mut().listener = None;
        self.said.set(String::new());
        self.marks.set((Vec::new(), None));
    }

    fn sync(&self) {
        let st = self.st.borrow();
        let Some(l) = st.listener.as_ref() else { return };
        let marks = l
            .outcomes()
            .iter()
            .map(|o| match o {
                o if o.skipped => SKIPPED,
                o if o.clean() => CLEAR,
                o if o.landed || !o.troubles.is_empty() => TROUBLE,
                _ => WAITING,
            })
            .collect();
        let next = (marks, l.at());
        drop(st);
        if self.marks.with_untracked(|m| *m != next).unwrap_or(true) {
            self.marks.set(next);
        }
    }

    fn run(&self) {
        let me = self.clone();
        let id = self.cx.ui.after(FRAME, move || me.tick());
        self.st.borrow_mut().timer = Some(id);
    }

    fn tick(&self) {
        self.st.borrow_mut().timer = None;
        let now = self.cx.now_ms();
        let (mut failed, mut listening, mut events) = (None, false, Vec::new());
        {
            let mut guard = self.st.borrow_mut();
            let st = &mut *guard;
            let (Some(mic), Some(l)) = (st.mic.as_ref(), st.listener.as_mut()) else { return };
            // Any sound of the app's own (a tab playing, the metronome, Hear it) is not the
            // player: the ear waits until it has died away.
            if self.cx.audio.voices() > 0 || self.cx.audio.metronome_running() {
                st.deaf_until = now + 400.0;
            }
            if let Some(why) = mic.failure() {
                failed = Some(why);
            } else {
                listening = mic.is_listening();
                for window in mic.windows() {
                    if now < st.deaf_until {
                        continue;
                    }
                    let Some(at) = l.at() else { break };
                    if let Some(event) = l.feed(listen::hear(&window, mic.sample_rate(), st.a4, st.gate)) {
                        events.push((at, event));
                    }
                }
            }
        }
        if let Some(why) = failed {
            return self.fail(mic_failure_text(self.cx.tr, &why));
        }
        if listening && self.phase.get_untracked().ok() == Some(Phase::Starting) {
            self.phase.set(Phase::Live);
            self.cx.record_practice();
        }
        if let Some(&(at, event)) = events.last() {
            self.say(at, event);
        }
        self.sync();
        if self.st.borrow().listener.as_ref().is_some_and(Listener::done) {
            return self.finish();
        }
        self.run();
    }

    /// What the last window changed, then what to play next.
    fn say(&self, at: usize, event: Event) {
        let tr = self.cx.tr;
        let exercise = self.exercise();
        let Some(&target) = exercise.targets.get(at) else { return };
        let then = |first: String| match exercise.targets.get(at + 1) {
            Some(&next) => tr.fx("{first} {next}", &[("first", first), ("next", self.prompt(next))]),
            None => first,
        };
        let text = match event {
            Event::Landed => then(tr.tx("That rang clear.")),
            Event::Short => then(tr.tx("That note stopped too soon. Let it ring.")),
            Event::Muted if target.fret == 0 => {
                tr.tx("I heard the string, but no note. A finger may be touching it.")
            }
            Event::Muted => tr.tx("I heard the string, but no note. Press down just behind the fret wire."),
            Event::Unsure => tr.tx("I can't pick out this note. Rest your hand on the strings, then play it alone."),
            Event::Wrong(heard) => {
                let note = ("note", self.note(heard));
                match listen::slip(target, heard) {
                    Slip::Frets(-1) => tr.fx("I heard {note}. Move one fret toward the body.", &[note]),
                    Slip::Frets(1) => tr.fx("I heard {note}. Move one fret toward the headstock.", &[note]),
                    Slip::Frets(d) if d < 0 => tr.fx("I heard {note}. Move two frets toward the body.", &[note]),
                    Slip::Frets(_) => tr.fx("I heard {note}. Move two frets toward the headstock.", &[note]),
                    Slip::String(s) => {
                        tr.fx("I heard {note}. You picked string {n}, next to the one you want.", &[note, ("n", string_number(s))])
                    }
                    Slip::Other => tr.fx(
                        "I heard {note}. You want {want}: {place}.",
                        &[note, ("want", self.note(target.midi)), ("place", self.place(target))],
                    ),
                }
            }
        };
        self.said.set(text);
    }

    fn skip(&self) {
        let next = {
            let mut st = self.st.borrow_mut();
            let Some(l) = st.listener.as_mut() else { return };
            l.skip();
            l.at()
        };
        if let Some(i) = next {
            self.said.set(self.prompt(self.exercise().targets[i]));
        }
        self.sync();
    }

    /// The run is over: how many rang clear, and the one thing to work on.
    fn finish(&self) {
        let tr = self.cx.tr;
        let exercise = self.exercise();
        let outcomes = self.st.borrow().listener.as_ref().map(|l| l.outcomes().to_vec()).unwrap_or_default();
        let clean = outcomes.iter().filter(|o| o.clean()).count();
        let place = |i: usize| ("place", exercise.targets.get(i).map(|t| self.place(*t)).unwrap_or_default());
        let open = |i: usize| exercise.targets.get(i).is_some_and(|t| t.fret == 0);
        let advice = match listen::fix(&exercise.targets, &outcomes) {
            Fix::Nothing => {
                tr.tx("Every note rang clear on the first try. If you can do that again without looking, you are ready to move on.")
            }
            Fix::Muted(i) if open(i) => tr.fx(
                "{place} gave no note at first. A finger on the next string is touching it. Curl that finger more.",
                &[place(i)],
            ),
            Fix::Muted(i) => {
                tr.fx("{place} gave no note at first. Press with the fingertip, just behind the fret wire.", &[place(i)])
            }
            Fix::Wrong(i, _) => {
                tr.fx("{place}: the first try was a different note. Check the string and the fret before you pick.", &[place(i)])
            }
            Fix::Short(i) if open(i) => tr.fx(
                "{place} stopped ringing early. Something touched the string: check the fingers near it.",
                &[place(i)],
            ),
            Fix::Short(i) => tr.fx(
                "{place} stopped ringing early. Keep pressing after you pick, and keep the other fingers off that string.",
                &[place(i)],
            ),
            Fix::Sharp(i) => tr.fx(
                "{place} sounded too high. You may be pressing too hard, or pushing the string sideways.",
                &[place(i)],
            ),
            Fix::Tuning(i) => tr.fx("{place} is out of tune. Tune that string, then try again.", &[place(i)]),
            Fix::Skipped(i) => tr.fx("{place} was skipped. Try that one on its own next.", &[place(i)]),
        };
        let text = if clean == outcomes.len() && !outcomes.is_empty() {
            advice
        } else {
            let count = tr.fx(
                "Clear on the first try: {clean} of {total}.",
                &[("clean", clean.to_string()), ("total", outcomes.len().to_string())],
            );
            tr.fx("{first} {next}", &[("first", count), ("next", advice)])
        };
        self.close(Phase::Done);
        self.said.set(text);
    }

    /// Plays the note waited for, or the whole exercise when not listening.
    fn hear_it(&self) {
        let exercise = self.exercise();
        let at = self.st.borrow().listener.as_ref().and_then(Listener::at);
        let live = self.phase.get_untracked().ok() == Some(Phase::Live);
        let notes: Vec<i32> = match at {
            Some(i) if live => vec![exercise.targets[i].midi],
            _ => exercise.targets.iter().map(|t| t.midi).collect(),
        };
        let a4 = TunerPrefs::from_saved(&self.cx.files.read(STORAGE_KEY).unwrap_or_default()).a4;
        let start = self.cx.audio.now() + 0.05;
        for (i, midi) in notes.iter().enumerate() {
            if let Err(e) = self.cx.audio.play_note(*midi, 0.5, Some(start + i as f64 * 0.55), Some(a4)) {
                return self.error.set(Some(self.cx.tr.tx(&e)));
            }
        }
        self.st.borrow_mut().deaf_until = self.cx.now_ms() + notes.len() as f64 * 550.0 + 900.0;
    }
}

/// The exercise's name in the picker.
fn exercise_title(cx: &Cx, source: Option<&Lesson>, e: &Exercise) -> String {
    let tr = cx.tr;
    match &e.kind {
        Kind::Strings => tr.tx("The six open strings"),
        Kind::Chord(title) => {
            let spec = source
                .and_then(|l| l.diagrams.iter().find(|d| d.spec.title == *title))
                .map(|d| present::diagram(tr, &d.spec));
            tr.fx("{chord}, one string at a time", &[("chord", spec.map_or(title.clone(), |s| s.title))])
        }
        Kind::Notes(id) => {
            let title = library_item(id).map(|item| present::library_title(tr, item)).unwrap_or_default();
            tr.fx("{title}: the first notes", &[("title", title)])
        }
    }
}

/// The card for a lesson, or nothing when it has no set notes to listen for.
pub fn check(cx: &Cx, source: &'static Lesson) -> Option<El> {
    card(cx, Some(source), listen::exercises(source))
}

/// The card for a built-in tab's opening notes.
pub fn for_tab(cx: &Cx, id: &str) -> Option<El> {
    card(cx, None, listen::tab_exercise(id).into_iter().collect())
}

fn card(cx: &Cx, source: Option<&Lesson>, exercises: Vec<Exercise>) -> Option<El> {
    if exercises.is_empty() {
        return None;
    }
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let titles: Vec<String> = exercises.iter().map(|e| exercise_title(cx, source, e)).collect();
    let ear = Ear {
        cx: cx.clone(),
        exercises: Rc::new(exercises),
        pick: Signal::new(0),
        phase: Signal::new(Phase::Idle),
        marks: Signal::new((Vec::new(), None)),
        said: Signal::new(String::new()),
        error: Signal::new(None),
        st: Rc::default(),
    };
    let (pick, phase, marks, said, error) = (ear.pick, ear.phase, ear.marks, ear.said, ear.error);

    let head = w::column(ui)
        .gap(u)
        .child(eyebrow(ui, tr.tx("Optional · uses the microphone")))
        .child(type_role(w::heading(ui, 3, tr.tx("Let me hear you play.")), false, 20.0, 600.0));
    let intro = w::text(
        ui,
        tr.tx("Tune first, then play one note at a time and let each one ring. I will tell you which rang clear and which ones need more work."),
    );

    let e = ear.clone();
    let picker = (titles.len() > 1).then(|| {
        choice(ui, tr.tx("What to play"), titles.clone(), move || pick.get(), move |i| {
            if pick.get_untracked().ok() != Some(i) {
                e.stop();
                pick.set(i);
            }
        })
    });
    let only = (titles.len() == 1).then(|| w::text(ui, titles[0].clone()).style(Style::new().weight(600.0)));

    // The notes, in playing order: string number over fret, then how it went.
    let e = ear.clone();
    let notes = region(ui, move || (pick.get(), marks.get()), move |(at_pick, (marks, at))| {
        let (ui, tr) = (&e.cx.ui, e.cx.tr);
        let Some(exercise) = e.exercises.get(*at_pick) else { return w::column(ui) };
        let mut cells: Vec<(usize, El, String)> = Vec::new();
        for (i, t) in exercise.targets.iter().enumerate() {
            let now = *at == Some(i);
            let (glyph, state) = match (now, marks.get(i).copied().unwrap_or(WAITING)) {
                (true, _) => ("●", tr.tx("play this one now")),
                (_, CLEAR) => ("✓", tr.tx("rang clear")),
                (_, TROUBLE) => ("!", tr.tx("needed another try")),
                (_, SKIPPED) => ("–", tr.tx("skipped")),
                _ => ("·", tr.tx("waiting")),
            };
            let fret = if t.fret == 0 { "○".to_owned() } else { t.fret.to_string() };
            let cell = w::column(ui)
                .align(Align::Center)
                .gap(u * 0.5)
                .padding(Insets::symmetric(u * 2.0, u * 3.0))
                .style(
                    Style::new()
                        .border(if now { ColorRole::Accent } else { ColorRole::Line })
                        .border_width(if now { 2.0 } else { 1.0 })
                        .radius(10.0),
                )
                .child(w::text(ui, string_number(t.string)).style(Style::new().weight(600.0)))
                .child(small(ui, fret))
                .child(w::text(ui, glyph).style(Style::new().foreground(ColorRole::Accent).weight(700.0)));
            cells.push((t.string, cell, format!("{}: {state}", e.place(*t))));
        }
        for &s in &exercise.muted {
            let cell = w::column(ui)
                .align(Align::Center)
                .gap(u * 0.5)
                .padding(Insets::symmetric(u * 2.0, u * 3.0))
                .style(Style::new().border(ColorRole::Line).border_width(1.0).radius(10.0))
                .child(w::text(ui, string_number(s)).style(Style::new().weight(600.0).foreground(ColorRole::Muted)))
                .child(small(ui, "×"))
                .child(w::text(ui, " "));
            cells.push((s, cell, tr.fx("String {n}: leave it silent", &[("n", string_number(s))])));
        }
        // A shape reads across the strings; a melody keeps the order it is played in.
        if exercise.ring() {
            cells.sort_by_key(|c| c.0);
        }
        let label = cells.iter().map(|c| c.2.clone()).collect::<Vec<_>>().join(". ");
        cells
            .into_iter()
            .fold(w::wrap(ui).gap(u * 2.0), |row, c| row.child(c.1))
            .semantics(Semantics::new(Role::Group).label(label))
    });
    let legend = small(ui, tr.tx("Top: the string, where 6 is the thickest. Under it: the fret, ○ for open, × for a string you leave silent."));

    // The words keep their own names for a screen reader: the status is the box around them.
    let status = visible_when(
        w::column(ui)
            .fill_width()
            .child(
                w::text(ui, move || said.get())
                    .style(Style::new().text_size(remedy_ui::style::Dp::Px(ui.theme().type_scale.body + 2.0))),
            )
            .semantics(move || Semantics::new(Role::Status).label(said.get()).live(Live::Polite)),
        move || !said.with(String::is_empty),
    );
    let error_line = visible_when(
        w::column(ui)
            .fill_width()
            .child(w::text(ui, move || error.get().unwrap_or_default()).style(Style::new().foreground(ColorRole::Danger)))
            .semantics(move || Semantics::new(Role::Alert).label(error.get().unwrap_or_default())),
        move || error.with(Option::is_some),
    );

    let on = move || matches!(phase.get(), Phase::Starting | Phase::Live);
    let e = ear.clone();
    let main = w::button(
        ui,
        move || match phase.get() {
            Phase::Starting | Phase::Live => tr.tx("Stop listening"),
            Phase::Done => tr.tx("Listen again"),
            Phase::Idle => tr.tx("Start listening"),
        },
        move || if untrack(on) { e.stop() } else { e.start() },
    )
    .variant("primary");
    let e = ear.clone();
    let skip = visible_when(
        w::button(ui, tr.tx("Skip this note"), move || e.skip()).variant("quiet"),
        move || phase.get() == Phase::Live,
    );
    let e = ear.clone();
    let hear = w::button(
        ui,
        move || if phase.get() == Phase::Live { tr.tx("Hear this note") } else { tr.tx("Hear it first") },
        move || e.hear_it(),
    )
    .variant("quiet");
    let c = cx.clone();
    let tune = w::button(ui, tr.tx("Open the tuner"), move || c.go_tool("tuner")).variant("quiet");

    let mut card = coach_card(ui)
        .gap(u * 4.0)
        .semantics(Semantics::new(Role::Region).label(tr.tx("Let me hear you play.")))
        .child(head)
        .child(intro);
    if let Some(p) = picker {
        card = card.child(p);
    }
    if let Some(o) = only {
        card = card.child(o);
    }
    let card = card
        .child(notes)
        .child(legend)
        .child(status)
        .child(error_line)
        .child(w::wrap(ui).gap(u * 2.0).align(Align::Center).child(main).child(skip).child(hear).child(tune))
        .child(muted(
            ui,
            tr.tx("The microphone is on only while this listens. Nothing is recorded and nothing leaves this device. In a noisy room, press Quiet room in the tuner first."),
        ));

    // The app went out of sight, or the page left: stop listening.
    let (e, seen, left) = (ear.clone(), std::cell::Cell::new(false), cx.left);
    let card = card.bind(move || {
        left.get();
        if seen.replace(true) && untrack(|| matches!(e.phase.get(), Phase::Starting | Phase::Live)) {
            untrack(|| e.stop());
        }
    });
    let e = ear;
    Some(card.on_removed(move || e.close(Phase::Idle)))
}
