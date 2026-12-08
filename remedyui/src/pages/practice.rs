//! The practice room: fretboard lab, metronome and tuner (`src/pages/PracticePage.tsx`).
//!
//! Routes: `/practice`, with the tool asked for in the route state: `cx.route_tool()` is `fretboard`, `metronome` or `tuner`.

pub mod metronome;
pub mod tuner;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use guitar_core::synth_plan::midis_to_pitch_classes;
use guitar_core::theory::{NOTE_NAMES, STANDARD_TUNING, ScaleCategory, get_scale, pitch_class};
use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::core::{Color, Point};
use remedy_ui::layout::{Align, Display, Justify, Length};
use remedy_ui::paint::{Brush, Item, Path};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::router::Route;
use remedy_ui::style::{ColorRole, Dp, States, Style};
use remedy_ui::view::RichText;
use remedy_ui::widgets::{self as w, Icon};
use remedy_ui::{El, Ui};

use crate::audio::Owner;
use crate::cx::Cx;
use crate::present;
use crate::view::{card, checkbox, choice, eyebrow, muted, region, small, visible_when, whole_number};
use crate::widgets::fretboard::{FretboardProps, fretboard};
use crate::widgets::scale_picker::scale_picker;

/// The web's mint, lime, teal and rose (`tailwind.config`).
pub const MINT: Color = srgb(0x5d, 0xff, 0xb0);
pub const LIME: Color = srgb(0xc8, 0xf5, 0x60);
pub const TEAL: Color = srgb(0x2d, 0xd4, 0xa8);
pub const ROSE: Color = srgb(0xfb, 0x71, 0x85);

/// `Color::rgb8`, usable in constants.
const fn srgb(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

/// The four views of the room, in the order of the switch.
const TABS: [(&str, &str); 4] =
    [("tools", "Both tools"), ("metronome", "Metronome"), ("tuner", "Tuner"), ("fretboard", "Fretboard lab")];

/// A button with an icon before its label (`<Icon /> {label}`), the accent while `primary`.
pub fn icon_action(
    ui: &Ui,
    glyph: impl Fn() -> Icon + 'static,
    label: impl Fn() -> String + 'static,
    primary: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> El {
    let label = Rc::new(label);
    let l = label.clone();
    let u = ui.theme().spacing.unit;
    let (iui, size) = (ui.clone(), ui.theme().type_scale.body + 2.0);
    let icon = region(ui, glyph, move |&g| w::icon(&iui, g, size)).layout(|l| l.width = Length::Auto);
    ui.el("button")
        .row()
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(u * 1.5)
        .child(icon)
        .child(ui.el("button_label").text(move || RichText::plain(l())))
        .variant(move || if primary() { "primary" } else { "plain" })
        .on_click(on_press)
        .semantics(move || Semantics::new(Role::Button).label(label()).action(Action::Click))
}

/// A button that shows when it is the current choice (the web's mint-tinted pill).
pub fn toggle(ui: &Ui, label: impl Fn() -> String + 'static, on: impl Fn() -> bool + 'static, press: impl Fn() + 'static) -> El {
    let (label, on) = (Rc::new(label), Rc::new(on));
    let (l, o, o2) = (label.clone(), on.clone(), on.clone());
    let el = w::button(ui, move || l(), press)
        .semantics(move || Semantics::new(Role::Button).label(label()).checked(o()).action(Action::Click));
    let target = el.clone();
    el.bind(move || target.state(States::CHECKED, o2()))
}

/// A small filled dot, `size` across (legend swatches, beat lights).
pub fn dot(ui: &Ui, size: f32, color: Color, ring: Option<Color>) -> El {
    w::canvas(ui, move |cx| {
        let c = Point::new(cx.size.width / 2.0, cx.size.height / 2.0);
        let r = cx.size.width.min(cx.size.height) / 2.0;
        if let Some(ring) = ring {
            cx.list.push(Item::FillPath { path: Path::circle(c, r), brush: Brush::Solid(ring), even_odd: false });
            cx.list.push(Item::FillPath {
                path: Path::circle(c, r - 2.0),
                brush: Brush::Solid(color),
                even_odd: false,
            });
        } else {
            cx.list.push(Item::FillPath { path: Path::circle(c, r), brush: Brush::Solid(color), even_odd: false });
        }
    })
    .width(size)
    .height(size)
}

/// The page.
pub fn build(cx: &Cx, _route: &Route) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let start = cx.route_tool().and_then(|t| TABS.iter().position(|(id, _)| *id == t)).unwrap_or(0);
    let tab = Signal::new(start);

    let head = w::column(ui)
        .gap(u)
        .fill_width()
        .child(eyebrow(ui, tr.tx("Practice")))
        .child(super::title(cx, tr.tx("Practice room")))
        .child(muted(ui, move || {
            let state = if s.app.with(|a| a.lefty) { tr.tx("on") } else { tr.tx("off") };
            tr.fx("Metronome, chromatic tuner, and fretboard lab. Left-handed: {state} (Profile).", &[("state", state)])
        }));

    let labels: Vec<String> = TABS.iter().map(|(_, l)| tr.tx(l)).collect();
    let names: Vec<&str> = labels.iter().map(String::as_str).collect();
    // Tabs that wrap on a phone, as the web's `flex-wrap` pill does.
    let switch = names.iter().enumerate().fold(
        w::wrap(ui)
            .gap(u * 2.0)
            .padding(remedy_ui::core::Insets::all(u))
            .style(Style::new().background(ColorRole::Card).border(ColorRole::Line).radius(Dp::Px(16.0)))
            .semantics(Semantics::new(Role::TabList).label(tr.tx("Practice room"))),
        |row, (i, name)| {
            let label = (*name).to_owned();
            let l2 = label.clone();
            let b = w::button(ui, label, move || tab.set(i))
                .variant(move || if tab.get() == i { "primary" } else { "quiet" })
                .semantics(move || {
                    Semantics::new(Role::Tab).label(l2.clone()).selected(tab.get() == i).set_position(i + 1, 4).action(Action::Click)
                });
            row.child(b)
        },
    );
    let switch = w::row(ui).child(switch);

    // The tools: one region each, so a tool kept on screen keeps running (the tuner stays on
    // from Both tools to Tuner) and one taken off stops, as React unmounts it.
    let show_m = move || matches!(tab.get(), 0 | 1);
    let show_t = move || matches!(tab.get(), 0 | 2);
    let (c1, c2) = (cx.clone(), cx.clone());
    let metro = visible_when(
        region(ui, show_m, move |&on| if on { metronome::panel(&c1) } else { w::column(&c1.ui) }),
        show_m,
    );
    let tune =
        visible_when(region(ui, show_t, move |&on| if on { tuner::panel(&c2) } else { w::column(&c2.ui) }), show_t);
    let tools = w::column(ui).fill_width().child(metro).child(tune).layout(move |l| {
        l.display = Display::Grid;
        l.gap = (u * 4.0, u * 4.0);
    });
    let (grid, wui) = (tools.clone(), ui.clone());
    let tools = tools.bind(move || {
        let both = tab.get() == 0;
        let n = if both && wui.window_size().width >= 1024.0 { 2 } else { 1 };
        let _ = grid.clone().layout(move |l| {
            l.columns = vec![crate::view::share(); n];
            l.max_width = if both { Length::Auto } else { Length::Px(576.0) };
        });
    });
    let tools = visible_when(tools, move || tab.get() != 3);

    let (c3, lab) = (cx.clone(), Lab::new(cx));
    let l2 = lab.clone();
    let lab_view = region(ui, move || tab.get() == 3, move |&on| if on { l2.view(&c3) } else { w::column(&c3.ui) });

    let page = w::column(ui).gap(u * 6.0).fill_width().child(head).child(switch).child(tools).child(lab_view);
    page.on_removed(move || lab.stop())
}

/// The fretboard lab's state: kept while the tabs switch, as the page's own state is.
#[derive(Clone)]
struct Lab {
    root: Signal<i32>,
    scale: Signal<String>,
    position: Signal<Option<u32>>,
    octaves: Signal<usize>,
    play_down: Signal<bool>,
    playing: Signal<bool>,
    active: Signal<Vec<u8>>,
    error: Signal<Option<String>>,
    generation: Signal<u64>,
    audio: crate::audio::Audio,
}

impl Lab {
    fn new(cx: &Cx) -> Lab {
        Lab {
            root: Signal::new(9),
            scale: Signal::new("minor_pentatonic".to_owned()),
            position: Signal::new(None),
            octaves: Signal::new(0),
            play_down: Signal::new(true),
            playing: Signal::new(false),
            active: Signal::new(Vec::new()),
            error: Signal::new(None),
            generation: Signal::new(0),
            audio: cx.audio.clone(),
        }
    }

    /// `stopLab`: a hard stop, and the highlight goes.
    fn stop(&self) {
        // Also on the page's way out, when its signals may already be gone.
        let _ = self.generation.try_update(|g| *g += 1);
        self.audio.stop_all_notes();
        self.audio.release(Owner::Scale);
        if self.playing.get_untracked().unwrap_or(false) {
            self.playing.set(false);
        }
        if !self.active.with_untracked(Vec::is_empty).unwrap_or(true) {
            self.active.set(Vec::new());
        }
    }

    fn play(&self, cx: &Cx) {
        if self.playing.get_untracked().unwrap_or(false) {
            self.stop();
            return;
        }
        self.generation.update(|g| *g += 1);
        let generation = self.generation.get_untracked().unwrap_or(0);
        self.playing.set(true);
        self.active.set(Vec::new());
        self.error.set(None);
        cx.record_practice();
        let root = NOTE_NAMES[pitch_class(self.root.get_untracked().unwrap_or(9)) as usize];
        let scale = get_scale(&self.scale.get_untracked().unwrap_or_default()).id;
        let octaves = self.octaves.get_untracked().unwrap_or(0) as i32 + 1;
        let reverse = self.play_down.get_untracked().unwrap_or(true);
        let bpm = cx.s.app.with_untracked(|a| a.bpm).unwrap_or(80.0);
        let me = self.clone();
        let lit: crate::audio::OnNotes = Some(Rc::new(move |h| {
            if me.generation.get_untracked().ok() == Some(generation) {
                me.active.set(midis_to_pitch_classes(&h.midis).into_iter().map(|p| p as u8).collect());
            }
        }));
        match cx.audio.play_scale(root, scale, octaves, reverse, bpm, lit) {
            Ok(seconds) => {
                let me = self.clone();
                // The web cleared `playing` as soon as the notes were scheduled, which hid the
                // play-along; the lab plays until the phrase ends, as Library's player does.
                cx.ui.after(Duration::from_secs_f64(seconds.max(0.0) + 0.12), move || {
                    if me.generation.get_untracked().ok() == Some(generation) {
                        me.playing.set(false);
                        me.active.set(Vec::new());
                        me.audio.release(Owner::Scale);
                    }
                });
            }
            Err(e) => {
                self.audio.release(Owner::Scale);
                self.playing.set(false);
                self.error.set(Some(cx.tr.tx(&e)));
            }
        }
    }

    fn reset(&self) {
        self.stop();
        self.position.set(None);
        self.octaves.set(0);
        self.play_down.set(true);
        self.root.set(9);
        self.scale.set("minor_pentatonic".to_owned());
    }

    fn view(&self, cx: &Cx) -> El {
        let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
        let u = ui.theme().spacing.unit;
        let me = self.clone();
        let (sc, rt) = (self.scale, self.root);
        let scale = move || get_scale(&sc.get());
        let root_name = move || NOTE_NAMES[pitch_class(rt.get()) as usize];

        let blurb = move || {
            tr.tx(match scale().category {
                ScaleCategory::Mode => "Mode colors — tap frets or Play to walk the pattern.",
                ScaleCategory::Pentatonic => "Five-note box shapes. Tap frets or Play to walk the neck.",
                ScaleCategory::Scale => "Full diatonic map. Tap frets or Play to walk the neck.",
                ScaleCategory::Other => "Tap a lit fret to hear it. Play walks the scale on the neck.",
            })
        };
        let open_names = move || {
            let t = s.app.with(|a| a.tuning());
            let t = if t.len() == 6 { t } else { STANDARD_TUNING };
            t.iter().rev().map(|&m| NOTE_NAMES[pitch_class(m) as usize]).collect::<Vec<_>>().join(" ")
        };
        let mono = |ui: &Ui, text: Box<dyn Fn() -> String>, color: ColorRole| {
            w::text(ui, text)
                .style(Style::new().mono(true).text_size(Dp::Px(11.0)).foreground(color))
        };
        let facts = w::column(ui)
            .gap(u * 0.5)
            .child(mono(
                ui,
                Box::new(move || format!("{} {}", tr.tx("Degrees:"), scale().degrees.join(" · "))),
                ColorRole::Accent,
            ))
            .child(mono(
                ui,
                Box::new(move || tr.fx("Open (high→low): {notes}", &[("notes", open_names())])),
                ColorRole::Muted,
            ));
        let top = w::wrap(ui)
            .gap(u * 3.0)
            .fill_width()
            .justify(Justify::SpaceBetween)
            .child(
                w::column(ui)
                    .gap(u)
                    .layout(|l| l.min_width = Length::Px(0.0))
                    .child(eyebrow(ui, tr.tx("Fretboard lab")))
                    .child(w::heading(ui, 2, move || {
                        let sc = scale();
                        format!("{} {}", root_name(), present::scale_name(tr, sc.id, sc.name))
                    }))
                    .child(small(ui, blurb).layout(|l| l.max_width = Length::Px(576.0))),
            )
            .child(facts);

        let picker = scale_picker(cx, me.root, me.scale);
        let pos = me.position;

        let presets: [(Option<u32>, String, String); 7] = [
            (None, tr.tx("All"), tr.tx("Full neck")),
            (Some(0), tr.tx("Open"), tr.tx("Open position")),
            (Some(3), "3".into(), tr.fx("From fret {n}", &[("n", "3".into())])),
            (Some(5), "5".into(), tr.fx("From fret {n}", &[("n", "5".into())])),
            (Some(7), "7".into(), tr.fx("From fret {n}", &[("n", "7".into())])),
            (Some(9), "9".into(), tr.fx("From fret {n}", &[("n", "9".into())])),
            (Some(12), "12".into(), tr.fx("From fret {n}", &[("n", "12".into())])),
        ];
        let buttons = presets.into_iter().fold(w::wrap(ui).gap(u * 1.5), |row, (fret, label, hint)| {
            let b = toggle(ui, move || label.clone(), move || pos.get() == fret, move || pos.set(fret));
            w::tooltip(&b, hint);
            row.child(b)
        });
        let position = w::column(ui)
            .gap(u * 2.0)
            .child(small(ui, tr.tx("Position box")))
            .child(buttons)
            .child(small(
                ui,
                tr.tx("Dims frets outside a 5-fret window (open strings stay lit). Good for box practice."),
            ));

        let (c, m2, playing) = (cx.clone(), me.clone(), me.playing);
        let play = icon_action(
            ui,
            move || if playing.get() { Icon::Stop } else { Icon::Play },
            move || if playing.get() { tr.tx("Stop") } else { tr.tx("Play scale") },
            move || !playing.get(),
            move || m2.play(&c),
        );
        let (octaves, play_down, m3) = (me.octaves, me.play_down, me.clone());
        let controls = w::wrap(ui)
            .gap(u * 3.0)
            .align(Align::End)
            .fill_width()
            .child(
                whole_number(ui, tr.tx("BPM"), 30, 300, move || s.app.with(|a| a.bpm), move |bpm| {
                    s.app.update(|a| a.set_bpm(bpm))
                })
                .width(112.0),
            )
            .child(
                choice(ui, tr.tx("Octaves"), vec!["1".into(), "2".into()], move || octaves.get(), move |i| {
                    octaves.set(i.min(1))
                })
                .width(112.0),
            )
            .child(checkbox(ui, tr.tx("Degrees"), move || s.app.with(|a| a.show_degrees), move |on| {
                s.app.update(|a| a.show_degrees = on)
            }))
            .child(checkbox(ui, tr.tx("Up then down"), move || play_down.get(), move |on| play_down.set(on)))
            .child(play)
            .child(icon_action(ui, || Icon::Refresh, move || tr.tx("Defaults"), || false, move || m3.reset()));
        let err = me.error;
        let error = visible_when(
            w::text(ui, move || err.get().unwrap_or_default()).style(Style::new().foreground(ColorRole::Danger)),
            move || err.with(Option::is_some),
        );

        let swatch = |el: El, label: String| {
            w::row(ui).gap(u * 1.5).align(Align::Center).child(el).child(small(ui, label))
        };
        let legend = w::wrap(ui)
            .gap(u * 4.0)
            .align(Align::Center)
            .fill_width()
            .child(swatch(dot(ui, 14.0, LIME, Some(MINT.with_alpha(0.7))), tr.tx("Root")))
            .child(swatch(dot(ui, 14.0, MINT, None), tr.tx("Scale tone")))
            .child(swatch(dot(ui, 14.0, LIME, Some(Color::WHITE)), tr.tx("Sounding")))
            .child(small(ui, move || {
                tr.fx(
                    "A4={a4} · Profile tuning · click any lit fret",
                    &[("a4", guitar_core::js::num(s.app.with(|a| a.a4)))],
                )
            }));
        let legend = w::column(ui).gap(u * 3.0).fill_width().child(w::divider(ui, false)).child(legend);

        let card = card(ui)
            .gap(u * 5.0)
            .child(top)
            .child(picker)
            .child(position)
            .child(controls)
            .child(error)
            .child(legend);

        let (c2, active) = (cx.clone(), me.active);
        let board = region(
            ui,
            move || (rt.get(), sc.get(), pos.get(), s.app.with(|a| a.show_degrees)),
            move |(root, id, position, degrees)| {
                let mut p = FretboardProps::new(get_scale(id), *root);
                p.position = *position;
                p.show_degrees = *degrees;
                p.active_pcs = active;
                p.dim_inactive_while_playing = true;
                fretboard(&c2, p)
            },
        );

        // A change of root, scale, box or octaves mid-play stops it.
        let seen = Rc::new(Cell::new(false));
        let view = w::column(ui).gap(u * 6.0).fill_width().child(card).child(board);
        view.bind(move || {
            let _ = (rt.get(), sc.with(|_| ()), pos.get(), octaves.get());
            if seen.replace(true) {
                untrack(|| me.stop());
            }
        })
    }
}
