//! Root and scale choice (`components/ScalePicker.tsx`).

use guitar_core::theory::{SCALE_LIST, ScaleCategory, resolve_scale_id};
use remedy_ui::El;
use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::reactive::Signal;
use remedy_ui::widgets as w;

use crate::cx::Cx;
use crate::present;
use crate::view::small;
use crate::widgets::spell_pitch_class;

/// A button that shows whether it is the current choice.
fn choice_button(cx: &Cx, label: String, on: impl Fn() -> bool + 'static, pick: impl Fn() + 'static) -> El {
    let on = std::rc::Rc::new(on);
    let (o1, o2) = (on.clone(), on.clone());
    let name = label.clone();
    w::button(&cx.ui, label, pick).variant(move || if o1() { "primary" } else { "quiet" }).semantics(
        move || Semantics::new(Role::Button).label(name.clone()).checked(o2()).action(Action::Click),
    )
}

/// Twelve roots and every scale by category; `root` is a pitch class, `scale` a scale id.
pub fn scale_picker(cx: &Cx, root: Signal<i32>, scale: Signal<String>) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let spelling = cx.s.app.with_untracked(|a| a.note_spelling).unwrap_or_default();
    let roots = (0..12).fold(w::wrap(ui).gap(u * 1.5), |row, pc| {
        row.child(choice_button(
            cx,
            spell_pitch_class(pc, spelling).to_owned(),
            move || root.get() == pc,
            move || root.set(pc),
        ))
    });
    let categories = [
        (ScaleCategory::Pentatonic, "Pentatonic"),
        (ScaleCategory::Scale, "Diatonic"),
        (ScaleCategory::Mode, "Modes"),
        (ScaleCategory::Other, "Other"),
    ];
    let groups = categories.iter().fold(w::column(ui).gap(u * 3.0), |col, (cat, label)| {
        let scales: Vec<_> = SCALE_LIST.iter().filter(|s| s.category == *cat).collect();
        if scales.is_empty() {
            return col;
        }
        let row = scales.into_iter().fold(w::wrap(ui).gap(u * 1.5), |row, s| {
            let id = s.id;
            row.child(choice_button(
                cx,
                present::scale_name(tr, s.id, s.name),
                move || scale.with(|cur| resolve_scale_id(cur) == id),
                move || scale.set(id.to_owned()),
            ))
        });
        col.child(w::column(ui).gap(u * 1.5).child(small(ui, tr.tx(label))).child(row))
    });
    w::column(ui)
        .gap(u * 4.0)
        .fill_width()
        .child(w::column(ui).gap(u * 2.0).child(w::heading(ui, 3, tr.tx("Root"))).child(roots))
        .child(w::column(ui).gap(u * 2.0).child(w::heading(ui, 3, tr.tx("Scale / mode"))).child(groups))
}
