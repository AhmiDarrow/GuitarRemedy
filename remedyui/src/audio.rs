//! The one audio service every page uses (`src/lib/audio.ts` and `src/lib/metronome.ts`):
//! the play-along synth for notes, scales, chords, progressions and tabs, the metronome, the
//! single-owner audio session, the microphone's analysis windows for the tuner, and decoding
//! audio files for song import. Sound goes through the engine's [`MediaHost`], so tests give
//! their own.
//!
//! The synth renders [`guitar_core::synth_plan`]'s voice itself (triangle, Tone's envelope,
//! −6 dB) on an [`AudioFeed`]; the audio clock is the frames written to it. UI callbacks at
//! audio times (`Tone.Draw`) come back on the UI thread through the reactive waker.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};

use guitar_core::Msg;
use guitar_core::breakdown::DecodedAudio;
use guitar_core::metronome::{BeatInfo, ClickKind, MetronomeClock, MetronomeConfig};
use guitar_core::synth_plan::{self, Highlight, Plan};
use guitar_core::tuner::FrameCollector;
use remedy_ui::playback::{
    AudioFeed, AudioFormat, Latency, MediaBytes, MediaHost, MediaSource, Microphone, MicrophoneOptions,
    MicrophoneState, Sample, open_source,
};
use remedy_ui::reactive::Signal;

pub type Host = Arc<dyn MediaHost>;

/// What hears each highlight of a planned phrase (fretboard play-along).
pub type OnNotes = Option<Rc<dyn Fn(&Highlight)>>;

/// Frames per second of the output and the microphone.
pub const RATE: u32 = 48_000;

/// Who holds the audio session (`AudioSessionOwner`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Owner {
    #[default]
    Idle,
    Metronome,
    Tabs,
    Scale,
}

/// A catalog key: the output could not start.
pub const START_FAILED: &str = "Audio context could not start — click the app once, then play again";

enum Kind {
    /// The play-along synth: released after `hold` seconds.
    Synth { hz: f64, hold: f64 },
    /// The metronome's membrane click (Tone `MembraneSynth`): `hz` with a two-octave drop
    /// over 8 ms, a 1 ms attack, an 80 ms decay, released after `hold`.
    Click { hz: f64, hold: f64, gain: f64 },
}

struct Voice {
    start: u64,
    kind: Kind,
    phase: f64,
}

impl Voice {
    /// Seconds it sounds in all.
    fn length(&self) -> f64 {
        match self.kind {
            Kind::Synth { hold, .. } => synth_plan::sounding_sec(hold),
            Kind::Click { hold, .. } => hold + CLICK_RELEASE,
        }
    }
}

const CLICK_ATTACK: f64 = 0.001;
const CLICK_DECAY: f64 = 0.08;
const CLICK_RELEASE: f64 = 0.02;
const CLICK_PITCH_DECAY: f64 = 0.008;

/// Tone's exponential approach: the time constant that gets 99.5 % of the way in `rise`.
fn time_constant(rise: f64) -> f64 {
    (rise + 1.0).ln() / 200f64.ln()
}

fn click_level(t: f64, hold: f64) -> f64 {
    let on = |t: f64| {
        if t < CLICK_ATTACK {
            t / CLICK_ATTACK
        } else {
            (-(t - CLICK_ATTACK) / time_constant(CLICK_DECAY)).exp()
        }
    };
    if t < hold { on(t) } else { on(hold) * (-(t - hold) / time_constant(CLICK_RELEASE)).exp() }
}

fn click_hz(hz: f64, t: f64) -> f64 {
    // octaves: 2 → the sweep starts at twice the note and falls exponentially onto it.
    if t >= CLICK_PITCH_DECAY { hz } else { hz * 2f64.powf(1.0 - t / CLICK_PITCH_DECAY) }
}

struct Mark {
    frame: u64,
    id: u64,
}

struct Metro {
    clock: MetronomeClock,
    /// The next click's frame, with its fraction kept so long runs do not drift.
    next: f64,
    step: f64,
}

/// What the audio thread holds.
#[derive(Default)]
struct Engine {
    /// The next frame the feed will write: the audio clock.
    pos: u64,
    voices: Vec<Voice>,
    marks: Vec<Mark>,
    metro: Option<Metro>,
}

fn frames(seconds: f64) -> u64 {
    (seconds.max(0.0) * f64::from(RATE)).round() as u64
}

impl Engine {
    fn fill(&mut self, out: &mut [f32], at: u64, fired: &mut Vec<u64>, beats: &mut Vec<BeatInfo>) {
        let n = out.len() as u64;
        let end = at + n;
        if let Some(m) = &mut self.metro {
            while m.next < end as f64 {
                let frame = (m.next.round() as u64).max(at);
                let info = m.clock.tick();
                let sound = info.kind.sound();
                self.voices.push(Voice {
                    start: frame,
                    kind: Kind::Click {
                        hz: sound.frequency_hz,
                        hold: sound.duration_sec,
                        gain: 10f64.powf(sound.volume_db / 20.0),
                    },
                    phase: 0.0,
                });
                beats.push(info);
                m.next += m.step;
            }
        }
        let rate = f64::from(RATE);
        let gain = synth_plan::volume_gain();
        for v in &mut self.voices {
            let from = v.start.max(at);
            for frame in from..end {
                let t = (frame - v.start) as f64 / rate;
                let (hz, level) = match v.kind {
                    Kind::Synth { hz, hold } => (hz, gain * synth_plan::envelope_level(t, hold)),
                    Kind::Click { hz, hold, gain } => (click_hz(hz, t), gain * click_level(t, hold)),
                };
                let wave = match v.kind {
                    Kind::Synth { .. } => 1.0 - 4.0 * (v.phase - 0.5).abs(),
                    Kind::Click { .. } => (v.phase * std::f64::consts::TAU).sin(),
                };
                out[(frame - at) as usize] += (wave * level) as f32;
                v.phase = (v.phase + hz / rate).fract();
            }
        }
        self.voices.retain(|v| (end.saturating_sub(v.start) as f64) < v.length() * rate);
        for s in out.iter_mut() {
            *s = if s.is_nan() { 0.0 } else { s.clamp(-1.0, 1.0) };
        }
        self.marks.retain(|m| {
            let due = m.frame < end;
            if due {
                fired.push(m.id);
            }
            !due
        });
        self.pos = end;
    }
}

fn locked(engine: &Mutex<Engine>) -> MutexGuard<'_, Engine> {
    engine.lock().unwrap_or_else(PoisonError::into_inner)
}

type Callback = Box<dyn FnOnce()>;
type BeatFn = Rc<dyn Fn(BeatInfo)>;

struct Inner {
    host: Option<Host>,
    engine: Arc<Mutex<Engine>>,
    feed: RefCell<Option<AudioFeed>>,
    owner: Signal<Owner>,
    generation: Cell<u64>,
    a4: Cell<f64>,
    next_mark: Cell<u64>,
    marks: RefCell<HashMap<u64, Callback>>,
    on_beat: RefCell<Option<BeatFn>>,
    running: Signal<bool>,
}

thread_local! {
    /// The services of this thread, for what the audio thread posts back.
    static SERVICES: RefCell<HashMap<u64, Weak<Inner>>> = RefCell::new(HashMap::new());
}

static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

/// The audio service. Clones share it.
#[derive(Clone)]
pub struct Audio {
    id: u64,
    inner: Rc<Inner>,
}

impl Audio {
    /// The service on `host`; without one, playing reports [`START_FAILED`]. Call it on the
    /// UI thread.
    pub fn new(host: Option<Host>) -> Audio {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed) as u64;
        let inner = Rc::new(Inner {
            host,
            engine: Arc::default(),
            feed: RefCell::new(None),
            owner: Signal::new(Owner::Idle),
            generation: Cell::new(0),
            a4: Cell::new(440.0),
            next_mark: Cell::new(1),
            marks: RefCell::default(),
            on_beat: RefCell::new(None),
            running: Signal::new(false),
        });
        SERVICES.with(|s| s.borrow_mut().insert(id, Rc::downgrade(&inner)));
        Audio { id, inner }
    }

    pub fn host(&self) -> Option<Host> {
        self.inner.host.clone()
    }

    /// Opens the output the first time sound is needed (`ensureAudio`).
    pub fn ensure(&self) -> Result<(), String> {
        // A device that failed or went away is opened again on the next sound.
        if self.inner.feed.borrow().as_ref().is_some_and(|f| f.error().is_none()) {
            return Ok(());
        }
        let host = self.inner.host.clone().ok_or_else(|| START_FAILED.to_owned())?;
        let engine = self.inner.engine.clone();
        let waker = remedy_ui::reactive::waker().ok();
        let id = self.id;
        let mut fired = Vec::new();
        let mut beats = Vec::new();
        let feed = AudioFeed::start(host, AudioFormat::new(RATE, 1), Latency::Interactive, move |out, at| {
            locked(&engine).fill(out, at, &mut fired, &mut beats);
            if (!fired.is_empty() || !beats.is_empty())
                && let Some(w) = &waker
            {
                let (f, b) = (std::mem::take(&mut fired), std::mem::take(&mut beats));
                let _ = w.post(move || deliver(id, f, b));
            }
        })
        .map_err(|_| START_FAILED.to_owned())?;
        // Sounds asked for before the device opened start when it does.
        *self.inner.feed.borrow_mut() = Some(feed);
        Ok(())
    }

    /// Why nothing can be heard, once the output failed.
    pub fn error(&self) -> Option<String> {
        self.inner.feed.borrow().as_ref().and_then(AudioFeed::error).map(|e| e.to_string())
    }

    /// Concert A for playback (`setPlaybackA4`): 400–480 Hz, else 440.
    pub fn set_a4(&self, hz: f64) {
        self.inner.a4.set(synth_plan::clamp_playback_a4(hz));
    }

    pub fn a4(&self) -> f64 {
        self.inner.a4.get()
    }

    /// The audio clock in seconds (`Tone.now()`).
    pub fn now(&self) -> f64 {
        locked(&self.inner.engine).pos as f64 / f64::from(RATE)
    }

    /// Bumped by [`Audio::stop_all_notes`] (`getPlayGeneration`): schedulers holding an older
    /// one stop.
    pub fn generation(&self) -> u64 {
        self.inner.generation.get()
    }

    // ---- the session -------------------------------------------------------------------

    /// Who holds the session now (tracked: a binding on it hears every change, which is how
    /// a player hears that another took over).
    pub fn owner(&self) -> Owner {
        self.inner.owner.get()
    }

    pub fn owner_untracked(&self) -> Owner {
        self.inner.owner.get_untracked().unwrap_or_default()
    }

    /// Takes the session (`claimAudioSession`): the metronome stops when another owner takes
    /// over, and leaving tabs or a scale silences everything they scheduled.
    pub fn claim(&self, owner: Owner) {
        let prev = self.owner_untracked();
        if prev == owner || owner == Owner::Idle {
            return;
        }
        if prev == Owner::Metronome {
            self.stop_metronome(true);
        }
        if matches!(prev, Owner::Tabs | Owner::Scale) {
            self.stop_all_notes();
        }
        self.inner.owner.set(owner);
    }

    /// Gives the session back, when `owner` holds it.
    pub fn release(&self, owner: Owner) {
        if self.owner_untracked() == owner && owner != Owner::Idle {
            self.inner.owner.set(Owner::Idle);
        }
    }

    // ---- the synth ---------------------------------------------------------------------

    /// Hard stop of the synth (`stopAllNotes`): what it scheduled and every pending UI
    /// callback go, and the generation moves on.
    pub fn stop_all_notes(&self) {
        self.inner.generation.set(self.inner.generation.get() + 1);
        let mut e = locked(&self.inner.engine);
        e.voices.retain(|v| matches!(v.kind, Kind::Click { .. }));
        e.marks.clear();
        drop(e);
        self.inner.marks.borrow_mut().clear();
    }

    /// Plays one note at `at` on the audio clock (now when `None`), held `seconds` (at least
    /// 50 ms), at `a4` or the playback A4 (`playNote`). Does not take the session, as the
    /// fretboard's tap does not.
    pub fn play_note(&self, midi: i32, seconds: f64, at: Option<f64>, a4: Option<f64>) -> Result<(), String> {
        self.ensure()?;
        let hz = synth_plan::midi_note_hz(f64::from(midi), a4.unwrap_or_else(|| self.a4()));
        let mut e = locked(&self.inner.engine);
        let start = at.map_or(e.pos, frames).max(e.pos);
        e.voices.push(Voice {
            start,
            kind: Kind::Synth { hz, hold: synth_plan::note_duration(seconds) },
            phase: 0.0,
        });
        Ok(())
    }

    /// Runs `f` on the UI thread when the audio clock reaches `at` (`Tone.Draw.schedule`).
    /// [`Audio::stop_all_notes`] and [`Audio::cancel_draw`] drop it.
    pub fn schedule_draw(&self, at: f64, f: impl FnOnce() + 'static) {
        let id = self.inner.next_mark.get();
        self.inner.next_mark.set(id + 1);
        self.inner.marks.borrow_mut().insert(id, Box::new(f));
        locked(&self.inner.engine).marks.push(Mark { frame: frames(at), id });
    }

    /// Drops every pending UI callback (`cancelDraw(0)`).
    pub fn cancel_draw(&self) {
        locked(&self.inner.engine).marks.clear();
        self.inner.marks.borrow_mut().clear();
    }

    /// Plays a planned phrase for `owner` (`playMidiSequence` and friends): stops what was
    /// scheduled, takes the session, starts the notes 50 ms on (the plan's own lead-in) and
    /// calls `on_notes` at each highlight. Returns the plan's length in seconds.
    pub fn play_plan(&self, owner: Owner, plan: &Plan, on_notes: OnNotes) -> Result<f64, String> {
        self.stop_all_notes();
        self.claim(owner);
        self.ensure()?;
        let base = self.now();
        {
            let mut e = locked(&self.inner.engine);
            for n in &plan.notes {
                let start = frames(base + n.time).max(e.pos);
                e.voices.push(Voice { start, kind: Kind::Synth { hz: n.hz, hold: n.hold }, phase: 0.0 });
            }
        }
        if let Some(f) = on_notes {
            let generation = self.generation();
            for h in &plan.highlights {
                let (f, h, me) = (f.clone(), h.clone(), self.clone());
                self.schedule_draw(base + h.time, move || {
                    if me.generation() == generation {
                        f(&h);
                    }
                });
            }
        }
        Ok(plan.duration_sec)
    }

    /// `playScale(root, scaleId)`: one octave up by default, eighths at `bpm`.
    pub fn play_scale(
        &self,
        root: &str,
        scale_id: &str,
        octaves: i32,
        reverse: bool,
        bpm: f64,
        on_notes: OnNotes,
    ) -> Result<f64, String> {
        let Some(plan) = synth_plan::play_scale_plan(root, scale_id, octaves, reverse, bpm, self.a4()) else {
            return Ok(0.0);
        };
        self.play_plan(Owner::Scale, &plan, on_notes)
    }

    /// `playChord(root, quality)`: strummed, or arpeggiated at `bpm`.
    pub fn play_chord(
        &self,
        root: &str,
        quality: &str,
        arpeggio: bool,
        bpm: f64,
        on_notes: OnNotes,
    ) -> Result<f64, String> {
        let Some(plan) = synth_plan::play_chord_plan(root, quality, arpeggio, bpm, self.a4()) else {
            return Ok(0.0);
        };
        if plan.notes.is_empty() {
            return Ok(0.0);
        }
        self.play_plan(Owner::Scale, &plan, on_notes)
    }

    /// `playProgression(symbols)`: `beats_per_chord` beats each at `bpm`.
    pub fn play_progression<S: AsRef<str>>(
        &self,
        symbols: &[S],
        bpm: f64,
        beats_per_chord: f64,
        on_notes: OnNotes,
    ) -> Result<f64, String> {
        let chords = synth_plan::progression_chords(symbols);
        let plan = synth_plan::progression_plan(&chords, bpm, beats_per_chord, self.a4());
        self.play_plan(Owner::Scale, &plan, on_notes)
    }

    // ---- the metronome -----------------------------------------------------------------

    /// Starts (or restarts) the click (`startMetronome`): takes the session, then calls
    /// `on_beat` for every click as it is scheduled.
    pub fn start_metronome(
        &self,
        config: MetronomeConfig,
        on_beat: impl Fn(BeatInfo) + 'static,
    ) -> Result<(), String> {
        self.stop_metronome(true);
        self.claim(Owner::Metronome);
        self.ensure()?;
        *self.inner.on_beat.borrow_mut() = Some(Rc::new(on_beat));
        let clock = MetronomeClock::new(config);
        let step = clock.step_sec() * f64::from(RATE);
        let mut e = locked(&self.inner.engine);
        // A little ahead, as the Transport starts, so the first click is whole.
        let next = (e.pos + frames(0.05)) as f64;
        e.metro = Some(Metro { clock, next, step });
        drop(e);
        self.inner.running.set(true);
        Ok(())
    }

    /// Stops the click (`stopMetronome`); `keep_session` leaves the session as it is.
    pub fn stop_metronome(&self, keep_session: bool) {
        locked(&self.inner.engine).metro = None;
        *self.inner.on_beat.borrow_mut() = None;
        if self.inner.running.get_untracked().unwrap_or(false) {
            self.inner.running.set(false);
        }
        if !keep_session {
            self.release(Owner::Metronome);
        }
    }

    /// Whether the click runs (tracked).
    pub fn metronome_running(&self) -> bool {
        self.inner.running.get()
    }

    /// One click on the metronome's voice (`playOneShotClick`).
    pub fn play_click(&self, kind: ClickKind) -> Result<(), String> {
        self.ensure()?;
        let s = kind.sound();
        let mut e = locked(&self.inner.engine);
        let start = e.pos;
        e.voices.push(Voice {
            start,
            kind: Kind::Click {
                hz: s.frequency_hz,
                hold: s.duration_sec,
                gain: 10f64.powf(s.volume_db / 20.0),
            },
            phase: 0.0,
        });
        Ok(())
    }

    /// Sounds playing or waiting, for tests and meters.
    pub fn voices(&self) -> usize {
        locked(&self.inner.engine).voices.len()
    }
}

/// Runs what the audio thread reported, on the UI thread.
fn deliver(id: u64, fired: Vec<u64>, beats: Vec<BeatInfo>) {
    let Some(inner) = SERVICES.with(|s| s.borrow().get(&id).and_then(Weak::upgrade)) else { return };
    for mark in fired {
        let f = inner.marks.borrow_mut().remove(&mark);
        if let Some(f) = f {
            f();
        }
    }
    let on_beat = inner.on_beat.borrow().clone();
    if let Some(f) = on_beat {
        for b in beats {
            f(b);
        }
    }
}

// ---- the microphone ------------------------------------------------------------------

/// The microphone, collected into the tuner's analysis windows (the AudioWorklet's
/// `FrameCollector`). Dropping it closes the device.
pub struct Mic {
    mic: Microphone,
    windows: Receiver<Vec<f32>>,
    fft: Arc<AtomicUsize>,
}

impl Mic {
    /// Opens `host`'s default input at [`RATE`], mono, without voice processing.
    pub fn open(host: &Host) -> Mic {
        let (send, windows) = channel();
        let fft = Arc::new(AtomicUsize::new(FrameCollector::default().fft_size()));
        let size = fft.clone();
        let mut collector = FrameCollector::default();
        let mic = Microphone::open(host.clone(), MicrophoneOptions::default(), move |samples| {
            collector.set_fft_size(size.load(Ordering::Relaxed));
            collector.push(samples, |w| {
                let _ = send.send(w.to_vec());
            });
        });
        Mic { mic, windows, fft }
    }

    /// The window size the tuner wants (2048, 4096 or 8192).
    pub fn set_fft_size(&self, n: usize) {
        self.fft.store(n, Ordering::Relaxed);
    }

    /// The windows filled since the last call, oldest first.
    pub fn windows(&self) -> Vec<Vec<f32>> {
        self.windows.try_iter().collect()
    }

    pub fn sample_rate(&self) -> f64 {
        f64::from(RATE)
    }

    pub fn state(&self) -> MicrophoneState {
        self.mic.state()
    }

    pub fn is_listening(&self) -> bool {
        self.mic.state() == MicrophoneState::Listening
    }

    /// The device's error once it failed (format it with `tuner::format_mic_permission_error`).
    pub fn failure(&self) -> Option<String> {
        (self.mic.state() == MicrophoneState::Failed)
            .then(|| self.mic.error().map(|e| e.to_string()).unwrap_or_default())
    }
}

// ---- reading audio files -------------------------------------------------------------

struct Unpark(std::thread::Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Decodes an audio file's bytes with the platform's decoders, every channel kept at the
/// file's own rate (`decodeAudioData`). Waits on the calling thread: call it off the UI
/// thread (`App::background`). `name` gives the decoder the file's type by its extension.
pub fn decode_audio(
    host: &Host,
    bytes: &[u8],
    name: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<DecodedAudio, Msg> {
    let fail = |detail: String| Msg::new("{detail}").with("detail", detail);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let wait = || {
        if cancelled() {
            return Err(Msg::new("Cancelled"));
        }
        std::thread::park_timeout(std::time::Duration::from_millis(5));
        Ok(())
    };
    let source = MediaSource::Bytes(MediaBytes { data: Arc::from(bytes), name: name.to_owned() });
    let mut decoder = open_source(host.as_ref(), &source).map_err(|e| fail(e.to_string()))?;
    loop {
        match decoder.poll_ready(&mut cx) {
            Poll::Ready(r) => break r.map_err(|e| fail(e.to_string()))?,
            Poll::Pending => wait()?,
        }
    }
    let format = decoder.info().audio.ok_or_else(|| fail("no audio track".into()))?;
    let count = usize::from(format.channels.max(1));
    let mut channels: Vec<Vec<f32>> = vec![Vec::new(); count];
    loop {
        match decoder.poll_read(&mut cx) {
            Poll::Ready(read) => match read.map_err(|e| fail(e.to_string()))? {
                Some(Sample::Audio { samples, .. }) => {
                    for frame in samples.chunks_exact(count) {
                        for (channel, &v) in channels.iter_mut().zip(frame) {
                            channel.push(v);
                        }
                    }
                }
                Some(_) => {}
                None => break,
            },
            Poll::Pending => wait()?,
        }
    }
    Ok(DecodedAudio { channels, sample_rate: f64::from(format.sample_rate) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_falls_and_sweeps() {
        assert!(click_level(0.0005, 0.05) > 0.4 && click_level(0.0005, 0.05) < 0.6);
        assert!(click_level(0.04, 0.05) < 0.1);
        assert!(click_level(0.2, 0.05) < 1e-6);
        assert!((click_hz(440.0, 0.0) - 880.0).abs() < 1e-9);
        assert_eq!(click_hz(440.0, 0.01), 440.0);
    }

    #[test]
    fn the_engine_renders_marks_clicks_and_notes() {
        let mut e = Engine::default();
        e.voices.push(Voice { start: 10, kind: Kind::Synth { hz: 440.0, hold: 0.1 }, phase: 0.0 });
        e.marks.push(Mark { frame: 100, id: 7 });
        let (mut fired, mut beats) = (Vec::new(), Vec::new());
        let mut out = vec![0.0f32; 480];
        e.fill(&mut out, 0, &mut fired, &mut beats);
        assert_eq!(fired, [7]);
        assert!(out[..10].iter().all(|s| *s == 0.0));
        assert!(out[200..].iter().any(|s| s.abs() > 0.01));
        e.metro = Some(Metro {
            clock: MetronomeClock::new(guitar_core::metronome::DEFAULT_METRONOME),
            next: 500.0,
            step: 36_000.0,
        });
        let mut out = vec![0.0f32; 480];
        e.fill(&mut out, 480, &mut fired, &mut beats);
        assert_eq!(beats.len(), 1);
        assert_eq!(e.pos, 960);
    }
}
