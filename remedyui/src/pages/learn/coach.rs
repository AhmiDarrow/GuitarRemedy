//! The lesson's coach and its self-check (`components/LessonCoach.tsx`: `LessonCoach`,
//! `LessonReflection`).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use guitar_core::data::{Lesson, lesson};
use guitar_core::lesson_store::{Confidence, LessonPatch};
use remedy_ui::El;
use remedy_ui::a11y::{Action, Current, Live, Role, Semantics};
use remedy_ui::core::{CornerRadii, Insets, Point, Rect};
use remedy_ui::layout::{Align, Display, Justify, Track};
use remedy_ui::reactive::Signal;
use remedy_ui::style::{ColorRole, Style};
use remedy_ui::text::{RichText, TextStylePatch};
use remedy_ui::widgets as w;

use super::{grid, session};
use crate::cx::Cx;
use crate::present;
use crate::view::{coach_card, eyebrow, muted, region, small, text_box, visible_when};

const RATINGS: [Confidence; 3] = [Confidence::Building, Confidence::Steady, Confidence::Ready];

fn rating_words(tr: crate::i18n::Tr, c: Confidence) -> (String, String) {
    match c {
        Confidence::Building => (tr.tx("Still building"), tr.tx("I need a smaller step.")),
        Confidence::Steady => (tr.tx("Getting steady"), tr.tx("I can do it with support.")),
        Confidence::Ready => (tr.tx("Ready to move on"), tr.tx("I can repeat the target on my own.")),
    }
}

/// A box of quiet words under a coach action (`coach-recall`).
fn recall_box(cx: &Cx, child: El) -> El {
    let u = cx.ui.theme().spacing.unit;
    w::column(&cx.ui)
        .gap(u * 2.0)
        .padding(Insets::all(u * 3.5))
        .fill_width()
        .style(Style::new().border(ColorRole::Line).border_width(1.0).radius(12.0))
        .child(child)
}

/// The count and strum grid of day 9's later steps.
fn rhythm_table(cx: &Cx) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let rows = [
        (tr.tx("Count"), ["1", "&", "2", "&", "3", "&", "4", "&"]),
        (tr.tx("Strum"), ["↓", "–", "↓", "↑", "↓", "–", "↓", "↑"]),
    ];
    let cell = |text: String, head: bool| {
        ui.el("md_cell")
            .variant(if head { "head" } else { "" })
            .text(RichText::plain(text.clone()))
            .text_align(remedy_ui::style::TextAlign::Center)
            .semantics(Semantics::new(if head { Role::ColumnHeader } else { Role::Cell }).label(text))
    };
    let table = rows.into_iter().fold(
        ui.el("md_table")
            .layout(|l| {
                l.display = Display::Grid;
                // Max-content: the engine's min-content breaks a word letter by letter.
                l.columns = vec![Track::MaxContent; 9];
            })
            .semantics(Semantics::new(Role::Table).label(tr.tx("Strum pattern: down, down up, down, down up"))),
        |t, (head, beats)| beats.iter().fold(t.child(cell(head, true)), |t, b| t.child(cell((*b).to_owned(), false))),
    );
    w::column(ui)
        .gap(u * 2.0)
        .fill_width()
        .child(w::column(ui).fill_width().scroll_x().child(table))
        .child(small(ui, tr.tx("↓ down · ↑ up · – move the hand without touching the strings. & means “and.”")))
}

/// `LessonCoach`: one practice step at a time, help, words and a recall of the day before.
pub fn coach(cx: &Cx, source: &'static Lesson, to_check: impl Fn() + Clone + 'static) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let day = source.day;
    let guide = present::guide(tr, source);
    let steps = present::steps(tr, source);
    let count = steps.len();
    let step = move || (session(s, day).practice_step.unwrap_or(0) as usize).min(count.saturating_sub(1));
    let set_step = move |i: usize| {
        s.lessons.update(|l| l.update(day, LessonPatch { practice_step: Some(i as u32), ..LessonPatch::default() }))
    };

    let c = cx.clone();
    let tune = w::button(ui, tr.tx("Tune up first"), move || c.go_tool("tuner")).variant("quiet");
    let top = w::wrap(ui)
        .fill_width()
        .gap(u * 3.0)
        .justify(Justify::SpaceBetween)
        .align(Align::Start)
        .child(
            w::column(ui)
                .gap(u)
                .child(eyebrow(ui, tr.tx("Start here")))
                .child(crate::view::type_role(w::heading(ui, 3, tr.tx("One step at a time.")), false, 20.0, 600.0)),
        )
        .child(tune);

    // The step panel; its heading takes focus when the step changes.
    let shown_step: Rc<Cell<Option<usize>>> = Rc::default();
    let c = cx.clone();
    let check = to_check.clone();
    let panel = region(ui, step, move |&at| {
        let (ui, tr) = (&c.ui, c.tr);
        let dots = (0..count).fold(w::row(ui).gap(u * 1.5), |row, i| {
            let label = tr.fx("Go to practice step {n}", &[("n", (i + 1).to_string())]);
            let on = i == at;
            let b = w::button(ui, (i + 1).to_string(), move || set_step(i))
                .variant(if on { "primary" } else { "quiet" })
                .semantics(move || {
                    let sem = Semantics::new(Role::Button).label(label.clone()).action(Action::Click);
                    if on { sem.current(Current::Step) } else { sem }
                });
            row.child(b)
        });
        let dots = dots.semantics(Semantics::new(Role::Navigation).label(tr.tx("Practice steps")));
        let Some(current) = steps.get(at) else { return w::column(ui) };
        let heading = crate::view::type_role(w::heading(ui, 4, current.title.clone()), false, 18.0, 600.0).focus_target();
        if shown_step.replace(Some(at)).is_some_and(|before| before != at) {
            let h = heading.clone();
            ui.after(Duration::ZERO, move || {
                h.scroll_into_view();
                h.focus();
            });
        }
        let mut panel = w::column(ui)
            .gap(u * 3.0)
            .padding(Insets::all(u * 4.0))
            .fill_width()
            .style(Style::new().background(ColorRole::Panel).border(ColorRole::Line).border_width(1.0).radius(14.0))
            .child(
                w::wrap(ui)
                    .fill_width()
                    .gap(u * 3.0)
                    .justify(Justify::SpaceBetween)
                    .align(Align::Center)
                    .child(eyebrow(
                        ui,
                        tr.fx("Step {n} of {m}", &[("n", (at + 1).to_string()), ("m", count.to_string())]),
                    ))
                    .child(dots),
            )
            .child(heading)
            .child(
                w::text(ui, current.instruction.clone())
                    .style(Style::new().text_size(remedy_ui::style::Dp::Px(ui.theme().type_scale.body + 2.0))),
            );
        if day == 9 && at >= 2 {
            panel = panel.child(rhythm_table(&c));
        }
        let back = w::button(ui, tr.tx("Previous step"), move || set_step(at.saturating_sub(1)))
            .variant("quiet")
            .disabled(at == 0);
        let onward = if at + 1 < count {
            w::button(ui, tr.tx("Next step"), move || set_step(at + 1)).variant("primary")
        } else {
            let t = check.clone();
            w::button(ui, tr.tx("Try the self-check"), t).variant("primary")
        };
        panel.child(w::wrap(ui).gap(u * 2.0).child(back).child(onward))
    });

    // Help.
    let help = Signal::new(false);
    let c = cx.clone();
    let help_button = w::button(
        ui,
        move || if help.get() { tr.tx("Hide smaller step") } else { tr.tx("Stuck? Make it smaller") },
        move || help.update(|h| *h = !*h),
    )
    .semantics(move || {
        let label = if help.get() { tr.tx("Hide smaller step") } else { tr.tx("Stuck? Make it smaller") };
        Semantics::new(Role::Button).label(label).expanded(help.get()).action(Action::Click)
    });
    let jump = to_check.clone();
    let actions = w::wrap(ui)
        .gap(u * 3.0)
        .align(Align::Center)
        .child(help_button)
        .child(w::button(ui, tr.tx("Open metronome"), move || c.go_tool("metronome")).variant("quiet"))
        .child(w::button(ui, tr.tx("Jump to self-check"), jump).variant("quiet"));
    let rescue = visible_when(
        recall_box(cx, w::text(ui, guide.rescue.clone())).semantics(Semantics::new(Role::Status).live(Live::Polite)),
        move || help.get(),
    );

    // Words.
    let terms = present::terms(tr, source).into_iter().fold(w::column(ui).gap(u * 3.0).fill_width(), |col, t| {
        col.child(
            w::column(ui)
                .gap(u)
                .fill_width()
                .child(
                    w::text(ui, t.term).style(Style::new().weight(600.0).foreground(ColorRole::Accent)),
                )
                .child(w::text(ui, t.meaning)),
        )
    });
    let words = w::disclosure(
        ui,
        tr.tx("What do these words mean?"),
        terms.padding(Insets { top: u * 3.0, ..Insets::all(0.0) }),
        Signal::new(false),
    );

    let mut body = coach_card(ui)
        .gap(u * 5.0)
        .semantics(Semantics::new(Role::Region).label(tr.tx("One step at a time.")))
        .child(top)
        .child(w::text(ui, tr.tx("Take as long as you need on each step. You can stop and return here later. The lesson number is a place in the path, not a deadline.")))
        .child(panel)
        .child(
            w::column(ui)
                .gap(u * 2.0)
                .fill_width()
                .child(eyebrow(ui, tr.tx("What to listen for")))
                .child(w::text(ui, guide.listen.clone()))
                .child(muted(ui, tr.tx("Try the exercise three times slowly. If it keeps breaking down, use the smaller step below. Clear, comfortable playing matters more than speed."))),
        )
        .child(actions)
        .child(rescue)
        .child(words);

    // The day before, from memory.
    if let Some(previous) = day.checked_sub(1).and_then(lesson) {
        let before = present::lesson(tr, previous);
        let recall = Signal::new(false);
        let reveal = w::link(
            ui,
            move || if recall.get() { tr.tx("Hide recall target") } else { tr.tx("Reveal recall target") },
            move || recall.update(|r| *r = !*r),
        )
        .semantics(move || {
            let label = if recall.get() { tr.tx("Hide recall target") } else { tr.tx("Reveal recall target") };
            Semantics::new(Role::Button).label(label).expanded(recall.get()).action(Action::Click)
        });
        let link_color = remedy_ui::style::ensure_contrast(ui.theme().colors.accent, ui.theme().colors.card, 4.5);
        let mut link = TextStylePatch::link(1);
        link.color = Some(link_color);
        let c = cx.clone();
        let target = ui
            .el("label")
            .text(RichText::new().text(&format!("{} ", before.mastery_check)).styled(&tr.tx("Revisit lesson"), link))
            .fill_width()
            .on_link(move |_| c.go(&format!("/learn/{}", previous.day)));
        let inner = w::column(ui)
            .gap(u * 2.0)
            .padding(Insets { top: u * 3.0, ..Insets::all(0.0) })
            .fill_width()
            .child(muted(
                ui,
                tr.fx(
                    "If you have practiced lesson {day}, try its skill from memory: {title}.",
                    &[("day", previous.day.to_string()), ("title", before.title.clone())],
                ),
            ))
            .child(w::row(ui).child(reveal))
            .child(visible_when(target, move || recall.get()));
        body = body.child(w::disclosure(
            ui,
            tr.tx("Optional warm-up: revisit the previous lesson"),
            inner,
            Signal::new(false),
        ));
    }
    body
}

/// The radio dot of a rating (the engine's `radio` look).
fn radio_dot(cx: &Cx) -> El {
    let size = cx.ui.theme().type_scale.body + 3.0;
    cx.ui.el("radio").width(size).height(size).layout(|l| l.shrink = 0.0).paint(|p| {
        if p.states.contains(remedy_ui::style::States::CHECKED) {
            let r = p.size.width * 0.25;
            let c = Point::new(p.size.width / 2.0, p.size.height / 2.0);
            p.list.fill_rounded(
                Rect::new(c.x - r, c.y - r, c.x + r, c.y + r),
                CornerRadii::all(r),
                remedy_ui::paint::Brush::Solid(p.style.foreground),
            );
        }
    })
}

/// `LessonReflection`: how it felt, a note, saving practice and completing the lesson.
pub fn reflection(cx: &Cx, source: &'static Lesson, heading: El, on_next: impl Fn() + 'static) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let day = source.day;
    let shown = present::lesson(tr, source);
    let guide = present::guide(tr, source);
    let rating: Signal<Option<Confidence>> = Signal::new(None);
    let saved = Signal::new(false);
    let done = move || s.app.with(|a| a.completed_lessons.contains(&day));

    let tiles = RATINGS
        .iter()
        .map(|&value| {
            let (title, detail) = rating_words(tr, value);
            let dot = radio_dot(cx);
            let (d2, t2, x2) = (dot.clone(), title.clone(), detail.clone());
            let tile = ui
                .el("button")
                .row()
                .align(Align::Start)
                .gap(u * 3.0)
                .padding(Insets::symmetric(u * 3.0, u * 3.5))
                .fill_width()
                .child(dot)
                .child(
                    w::column(ui)
                        .gap(u)
                        .grow(1.0)
                        .layout(|l| l.min_width = remedy_ui::layout::Length::Px(0.0))
                        .child(w::text(ui, title).style(Style::new().weight(600.0)))
                        // Body ink, not muted: the muted ink falls short of contrast on a hovered or chosen tile.
                        .child(w::text(ui, detail).style(
                            Style::new().text_size(remedy_ui::style::Dp::Px(ui.theme().type_scale.small)),
                        )),
                )
                .on_click(move || {
                    rating.set(Some(value));
                    saved.set(false);
                })
                .semantics(move || {
                    Semantics::new(Role::Radio)
                        .label(t2.clone())
                        .description(x2.clone())
                        .checked(rating.get() == Some(value))
                        .action(Action::Click)
                });
            let t3 = tile.clone();
            tile.bind(move || {
                let on = rating.get() == Some(value);
                d2.state(remedy_ui::style::States::CHECKED, on);
                t3.state(remedy_ui::style::States::CHECKED, on);
            })
        })
        .collect();
    let feel = w::column(ui)
        .gap(u * 2.0)
        .fill_width()
        .semantics(Semantics::new(Role::Group).label(tr.tx("How did it feel?")))
        .child(w::text(ui, tr.tx("How did it feel?")).style(Style::new().weight(500.0)))
        .child(grid(cx, tiles, |width| if width >= 640.0 { 3 } else { 1 }));

    let note_label = format!("{} {}", tr.tx("A note for your next practice"), tr.tx("(optional · saved as you type)"));
    let note = text_box(ui, note_label, &session(s, day).note, move |text| {
        s.lessons.update(|l| l.update(day, LessonPatch { note: Some(text), ..LessonPatch::default() }));
    })
    .placeholder(tr.tx("e.g. The first two steps felt easier. Repeat the last step slowly next time."))
    .max_length(500);
    let note = w::column(ui)
        .gap(u * 2.0)
        .fill_width()
        .child(
            w::wrap(ui)
                .gap(u)
                .child(w::text(ui, tr.tx("A note for your next practice")))
                .child(muted(ui, tr.tx("(optional · saved as you type)"))),
        )
        .child(note.el());

    let c = cx.clone();
    let save = move || {
        let Some(value) = rating.get_untracked().ok().flatten() else { return };
        let today = c.today();
        s.lessons.update(|l| l.assess(day, value, &today));
        c.record_practice();
        if value == Confidence::Ready {
            s.app.update(|a| a.complete_lesson(day));
        } else if s.app.with_untracked(|a| a.completed_lessons.contains(&day)).unwrap_or(false) {
            // A lower answer takes an earlier "ready" back.
            s.app.update(|a| a.uncomplete_lesson(day));
        }
        saved.set(true);
    };
    let save_label = move || {
        if saved.get() {
            tr.tx("Practice saved")
        } else if rating.get() == Some(Confidence::Ready) {
            tr.tx("Save & complete lesson")
        } else {
            tr.tx("Save practice")
        }
    };
    let save_button = w::button(ui, save_label, save).variant("primary").disabled(move || rating.get().is_none() || saved.get());
    let next = visible_when(
        w::button(ui, tr.fx("Continue to day {n}", &[("n", (day + 1).to_string())]), on_next),
        move || done() && day < 365,
    );

    let due = move || session(s, day).review_due;
    let c = cx.clone();
    let rescue = guide.rescue.clone();
    let result = region(
        ui,
        move || (saved.get(), rating.get().map(|r| r as u8), due()),
        move |(is_saved, _, due)| {
            let (ui, tr) = (&c.ui, c.tr);
            if !*is_saved {
                return w::column(ui);
            }
            let words = match rating.get_untracked().ok().flatten() {
                Some(Confidence::Building) => rescue.clone(),
                Some(Confidence::Steady) => {
                    tr.tx("Stay with this lesson. Try the target again with fewer prompts before moving on.")
                }
                _ => tr.tx("Target achieved. Move on when you want, and return to this skill after a break."),
            };
            recall_box(
                &c,
                w::column(ui)
                    .gap(u * 2.0)
                    .fill_width()
                    .child(w::text(ui, words))
                    .child(
                        w::text(
                            ui,
                            tr.fx(
                                "Practice logged. Review scheduled for {date}.",
                                &[("date", tr.day_stamp(due.as_deref().unwrap_or("")))],
                            ),
                        )
                        .style(Style::new().foreground(ColorRole::Accent)),
                    ),
            )
            .semantics(Semantics::new(Role::Status).live(Live::Polite))
        },
    );
    let last = visible_when(
        small(ui, move || {
            let sess = session(s, day);
            let title = sess.confidence.map(|c| rating_words(tr, c).0).unwrap_or_default();
            tr.fx(
                "Last check: {title} · Next review: {date}",
                &[("title", title), ("date", tr.day_stamp(sess.review_due.as_deref().unwrap_or("")))],
            )
        }),
        move || !saved.get() && due().is_some(),
    );

    coach_card(ui)
        .gap(u * 4.0)
        .semantics(Semantics::new(Role::Region).label(tr.tx("Try it on your own.")))
        .child(w::column(ui).gap(u).child(eyebrow(ui, tr.tx("When you feel ready"))).child(heading))
        .child(w::text(ui, shown.mastery_check.clone()))
        .child(muted(ui, if guitar_core::listen::exercises(source).is_empty() {
            tr.tx("Try the target twice without reading the steps. Choose the answer that fits today. Every answer saves your practice; only “Ready to move on” completes the lesson. The app does not listen to or grade your playing.")
        } else {
            tr.tx("Try the target twice without reading the steps. Choose the answer that fits today. Every answer saves your practice; only “Ready to move on” completes the lesson. The app never grades you. “Let me hear you play” can check your notes; the answer is still yours.")
        }))
        .child(feel)
        .child(note)
        .child(w::wrap(ui).gap(u * 2.0).child(save_button).child(next))
        .child(result)
        .child(last)
}
