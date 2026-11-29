//! A tab with playback and phrase practice (`components/TabView.tsx`): speed, play and stop,
//! a phrase of hits to repeat with a count-in, the sounding hit lit, weak audio-converted
//! notes marked, and the session given up when another player takes over.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use guitar_core::score::{Articulation, TabNote as ScoreNote, TabScore};
use guitar_core::tab_phrase::tab_phrase;
use guitar_core::tab_score::{beat_duration_sec, open_midi_high_to_low};
use remedy_ui::El;
use remedy_ui::forms::{Decimal, NumberOptions, number_input_within};
use remedy_ui::layout::Align;
use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::core::{Color, Insets, Vec2};
use remedy_ui::input::Key;
use remedy_ui::music::{TabEvent, TabMeasure, TabNote, Technique, describe_tab_note_in};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::style::{BorderEdge, BorderSide, ColorRef, ColorRole, Dp, LineHeight, Style, TextAlign};
use remedy_ui::widgets::{self as w, Icon};

use crate::audio::Owner;
use crate::cx::Cx;
use crate::i18n::Tr;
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
    let (ui, tr) = (&cx.ui, cx.tr);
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

    // The tab itself: the web's monospace grid, a row per string ("e B G D A E"), a 32 px
    // column per hit with its number above, "—" where a string rests, technique letters, weak
    // notes in the danger colour, the phrase bright and the rest faint, the sounding hit lit.
    let title = props.title.clone().or_else(|| score.title.clone()).filter(|t| !t.is_empty());
    let label = title.clone().unwrap_or_else(|| tr.tx("Tablature"));
    let staff = if count == 0 {
        muted(ui, tr.tx("No notes to display.")).padding(Insets::all(u * 4.0))
    } else {
        tab_grid(cx, &columns, strings, label.clone(), run.cursor, Rc::new(first), Rc::new(last))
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
    // A band over the tab (`px-4 py-3 border-b`), as the web's sections are.
    let line = ui.theme().colors.line.unwrap_or(ui.theme().colors.muted);
    let band = move |el: El| {
        el.padding(Insets::symmetric(u * 3.0, u * 4.0))
            .style(Style::new().border_side(BorderEdge::Bottom, BorderSide::new(1.0, line)))
    };
    let header = band(w::wrap(ui))
        .gap(u * 3.0)
        .align(Align::Center)
        .fill_width()
        // `font-display font-semibold text-sm`.
        .child(crate::view::type_role(w::heading(ui, 3, label), true, 14.0, 600.0).grow(1.0))
        .child(w::icon(ui, Icon::Clock, 14.0).style(Style::new().foreground(ColorRole::Muted)))
        .child(speed_slider)
        .child(small(ui, move || {
            tr.fx("{pct}%", &[("pct", ((speed.get() * 100.0).round() as i64).to_string())])
        })
        .style(Style::new().mono(true)))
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
        .width(80.0);
    let last_field = number_input_within(ui, tr.tx("Last hit"), range_end, hit_options, move || {
        (Some(range_start.get()), Some(total))
    })
    .disabled(move || playing.get() || count == 0)
    .width(80.0);
    // `<label className="text-xs">First hit<input …/></label>`: the words beside the field.
    let inline = |words: String, field: El| {
        w::row(ui).gap(u * 2.0).align(Align::Center).child(small(ui, words)).child(field)
    };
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
    let phrase = band(w::column(ui))
        .gap(u * 3.0)
        .fill_width()
        .child(small(
            ui,
            tr.tx("Practice a phrase: choose its first and last hit. A hit is one note or chord attack."),
        ))
        .child(
            w::wrap(ui)
                .gap(u * 3.0)
                .align(Align::Center)
                .child(inline(tr.tx("First hit"), first_field))
                .child(inline(tr.tx("Last hit"), last_field))
                .child(w::check(ui, tr.tx("Repeat phrase"), repeat).disabled(move || playing.get()))
                .child(w::check(ui, tr.tx("Count in"), count_in).disabled(move || playing.get()))
                .child(whole_tab),
        )
        .child(small(ui, status).style(Style::new().foreground(ColorRole::Accent)))
        .child(visible_when(
            w::text(ui, move || error.get())
                .variant("error")
                .semantics(move || Semantics::new(Role::Alert).label(error.get())),
            move || !error.with(String::is_empty),
        ));

    let mut footer = w::wrap(ui).gap(u * 3.0).align(Align::Center).padding(Insets { top: 0.0, end: u * 4.0, bottom: u * 3.0, start: u * 4.0 });
    if let Some(t) = score.tempo.filter(|t| *t != 0.0) {
        footer = footer.child(small(ui, tr.fx("♩ = {bpm}", &[("bpm", guitar_core::js::num(t))])));
    }
    if let Some([a, b]) = score.time_sig {
        // The mint chip (`border-mint/25 bg-mint/10 font-mono text-[11px]`).
        let accent = ui.theme().colors.accent;
        footer = footer.child(
            w::text(ui, format!("{a}/{b}"))
                .padding(Insets::symmetric(u * 0.5, u * 1.5))
                .style(
                    Style::new()
                        .mono(true)
                        .text_size(Dp::Px(11.0))
                        .foreground(ColorRole::Accent)
                        .background(accent.with_alpha(0.1))
                        .border(accent.with_alpha(0.25))
                        .border_width(Dp::Px(1.0))
                        .radius(Dp::Px(6.0)),
                ),
        );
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
    let root = w::card(ui).gap(0.0).padding(Insets::all(0.0)).clip().fill_width();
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

/// The tooltip of a note with a confidence or a technique (`conf … · art …`).
fn tip_for(tr: Tr, n: &ScoreNote) -> Option<String> {
    let art = n.articulation.filter(|a| *a != Articulation::None).map(|a| {
        tr.tx(match a {
            Articulation::Bend => "bend",
            Articulation::Slide => "slide",
            Articulation::Hammer => "hammer",
            _ => "pull",
        })
    });
    match (n.confidence, art) {
        (Some(c), Some(a)) => {
            Some(tr.fx("conf {n} · art {name}", &[("n", guitar_core::js::to_fixed(c, 2)), ("name", a)]))
        }
        (Some(c), None) => Some(tr.fx("conf {n}", &[("n", guitar_core::js::to_fixed(c, 2))])),
        (None, Some(a)) => Some(tr.fx("art {name}", &[("name", a)])),
        (None, None) => None,
    }
}

/// The letter after a fret: b(end), / (slide), h(ammer), p(ull).
fn technique_letter(a: Option<Articulation>) -> &'static str {
    match a {
        Some(Articulation::Bend) => "b",
        Some(Articulation::Slide) => "/",
        Some(Articulation::Hammer) => "h",
        Some(Articulation::Pull) => "p",
        _ => "",
    }
}

/// A hit's column: its number, its cells, and each cell's own colour when it is not lit.
struct GridColumn {
    number: El,
    cells: El,
    notes: Vec<(El, ColorRef)>,
}

/// A hit's width (`w-8`), the string names' (`w-6`), a bar's, the padding (`p-4`).
const CELL: f32 = 32.0;
const NAME: f32 = 24.0;
const BAR: f32 = 8.0;
const PAD: f32 = 16.0;

/// The tab as the web draws it (`font-mono text-sm leading-7`), scrolling sideways and
/// following the sounding hit. Keyboard: the grid takes focus, Left / Right / Home / End move
/// along the hits and assistive technology hears the hit's notes.
// shortcut: an element per cell (about 9 per hit), fine for the few hundred hits a converted
// song has; draw on a canvas if tabs of thousands of hits turn up.
fn tab_grid(
    cx: &Cx,
    columns: &Rc<Vec<Vec<ScoreNote>>>,
    strings: usize,
    label: String,
    cursor: Signal<i64>,
    first: Rc<dyn Fn() -> i64>,
    last: Rc<dyn Fn() -> i64>,
) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let colors = ui.theme().colors.clone();
    let (accent, danger) = (colors.accent, colors.danger);
    let rule = accent.with_alpha(0.18);
    let row_h = 28.0;
    let text = |s: String, size: f32, height: f32| {
        w::text(ui, s)
            .nowrap()
            .text_align(TextAlign::Center)
            .line_height(LineHeight::Absolute(height))
            .style(Style::new().mono(true).text_size(Dp::Px(size)))
    };
    let names = (0..strings).fold(w::column(ui).width(NAME).child(w::column(ui).height(16.0)), |c, s| {
        let name = ["e", "B", "G", "D", "A", "E"].get(s).map_or_else(|| (s + 1).to_string(), |n| (*n).to_owned());
        c.child(
            w::text(ui, name)
                .nowrap()
                .line_height(LineHeight::Absolute(row_h))
                .style(Style::new().mono(true).text_size(Dp::Px(12.0)).foreground(ColorRole::Muted)),
        )
    });
    // The web's "|" glyphs, as a drawn rule (decoration, not text).
    let bar = |alpha: f32| {
        w::column(ui).width(BAR).padding(Insets { top: 16.0 + 6.0, end: 0.0, bottom: 6.0, start: 0.0 }).align(Align::Center).child(
            w::column(ui)
                .width(1.0)
                .height(strings as f32 * row_h - 12.0)
                .style(Style::new().background(accent.with_alpha(alpha))),
        )
    };
    let mut row = w::row(ui).child(names).child(bar(0.22));
    let mut grid = Vec::with_capacity(columns.len());
    for (i, col) in columns.iter().enumerate() {
        let number = text((i + 1).to_string(), 10.0, 16.0);
        let mut cells = w::column(ui).style(
            Style::new().radius(Dp::Px(4.0)).border(Color::TRANSPARENT).border_width(Dp::Px(1.0)),
        );
        let mut notes = Vec::with_capacity(strings);
        for s in 0..strings {
            let note = col.iter().find(|n| n.string == s as i32);
            let weak = note.and_then(|n| n.confidence).is_some_and(|c| c < 0.4);
            let shown = note.map_or_else(
                || "—".to_owned(),
                |n| format!("{}{}", n.fret, technique_letter(n.articulation)),
            );
            let own: ColorRef = if weak { danger.with_alpha(0.9).into() } else { ColorRole::Text.into() };
            let cell = text(shown, 14.0, row_h - 1.0).width(CELL - 2.0).style(
                Style::new().foreground(own).border_side(BorderEdge::Bottom, BorderSide::new(1.0, rule)),
            );
            if let Some(tip) = note.and_then(|n| tip_for(tr, n)) {
                w::tooltip(&cell, tip);
            }
            cells = cells.child(cell.clone());
            notes.push((cell, own));
        }
        row = row.child(w::column(ui).width(CELL).child(number.clone()).child(cells.clone()));
        grid.push(GridColumn { number, cells, notes });
    }
    let row = row.child(bar(0.25));
    let grid = Rc::new(grid);
    let n = grid.len();

    let scroller = w::column(ui).fill_width().scroll_x().padding(Insets::all(PAD));
    // Brings hit `i` into view when it nears an edge, a third in (the web's `scrollLeft`).
    let follow = {
        let (sc, ui) = (scroller.clone(), ui.clone());
        Rc::new(move |i: usize| {
            let Some(b) = sc.bounds() else { return };
            let off = ui.scroll_offset(sc.id());
            let left = PAD + NAME + BAR + i as f32 * CELL - off.x;
            if left < 35.0 || left > b.width() - 50.0 {
                sc.scroll_to_exact(Vec2::new((off.x + left - b.width() / 3.0).max(0.0), off.y));
            }
        })
    };
    // The sounding hit: lit in mint (`bg-mint/20 text-mint`).
    let lit_now = Cell::new(None::<usize>);
    let (g, f) = (grid.clone(), follow.clone());
    let scroller = scroller.bind(move || {
        let i = usize::try_from(cursor.get()).ok().filter(|i| *i < n);
        untrack(|| {
            let paint = |c: &GridColumn, lit: bool| {
                let _ = c.cells.clone().style(Style::new().background(if lit {
                    accent.with_alpha(0.2)
                } else {
                    Color::TRANSPARENT
                }));
                for (cell, own) in &c.notes {
                    let fg: ColorRef = if lit { accent.into() } else { *own };
                    let _ = cell.clone().style(Style::new().foreground(fg));
                }
            };
            if let Some(old) = lit_now.replace(i).and_then(|o| g.get(o)) {
                paint(old, false);
            }
            if let Some(i) = i {
                paint(&g[i], true);
                f(i);
            }
        });
    });
    // The phrase: its numbers in mint, the hits outside it faint (`opacity-30`).
    let g = grid.clone();
    let scroller = scroller.bind(move || {
        let (a, b) = (first(), last());
        untrack(|| {
            for (i, c) in g.iter().enumerate() {
                let inside = (a..=b).contains(&(i as i64 + 1));
                let _ = c.cells.clone().style(Style::new().opacity(if inside { 1.0 } else { 0.3 }));
                let _ = c.number.clone().style(Style::new().foreground(if inside {
                    ColorRole::Accent
                } else {
                    ColorRole::Muted
                }));
            }
        });
    });

    // The keyboard's hit, outlined while the grid has focus.
    let at = Signal::new(0usize);
    let focused = Signal::new(false);
    let shown_at = Cell::new(None::<usize>);
    let g = grid.clone();
    let row = row.bind(move || {
        let want = focused.get().then(|| at.get());
        untrack(|| {
            if let Some(old) = shown_at.replace(want).and_then(|o| g.get(o)) {
                let _ = old.cells.clone().style(Style::new().border(Color::TRANSPARENT));
            }
            if let Some(i) = want {
                let _ = g[i].cells.clone().style(Style::new().border(accent));
                follow(i);
            }
        });
    });
    let events = measures(columns, strings).into_iter().next().map(|m| m.events).unwrap_or_default();
    let (u2, cols) = (ui.clone(), columns.clone());
    let row = row
        .focusable(true)
        .on_focus_change(move |on| focused.set(on))
        .on_key(move |e| {
            if !e.pressed {
                return false;
            }
            let cur = at.get_untracked().unwrap_or(0);
            let next = match e.key {
                Key::ArrowRight => (cur + 1).min(n - 1),
                Key::ArrowLeft => cur.saturating_sub(1),
                Key::Home => 0,
                Key::End => n - 1,
                _ => return false,
            };
            at.set(next);
            true
        })
        .semantics(move || {
            let i = at.get().min(n - 1);
            let locale = u2.locale();
            let said: Vec<String> = (0..strings)
                .filter(|s| cols[i].iter().any(|x| x.string == *s as i32))
                .map(|s| describe_tab_note_in(&events[i], strings - 1 - s, strings, &locale))
                .collect();
            Semantics::new(Role::Grid)
                .label(label.clone())
                .value(format!("{} / {}: {}", i + 1, n, said.join(", ")))
                .action(Action::Focus)
        });
    scroller.child(row)
}
