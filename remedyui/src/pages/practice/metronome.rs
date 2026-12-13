//! The metronome panel (`components/MetronomePanel.tsx`): tempo, meter, subdivision, accent,
//! count-in and tap tempo, clicking on the audio service's metronome.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use guitar_core::metronome::{ClickKind, MetronomeConfig, bpm_from_taps, clamp_bpm};
use remedy_ui::El;
use remedy_ui::core::{Color, CornerRadii, Rect};
use remedy_ui::forms::{Decimal, NumberOptions, number_input};
use remedy_ui::layout::{Align, Justify, Length};
use remedy_ui::paint::{Brush, Item};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::style::{Dp, Style, TextTransform};
use remedy_ui::widgets::{self as w, Icon};

use super::{LIME, MINT, TEAL, icon_action};
use crate::cx::Cx;
use crate::view::{card, checkbox, choice, eyebrow, linked, small, visible_when};

/// Beats per bar the meter offers (`BEATS`).
const BEATS: [u32; 6] = [2, 3, 4, 5, 6, 7];

/// The click's settings from the store, made safe as `start()` makes them.
pub fn config(a: &guitar_core::app_store::AppState) -> MetronomeConfig {
    MetronomeConfig {
        bpm: clamp_bpm(a.bpm),
        beats_per_bar: if BEATS.contains(&a.time_signature_beats) { a.time_signature_beats } else { 4 },
        subdivision: if (1..=4).contains(&a.metronome_subdivision) { a.metronome_subdivision } else { 1 },
        accent: a.metronome_accent,
        count_in_bars: a.metronome_count_in_bars.min(4),
    }
}

/// The panel. Its click stops when it leaves the screen.
pub fn panel(cx: &Cx) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let audio = cx.audio.clone();
    let pulse = Signal::new(0u32);
    let kind = Signal::new(ClickKind::Beat);
    let counting = Signal::new(false);
    let error = Signal::new(None::<String>);
    let taps: Rc<RefCell<Vec<f64>>> = Rc::default();

    let a1 = audio.clone();
    let running = move || a1.metronome_running();
    let (c, a2) = (cx.clone(), audio.clone());
    // Set for a restart on changed settings: the count-in was already heard.
    let again = Rc::new(Cell::new(false));
    let again2 = again.clone();
    let start = Rc::new(move || {
        c.record_practice();
        let mut cfg = s.app.with_untracked(config).unwrap_or(guitar_core::metronome::DEFAULT_METRONOME);
        if again.replace(false) {
            cfg.count_in_bars = 0;
        }
        let on_beat = move |info: guitar_core::metronome::BeatInfo| {
            pulse.set(info.bar_beat);
            kind.set(info.kind);
            counting.set(info.counting_in);
        };
        match a2.start_metronome(cfg, on_beat) {
            Ok(()) => {
                error.set(None);
                s.app.update(|a| a.metronome_on = true);
            }
            Err(e) => error.set(Some(c.tr.tx(&e))),
        }
    });
    let a3 = audio.clone();
    let stop = Rc::new(move || {
        a3.stop_metronome(false);
        s.app.update(|a| a.metronome_on = false);
        pulse.set(0);
        counting.set(false);
    });

    let (st, sp, r1) = (start.clone(), stop.clone(), running.clone());
    let start_stop = icon_action(
        ui,
        {
            let r = running.clone();
            move || if r() { Icon::Stop } else { Icon::Play }
        },
        {
            let r = running.clone();
            move || if r() { tr.tx("Stop") } else { tr.tx("Start") }
        },
        {
            let r = running.clone();
            move || !r()
        },
        move || if untrack(&r1) { sp() } else { st() },
    )
    .layout(|l| l.min_width = Length::Px(112.0));
    let (sp, t1) = (stop.clone(), taps.clone());
    let defaults = icon_action(ui, || Icon::Refresh, move || tr.tx("Defaults"), || false, move || {
        sp();
        t1.borrow_mut().clear();
        s.app.update(|a| a.reset_metronome_defaults());
    })
    .semantics(move || {
        remedy_ui::a11y::Semantics::new(remedy_ui::a11y::Role::Button)
            .label(tr.tx("Reset metronome to defaults"))
            .description(tr.tx("Reset to defaults (80 BPM, 4/4, quarters, accent on, 1-bar count-in)"))
            .action(remedy_ui::a11y::Action::Click)
    });
    w::tooltip(&defaults, tr.tx("Reset to defaults (80 BPM, 4/4, quarters, accent on, 1-bar count-in)"));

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
                .child(eyebrow(ui, tr.tx("Metronome")))
                .child(w::heading(ui, 2, tr.tx("Keep time"))),
        )
        .child(w::wrap(ui).gap(u * 2.0).align(Align::Center).justify(Justify::End).child(defaults).child(start_stop));

    // The beat lights: one per beat of the bar, the sounding one wider and lit.
    let r2 = running.clone();
    let lights = w::canvas(ui, move |p| {
        // The bar that clicks: a meter the panel does not offer (an older save's 8) plays 4/4.
        let beats = s.app.with(|a| config(a).beats_per_bar);
        let (on, now, k, count) = (r2(), pulse.get(), kind.get(), counting.get());
        let mut x = 0.0;
        for i in 0..beats {
            let lit = on && i == now;
            let (width, color) = match (lit, k, count) {
                (false, ..) => (16.0, Color::rgb8(0x1a, 0x3a, 0x2c)),
                (true, ClickKind::Accent, _) => (32.0, LIME),
                (true, _, true) => (24.0, TEAL),
                (true, ..) => (24.0, MINT),
            };
            p.list.push(Item::FillRect {
                rect: Rect::new(x, 0.0, x + width, 12.0),
                radii: CornerRadii::all(6.0),
                brush: Brush::Solid(color),
            });
            x += width + 8.0;
        }
    })
    .height(12.0)
    .width(8.0 * 32.0 + 7.0 * 8.0)
    .layout(|l| l.shrink = 1.0);
    let r3 = running.clone();
    let count_in = visible_when(
        w::text(ui, tr.tx("Count-in")).style(
            Style::new()
                .foreground(TEAL)
                .weight(600.0)
                .text_size(Dp::Px(10.0))
                .text_transform(TextTransform::Upper),
        )
        .semantics(remedy_ui::a11y::Semantics::new(remedy_ui::a11y::Role::Status).label(tr.tx("Count-in"))),
        move || counting.get() && r3(),
    );
    let beat_row = w::wrap(ui).gap(u * 2.0).align(Align::Center).fill_width().child(lights).child(count_in);

    // Tempo.
    let bpm_value = {
        let holder = w::column(ui);
        let v = linked(
            &holder,
            move || Decimal::from_int(s.app.with(|a| a.bpm).round() as i64),
            move |d: Decimal| s.app.update(|a| a.set_bpm(d.to_f64())),
        );
        let opts = NumberOptions::range(Decimal::from_int(30), Decimal::from_int(300), Decimal::ONE, 0);
        holder.child(
            number_input(ui, tr.tx("Beats per minute"), v, opts)
                .style(Style::new().text_size(Dp::Px(18.0)).weight(700.0))
                .width(80.0),
        )
    };
    let slower = w::icon_button(ui, Icon::Minus, tr.tx("Slower"), move || {
        s.app.update(|a| {
            let b = a.bpm;
            a.set_bpm(b - 1.0)
        })
    });
    let faster = w::icon_button(ui, Icon::Plus, tr.tx("Faster"), move || {
        s.app.update(|a| {
            let b = a.bpm;
            a.set_bpm(b + 1.0)
        })
    });
    let holder = w::column(ui).gap(u);
    let slide = linked(
        &holder,
        move || s.app.with(|a| a.bpm.clamp(30.0, 300.0)),
        move |v: f64| s.app.update(|a| a.set_bpm(v)),
    );
    let tempo = holder
        .child(small(ui, tr.tx("BPM")))
        .child(w::row(ui).gap(u * 2.0).align(Align::Center).child(slower).child(bpm_value).child(faster))
        .child(w::slider(ui, tr.tx("BPM"), slide, 30.0, 300.0, 1.0).width(192.0));

    let meters: Vec<String> = BEATS.iter().map(|b| format!("{b}/4")).collect();
    let time = choice(
        ui,
        tr.tx("Time"),
        meters,
        move || {
            let b = s.app.with(|a| config(a).beats_per_bar);
            BEATS.iter().position(|x| *x == b).unwrap_or(2)
        },
        move |i| s.app.update(|a| a.set_time_signature_beats(f64::from(BEATS[i.min(BEATS.len() - 1)]))),
    )
    .width(88.0);
    let subs = vec![tr.tx("Quarter"), tr.tx("Eighth"), tr.tx("Triplet"), tr.tx("16th")];
    let subdivision = choice(
        ui,
        tr.tx("Subdivision"),
        subs,
        move || s.app.with(|a| a.metronome_subdivision.clamp(1, 4) as usize - 1),
        move |i| s.app.update(|a| a.set_metronome_subdivision(i as u32 + 1)),
    )
    .width(120.0);
    let accent = checkbox(ui, tr.tx("Accent 1"), move || s.app.with(|a| a.metronome_accent), move |on| {
        s.app.update(|a| a.metronome_accent = on)
    });
    let count_label = |n: u32| match n {
        0 => tr.tx("None"),
        1 => tr.fx("{n} bar", &[("n", "1".into())]),
        n => tr.fx("{n} bars", &[("n", n.to_string())]),
    };
    let count = choice(
        ui,
        tr.tx("Count-in"),
        (0..=4).map(count_label).collect(),
        move || s.app.with(|a| a.metronome_count_in_bars.min(4) as usize),
        move |i| s.app.update(|a| a.set_metronome_count_in_bars(i as f64)),
    )
    .width(120.0);
    let (c, t2) = (cx.clone(), taps.clone());
    let tap = w::button(ui, tr.tx("Tap tempo"), move || {
        let now = c.now_ms();
        let mut t = t2.borrow_mut();
        t.retain(|x| now - x < 3000.0);
        t.push(now);
        let keep = t.len().saturating_sub(8);
        t.drain(..keep);
        if let Some(bpm) = bpm_from_taps(&t) {
            s.app.update(|a| a.set_bpm(bpm));
        }
    });
    let settings = w::wrap(ui)
        .gap(u * 4.0)
        .align(Align::End)
        .fill_width()
        .child(tempo)
        .child(time)
        .child(subdivision)
        .child(accent)
        .child(count)
        .child(tap);
    let error_line = visible_when(
        w::text(ui, move || error.get().unwrap_or_default())
            .style(Style::new().foreground(remedy_ui::style::ColorRole::Danger)),
        move || error.with(Option::is_some),
    );

    let panel = card(ui).gap(u * 4.0).child(head).child(beat_row).child(settings).child(error_line);

    // Settings changed while it clicks: start again on them.
    let (st, r4) = (start.clone(), running.clone());
    let last = Cell::new(None::<MetronomeConfig>);
    let panel = panel.bind(move || {
        let cfg = s.app.with(config);
        if last.replace(Some(cfg)).is_some_and(|old| old != cfg) && untrack(&r4) {
            again2.set(true);
            untrack(|| st());
        }
    });
    // Another player took the session (scale, chord, tab): the click stopped, so say so.
    let a4 = audio.clone();
    let panel = panel.bind(move || {
        if !a4.metronome_running() {
            untrack(|| {
                pulse.set(0);
                counting.set(false);
                if s.app.with_untracked(|a| a.metronome_on).unwrap_or(false) {
                    s.app.update(|a| a.metronome_on = false);
                }
            });
        }
    });
    panel.on_removed(move || {
        if audio.metronome_running() || audio.owner_untracked() == crate::audio::Owner::Metronome {
            audio.stop_metronome(false);
            s.app.update(|a| a.metronome_on = false);
        }
    })
}
