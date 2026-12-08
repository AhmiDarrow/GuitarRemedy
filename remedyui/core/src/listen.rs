//! Listening to the player ("Play it for me"): what a lesson can ask to hear, and what was
//! heard. One note at a time through the tuner's pitch detectors: a chord is checked the way
//! a teacher checks it, string by string, so a muted or buzzing string has nowhere to hide.

use crate::data::{Lesson, library_item};
use crate::theory::STANDARD_TUNING;
use crate::tuner::{
    DetectOpts, TUNER_ANALYSIS_SR, detect_pitch_mpm, detect_pitch_yin, downsample_frame, fuse_pitch_detectors,
    should_analyze_frame,
};

/// The analysis window: 85 ms at 48 kHz, seven periods of the low E string.
pub const WINDOW: usize = 4096;
/// Windows on the note before it counts as played.
const NEED: u32 = 2;
/// Windows a chord's string has to keep ringing (about 0.4 s) to count as clear.
// shortcut: one figure for every microphone and room, upgrade to a per-device measure if
// quiet phone microphones call clear strings short.
const RING: u32 = 5;
/// Windows of another note before it is called wrong.
const WRONG: u32 = 3;
/// Loud windows in a row with nothing to say (about a second) before the ear admits it.
const STALL: u32 = 12;
/// The most notes taken from the start of a tab.
const PHRASE: usize = 8;

/// One note to play: a string (0 = low E) and a fret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub string: usize,
    pub fret: i32,
    pub midi: i32,
}

impl Target {
    fn new(string: usize, fret: i32) -> Target {
        Target { string, fret, midi: STANDARD_TUNING[string.min(5)] + fret }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// The six open strings, low to high.
    Strings,
    /// A chord shape, one string at a time. The diagram's own title.
    Chord(String),
    /// The opening notes of a library tab, by the item's id.
    Notes(String),
}

/// Something a lesson can ask to hear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exercise {
    pub kind: Kind,
    pub targets: Vec<Target>,
    /// Strings the shape leaves silent (0 = low E).
    pub muted: Vec<usize>,
}

impl Exercise {
    /// Each note has to keep ringing: chords and open strings, not melodies.
    pub fn ring(&self) -> bool {
        !matches!(self.kind, Kind::Notes(_))
    }
}

/// What a lesson gives the ear to check: its chord shapes and open strings from the
/// diagrams, then the opening of its tabs. Empty when the lesson has nothing with set notes.
pub fn exercises(lesson: &Lesson) -> Vec<Exercise> {
    let mut out: Vec<Exercise> = Vec::new();
    for d in &lesson.diagrams {
        let kind = match d.spec.kind.as_str() {
            "open_strings" => Kind::Strings,
            "chord_shape" | "power_chord" => Kind::Chord(d.spec.title.clone()),
            _ => continue,
        };
        let mut targets: Vec<Target> = d
            .dots
            .iter()
            .filter(|dot| !dot.muted && dot.string < 6 && (0..=24).contains(&dot.fret))
            .map(|dot| Target::new(dot.string as usize, dot.fret))
            .collect();
        targets.sort_by_key(|t| t.string);
        targets.dedup_by_key(|t| t.string);
        let muted = d.dots.iter().filter(|dot| dot.muted).map(|dot| dot.string as usize).collect();
        if targets.len() >= 2 && !out.iter().any(|e| e.kind == kind) {
            out.push(Exercise { kind, targets, muted });
        }
    }
    out.extend(lesson.library_ids.iter().filter_map(|id| tab_exercise(id)));
    out.truncate(4);
    out
}

/// Studies written one note at a time but meant to ring together (arpeggios, rolls, Travis
/// picking): the ear follows one note at a time, and the notes left ringing confuse it.
const LET_RING: [&str; 5] = [
    "rf-d-folk-pattern-study",
    "rf-am-arpeggio-cascade",
    "rf-open-g-roll-study",
    "rf-travis-pick-sketch-in-c",
    "rf-caged-c",
];

/// The opening notes of a built-in tab, when it is single notes in standard tuning.
pub fn tab_exercise(id: &str) -> Option<Exercise> {
    if LET_RING.contains(&id) {
        return None;
    }
    let tab = library_item(id)?.tab.as_ref()?;
    if tab.tuning.as_ref().is_some_and(|t| t[..] != STANDARD_TUNING) {
        return None;
    }
    // Notes struck together anywhere are strums: the ear follows one note at a time.
    let strum = tab.measures.iter().any(|m| {
        m.notes.iter().enumerate().any(|(i, n)| n.start.is_some() && m.notes[..i].iter().any(|b| b.start == n.start))
    });
    if strum {
        return None;
    }
    let mut targets = Vec::new();
    'tab: for measure in &tab.measures {
        for n in &measure.notes {
            if n.string > 5 || !(0..=24).contains(&n.fret) || targets.len() >= PHRASE {
                break 'tab;
            }
            targets.push(Target::new(5 - n.string as usize, n.fret));
        }
    }
    (targets.len() >= 3).then(|| Exercise { kind: Kind::Notes(id.to_owned()), targets, muted: Vec::new() })
}

/// One analysis window as the ear hears it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    /// The pitch as a fractional MIDI note, when one was clear.
    pub midi: Option<f64>,
    /// Loud enough to be a pluck, whether or not a pitch was clear.
    pub loud: bool,
    pub level: f64,
}

/// Analyses one window from the microphone.
pub fn hear(window: &[f32], sample_rate: f64, a4: f64, rms_gate: f64) -> Heard {
    let gate = should_analyze_frame(window, rms_gate);
    // Loud enough to be a played note: twice what lets a window be analysed at all.
    let loud = gate.level >= rms_gate * 8.0;
    if !gate.ok {
        return Heard { midi: None, loud, level: gate.level };
    }
    let (ds, sr) = downsample_frame(window, sample_rate, TUNER_ANALYSIS_SR);
    let opts = DetectOpts { rms_gate, ..DetectOpts::default() };
    let p = fuse_pitch_detectors(
        detect_pitch_yin(&ds, sr, DetectOpts { threshold: 0.11, ..opts }),
        detect_pitch_mpm(&ds, sr, opts),
    );
    let midi = (p.hz > 0.0 && p.confidence >= 0.5).then(|| 69.0 + 12.0 * (p.hz / a4).log2());
    Heard { midi, loud, level: gate.level }
}

/// What went wrong on the way to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// Another note was held instead (its MIDI number).
    Wrong(i32),
    /// A pluck with no note in it.
    Muted,
}

/// How one target went.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub troubles: Vec<Trouble>,
    pub landed: bool,
    /// It sounded, but stopped ringing early.
    pub short: bool,
    /// Median distance from the note, in cents.
    pub cents: f64,
    pub skipped: bool,
}

impl Outcome {
    /// Played clear on the first try.
    pub fn clean(&self) -> bool {
        self.landed && !self.short && self.troubles.is_empty()
    }
}

/// What a window changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Landed,
    Short,
    Wrong(i32),
    Muted,
    /// Sound for a while, but nothing the ear can follow toward this note.
    Unsure,
}

/// Follows the player through an exercise's notes.
#[derive(Debug, Clone)]
pub struct Listener {
    targets: Vec<Target>,
    ring: bool,
    at: usize,
    outcomes: Vec<Outcome>,
    hits: u32,
    cents: Vec<f64>,
    /// Windows in a row without the note, once it had sounded.
    gap: u32,
    wrong: (i32, u32),
    /// The trouble already told for this pluck, so it is said once.
    told: Option<Trouble>,
    /// The next note is the one just played: wait for it to be struck again.
    restrike: bool,
    /// The levels of the two windows before, to hear a new pluck as a jump.
    before: [f64; 2],
    /// The level just before the last pluck: what a dead pluck falls back to.
    floor: f64,
    /// The level of the last window that had the note.
    sounded: f64,
    /// A pluck was heard since the last note landed.
    plucked: bool,
    /// Windows since a pluck that has not turned into the note yet.
    pending: Option<u32>,
    quiet: u32,
    /// Loud windows in a row that changed nothing.
    stall: u32,
    /// `Unsure` was said for this note.
    unsure: bool,
}

fn off(midi: f64, want: i32) -> f64 {
    midi - f64::from(want)
}

impl Listener {
    pub fn new(exercise: &Exercise) -> Listener {
        Listener {
            targets: exercise.targets.clone(),
            ring: exercise.ring(),
            at: 0,
            outcomes: vec![Outcome::default(); exercise.targets.len()],
            hits: 0,
            cents: Vec::new(),
            gap: 0,
            wrong: (0, 0),
            told: None,
            restrike: false,
            // Nothing heard yet: the first window is not a pluck, whatever the room sounds like.
            before: [f64::INFINITY; 2],
            floor: 0.0,
            sounded: 0.0,
            plucked: false,
            pending: None,
            quiet: 0,
            stall: 0,
            unsure: false,
        }
    }

    /// The note waited for, or none once all are done.
    pub fn at(&self) -> Option<usize> {
        (self.at < self.targets.len()).then_some(self.at)
    }

    pub fn done(&self) -> bool {
        self.at >= self.targets.len()
    }

    pub fn outcomes(&self) -> &[Outcome] {
        &self.outcomes
    }

    /// Leaves the current note unplayed and moves on.
    pub fn skip(&mut self) {
        if let Some(o) = self.outcomes.get_mut(self.at) {
            o.skipped = true;
            self.advance();
        }
    }

    fn advance(&mut self) {
        self.at += 1;
        (self.hits, self.gap, self.wrong, self.told) = (0, 0, (0, 0), None);
        (self.plucked, self.pending) = (false, None);
        (self.stall, self.unsure) = (0, false);
        self.cents.clear();
        // The same note as one of the last few (an open string rings on under what follows)
        // has to be struck again.
        let next = self.targets.get(self.at).map(|t| t.midi);
        self.restrike = next.is_some() && self.targets[self.at.saturating_sub(3)..self.at].iter().any(|t| Some(t.midi) == next);
    }

    fn land(&mut self, short: bool) -> Option<Event> {
        let o = &mut self.outcomes[self.at];
        o.landed = true;
        o.short = short;
        self.cents.sort_by(f64::total_cmp);
        o.cents = self.cents.get(self.cents.len() / 2).copied().unwrap_or(0.0);
        self.advance();
        Some(if short { Event::Short } else { Event::Landed })
    }

    fn hit(&mut self, cents: f64, level: f64) -> Option<Event> {
        self.sounded = level;
        (self.gap, self.wrong, self.pending, self.stall) = (0, (0, 0), None, 0);
        self.hits += 1;
        self.cents.push(cents);
        if self.hits >= if self.ring { RING } else { NEED } { self.land(false) } else { None }
    }

    /// The note had sounded and this window did not have it: one is a blink, two is the end.
    /// It stopped too soon only if it was cut off: a soft note that faded under what the ear
    /// can follow rang as long as it could.
    fn miss(&mut self, level: f64) -> Option<Event> {
        self.gap += 1;
        if self.gap < 2 {
            return None;
        }
        self.land(self.ring && level < self.sounded * 0.5)
    }

    /// Takes one window and says what it changed, if anything.
    pub fn feed(&mut self, h: Heard) -> Option<Event> {
        let event = self.step(h);
        if event.is_some() || !h.loud || self.done() {
            self.stall = 0;
            return event;
        }
        // Sound that goes on without the note or anything else to say: tell it once per note.
        self.stall += 1;
        if self.stall < STALL || self.unsure {
            return None;
        }
        self.unsure = true;
        Some(Event::Unsure)
    }

    fn step(&mut self, h: Heard) -> Option<Event> {
        let target = *self.targets.get(self.at)?;
        // A new pluck is a jump in level over the two windows before (it may straddle them).
        let was = self.before[0].min(self.before[1]);
        let pluck = (h.loud || h.midi.is_some()) && h.level > was * 1.3;
        self.before = [self.before[1], h.level];
        self.quiet = if h.loud || h.midi.is_some() { 0 } else { self.quiet + 1 };
        if pluck {
            self.floor = was;
            self.plucked = true;
            if self.hits == 0 {
                self.pending = Some(0);
            }
        }
        if self.restrike {
            // The same note twice: the first is still ringing until it is struck again, or
            // has died away.
            if !pluck && self.quiet < 3 {
                return None;
            }
            self.restrike = false;
        }
        if !h.loud {
            self.told = None;
        }
        let Some(midi) = h.midi else {
            if self.hits >= NEED {
                return self.miss(h.level);
            }
            (self.hits, self.wrong) = (0, (0, 0));
            self.cents.clear();
            return self.dead_pluck(h.level, None);
        };
        let d = off(midi, target.midi);
        if d.abs() <= 0.5 {
            return self.hit(d * 100.0, h.level);
        }
        // Earlier notes still ringing: every string of a shape, the last few of a melody.
        let from = if self.ring { 0 } else { self.at.saturating_sub(3) };
        let ringing = self.targets[from..self.at].iter().any(|t| off(midi, t.midi).abs() <= 0.5);
        let octaves = (d / 12.0).round();
        let octave_out = octaves != 0.0 && (d - octaves * 12.0).abs() <= 0.5;
        // After a fresh pluck that is still sounding over what rang before it, a reading an
        // octave out stands for this string: the same note an octave or two below reads as
        // the lower one, and a low string can read as its own first overtone.
        let alive = self.ring && self.plucked && h.level > self.floor * 1.15;
        if alive && octave_out && ((ringing && octaves < 0.0) || octaves == 1.0) {
            return self.hit((d - octaves * 12.0) * 100.0, h.level);
        }
        if self.hits >= NEED {
            // It had sounded: an old string or another note in its place is the note gone.
            return self.miss(h.level);
        }
        if ringing || octave_out {
            // Neither the note nor a wrong one yet: the detector an octave out, or an old string.
            return self.dead_pluck(h.level, (!octave_out).then_some(midi));
        }
        (self.hits, self.cents) = (0, Vec::new());
        let heard = midi.round() as i32;
        self.wrong = if self.wrong.0 == heard { (heard, self.wrong.1 + 1) } else { (heard, 1) };
        if self.wrong.1 == WRONG && self.told != Some(Trouble::Wrong(heard)) {
            (self.told, self.pending) = (Some(Trouble::Wrong(heard)), None);
            self.outcomes[self.at].troubles.push(Trouble::Wrong(heard));
            return Some(Event::Wrong(heard));
        }
        None
    }

    /// A pluck that gave neither the note nor another one within three windows, and has died
    /// back to what sounded before it, was muted. One still sounding that reads as an earlier
    /// string of the shape (`reading`, not an octave of this note) is that string picked again.
    fn dead_pluck(&mut self, level: f64, reading: Option<f64>) -> Option<Event> {
        let waited = self.pending.as_mut()?;
        *waited += 1;
        if *waited < WRONG || !self.ring || self.hits > 0 {
            return None;
        }
        self.pending = None;
        if level > self.floor * 1.15 {
            // Still sounding: a note the ear could not name is not a muted one.
            let heard = reading?.round() as i32;
            if self.told == Some(Trouble::Wrong(heard)) {
                return None;
            }
            self.told = Some(Trouble::Wrong(heard));
            self.outcomes[self.at].troubles.push(Trouble::Wrong(heard));
            return Some(Event::Wrong(heard));
        }
        if self.told == Some(Trouble::Muted) {
            return None;
        }
        self.told = Some(Trouble::Muted);
        self.outcomes[self.at].troubles.push(Trouble::Muted);
        Some(Event::Muted)
    }
}

/// How a wrong note relates to the one asked for, so the hint can say what to move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slip {
    /// So many frets too low (negative) or too high on the right string.
    Frets(i32),
    /// The right fret on the string next to it (0 = low E).
    String(usize),
    Other,
}

pub fn slip(target: Target, heard: i32) -> Slip {
    for s in [target.string.wrapping_sub(1), target.string + 1] {
        if s < 6 && STANDARD_TUNING[s] + target.fret == heard {
            return Slip::String(s);
        }
    }
    match heard - target.midi {
        d @ (-2..=2) if d != 0 && target.fret + d >= 0 => Slip::Frets(d),
        _ => Slip::Other,
    }
}

/// The one thing to work on after a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// Every note clear and in tune.
    Nothing,
    Muted(usize),
    Wrong(usize, i32),
    Short(usize),
    /// A fretted note well above its pitch: pressed too hard or pushed sideways.
    Sharp(usize),
    /// A note well off on a string that should be in tune: the tuning.
    Tuning(usize),
    Skipped(usize),
}

/// Cents off before the tuning is worth a word.
const OFF_CENTS: f64 = 25.0;

/// The first of what matters most: silence, a wrong note, a short ring, then the tuning.
pub fn fix(targets: &[Target], outcomes: &[Outcome]) -> Fix {
    let each = || outcomes.iter().enumerate();
    let found = each()
        .find_map(|(i, o)| o.troubles.iter().find(|t| **t == Trouble::Muted).map(|_| Fix::Muted(i)))
        .or_else(|| {
            each().find_map(|(i, o)| {
                o.troubles.iter().find_map(|t| if let Trouble::Wrong(m) = t { Some(Fix::Wrong(i, *m)) } else { None })
            })
        })
        .or_else(|| each().find(|(_, o)| o.skipped).map(|(i, _)| Fix::Skipped(i)))
        .or_else(|| each().find(|(_, o)| o.short).map(|(i, _)| Fix::Short(i)))
        .or_else(|| {
            each().find(|(_, o)| o.landed && o.cents.abs() > OFF_CENTS).map(|(i, o)| {
                if targets.get(i).is_some_and(|t| t.fret > 0) && o.cents > 0.0 { Fix::Sharp(i) } else { Fix::Tuning(i) }
            })
        });
    found.unwrap_or(Fix::Nothing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::lesson;

    fn ring(midi: f64) -> Heard {
        Heard { midi: Some(midi), loud: true, level: 0.3 }
    }
    const QUIET: Heard = Heard { midi: None, loud: false, level: 0.0 };

    /// A pluck (one louder window) and its ring, `windows` long in all.
    fn play(l: &mut Listener, midi: f64, windows: usize) -> Vec<Event> {
        let first = l.feed(Heard { midi: Some(midi), loud: true, level: 0.6 });
        first.into_iter().chain((1..windows).filter_map(|_| l.feed(ring(midi)))).collect()
    }

    fn hold(l: &mut Listener, h: Heard, windows: usize) -> Vec<Event> {
        (0..windows).filter_map(|_| l.feed(h)).collect()
    }

    #[test]
    fn lessons_give_the_ear_something() {
        let day1 = exercises(lesson(1).unwrap());
        assert_eq!(day1[0].kind, Kind::Strings);
        assert_eq!(day1[0].targets.iter().map(|t| t.midi).collect::<Vec<_>>(), STANDARD_TUNING);
        // The spider: frets 1 to 4 on the low E string.
        assert_eq!(day1[1].targets[..4].iter().map(|t| t.midi).collect::<Vec<_>>(), [41, 42, 43, 44]);
        let c = exercises(lesson(5).unwrap()).into_iter().find(|e| matches!(e.kind, Kind::Chord(_)));
        let c = c.expect("day 5 has the C shape");
        assert_eq!(c.muted, [0]);
        assert_eq!(c.targets.iter().map(|t| t.midi).collect::<Vec<_>>(), [48, 52, 55, 60, 64]);
        let with = crate::data::lessons().iter().filter(|l| !exercises(l).is_empty()).count();
        assert!(with > 220, "{with} lessons can be listened to");
    }

    #[test]
    fn a_chord_string_by_string() {
        let em = exercises(lesson(3).unwrap()).remove(0);
        let mut l = Listener::new(&em);
        assert_eq!(play(&mut l, 40.1, 5), [Event::Landed]);
        // The A string: a dead pluck over the ringing low E, then a fret low, then right
        // with one blink of the detector, but gone too soon.
        let thud = Heard { midi: Some(40.0), loud: true, level: 0.6 };
        assert_eq!(hold(&mut l, thud, 1), []);
        assert_eq!(hold(&mut l, ring(40.0), 4), [Event::Muted]);
        assert_eq!(play(&mut l, 46.0, 4), [Event::Wrong(46)]);
        assert_eq!(play(&mut l, 47.0, 2), []);
        assert_eq!(hold(&mut l, ring(40.0), 1), [], "one window of the old string is a blink");
        assert_eq!(hold(&mut l, ring(47.0), 1), []);
        assert_eq!(hold(&mut l, QUIET, 2), [Event::Short], "cut off, not faded");
        // The D string's E reads as the low E under it: after a pluck that is this string.
        assert_eq!(play(&mut l, 40.0, 5), [Event::Landed]);
        for m in [55.0, 59.0, 64.0] {
            assert_eq!(play(&mut l, m, 5), [Event::Landed]);
        }
        assert!(l.done());
        assert_eq!(l.outcomes().iter().filter(|o| o.clean()).count(), 5);
        assert_eq!(fix(&em.targets, l.outcomes()), Fix::Muted(1));
        assert_eq!(slip(em.targets[1], 46), Slip::Frets(-1));
        assert_eq!(slip(em.targets[1], 52), Slip::String(2));
        // A fretted note 30 cents sharp is the hand; an open one is the tuning.
        let landed = |cents| Outcome { landed: true, cents, ..Outcome::default() };
        assert_eq!(fix(&em.targets, &[landed(0.0), landed(30.0)]), Fix::Sharp(1));
        assert_eq!(fix(&em.targets, &[landed(30.0)]), Fix::Tuning(0));
    }

    #[test]
    fn a_sound_the_ear_cannot_follow() {
        let em = exercises(lesson(3).unwrap()).remove(0);
        let mut l = Listener::new(&em);
        let hum = Heard { midi: None, loud: true, level: 0.3 };
        assert_eq!(hold(&mut l, hum, 11), []);
        assert_eq!(hold(&mut l, hum, 20), [Event::Unsure], "said once per note");
        assert!(l.outcomes()[0].troubles.is_empty());
    }

    #[test]
    fn a_melody_with_a_repeated_note() {
        let targets = vec![Target::new(5, 0), Target::new(5, 0), Target::new(5, 1)];
        let e = Exercise { kind: Kind::Notes("x".into()), targets, muted: vec![] };
        let mut l = Listener::new(&e);
        assert_eq!(play(&mut l, 64.0, 6), [Event::Landed], "one long note is one note");
        assert_eq!(play(&mut l, 64.0, 2), [Event::Landed]);
        assert_eq!(play(&mut l, 65.0, 2), [Event::Landed]);
        assert_eq!(fix(&e.targets, l.outcomes()), Fix::Nothing);
    }
}
