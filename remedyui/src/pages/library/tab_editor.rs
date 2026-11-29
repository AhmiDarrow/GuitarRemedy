//! The tab editor (`components/TabEditor.tsx`): tempo, fretting zone, add and remove notes,
//! one-click clean-ups, a note table coloured by pitch confidence, the selected note's
//! fields, and a playable preview. Library opens it on Your tabs; the source-audio A/B strip
//! belongs to song import and is not part of it here.

use std::rc::Rc;

use guitar_core::score::{Articulation, TabScore};
use guitar_core::tab_edit::{
    CleanUpOptions, NotePatch, clean_up_score, delete_score_note, drop_low_confidence_notes, insert_score_note,
    keep_strongest_bars, lock_lead_mono, re_fret_score, set_score_tempo, update_score_note_tracked,
};
use guitar_core::theory::FretPositionPrefer;
use remedy_ui::El;
use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::core::{Color, Insets};
use remedy_ui::forms::{Decimal, NumberOptions, number_input};
use remedy_ui::layout::{Align, Length};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::style::{ColorRole, Dp, Style};
use remedy_ui::widgets::{self as w, Icon};

use crate::cx::Cx;
use crate::pages::practice::{MINT, icon_action};
use crate::view::{choice, linked, region, small, whole_number};
use crate::widgets::tab_view::{TabViewProps, tab_view};

/// Display strings, high e first (`STRING_LABELS`).
const STRING_LABELS: [&str; 6] = ["e", "B", "G", "D", "A", "E"];
const PREFERS: [FretPositionPrefer; 3] = [FretPositionPrefer::Auto, FretPositionPrefer::Open, FretPositionPrefer::Mid];
const ARTICULATIONS: [Articulation; 5] =
    [Articulation::None, Articulation::Bend, Articulation::Slide, Articulation::Hammer, Articulation::Pull];

/// The row tint for a pitch confidence (`confColor`).
fn conf_color(c: Option<f64>) -> Option<Color> {
    let c = c?;
    Some(if c >= 0.65 {
        MINT.with_alpha(0.22)
    } else if c >= 0.4 {
        Color::rgb8(232, 197, 71).with_alpha(0.18)
    } else {
        Color::rgb8(255, 107, 107).with_alpha(0.2)
    })
}

/// The mark of an articulation (`artLabel`).
fn art_label(a: Option<Articulation>) -> &'static str {
    match a {
        Some(Articulation::Bend) => "b",
        Some(Articulation::Slide) => "/",
        Some(Articulation::Hammer) => "h",
        Some(Articulation::Pull) => "p",
        _ => "",
    }
}

/// What the editor is handed.
pub struct EditorProps {
    pub title: Option<String>,
    /// The open strings, low E first, the notes are fretted on.
    pub tuning: [i32; 6],
    pub on_save: Rc<dyn Fn(TabScore)>,
    pub on_cancel: Option<Rc<dyn Fn()>>,
}

/// A decimal field from `min` up in steps of `step`, writing finished values only.
fn decimal_field(
    cx: &Cx,
    label: String,
    min: f64,
    step: f64,
    read: impl Fn() -> f64 + 'static,
    write: impl Fn(f64) + 'static,
) -> El {
    let ui = &cx.ui;
    let holder = w::column(ui).fill_width();
    let to = |v: f64| Decimal::from_f64(v, 3).unwrap_or(Decimal::ZERO);
    let value = linked(&holder, move || to(read()), move |d: Decimal| write(d.to_f64()));
    let options = NumberOptions::range(to(min), Decimal::from_int(100_000), to(step), 3).min_fraction_digits(0);
    holder.child(w::field(ui, label.clone(), number_input(ui, label, value, options)))
}

/// The editor.
pub fn tab_editor(cx: &Cx, score: &TabScore, props: EditorProps) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let tuning = props.tuning;
    let draft = Signal::new(score.clone());
    let version = Signal::new(0u64);
    let selected = Signal::new(0usize);
    let prefer = Signal::new(score.prefer_position.unwrap_or_default());
    let change = move |f: &dyn Fn(&TabScore) -> TabScore| {
        let next = draft.with_untracked(|d| f(d)).unwrap_or_default();
        draft.set(next);
        version.update(|v| *v += 1);
    };
    let count = move || draft.with(|d| d.notes.len());
    let safe = move || {
        let n = count();
        (n > 0).then(|| selected.get().min(n - 1))
    };

    // The toolbar.
    let title = props.title.clone();
    let heading = w::heading(ui, 3, match &title {
        Some(t) => format!("{}{}", tr.tx("Edit tab"), tr.fx(" · {title}", &[("title", t.clone())])),
        None => tr.tx("Edit tab"),
    })
    .grow(1.0)
    .layout(|l| l.min_width = Length::Px(0.0));
    let tempo = whole_number(ui, tr.tx("Tempo"), 30, 300, move || draft.with(|d| d.tempo.unwrap_or(100.0)), move |n| {
        change(&|s| set_score_tempo(s, n))
    })
    .width(96.0);
    let position = choice(
        ui,
        tr.tx("Position"),
        vec![tr.tx("Auto"), tr.tx("Open (0–5)"), tr.tx("Mid (5–7)")],
        move || PREFERS.iter().position(|p| *p == prefer.get()).unwrap_or(0),
        move |i| {
            let p = PREFERS[i.min(2)];
            prefer.set(p);
            change(&|s| re_fret_score(s, p, &tuning));
        },
    )
    .width(144.0);
    let tool = |glyph: Icon, label: &'static str, hint: Option<&'static str>, run: Rc<dyn Fn()>| {
        let b = icon_action(ui, move || glyph, move || tr.tx(label), || false, move || run())
            .disabled(move || count() == 0);
        if let Some(h) = hint {
            w::tooltip(&b, tr.tx(h));
        }
        b
    };
    let add = icon_action(ui, || Icon::Plus, move || tr.tx("Note"), || false, move || {
        let n = count();
        change(&|s| insert_score_note(s, &NotePatch::default(), &tuning));
        selected.set(n);
    });
    let clean = tool(
        Icon::Refresh,
        "Clean up",
        Some("Drop ghosts, quantize, merge, re-fret"),
        Rc::new(move || {
            let p = prefer.get_untracked().unwrap_or_default();
            change(&|s| clean_up_score(s, &CleanUpOptions { prefer_position: Some(p), ..Default::default() }, &tuning));
            selected.set(0);
        }),
    );
    let lead = tool(
        Icon::Pin,
        "Lock lead",
        Some("Force single lead line (highest conf per onset)"),
        Rc::new(move || {
            change(&|s| lock_lead_mono(s, 0.08, &tuning));
            selected.set(0);
        }),
    );
    let weak = tool(
        Icon::Minus,
        "Weak notes",
        Some("Drop low-confidence notes"),
        Rc::new(move || {
            change(&|s| drop_low_confidence_notes(s, 0.38, &tuning));
            selected.set(0);
        }),
    );
    let best = tool(
        Icon::Music,
        "Best bars",
        Some("Keep strongest 8 bars only"),
        Rc::new(move || {
            change(&|s| keep_strongest_bars(s, 8, 4.0, &tuning));
            selected.set(0);
        }),
    );
    let save = props.on_save.clone();
    let save = icon_action(ui, || Icon::Check, move || tr.tx("Save edits"), || true, move || {
        if let Ok(d) = draft.get_untracked() {
            save(d)
        }
    })
    .disabled(move || count() == 0);
    let mut bar = w::wrap(ui)
        .gap(u * 2.0)
        .align(Align::End)
        .fill_width()
        .child(w::icon(ui, Icon::Note, 16.0))
        .child(heading)
        .child(tempo)
        .child(position)
        .child(add)
        .child(clean)
        .child(lead)
        .child(weak)
        .child(best);
    if let Some(cancel) = props.on_cancel.clone() {
        bar = bar.child(icon_action(ui, || Icon::Close, move || tr.tx("Cancel"), || false, move || cancel()));
    }
    let bar = bar.child(save);

    let help = small(
        ui,
        [
            tr.tx("Fix frets, strings, beat time, and duration after convert. Row color = pitch confidence (mint strong · amber medium · red weak). Marks: "),
            "b".into(),
            tr.tx(" bend · "),
            "/".into(),
            tr.tx(" slide · "),
            "h".into(),
            tr.tx(" hammer · "),
            "p".into(),
            tr.tx(" pull. "),
            tr.tx("Lock lead"),
            " ".into(),
            tr.tx("forces mono; "),
            tr.tx("Clean up"),
            tr.tx(" snaps timing and re-frets."),
        ]
        .concat(),
    );

    // The note table.
    let widths = [36.0, 36.0, 44.0, 36.0, 56.0, 56.0, 48.0, 48.0, 40.0];
    let cell = move |ui: &remedy_ui::Ui, text: String, i: usize, color: ColorRole| {
        w::text(ui, text)
            .style(Style::new().mono(true).text_size(Dp::Px(12.0)).foreground(color))
            .width(widths[i])
            .layout(|l| l.shrink = 0.0)
    };
    let heads = ["#", "Str", "Fret", "Art", "Beat", "Dur", "MIDI", "Conf"];
    let header = heads.iter().enumerate().fold(
        w::row(ui).padding(Insets::symmetric(u * 2.0, u * 2.0)).gap(0.0),
        |row, (i, h)| row.child(cell(ui, tr.tx(h), i, ColorRole::Muted)),
    );
    let c = cx.clone();
    let rows = region(ui, move || (version.get(), safe()), move |&(_, current)| {
        let (ui, tr) = (&c.ui, c.tr);
        let notes = draft.with_untracked(|d| d.notes.clone()).unwrap_or_default();
        if notes.is_empty() {
            return w::column(ui)
                .padding(Insets::all(u * 4.0))
                .child(small(ui, tr.tx("No notes — add one to start editing.")));
        }
        notes.iter().enumerate().fold(w::column(ui).fill_width(), |col, (i, n)| {
            let on = current == Some(i);
            let midi = n.midi.map_or("—".to_owned(), |m| m.to_string());
            let conf = n.confidence.map_or("—".to_owned(), |c| format!("{c:.2}"));
            let label = format!(
                "{} {} {} {} {} {:.2} {:.2}",
                i + 1,
                STRING_LABELS.get(n.string as usize).copied().unwrap_or("?"),
                tr.tx("Fret"),
                n.fret,
                art_label(n.articulation),
                n.time,
                n.duration
            );
            let pick = ui
                .el("button")
                .variant("quiet")
                .row()
                .align(Align::Center)
                .gap(0.0)
                .padding(Insets::symmetric(u * 2.0, 0.0))
                // Muted grey falls short of contrast on the weak rows' tint: full text colour.
                .child(cell(ui, (i + 1).to_string(), 0, ColorRole::Text))
                .child(cell(
                    ui,
                    STRING_LABELS.get(n.string as usize).map_or(n.string.to_string(), |s| (*s).to_owned()),
                    1,
                    ColorRole::Text,
                ))
                .child(cell(ui, n.fret.to_string(), 2, ColorRole::Accent))
                .child(cell(ui, art_label(n.articulation).to_owned(), 3, ColorRole::Warn))
                .child(cell(ui, format!("{:.2}", n.time), 4, ColorRole::Text))
                .child(cell(ui, format!("{:.2}", n.duration), 5, ColorRole::Text))
                .child(cell(ui, midi, 6, ColorRole::Text))
                .child(cell(ui, conf, 7, ColorRole::Text))
                .on_click(move || selected.set(i))
                .semantics(Semantics::new(Role::Button).label(label).checked(on).action(Action::Click));
            let del = w::icon_button(ui, Icon::Trash, tr.fx("Delete note {n}", &[("n", (i + 1).to_string())]), move || {
                change(&|s| delete_score_note(s, i, &tuning));
                selected.update(|sel| *sel = if *sel >= i { sel.saturating_sub(1) } else { *sel });
            });
            let tint = if on { Some(MINT.with_alpha(0.1)) } else { conf_color(n.confidence) };
            let row = w::row(ui).align(Align::Center).child(pick).child(del);
            let row = match tint {
                Some(t) => row.style(Style::new().background(t)),
                None => row,
            };
            col.child(row)
        })
    });
    let table = w::column(ui)
        .fill_width()
        .style(Style::new().border(ColorRole::Line).radius(Dp::Px(12.0)))
        .clip()
        .child(w::column(ui).scroll_x().fill_width().child(w::column(ui).child(header).child(
            w::scroll(ui).layout(|l| l.max_height = Length::Px(224.0)).child(rows),
        )));

    // The selected note.
    let c = cx.clone();
    let fields = region(ui, safe, move |&current| {
        let (ui, tr) = (&c.ui, c.tr);
        let Some(i) = current else {
            return small(ui, tr.tx("Select or add a note."));
        };
        let patch = move |p: NotePatch| {
            let (next, at) = draft.with_untracked(|d| update_score_note_tracked(d, i, &p, &tuning)).unwrap();
            draft.set(next);
            version.update(|v| *v += 1);
            selected.set(at);
        };
        let note = move || draft.with(|d| d.notes.get(i).cloned().unwrap_or_default());
        let roles = |i: usize| match i {
            0 => tr.tx("high"),
            5 => tr.tx("low"),
            _ => tr.tx("mid"),
        };
        let strings =
            STRING_LABELS.iter().enumerate().map(|(i, l)| format!("{l}{}", tr.fx(" ({role})", &[("role", roles(i))]))).collect();
        let arts = vec![tr.tx("None"), tr.tx("Bend"), tr.tx("Slide"), tr.tx("Hammer-on"), tr.tx("Pull-off")];
        let p1 = patch;
        w::column(ui)
            .gap(u * 3.0)
            .fill_width()
            .child(choice(ui, tr.tx("String"), strings, move || note().string.clamp(0, 5) as usize, move |s| {
                p1(NotePatch { string: Some(s as i32), ..Default::default() })
            }))
            .child(whole_number(ui, tr.tx("Fret"), 0, 24, move || f64::from(note().fret), move |f| {
                patch(NotePatch { fret: Some(f as i32), ..Default::default() })
            }))
            .child(decimal_field(&c, tr.tx("Start beat"), 0.0, 0.25, move || note().time, move |t| {
                patch(NotePatch { time: Some(t), ..Default::default() })
            }))
            .child(decimal_field(&c, tr.tx("Duration (beats)"), 0.05, 0.25, move || note().duration, move |d| {
                patch(NotePatch { duration: Some(d), ..Default::default() })
            }))
            .child(choice(
                ui,
                tr.tx("Articulation"),
                arts,
                move || ARTICULATIONS.iter().position(|a| Some(*a) == note().articulation).unwrap_or(0),
                move |a| patch(NotePatch { articulation: Some(ARTICULATIONS[a.min(4)]), ..Default::default() }),
            ))
    });
    let side = w::column(ui)
        .gap(u * 3.0)
        .padding(Insets::all(u * 3.0))
        .style(Style::new().border(ColorRole::Line).radius(Dp::Px(12.0)))
        .child(w::heading(ui, 3, tr.tx("Selected note")))
        .child(fields);
    let body = w::wrap(ui).gap(u * 4.0).align(Align::Start).fill_width().child(table.grow(1.0).layout(|l| {
        l.min_width = Length::Px(280.0);
        l.basis = Length::Px(0.0);
    }));
    let body = body.child(side.layout(|l| {
        l.width = Length::Auto;
        l.min_width = Length::Px(220.0);
        l.grow = 1.0;
        l.max_width = Length::Px(420.0);
    }));

    // The preview, played as it stands.
    let c = cx.clone();
    let preview_title = title.clone();
    let preview = region(ui, move || version.get(), move |_| {
        let score = draft.with_untracked(Clone::clone).unwrap_or_default();
        let title = preview_title.clone().or_else(|| score.title.clone());
        tab_view(&c, &score, TabViewProps { title, ..Default::default() })
    });

    let editor = crate::view::accented(crate::view::card(ui)).gap(u * 4.0).child(bar).child(help).child(body);
    w::column(ui)
        .gap(u * 4.0)
        .fill_width()
        .child(editor)
        .child(w::column(ui).gap(u * 2.0).fill_width().child(w::heading(ui, 3, tr.tx("Preview"))).child(preview))
        .bind(move || {
            // Keep the selection on a note that exists.
            let n = count();
            untrack(|| {
                if n > 0 && selected.get_untracked().unwrap_or(0) >= n {
                    selected.set(n - 1);
                }
            });
        })
}
