//! The scale fretboard (`components/Fretboard.tsx`), drawn as the web draws it: a row per
//! string (36 px, 44 px from `md`), a column per fret with wires, inlays and the nut, every
//! note of the scale on a round mint dot (degrees or names), roots in lime, an optional
//! five-fret box, the notes sounding now lit and the rest faded, and a tap that plays the note.
//! Each fret is a button named as the web names it ("A fret 5", "Empty fret 1").

use std::rc::Rc;

use guitar_core::app_store::NoteSpelling;
use guitar_core::theory::{ScaleDef, degree_of, pitch_class};
use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::core::{Color, Insets};
use remedy_ui::layout::{Align, Justify, Length, Position};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::style::{
    BorderEdge, BorderSide, ColorRole, Dp, Gradient, GradientStop, LineHeight, Shadow, Style, TextAlign,
};
use remedy_ui::widgets as w;
use remedy_ui::{El, Ui};

use crate::cx::Cx;
use crate::present;
use crate::shell::WIDE;
use crate::view::region;
use crate::widgets::spell_pitch_class;

/// Frets shown, as the web app shows them.
pub const FRETS: u32 = 15;

/// Frets with one inlay, and the octave's two.
const SINGLE: [u32; 5] = [3, 5, 7, 9, 15];
const DOUBLE: u32 = 12;
/// The open-string names' column (`w-10`).
const NAMES: f32 = 40.0;

/// What the fretboard shows.
#[derive(Clone)]
pub struct FretboardProps {
    pub scale: &'static ScaleDef,
    /// The root's pitch class.
    pub root: i32,
    /// The first fret of a five-fret box, if one is shown.
    pub position: Option<u32>,
    pub show_degrees: bool,
    /// Taps play the note.
    pub interactive: bool,
    /// Pitch classes sounding now (play-along): they light, and with
    /// `dim_inactive_while_playing` the other scale notes fade.
    pub active_pcs: Signal<Vec<u8>>,
    pub dim_inactive_while_playing: bool,
}

impl FretboardProps {
    pub fn new(scale: &'static ScaleDef, root: i32) -> FretboardProps {
        FretboardProps {
            scale,
            root,
            position: None,
            show_degrees: true,
            interactive: true,
            active_pcs: Signal::new(Vec::new()),
            dim_inactive_while_playing: true,
        }
    }
}

/// The pitch classes of `p`'s scale from its own intervals (a chord preview's tones, too).
fn scale_pcs(p: &FretboardProps) -> Vec<i32> {
    p.scale.intervals.iter().map(|i| pitch_class(p.root + i)).collect()
}

/// Whether `fret` is in the box (`inPosition`): every fret when there is none, and the nut.
fn in_box(position: Option<u32>, fret: u32) -> bool {
    position.is_none_or(|b| fret == 0 || (b..=b + 4).contains(&fret))
}

/// A dot's look: lit (sounding), root or plain, and how faint.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    lit: bool,
    root: bool,
    opacity: f32,
}

/// The look of a scale note at `fret` with pitch class `pc` while `active` sound
/// (`fret-dot-active`, `opacity-35` outside the box, `opacity-22` while others play).
fn look(p: &FretboardProps, pc: i32, fret: u32, active: &[u8]) -> Look {
    let lit = active.contains(&(pc as u8));
    let root = pc == pitch_class(p.root);
    let opacity = if lit {
        1.0
    } else if !active.is_empty() && p.dim_inactive_while_playing {
        0.22
    } else if !in_box(p.position, fret) {
        0.35
    } else {
        1.0
    };
    Look { lit, root, opacity }
}

fn rgba(hex: u32, a: f32) -> Color {
    Color::rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8).with_alpha(a)
}

/// A dot's box for `l`, `size` across (28 px, 32 from `md`; lit ones 125 %).
fn dot_style(l: Look, size: f32) -> Style {
    let (mint, lime) = (rgba(0x5dffb0, 1.0), rgba(0xc8f560, 1.0));
    let (bg, border, glow) = if l.lit {
        (lime, rgba(0xffffff, 1.0), Shadow::new(0.0, 0.0, 22.0, rgba(0xc8f560, 0.85)))
    } else if l.root {
        (lime, lime, Shadow::new(0.0, 0.0, 14.0, rgba(0xc8f560, 0.55)))
    } else {
        (mint, rgba(0x5dffb0, 0.8), Shadow::new(0.0, 0.0, 12.0, rgba(0x5dffb0, 0.4)))
    };
    Style::new()
        .background(bg)
        .border(border)
        .border_width(Dp::Px(if l.lit { 2.0 } else { 1.0 }))
        .shadow(glow)
        .opacity(l.opacity)
        .radius(Dp::Px(size / 2.0))
}

/// An element filling its parent behind the content (`absolute inset-0`).
fn overlay(el: El) -> El {
    el.layout(|l| {
        l.position = Position::Absolute;
        l.inset = Insets::all(0.0);
        l.width = Length::Percent(1.0);
        l.height = Length::Percent(1.0);
    })
}

/// A share of the row's width, as `flex-1` gives each fret.
fn share(el: El) -> El {
    el.grow(1.0).layout(|l| {
        l.basis = Length::Px(0.0);
        l.min_width = Length::Px(0.0);
    })
}

/// The wires, inlays, nut and box behind the strings (`pl-10`).
fn frets_behind(ui: &Ui, order: &[u32], position: Option<u32>, lefty: bool) -> El {
    let inlay = |a: f32| {
        w::column(ui).width(8.0).height(8.0).style(
            Style::new()
                .background(rgba(0xc8f560, a))
                .border(rgba(0x5dffb0, a + 0.05))
                .border_width(Dp::Px(1.0))
                .radius(Dp::Px(4.0)),
        )
    };
    let mut row = w::row(ui).padding(Insets { top: 0.0, end: 0.0, bottom: 0.0, start: NAMES });
    for &f in order {
        let mut cell = share(w::column(ui)).align(Align::Center).justify(Justify::Center).gap(12.0);
        if position.is_some_and(|b| f >= b && f <= b + 4) {
            cell = cell.style(Style::new().background(rgba(0x5dffb0, 0.05)));
        }
        // The wire on the nut's side of each fret; the nut itself in lime.
        let (wire_edge, nut_edge) =
            if lefty { (BorderEdge::End, BorderEdge::Start) } else { (BorderEdge::Start, BorderEdge::End) };
        cell = cell.style(if f == 0 {
            Style::new().border_side(nut_edge, BorderSide::new(3.0, rgba(0xc8f560, 0.8)))
        } else {
            Style::new().border_side(wire_edge, BorderSide::new(1.0, rgba(0x5dffb0, 0.22)))
        });
        if SINGLE.contains(&f) {
            cell = cell.child(inlay(0.25));
        } else if f == DOUBLE {
            cell = cell.child(inlay(0.3)).child(inlay(0.3));
        }
        row = row.child(cell);
    }
    overlay(row)
}

/// The fretboard, rebuilt when the tuning, the hand or the note names change in Profile.
pub fn fretboard(cx: &Cx, props: FretboardProps) -> El {
    let s = cx.s;
    let key = move || s.app.with(|a| (a.tuning(), a.lefty, a.note_spelling as u8));
    let c = cx.clone();
    region(&cx.ui, key, move |&(tuning, lefty, _)| {
        let (ui, tr) = (&c.ui, c.tr);
        let spelling: NoteSpelling = s.app.with_untracked(|a| a.note_spelling).unwrap_or_default();
        let p = props.clone();
        let pcs = scale_pcs(&p);
        let size = ui.clone();
        let wide = Rc::new(move || size.window_size().width >= WIDE);
        let order: Vec<u32> =
            if lefty { (0..=FRETS).rev().collect() } else { (0..=FRETS).collect() };
        // Rows in the tuning's order (low E on top, as the web draws it); a left hand turns
        // the neck over.
        let mut rows_order: Vec<usize> = (0..tuning.len()).collect();
        if lefty {
            rows_order.reverse();
        }

        // Fret numbers (`text-[10px] font-mono`): marked frets in mint, the box in lime.
        let mut numbers = w::row(ui).padding(Insets { top: 0.0, end: 0.0, bottom: 6.0, start: NAMES });
        for &f in &order {
            let color = if p.position.is_some_and(|b| f >= b && f <= b + 4) {
                rgba(0xc8f560, 0.9)
            } else if SINGLE.contains(&f) || f == DOUBLE {
                rgba(0x5dffb0, 0.7)
            } else {
                ui.theme().colors.muted
            };
            // The nut's number is an invisible "·" on the web: an empty cell here.
            if f == 0 {
                numbers = numbers.child(share(w::column(ui)));
                continue;
            }
            numbers = numbers.child(share(w::text(ui, f.to_string())).text_align(TextAlign::Center).style(
                Style::new()
                    .mono(true)
                    .text_size(Dp::Px(10.0))
                    .weight(if SINGLE.contains(&f) || f == DOUBLE { 600.0 } else { 400.0 })
                    .foreground(color),
            ));
        }

        let mut strings = w::column(ui).fill_width();
        let mut dots: Vec<(El, El, i32, u32)> = Vec::new();
        for &string in &rows_order {
            let open = tuning[string];
            let open_name = spell_pitch_class(pitch_class(open), NoteSpelling::Letters).to_owned();
            // Low strings heavier (`stringWeight`).
            let weight = 1.5 + (tuning.len() - 1 - string) as f32 * 0.35;
            let line = w::column(ui)
                .fill_width()
                .height(weight)
                .style(
                    Style::new()
                        .radius(Dp::Px(999.0))
                        .background_layers([Gradient::linear(
                            90.0,
                            [
                                GradientStop::new(rgba(0x5dffb0, 0.5)),
                                GradientStop::new(rgba(0xb8d4c4, 0.25)),
                                GradientStop::new(rgba(0x1a3a2c, 0.4)),
                            ],
                        )])
                        .shadow(Shadow::new(0.0, 0.0, 6.0, rgba(0x5dffb0, 0.12))),
                );
            let line = overlay(w::column(ui).justify(Justify::Center)).child(line);
            let mut cells = w::row(ui)
                .grow(1.0)
                .align(Align::Stretch)
                .layout(|l| l.height = Length::Percent(1.0))
                .child(line);
            for &fret in &order {
                let midi = open + fret as i32;
                let pc = pitch_class(midi);
                let note = spell_pitch_class(pc, spelling).to_owned();
                let in_scale = pcs.contains(&pc);
                let mut cell = share(ui.el("button").variant("quiet"))
                    .padding(Insets::all(0.0))
                    .align(Align::Center)
                    .justify(Justify::Center)
                    .style(Style::new().radius(Dp::Px(6.0)));
                if in_scale {
                    let label = match degree_of(pc, p.root, p.scale) {
                        Some(d) if p.show_degrees => d.to_owned(),
                        _ => note.clone(),
                    };
                    let words = w::text(ui, label).nowrap().line_height(LineHeight::Relative(1.0));
                    let dot = w::column(ui)
                        .padding(Insets::symmetric(0.0, 4.0))
                        .align(Align::Center)
                        .justify(Justify::Center)
                        .child(words.clone());
                    cell = cell.child(dot.clone());
                    dots.push((dot, words, pc, fret));
                    if p.interactive {
                        let c2 = c.clone();
                        cell = cell.on_click(move || {
                            let _ = c2.audio.play_note(midi, 0.45, None, None);
                        });
                    }
                }
                let enabled = in_scale && p.interactive;
                let classes = p.active_pcs;
                cell = cell.semantics(move || {
                    let name = if !in_scale {
                        tr.fx("Empty fret {n}", &[("n", fret.to_string())])
                    } else if classes.with(|a| a.contains(&(pc as u8))) {
                        tr.fx("{note} fret {n} playing", &[("note", note.clone()), ("n", fret.to_string())])
                    } else {
                        tr.fx("{note} fret {n}", &[("note", note.clone()), ("n", fret.to_string())])
                    };
                    let s = Semantics::new(Role::Button).label(name).disabled(!enabled);
                    if enabled { s.action(Action::Click) } else { s }
                });
                cells = cells.child(cell);
            }
            let row = w::row(ui)
                .fill_width()
                .align(Align::Center)
                .child(
                    w::text(ui, open_name.clone())
                        .width(NAMES)
                        .style(
                            Style::new()
                                .mono(true)
                                .text_size(Dp::Px(12.0))
                                .weight(600.0)
                                .foreground(rgba(0x5dffb0, 0.9)),
                        ),
                )
                .child(cells);
            let (r2, wd) = (row.clone(), wide.clone());
            strings = strings.child(row.bind(move || {
                let _ = r2.clone().height(if wd() { 44.0 } else { 36.0 });
            }));
        }

        // Dots follow the window's size and the notes sounding now.
        let dots = Rc::new(dots);
        let (d2, p2, wd) = (dots.clone(), p.clone(), wide.clone());
        let classes = p.active_pcs;
        let strings = strings.bind(move || {
            let active = classes.get();
            let size = if wd() { 32.0 } else { 28.0 };
            untrack(|| {
                for (dot, words, pc, fret) in d2.iter() {
                    let l = look(&p2, *pc, *fret, &active);
                    let s = if l.lit { size * 1.25 } else { size };
                    let _ = dot.clone().height(s).layout(move |x| x.min_width = Length::Px(s)).style(dot_style(l, s));
                    let _ = words.clone().style(
                        Style::new()
                            .foreground(rgba(0x030705, 1.0))
                            .text_size(Dp::Px(if size > 30.0 { 12.0 } else { 11.0 }))
                            .weight(700.0),
                    );
                }
            });
        });

        let board = w::column(ui)
            .padding(Insets::all(12.0))
            .layout(|l| l.min_width = Length::Px(720.0))
            .child(numbers)
            .child(w::column(ui).child(frets_behind(ui, &order, p.position, lefty)).child(strings));
        let label = tr.fx(
            "{note} {scale} fretboard",
            &[
                ("note", spell_pitch_class(p.root, spelling).to_owned()),
                ("scale", present::scale_name(tr, p.scale.id, p.scale.name)),
            ],
        );
        // `.fretboard-lab`: a forest panel with a faint mint edge, scrolling sideways.
        let lab = w::column(ui)
            .fill_width()
            .scroll_x()
            .style(
                Style::new()
                    .background_layers([
                        Gradient::linear(180.0, [
                            GradientStop::new(rgba(0x0e1f18, 0.95)),
                            GradientStop::new(rgba(0x07110c, 0.98)),
                        ]),
                    ])
                    .border(rgba(0x5dffb0, 0.14))
                    .border_width(Dp::Px(1.0))
                    .radius(Dp::Px(16.0)),
            )
            .semantics(Semantics::new(Role::Group).label(label))
            .child(board);
        let mut caption = String::new();
        if lefty {
            caption.push_str(&tr.tx("Lefty · "));
        }
        caption.push_str(&tr.fx("frets 0–{n}", &[("n", FRETS.to_string())]));
        if let Some(b) = p.position {
            caption.push_str(
                &tr.fx(" · box {from}–{to}", &[("from", b.to_string()), ("to", (b + 4).to_string())]),
            );
        }
        w::column(ui)
            .gap(8.0)
            .fill_width()
            .child(lab)
            .child(
                w::text(ui, caption)
                    .text_align(TextAlign::Center)
                    .fill_width()
                    .style(Style::new().mono(true).text_size(Dp::Px(10.0)).foreground(ColorRole::Muted)),
            )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_fade_outside_the_box_and_while_others_sound() {
        let p = FretboardProps { position: Some(5), ..FretboardProps::new(guitar_core::theory::get_scale("minor_pentatonic"), 9) };
        // A (9) at fret 5 in the box: full; at fret 17 outside it: faint; the nut always in.
        assert_eq!(look(&p, 9, 5, &[]).opacity, 1.0);
        assert_eq!(look(&p, 0, 12, &[]).opacity, 0.35);
        assert_eq!(look(&p, 0, 0, &[]).opacity, 1.0);
        assert!(look(&p, 9, 5, &[]).root);
        // While C sounds, C lights and the rest fade.
        assert!(look(&p, 0, 12, &[0]).lit);
        assert_eq!(look(&p, 9, 5, &[0]).opacity, 0.22);
    }
}
