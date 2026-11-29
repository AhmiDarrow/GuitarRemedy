//! A tab with playback and phrase practice (`components/TabView.tsx`): speed, play and stop,
//! a phrase of hits to repeat with a count-in, the sounding hit lit, weak audio-converted
//! notes marked, and the session given up when another player takes over.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use guitar_core::score::{Articulation, TabNote as ScoreNote, TabScore};
use guitar_core::tab_phrase::tab_phrase;
use guitar_core::tab_score::{beat_duration_sec, open_midi_high_to_low};
use remedy_ui::El;
use remedy_ui::a11y::{Role, Semantics};
use remedy_ui::forms::{Decimal, NumberOptions, number_input_within};
use remedy_ui::layout::Align;
use remedy_ui::music::{
    NoteMark, TabCursor, TabDecor, TabEvent, TabFlow, TabMeasure, TabNote, TabOptions, TabView, Technique,
    tab_staff_view,
};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::style::{ColorRole, Style};
use remedy_ui::widgets::{self as w, Icon};

use crate::audio::Owner;
use crate::cx::Cx;
use crate::view::{muted, small, visible_when};

/// What the tab view is given besides its score.
#[derive(Clone, Default)]
pub struct TabViewProps {
    /// Shown instead of the score's own title.
    pub title: Option<String>,
    /// Changing it stops playback (a library item switch).
    pub stop_token: Option<Signal<u64>>,
    /// Hears when playback starts and stops.
    pub on_playing_change: Option<Rc<dyn Fn(bool)>>,
}

/// The score's notes grouped into attacks by onset (`groupByTime`), in time order.
pub fn group_by_time(notes: &[ScoreNote]) -> Vec<Vec<ScoreNote>> {
    let mut map: Vec<(i64, Vec<ScoreNote>)> = Vec::new();
    for n in notes {
        let t = (n.time * 1000.0).round() as i64;
        match map.iter_mut().find(|(k, _)| *k == t) {
            Some((_, list)) => list.push(n.clone()),
            None => map.push((t, vec![n.clone()])),
        }
    }
    map.sort_by_key(|(t, _)| *t);
    map.into_iter().map(|(_, v)| v).collect()
}

fn technique(n: &ScoreNote) -> Technique {
    match n.articulation {
        Some(Articulation::Bend) => {
            let up = n.bend_target.zip(n.midi).map_or(2, |(to, from)| (to - from).clamp(1, 4) as u8);
            Technique::Bend(up)
        }
        Some(Articulation::Slide) if n.bend_target.zip(n.midi).is_some_and(|(to, from)| to < from) => {
            Technique::SlideDown
        }
        Some(Articulation::Slide) => Technique::SlideUp,
        Some(Articulation::Hammer) => Technique::HammerOn,
        Some(Articulation::Pull) => Technique::PullOff,
        _ => Technique::None,
    }
}

/// The columns as one measure of free-time events for the engine's tab staff: each hit lasts
/// until the next one, the last as long as its longest note.
fn measures(columns: &[Vec<ScoreNote>], strings: usize) -> Vec<TabMeasure> {
    let events = columns
        .iter()
        .enumerate()
        .map(|(i, col)| {
            let start = col[0].time;
            let length = match columns.get(i + 1) {
                Some(next) => next[0].time - start,
                None => {
                    col.iter().map(|n| if n.duration > 0.0 { n.duration } else { 1.0 }).fold(0.125, f64::max)
                }
            };
            let notes = col
                .iter()
                .filter(|n| (0..strings as i32).contains(&n.string))
                .map(|n| {
                    TabNote::new(strings - 1 - n.string as usize, n.fret.max(0) as u32).with(technique(n))
                })
                .collect();
            TabEvent::free(notes, length.max(0.0) as f32)
        })
        .collect();
    vec![TabMeasure::new(events)]
}

struct Run {
    playing: Signal<bool>,
    cursor: Signal<i64>,
    lap: Signal<u32>,
    error: Signal<String>,
    stopped: Cell<bool>,
    run_id: Cell<u64>,
    /// The audio generation playback started in; `None` when it holds none.
    generation: Cell<Option<u64>>,
    end_timer: Cell<Option<u64>>,
}

/// The tab view for `score`. Build a new one for another score.
pub fn tab_view(cx: &Cx, score: &TabScore, props: TabViewProps) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let columns = Rc::new(group_by_time(&score.notes));
    let count = columns.len();
    let strings = score.strings.filter(|n| *n > 0).unwrap_or(6) as usize;
    let tempo = score.tempo.filter(|t| *t != 0.0 && !t.is_nan()).unwrap_or(100.0);
    let beats_per_bar = score.time_sig.map_or(4, |t| t[0]).max(1);
    let range_start = Signal::new(Decimal::ONE);
    let range_end = Signal::new(Decimal::from_int(count.max(1) as i64));
    let repeat = Signal::new(false);
    let count_in = Signal::new(true);
    let speed = Signal::new(1.0f64);
    let run = Rc::new(Run {
        playing: Signal::new(false),
        cursor: Signal::new(-1),
        lap: Signal::new(0),
        error: Signal::new(String::new()),
        stopped: Cell::new(true),
        run_id: Cell::new(0),
        generation: Cell::new(None),
        end_timer: Cell::new(None),
    });
    let first = move || (range_start.get().to_f64() as i64).max(1);
    let last = move || (range_end.get().to_f64() as i64).clamp(1, count.max(1) as i64);

    let on_change = props.on_playing_change.clone();
    let set_playing = {
        let run = run.clone();
        move |on: bool| {
            // Also called from `on_removed`, when the view's signals are already gone.
            let _ = run.playing.try_set(on);
            if let Some(f) = &on_change {
                f(on);
            }
        }
    };
    let stop: Rc<dyn Fn()> = {
        let (run, c, set_playing) = (run.clone(), cx.clone(), set_playing.clone());
        Rc::new(move || {
            run.stopped.set(true);
            run.run_id.set(run.run_id.get() + 1);
            if let Some(id) = run.end_timer.take() {
                c.ui.cancel_timer(id);
            }
            if run.generation.get() == Some(c.audio.generation()) {
                c.audio.cancel_draw();
                c.audio.stop_all_notes();
                c.audio.release(Owner::Tabs);
            }
            run.generation.set(None);
            set_playing(false);
            let _ = run.cursor.try_set(-1);
        })
    };

    let play: Rc<dyn Fn()> = {
        let (run, c, stop, columns) = (run.clone(), cx.clone(), stop.clone(), columns.clone());
        Rc::new(move || {
            if run.playing.get_untracked().unwrap_or(false) || columns.is_empty() {
                return;
            }
            let audio = &c.audio;
            audio.stop_all_notes();
            run.stopped.set(false);
            run.run_id.set(run.run_id.get() + 1);
            let my_run = run.run_id.get();
            if let Some(id) = run.end_timer.take() {
                c.ui.cancel_timer(id);
            }
            run.error.set(String::new());
            run.lap.set(0);
            set_playing(true);
            audio.claim(Owner::Tabs);
            run.generation.set(Some(audio.generation()));
            if let Err(e) = audio.ensure() {
                stop();
                run.error.set(c.tr.tx(&e));
                return;
            }
            let t0 = audio.now();
            let tuning =
                c.s.app.with_untracked(|a| a.tuning()).unwrap_or(guitar_core::theory::STANDARD_TUNING);
            let opens = open_midi_high_to_low(&tuning);
            let spb = beat_duration_sec(tempo, speed.get_untracked().unwrap_or(1.0));
            let (from, to) = untrack(|| (first() - 1, last() - 1));
            let phrase = tab_phrase(&columns, from, to);
            let (phrase_first, phrase_beats) = (phrase.first, phrase.beats);
            let phrase_cols: Rc<Vec<Vec<ScoreNote>>> = Rc::new(phrase.columns.to_vec());
            let base = phrase_cols[0][0].time;
            let lead = if count_in.get_untracked().unwrap_or(true) { beats_per_bar.clamp(1, 12) } else { 0 };
            for beat in 0..lead {
                let _ = audio.play_note(
                    if beat == 0 { 88 } else { 81 },
                    0.04,
                    Some(t0 + 0.1 + f64::from(beat) * spb),
                    None,
                );
            }
            let cycle = phrase_beats * spb;
            let valid = {
                let (run, c) = (run.clone(), c.clone());
                Rc::new(move || {
                    !run.stopped.get()
                        && run.run_id.get() == my_run
                        && run.generation.get() == Some(c.audio.generation())
                })
            };
            type Cycle = Rc<dyn Fn(f64, u32)>;
            let schedule: Rc<std::cell::RefCell<Option<Cycle>>> = Rc::default();
            let me = schedule.clone();
            let (run2, c2, stop2) = (run.clone(), c.clone(), stop.clone());
            *schedule.borrow_mut() = Some(Rc::new(move |at: f64, pass: u32| {
                if !valid() {
                    if run2.run_id.get() == my_run {
                        stop2();
                    }
                    return;
                }
                run2.lap.set(pass);
                for (i, col) in phrase_cols.iter().enumerate() {
                    let offset = col[0].time - base;
                    let when = at + offset * spb;
                    let (v, cursor) = (valid.clone(), run2.cursor);
                    c2.audio.schedule_draw(when, move || {
                        if v() {
                            cursor.set((phrase_first + i) as i64);
                        }
                    });
                    for n in col {
                        let midi = match n.midi {
                            Some(m) if m > 0 => m,
                            _ => opens.get(n.string.clamp(0, 5) as usize).copied().unwrap_or(64) + n.fret,
                        };
                        let length = if n.duration > 0.0 { n.duration } else { 1.0 };
                        let duration = length.min(phrase_beats - offset) * spb * 0.9;
                        let _ = c2.audio.play_note(midi, duration.max(0.05), Some(when), None);
                    }
                }
                let end_at = at + cycle;
                let lead_out =
                    if repeat.get_untracked().unwrap_or(false) { (cycle / 2.0).min(0.1) } else { 0.0 };
                let wait = (end_at - c2.audio.now() - lead_out).max(0.0);
                let (v, run3, stop3, again) = (valid.clone(), run2.clone(), stop2.clone(), me.clone());
                let id = c2.ui.after(Duration::from_secs_f64(wait), move || {
                    run3.end_timer.set(None);
                    if !v() {
                        if run3.run_id.get() == my_run {
                            stop3();
                        }
                    } else if repeat.get_untracked().unwrap_or(false) {
                        let next = again.borrow().clone();
                        if let Some(next) = next {
                            next(end_at, pass + 1);
                        }
                    } else {
                        stop3();
                    }
                });
                run2.end_timer.set(Some(id));
            }));
            let first_cycle = schedule.borrow().clone();
            if let Some(f) = first_cycle {
                f(t0 + 0.1 + f64::from(lead) * spb, 1);
            }
        })
    };

    // The tab itself.
    let tuning = s.app.with_untracked(|a| a.tuning()).unwrap_or(guitar_core::theory::STANDARD_TUNING);
    let shown = Signal::new(measures(&columns, strings));
    let base = columns.first().map_or(0.0, |c| c[0].time);
    let playhead = Signal::new(None::<f32>);
    let mut weak = HashMap::new();
    for (i, col) in columns.iter().enumerate() {
        for n in col {
            let art = n.articulation.filter(|a| *a != Articulation::None);
            let art_name = art.map(|a| {
                tr.tx(match a {
                    Articulation::Bend => "bend",
                    Articulation::Slide => "slide",
                    Articulation::Hammer => "hammer",
                    _ => "pull",
                })
            });
            let tip = match (n.confidence, &art_name) {
                (Some(c), Some(a)) => tr.fx(
                    "conf {n} · art {name}",
                    &[("n", guitar_core::js::to_fixed(c, 2)), ("name", a.clone())],
                ),
                (Some(c), None) => tr.fx("conf {n}", &[("n", guitar_core::js::to_fixed(c, 2))]),
                (None, Some(a)) => tr.fx("art {name}", &[("name", a.clone())]),
                (None, None) => continue,
            };
            let low = n.confidence.is_some_and(|c| c < 0.4);
            let at = TabCursor {
                measure: 0,
                event: i,
                string: strings.saturating_sub(1 + n.string.max(0) as usize),
            };
            weak.insert(at, NoteMark { color: low.then(|| ui.theme().colors.danger), dim: false, tip });
        }
    }
    let decor = Signal::new(TabDecor { notes: weak, active: None });
    let options = TabOptions::default()
        .tuning(tuning.to_vec())
        .flow(TabFlow::Row)
        .column_numbers(true)
        .string_names(true)
        .rhythm(false);
    let options = match score.time_sig {
        Some([a, b]) => options.time((a.min(255) as u8, b.min(255) as u8)),
        None => options,
    };
    let view = TabView::default().playhead(playhead).follow(true).decor(decor);
    let title = props.title.clone().or_else(|| score.title.clone()).filter(|t| !t.is_empty());
    let label = title.clone().unwrap_or_else(|| tr.tx("Tablature"));
    let staff = if count == 0 {
        muted(ui, tr.tx("No notes to display.")).padding(remedy_ui::core::Insets::all(u * 4.0))
    } else {
        let (cols, cursor) = (columns.clone(), run.cursor);
        let staff = tab_staff_view(ui, label.clone(), shown, Signal::new(None), options, view);
        let staff = staff.bind(move || {
            let i = cursor.get();
            playhead
                .set(usize::try_from(i).ok().and_then(|i| cols.get(i)).map(|c| (c[0].time - base) as f32));
        });
        let staff = staff.bind(move || {
            let (a, b) = (first() as usize, last() as usize);
            decor.update(|d| d.active = Some(a.saturating_sub(1)..b.max(a)));
        });
        w::column(ui).fill_width().scroll_x().child(staff)
    };

    // Controls.
    let playing = run.playing;
    let (p1, s1) = (play.clone(), stop.clone());
    let toggle = w::button(
        ui,
        move || tr.tx(if playing.get() { "Stop" } else { "Play" }),
        move || {
            if playing.get_untracked().unwrap_or(false) { s1() } else { p1() }
        },
    )
    .disabled(count == 0)
    .semantics(move || {
        let name = tr.tx(if playing.get() { "Stop playback" } else { "Play tab" });
        Semantics::new(Role::Button).label(name).action(remedy_ui::a11y::Action::Click).disabled(count == 0)
    });
    let s2 = stop.clone();
    let reset = w::icon_button(ui, Icon::Refresh, tr.tx("Reset"), move || s2());
    let speed_slider = w::slider(ui, tr.tx("Playback speed"), speed, 0.25, 1.5, 0.05)
        .disabled(move || playing.get())
        .width(120.0);
    let header = w::wrap(ui)
        .gap(u * 3.0)
        .align(Align::Center)
        .fill_width()
        .child(w::heading(ui, 3, label).grow(1.0))
        .child(speed_slider)
        .child(small(ui, move || {
            tr.fx("{pct}%", &[("pct", ((speed.get() * 100.0).round() as i64).to_string())])
        }))
        .child(toggle)
        .child(reset);

    let whole = Decimal::ONE;
    let total = Decimal::from_int(count.max(1) as i64);
    let hit_options = NumberOptions::range(whole, total, Decimal::ONE, 0);
    let first_field =
        number_input_within(ui, tr.tx("First hit"), range_start, hit_options.clone(), move || {
            (Some(Decimal::ONE), Some(range_end.get()))
        })
        .disabled(move || playing.get() || count == 0)
        .width(110.0);
    let last_field = number_input_within(ui, tr.tx("Last hit"), range_end, hit_options, move || {
        (Some(range_start.get()), Some(total))
    })
    .disabled(move || playing.get() || count == 0)
    .width(110.0);
    let whole_tab = w::button(ui, tr.tx("Whole tab"), move || {
        range_start.set(Decimal::ONE);
        range_end.set(total);
    })
    .variant("quiet")
    .disabled(move || playing.get());
    let lap = run.lap;
    let status = move || {
        let bpm = (tempo * speed.get()).round() as i64;
        let mut line = format!(
            "{} · {}",
            tr.fx("{bpm} BPM", &[("bpm", bpm.to_string())]),
            if playing.get() {
                tr.fx("Pass {n}", &[("n", lap.get().max(1).to_string())])
            } else {
                tr.tx("Ready")
            }
        );
        if repeat.get() {
            line.push_str(&format!(" · {}", tr.tx("repeats until stopped")));
        }
        line
    };
    let error = run.error;
    let phrase = w::column(ui)
        .gap(u * 3.0)
        .fill_width()
        .child(muted(
            ui,
            tr.tx("Practice a phrase: choose its first and last hit. A hit is one note or chord attack."),
        ))
        .child(
            w::wrap(ui)
                .gap(u * 3.0)
                .align(Align::End)
                .child(w::field(ui, tr.tx("First hit"), first_field))
                .child(w::field(ui, tr.tx("Last hit"), last_field))
                .child(w::check(ui, tr.tx("Repeat phrase"), repeat).disabled(move || playing.get()))
                .child(w::check(ui, tr.tx("Count in"), count_in).disabled(move || playing.get()))
                .child(whole_tab),
        )
        .child(w::text(ui, status))
        .child(visible_when(
            w::text(ui, move || error.get())
                .variant("error")
                .semantics(move || Semantics::new(Role::Alert).label(error.get())),
            move || !error.with(String::is_empty),
        ));

    let mut footer = w::wrap(ui).gap(u * 3.0);
    if let Some(t) = score.tempo.filter(|t| *t != 0.0) {
        footer = footer.child(small(ui, tr.fx("♩ = {bpm}", &[("bpm", guitar_core::js::num(t))])));
    }
    if let Some([a, b]) = score.time_sig {
        footer = footer.child(small(ui, format!("{a}/{b}")).style(Style::new().foreground(ColorRole::Text)));
    }
    if let Some(k) = score.key.as_ref().filter(|k| !k.is_empty()) {
        footer = footer.child(small(ui, tr.fx("· Key hint: {key}", &[("key", k.clone())])));
    }
    let all = tab_phrase(&columns, 0, count as i64 - 1).beats;
    footer = footer.child(small(ui, move || {
        let seconds = (all * beat_duration_sec(tempo, speed.get())).round().max(1.0) as i64;
        tr.fx("· {hits} hits · ~{seconds}s", &[("hits", count.to_string()), ("seconds", seconds.to_string())])
    }));

    // Stop when another player takes the session, when the app is put away, on a parent's
    // stop, and when the view goes.
    let root = w::card(ui).gap(u * 4.0).padding(remedy_ui::core::Insets::all(u * 4.0)).fill_width();
    let (a, r, s3) = (cx.audio.clone(), run.clone(), stop.clone());
    let root = root.bind(move || {
        let owner = a.owner();
        if owner != Owner::Tabs && !r.stopped.get() {
            untrack(|| s3());
        }
    });
    let (left, s4) = (cx.left, stop.clone());
    let seen = Cell::new(untrack(|| left.get()));
    let root = root.bind(move || {
        let now = left.get();
        if seen.replace(now) != now {
            untrack(|| s4());
        }
    });
    let root = match props.stop_token {
        Some(token) => {
            let s5 = stop.clone();
            let seen = Cell::new(untrack(|| token.get()));
            root.bind(move || {
                let now = token.get();
                if seen.replace(now) != now {
                    untrack(|| s5());
                }
            })
        }
        None => root,
    };
    let s6 = stop.clone();
    root.on_removed(move || s6()).child(header).child(phrase).child(staff).child(footer)
}
