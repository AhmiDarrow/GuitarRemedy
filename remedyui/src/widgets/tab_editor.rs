//! The tab editor (`components/TabEditor.tsx`), shared by Upload and Library: fix strings,
//! frets, timing and articulation after a convert, clean the draft up in one click, compare
//! with the source recording (when there is one), and save the edits back.

use std::rc::Rc;
use std::sync::Arc;

use guitar_core::score::{Articulation, TabNote, TabScore};
use guitar_core::tab_edit::{
    CleanUpOptions, NotePatch, clean_up_score, delete_score_note, drop_low_confidence_notes, insert_score_note,
    keep_strongest_bars, lock_lead_mono, re_fret_score, set_score_tempo, update_score_note_tracked,
};
use guitar_core::theory::FretPositionPrefer;
use remedy_ui::El;
use remedy_ui::core::{Color, Insets};
use remedy_ui::data::{Column, TableState, table};
use remedy_ui::forms::{Decimal, NumberOptions, number_input};
use remedy_ui::layout::{Align, Length};
use remedy_ui::playback::{MediaBytes, MediaSource, PlaybackState, Player, PlayerOptions, player};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::style::{ColorRole, Style};
use remedy_ui::view::RichText;
use remedy_ui::widgets::{self as w, Icon};

use crate::pages::upload::{icon_button_with_label, mono, rich_label, strong_accent, two_columns};
use crate::cx::Cx;
use crate::view::{choice, eyebrow, linked, small, visible_when};
use crate::widgets::tab_view::{TabViewProps, tab_view};

/// String names, display order (0 = high e).
const STRING_LABELS: [&str; 6] = ["e", "B", "G", "D", "A", "E"];
const POSITIONS: [FretPositionPrefer; 3] = [FretPositionPrefer::Auto, FretPositionPrefer::Open, FretPositionPrefer::Mid];
const ARTICULATIONS: [Articulation; 5] =
    [Articulation::None, Articulation::Bend, Articulation::Slide, Articulation::Hammer, Articulation::Pull];

/// A note table cell's text from its row.
type CellText = Rc<dyn Fn(&(usize, TabNote)) -> String>;

/// What the editor is handed.
pub struct EditorProps {
    pub score: TabScore,
    pub title: String,
    /// The open strings, low E first, the notes are fretted on.
    pub tuning: [i32; 6],
    /// The uploaded recording, for A/B listening under the tab.
    pub source: Option<(String, Arc<[u8]>)>,
    pub on_save: Rc<dyn Fn(TabScore)>,
    pub on_cancel: Rc<dyn Fn()>,
}

/// Row colour by pitch confidence (`confColor`).
fn conf_color(c: Option<f64>) -> Option<Color> {
    let c = c?;
    Some(if c >= 0.65 {
        Color::rgba8(93, 255, 176, 56)
    } else if c >= 0.4 {
        Color::rgba8(232, 197, 71, 46)
    } else {
        Color::rgba8(255, 107, 107, 51)
    })
}

/// The mark shown for an articulation (`artLabel`).
fn art_label(a: Option<Articulation>) -> &'static str {
    match a {
        Some(Articulation::Bend) => "b",
        Some(Articulation::Slide) => "/",
        Some(Articulation::Hammer) => "h",
        Some(Articulation::Pull) => "p",
        _ => "",
    }
}

fn fixed(x: f64) -> String {
    format!("{x:.2}")
}

/// The editor. `cx.hold("unsaved-tab")` while the draft differs from what it was given.
pub fn tab_editor(cx: &Cx, props: EditorProps) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let tuning = props.tuning;
    let initial = props.score.clone();
    let start_pos = POSITIONS.iter().position(|p| Some(*p) == initial.prefer_position).unwrap_or(0);
    let draft = Signal::new(initial.clone());
    let version = Signal::new(0u64);
    let selected = Signal::new(0usize);
    let prefer = Signal::new(start_pos);
    let set_draft = move |next: TabScore| {
        draft.set(next);
        version.update(|v| *v += 1);
    };
    let count = move || draft.with(|d| d.notes.len());
    // `safeIndex`: the selection kept inside the list.
    let current_index = move || {
        let n = count();
        (n > 0).then(|| selected.get().min(n - 1))
    };
    let current = move || current_index().and_then(|i| draft.with(|d| d.notes.get(i).cloned()));
    let patch = move |p: NotePatch| {
        let Some(i) = untrack(current_index) else { return };
        let (next, at) = draft.with_untracked(|d| update_score_note_tracked(d, i, &p, &tuning)).unwrap();
        set_draft(next);
        selected.set(at);
    };
    // A transform of the whole draft that starts the selection over.
    let transform = move |f: Rc<dyn Fn(&TabScore) -> TabScore>| {
        let next = draft.with_untracked(|d| f(d)).unwrap();
        set_draft(next);
        selected.set(0);
    };

    // The header: title, tempo, position and the actions.
    let tempo_holder = w::row(ui).gap(u * 2.0).align(Align::Center);
    let tempo = linked(
        &tempo_holder,
        move || Decimal::from_int(draft.with(|d| d.tempo.unwrap_or(100.0)).round() as i64),
        move |v: Decimal| {
            let t = v.to_f64();
            if draft.with_untracked(|d| d.tempo != Some(t)).unwrap_or(false) {
                let next = draft.with_untracked(|d| set_score_tempo(d, t)).unwrap();
                set_draft(next);
            }
        },
    );
    let tempo_field = tempo_holder.child(small(ui, tr.tx("Tempo"))).child(
        number_input(
            ui,
            tr.tx("Tempo"),
            tempo,
            NumberOptions::range(Decimal::from_int(30), Decimal::from_int(300), Decimal::ONE, 0),
        )
        .layout(|l| l.width = Length::Px(88.0)),
    );
    let position = choice(
        ui,
        tr.tx("Position"),
        vec![tr.tx("Auto"), tr.tx("Open (0–5)"), tr.tx("Mid (5–7)")],
        move || prefer.get(),
        move |i| {
            prefer.set(i);
            let p = POSITIONS[i.min(2)];
            transform(Rc::new(move |d: &TabScore| re_fret_score(d, p, &tuning)));
        },
    )
    .layout(|l| l.width = Length::Px(150.0));
    let empty = move || count() == 0;
    let tool = |glyph: Icon, label: &'static str, hint: Option<&'static str>, f: Rc<dyn Fn(&TabScore) -> TabScore>| {
        let b = icon_button_with_label(ui, glyph, tr.tx(label), move || transform(f.clone())).disabled(empty);
        if let Some(h) = hint {
            w::tooltip(&b, tr.tx(h));
        }
        b
    };
    let add = icon_button_with_label(ui, Icon::Plus, tr.tx("Note"), move || {
        let n = untrack(count);
        let next = draft.with_untracked(|d| insert_score_note(d, &NotePatch::default(), &tuning)).unwrap();
        set_draft(next);
        selected.set(n);
    });
    let on_cancel = props.on_cancel.clone();
    let on_save = props.on_save.clone();
    let save = icon_button_with_label(ui, Icon::Check, tr.tx("Save edits"), move || {
        on_save(draft.get_untracked().unwrap_or_default());
    })
    .variant("primary")
    .disabled(empty);
    let header = w::wrap(ui)
        .gap(u * 2.0)
        .align(Align::Center)
        .fill_width()
        .child(w::icon(ui, Icon::Note, ui.theme().type_scale.body))
        .child(
            w::heading(
                ui,
                3,
                format!(
                    "{}{}",
                    tr.tx("Edit tab"),
                    if props.title.is_empty() {
                        String::new()
                    } else {
                        tr.fx(" · {title}", &[("title", props.title.clone())])
                    }
                ),
            )
            // `font-display font-semibold text-sm`.
            .style(remedy_ui::style::Style::new().heading(true).text_size(remedy_ui::style::Dp::Px(14.0)).weight(600.0))
            .grow(1.0),
        )
        .child(tempo_field)
        .child(position)
        .child(add)
        .child(tool(
            Icon::Star,
            "Clean up",
            Some("Drop ghosts, quantize, merge, re-fret"),
            Rc::new(move |d: &TabScore| {
                let opts = CleanUpOptions {
                    prefer_position: Some(POSITIONS[untrack(|| prefer.get()).min(2)]),
                    ..CleanUpOptions::default()
                };
                clean_up_score(d, &opts, &tuning)
            }),
        ))
        .child(tool(
            Icon::Music,
            "Lock lead",
            Some("Force single lead line (highest conf per onset)"),
            Rc::new(move |d: &TabScore| lock_lead_mono(d, 0.08, &tuning)),
        ))
        .child(tool(
            Icon::Minus,
            "Weak notes",
            Some("Drop low-confidence notes"),
            Rc::new(move |d: &TabScore| drop_low_confidence_notes(d, 0.38, &tuning)),
        ))
        .child(tool(
            Icon::ListNumber,
            "Best bars",
            Some("Keep strongest 8 bars only"),
            Rc::new(move |d: &TabScore| keep_strongest_bars(d, 8, 4.0, &tuning)),
        ))
        .child(icon_button_with_label(ui, Icon::Close, tr.tx("Cancel"), move || on_cancel()))
        .child(save);

    let help = rich_label(
        ui,
        RichText::new()
            .text(&tr.tx("Fix frets, strings, beat time, and duration after convert. Row color = pitch confidence (mint strong · amber medium · red weak). Marks: "))
            .styled("b", mono(ui))
            .text(&tr.tx(" bend · "))
            .styled("/", mono(ui))
            .text(&tr.tx(" slide · "))
            .styled("h", mono(ui))
            .text(&tr.tx(" hammer · "))
            .styled("p", mono(ui))
            .text(&tr.tx(" pull. "))
            .styled(&tr.tx("Lock lead"), strong_accent(ui))
            .text(" ")
            .text(&tr.tx("forces mono; "))
            .styled(&tr.tx("Clean up"), strong_accent(ui))
            .text(&tr.tx(" snaps timing and re-frets.")),
    )
    .variant("small");

    // A/B with the recording.
    let ab = props.source.clone().map(|(name, bytes)| {
        let host = cx.audio.host();
        let player_state = Signal::new(PlaybackState::Paused);
        let source = MediaSource::Bytes(MediaBytes { data: bytes, name });
        let p = match host {
            Some(h) => Player::open(ui, h, source, PlayerOptions::default()),
            None => Player::open_platform(ui, source, PlayerOptions::default()),
        };
        let p2 = p.clone();
        let scrub = w::button(ui, tr.tx("Scrub to note"), move || {
            let Some(n) = untrack(current) else { return };
            let bpm = draft.with_untracked(|d| d.tempo.filter(|t| *t > 0.0).unwrap_or(100.0)).unwrap_or(100.0);
            let sec = (n.time * 60.0 / bpm).max(0.0);
            p2.seek(std::time::Duration::from_secs_f64(sec));
            p2.play();
        })
        .disabled(move || current().is_none());
        w::tooltip(&scrub, tr.tx("Jump source audio to selected note beat"));
        let (p3, c) = (p.clone(), cx.clone());
        let playing = move || player_state.get() == PlaybackState::Playing;
        let box_ = w::card(ui)
            .gap(u * 2.0)
            .padding(Insets::all(u * 3.0))
            .fill_width()
            .child(
                w::wrap(ui)
                    .gap(u * 2.0)
                    .align(Align::Center)
                    .child(w::icon(ui, Icon::Headphones, ui.theme().type_scale.small))
                    .child(w::text(ui, tr.tx("A/B original audio")).style(Style::new().weight(600.0)))
                    .child(scrub)
                    .child(small(ui, tr.tx("Play the recording under the tab — ear is the final check."))),
            )
            .child(player(ui, &p, tr.tx("A/B original audio")))
            .child(visible_when(
                small(ui, tr.tx("Source playing — compare with tab preview below.")).style(
                    Style::new().foreground(ColorRole::Accent),
                ),
                playing,
            ));
        // The player's state, the hold while it sounds, and a pause when the app is put away.
        let left = c.left;
        let seen = std::cell::Cell::new(untrack(|| left.get()));
        let p4 = p3.clone();
        box_.bind(move || {
            let st = p3.state();
            player_state.set(st);
            c.hold("source-audio", st == PlaybackState::Playing);
        })
        .bind(move || {
            if seen.replace(left.get()) != left.get() {
                untrack(|| p4.pause());
            }
        })
    });

    // The notes.
    let rows: Signal<Vec<(usize, TabNote)>> = Signal::new(Vec::new());
    let state: TableState<usize> = TableState::new(false);
    let sel = state.selection.clone();
    let cell = move |text: CellText, accent: bool| {
        move |ui: &remedy_ui::Ui, row: &(usize, TabNote)| {
            let (i, conf) = (row.0, row.1.confidence);
            let t = w::text(ui, text(row)).data_text().nowrap();
            let t = if accent { t.style(Style::new().foreground(ColorRole::Accent)) } else { t };
            let el = w::row(ui).fill_width().padding(Insets::symmetric(0.0, u)).child(t);
            el.clone().bind(move || {
                let tint = if current_index() == Some(i) { None } else { conf_color(conf) };
                let _ = el.clone().style(match tint {
                    Some(c) => Style::new().background(c),
                    None => Style::new().background(Color::TRANSPARENT),
                });
            })
        }
    };
    let columns = vec![
        Column::new("n", tr.tx("#"), 44.0, cell(Rc::new(|r| (r.0 + 1).to_string()), false)),
        Column::new(
            "str",
            tr.tx("Str"),
            48.0,
            cell(
                Rc::new(|r| {
                    STRING_LABELS.get(r.1.string as usize).map_or_else(|| r.1.string.to_string(), |s| (*s).into())
                }),
                false,
            ),
        ),
        Column::new("fret", tr.tx("Fret"), 52.0, cell(Rc::new(|r| r.1.fret.to_string()), true)),
        Column::new("art", tr.tx("Art"), 44.0, cell(Rc::new(|r| art_label(r.1.articulation).into()), false)),
        Column::new("beat", tr.tx("Beat"), 60.0, cell(Rc::new(|r| fixed(r.1.time)), false)),
        Column::new("dur", tr.tx("Dur"), 56.0, cell(Rc::new(|r| fixed(r.1.duration)), false)),
        Column::new(
            "midi",
            tr.tx("MIDI"),
            56.0,
            cell(Rc::new(|r| r.1.midi.map_or_else(|| "—".into(), |m| m.to_string())), false),
        ),
        Column::new(
            "conf",
            tr.tx("Conf"),
            56.0,
            cell(Rc::new(|r| r.1.confidence.map_or_else(|| "—".into(), fixed)), false),
        ),
        Column::new("del", tr.tx("Delete"), 52.0, move |ui, row: &(usize, TabNote)| {
            let i = row.0;
            w::icon_button(ui, Icon::Trash, tr.fx("Delete note {n}", &[("n", (i + 1).to_string())]), move || {
                let next = draft.with_untracked(|d| delete_score_note(d, i, &tuning)).unwrap();
                set_draft(next);
                selected.update(|sel| *sel = if *sel >= i { sel.saturating_sub(1) } else { *sel });
            })
        }),
    ];
    let list = table(ui, tr.tx("Edit tab"), rows, |r: &(usize, TabNote)| r.0, columns, &state, move |&k| {
        selected.set(k)
    })
    .layout(|l| l.height = Length::Px(224.0));
    let empty_line = visible_when(muted_line(ui, tr.tx("No notes — add one to start editing.")), empty);
    let list = w::column(ui)
        .gap(u * 2.0)
        .fill_width()
        .child(list)
        .child(empty_line)
        .bind(move || {
            let notes = draft.with(|d| d.notes.clone());
            untrack(|| rows.set(notes.into_iter().enumerate().collect()));
        })
        .bind(move || {
            // The table's selection and the editor's follow each other.
            let picked = sel.selected.with(|v| v.first().copied());
            if let Some(k) = picked
                && untrack(|| selected.get()) != k
            {
                untrack(|| selected.set(k));
            }
        })
        .bind({
            let sel = state.selection.clone();
            move || {
                if let Some(i) = current_index()
                    && untrack(|| sel.selected.with(|v| v.first().copied())) != Some(i)
                {
                    untrack(|| sel.select_only(i));
                }
            }
        });

    // The selected note.
    let note_panel = w::card(ui)
        .gap(u * 3.0)
        .padding(Insets::all(u * 3.0))
        .fill_width()
        .child(eyebrow(ui, tr.tx("Selected note")));
    let note_fields = note_fields(cx, current, patch);
    let note_panel = note_panel
        .child(visible_when(note_fields, move || current_index().is_some()))
        .child(visible_when(small(ui, tr.tx("Select or add a note.")), move || current_index().is_none()));

    let grid = two_columns(ui, list, note_panel, 220.0);

    // The preview.
    let c = cx.clone();
    let title = props.title.clone();
    let preview = crate::view::region(ui, move || version.get(), move |_| {
        let score = draft.get_untracked().unwrap_or_default();
        let shown = if title.is_empty() { score.title.clone() } else { Some(title.clone()) };
        tab_view(&c, &score, TabViewProps { title: shown, ..TabViewProps::default() })
    });

    // Held while the draft differs from what the editor was given.
    let c = cx.clone();
    let editor = crate::view::accented(crate::view::card(ui))
        .child(header)
        .child(help)
        .children(ab)
        .child(grid);
    w::column(ui)
        .gap(u * 4.0)
        .fill_width()
        .child(editor)
        .child(eyebrow(ui, tr.tx("Preview")))
        .child(preview)
        .bind(move || {
            let dirty = draft.with(|d| *d != initial);
            c.hold("unsaved-tab", dirty);
        })
        .on_removed({
            let c = cx.clone();
            move || {
                c.hold("unsaved-tab", false);
                c.hold("source-audio", false);
            }
        })
}

fn muted_line(ui: &remedy_ui::Ui, text: String) -> El {
    crate::view::muted(ui, text).padding(Insets::all(ui.theme().spacing.unit * 4.0))
}

/// String, fret, start, length and articulation of the selected note, each following it.
fn note_fields(
    cx: &Cx,
    current: impl Fn() -> Option<TabNote> + Copy + 'static,
    patch: impl Fn(NotePatch) + Copy + 'static,
) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let holder = w::column(ui).gap(u * 3.0).fill_width();
    let role = |i: usize| match i {
        0 => tr.tx("high"),
        5 => tr.tx("low"),
        _ => tr.tx("mid"),
    };
    let strings = STRING_LABELS
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{l}{}", tr.fx(" ({role})", &[("role", role(i))])))
        .collect();
    let string = choice(
        ui,
        tr.tx("String"),
        strings,
        move || current().map_or(0, |n| n.string.clamp(0, 5) as usize),
        move |i| {
            if untrack(current).is_some_and(|n| n.string != i as i32) {
                patch(NotePatch { string: Some(i as i32), ..NotePatch::default() });
            }
        },
    );
    let number = |label: String,
                  options: NumberOptions,
                  read: Rc<dyn Fn(&TabNote) -> f64>,
                  write: Rc<dyn Fn(f64) -> NotePatch>| {
        let field = w::column(ui).fill_width();
        let r = read.clone();
        let value = linked(
            &field,
            move || {
                let v = current().map_or(0.0, |n| r(&n));
                Decimal::from_f64(v, options.precision).unwrap_or(Decimal::ZERO)
            },
            move |d: Decimal| {
                let v = d.to_f64();
                if untrack(current).is_some_and(|n| (read(&n) - v).abs() > 1e-9) {
                    patch(write(v));
                }
            },
        );
        field.child(w::field(ui, label.clone(), number_input(ui, label, value, options)))
    };
    let fret = number(
        tr.tx("Fret"),
        NumberOptions::range(Decimal::ZERO, Decimal::from_int(24), Decimal::ONE, 0),
        Rc::new(|n| f64::from(n.fret)),
        Rc::new(|v| NotePatch { fret: Some(v.round() as i32), ..NotePatch::default() }),
    );
    let quarter = Decimal::new(25, 2).unwrap_or(Decimal::ONE);
    let start = number(
        tr.tx("Start beat"),
        NumberOptions::default()
            .min(Decimal::ZERO)
            .step(quarter)
            .precision(4)
            .min_fraction_digits(0),
        Rc::new(|n| n.time),
        Rc::new(|v| NotePatch { time: Some(v), ..NotePatch::default() }),
    );
    let length = number(
        tr.tx("Duration (beats)"),
        NumberOptions::default()
            .min(Decimal::new(5, 2).unwrap_or(Decimal::ZERO))
            .step(quarter)
            .precision(4)
            .min_fraction_digits(0),
        Rc::new(|n| n.duration),
        Rc::new(|v| NotePatch { duration: Some(v), ..NotePatch::default() }),
    );
    let art = choice(
        ui,
        tr.tx("Articulation"),
        vec![tr.tx("None"), tr.tx("Bend"), tr.tx("Slide"), tr.tx("Hammer-on"), tr.tx("Pull-off")],
        move || {
            let a = current().and_then(|n| n.articulation).unwrap_or_default();
            ARTICULATIONS.iter().position(|x| *x == a).unwrap_or(0)
        },
        move |i| {
            let a = ARTICULATIONS[i.min(4)];
            if untrack(current).is_some_and(|n| n.articulation.unwrap_or_default() != a) {
                patch(NotePatch { articulation: Some(a), ..NotePatch::default() });
            }
        },
    );
    holder.child(string).child(fret).child(start).child(length).child(art)
}
