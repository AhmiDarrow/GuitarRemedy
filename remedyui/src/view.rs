//! Small building blocks every page shares.

use std::cell::RefCell;
use std::hash::Hash;
use std::rc::Rc;

use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::core::Insets;
use remedy_ui::forms::{Decimal, NumberOptions, number_input};
use remedy_ui::layout::{Align, Track};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::view::IntoProp;
use remedy_ui::widgets::{self as w, Icon};
use remedy_ui::{El, Ui};

/// A part rebuilt from scratch whenever `key` changes.
pub fn region<K: Clone + PartialEq + Eq + Hash + 'static>(
    ui: &Ui,
    key: impl Fn() -> K + 'static,
    build: impl Fn(&K) -> El + 'static,
) -> El {
    let items = Signal::new(Vec::new());
    let holder = w::column(ui).fill_width();
    holder.clone().bind(move || {
        let key = key();
        if untrack(|| items.with(|v: &Vec<K>| v.first() != Some(&key))) {
            items.set(vec![key]);
        }
    });
    w::for_each(&holder, items, K::clone, move |k| build(k))
}

/// `el`, hidden (and out of the reading order) while `visible` is false.
pub fn visible_when(el: El, visible: impl Fn() -> bool + 'static) -> El {
    let target = el.clone();
    el.clone().bind(move || {
        let _ = target.clone().hidden(!visible());
    });
    el
}

/// A signal for a control that follows `read` and sends the person's changes to `write`.
pub fn linked<T: Clone + PartialEq + 'static>(
    owner: &El,
    read: impl Fn() -> T + 'static,
    write: impl Fn(T) + 'static,
) -> Signal<T> {
    let value = Signal::new(untrack(&read));
    let last = Rc::new(RefCell::new(untrack(|| value.get())));
    let seen = last.clone();
    owner.clone().bind(move || {
        let now = read();
        if *seen.borrow() != now {
            seen.borrow_mut().clone_from(&now);
            value.set(now);
        }
    });
    owner.clone().bind(move || {
        let now = value.get();
        let changed = *last.borrow() != now;
        if changed {
            last.borrow_mut().clone_from(&now);
            untrack(|| write(now));
        }
    });
    value
}

pub fn muted(ui: &Ui, text: impl IntoProp<String>) -> El {
    w::text(ui, text).variant("muted")
}

pub fn small(ui: &Ui, text: impl IntoProp<String>) -> El {
    w::text(ui, text).variant("small")
}

/// The short line over a section's heading (`coach-eyebrow`).
pub fn eyebrow(ui: &Ui, text: impl IntoProp<String>) -> El {
    use remedy_ui::style::{ColorRole, Dp, LetterSpacing, Style, TextTransform};
    // `.section-title`: 0.7rem, 600, 0.14em tracking.
    w::text(ui, text).style(
        Style::new()
            .weight(600.0)
            .text_size(Dp::Px(11.2))
            .letter_spacing(LetterSpacing::Em(0.14))
            .text_transform(TextTransform::Upper)
            .foreground(ColorRole::Accent),
    )
}

/// `el` as one of several that share a wrapping row: at least `min` wide, growing evenly.
pub fn flex_cell(el: El, min: f32) -> El {
    el.grow(1.0).layout(move |l| {
        l.width = remedy_ui::layout::Length::Auto;
        l.min_width = remedy_ui::layout::Length::Px(min);
        l.basis = remedy_ui::layout::Length::Px(0.0);
    })
}

/// A card with the page's usual padding and spacing.
pub fn card(ui: &Ui) -> El {
    let u = ui.theme().spacing.unit;
    w::card(ui).gap(u * 3.0).padding(Insets::all(u * 5.0)).fill_width()
}

/// The coach's highlighted card (`coach-card`).
pub fn coach_card(ui: &Ui) -> El {
    accented(card(ui))
}

/// A mint edge on a card, the web's `border-mint` (the engine's "accent" card tints the
/// surface too, which leaves muted text short of contrast).
pub fn accented(el: El) -> El {
    el.style(remedy_ui::style::Style::new().border(remedy_ui::style::ColorRole::Accent))
}

/// A button laid out as an icon, a label and an optional hint under it, named by the label
/// with the hint as its description.
pub fn tile(
    ui: &Ui,
    glyph: Icon,
    label: impl Fn() -> String + 'static,
    hint: Option<Rc<dyn Fn() -> String>>,
    on_press: impl Fn() + 'static,
) -> El {
    let u = ui.theme().spacing.unit;
    let label = Rc::new(label);
    let words =
        w::column(ui).gap(u * 0.5).grow(1.0).layout(|l| l.min_width = remedy_ui::layout::Length::Px(0.0));
    let l = label.clone();
    let words = words.child(w::text(ui, move || l()).style(remedy_ui::style::Style::new().weight(600.0)));
    let words = match &hint {
        Some(h) => {
            let h = h.clone();
            words.child(small(ui, move || h()))
        }
        None => words,
    };
    let (l, h) = (label.clone(), hint.clone());
    ui.el("button")
        .row()
        .align(Align::Center)
        .gap(u * 3.0)
        .padding(Insets::symmetric(u * 2.5, u * 3.0))
        .child(w::icon(ui, glyph, ui.theme().type_scale.body + 4.0))
        .child(words)
        .on_click(on_press)
        .semantics(move || {
            let s = Semantics::new(Role::Button).label(l()).action(Action::Click);
            match &h {
                Some(h) => s.description(h()),
                None => s,
            }
        })
}

/// A button whose label wraps onto more lines when the window is narrow (long, translated
/// labels: "Day 3: …"). `primary` gives it the accent.
pub fn action(
    ui: &Ui,
    label: impl Fn() -> String + 'static,
    primary: bool,
    on_press: impl Fn() + 'static,
) -> El {
    let label = Rc::new(label);
    let l = label.clone();
    let el = ui
        .el("button")
        .row()
        .align(Align::Center)
        .justify(remedy_ui::layout::Justify::Center)
        .child(ui.el("button_label").text(move || remedy_ui::view::RichText::plain(l())))
        .on_click(on_press)
        .semantics(move || Semantics::new(Role::Button).label(label()).action(Action::Click));
    if primary { el.variant("primary") } else { el }
}

/// `el` at the web's size and weight; `display` puts it in the theme's heading families
/// (the web's `font-display`; the chosen face, as the body, in Remedy's own look).
pub fn type_role(el: El, display: bool, size: f32, weight: f32) -> El {
    use remedy_ui::style::{Dp, Style};
    el.style(Style::new().heading(display).text_size(Dp::Px(size)).weight(weight))
}

/// A labelled stat: a small caption over a large value.
pub fn stat(ui: &Ui, label: impl IntoProp<String>, value: impl IntoProp<String>) -> El {
    let u = ui.theme().spacing.unit;
    w::card(ui)
        .gap(u)
        .padding(Insets::all(u * 4.0))
        .grow(1.0)
        .layout(|l| {
            l.min_width = remedy_ui::layout::Length::Px(120.0);
            l.basis = remedy_ui::layout::Length::Px(0.0);
        })
        .child(
            w::text(ui, label).style(
                remedy_ui::style::Style::new()
                    .text_size(remedy_ui::style::Dp::Px(ui.theme().type_scale.small))
                    .text_transform(remedy_ui::style::TextTransform::Upper)
                    .foreground(remedy_ui::style::ColorRole::Muted),
            ),
        )
        .child(type_role(w::heading(ui, 2, value), true, 24.0, 700.0))
}

/// A whole-number field between `min` and `max` that writes only finished, in-range values
/// (`NumberInput integer`).
pub fn whole_number(
    ui: &Ui,
    label: impl Into<String>,
    min: i64,
    max: i64,
    read: impl Fn() -> f64 + 'static,
    write: impl Fn(f64) + 'static,
) -> El {
    let holder = w::column(ui).fill_width();
    let value = linked(
        &holder,
        move || Decimal::from_int(read().round() as i64),
        move |d: Decimal| write(d.to_f64()),
    );
    let options = NumberOptions::range(Decimal::from_int(min), Decimal::from_int(max), Decimal::ONE, 0);
    let label = label.into();
    holder.child(w::field(ui, label.clone(), number_input(ui, label, value, options)))
}

/// A labelled choice from `options` (`<select>`).
pub fn choice(
    ui: &Ui,
    label: impl Into<String>,
    options: Vec<String>,
    read: impl Fn() -> usize + 'static,
    write: impl Fn(usize) + 'static,
) -> El {
    let label = label.into();
    let holder = w::column(ui).fill_width();
    let selected = linked(&holder, read, write);
    holder.child(w::field(ui, label.clone(), w::select(ui, label, options, selected)))
}

/// A text field starting at `start` that sends every change to `write`.
pub fn text_field(
    ui: &Ui,
    label: impl Into<String>,
    start: &str,
    write: impl Fn(String) + 'static,
) -> remedy_ui::TextField {
    let field = w::text_input(ui, label);
    field.set_value(start);
    let f = field.clone();
    field.on_change(move || write(f.value()))
}

/// A multi-line [`text_field`] (`<textarea>`).
pub fn text_box(
    ui: &Ui,
    label: impl Into<String>,
    start: &str,
    write: impl Fn(String) + 'static,
) -> remedy_ui::TextField {
    let field = w::text_area(ui, label);
    field.set_value(start);
    let f = field.clone();
    field.on_change(move || write(f.value()))
}

/// A check box that follows `read` and writes the person's choice.
pub fn checkbox(
    ui: &Ui,
    label: impl IntoProp<String>,
    read: impl Fn() -> bool + 'static,
    write: impl Fn(bool) + 'static,
) -> El {
    let holder = w::column(ui);
    let on = linked(&holder, read, write);
    holder.child(w::check(ui, label, on))
}

/// A grid column's share of the width that never grows past it (`minmax(0, 1fr)`): wide
/// content (a neck, a row of fields) scrolls or wraps inside instead of widening the grid.
pub fn share() -> Track {
    Track::MinMax(Box::new(Track::Px(0.0)), Box::new(Track::Fr(1.0)))
}
