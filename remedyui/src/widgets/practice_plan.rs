//! The daily plan, its preferences, the journal and the review queue
//! (`components/PracticePlan.tsx`, `ReviewQueue` in `components/LessonCoach.tsx`).

use std::rc::Rc;

use guitar_core::data::{lesson, library_item};
use guitar_core::lesson_store::due_lessons;
use guitar_core::practice_plan::{PlanStep, practice_plan};
use guitar_core::practice_store::{PracticeFocus, practice_week};
use remedy_ui::El;
use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::core::Insets;
use remedy_ui::layout::{Align, Display};
use remedy_ui::reactive::Signal;
use remedy_ui::widgets::{self as w, Icon};

use crate::cx::Cx;
use crate::i18n::Tr;
use crate::present;
use crate::view::{card, choice, coach_card, eyebrow, muted, region, small, tile, visible_when};

const FOCUSES: [PracticeFocus; 4] =
    [PracticeFocus::Balanced, PracticeFocus::Chords, PracticeFocus::Rhythm, PracticeFocus::Lead];

/// Daily time, days a week and musical focus (`PracticePreferences`).
pub fn preferences(cx: &Cx) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let minutes = [10u32, 20, 30];
    let row = w::wrap(ui).gap(ui.theme().spacing.unit * 3.0).fill_width();
    let cell = |el: El| crate::view::flex_cell(el, 150.0);
    row.child(cell(choice(
        ui,
        tr.tx("Daily time"),
        minutes.iter().map(|n| tr.fx("{n} minutes", &[("n", n.to_string())])).collect(),
        move || s.practice.with(|p| minutes.iter().position(|m| *m == p.minutes).unwrap_or(1)),
        move |i| s.practice.update(|p| p.configure(Some(minutes[i.min(2)]), None, None)),
    )))
    .child(cell(choice(
        ui,
        tr.tx("Days per week"),
        (1..=7)
            .map(|n| if n == 1 { tr.tx("1 day") } else { tr.fx("{n} days", &[("n", n.to_string())]) })
            .collect(),
        move || s.practice.with(|p| p.days.clamp(1, 7) as usize - 1),
        move |i| s.practice.update(|p| p.configure(None, Some(i as u32 + 1), None)),
    )))
    .child(cell(choice(
        ui,
        tr.tx("Musical focus"),
        vec![
            tr.tx("A little of everything"),
            tr.tx("Chords & changes"),
            tr.tx("Rhythm & riffs"),
            tr.tx("Scales & lead"),
        ],
        move || s.practice.with(|p| FOCUSES.iter().position(|f| *f == p.focus).unwrap_or(0)),
        move |i| s.practice.update(|p| p.configure(None, None, Some(FOCUSES[i.min(3)]))),
    )))
}

/// A plan step's title in the chosen language (the web app built it from presented content).
pub fn step_title(tr: Tr, step: &PlanStep) -> String {
    if let Some(item) = step.item_id.and_then(library_item) {
        return present::library_title(tr, item);
    }
    match step.lesson_day.and_then(lesson) {
        Some(l) if step.title.key == "Recall: {title}" => {
            tr.fx("Recall: {title}", &[("title", present::lesson_title(tr, l))])
        }
        Some(l) => present::lesson_title(tr, l),
        None => tr.msg(&step.title),
    }
}

/// Opens a step's route, with the tool it asks for.
pub fn open_step(cx: &Cx, step: &PlanStep) {
    match step.tool {
        Some(tool) => cx.go_with(&step.to, &format!("tool={tool}")),
        None => cx.go(&step.to),
    }
}

fn plan_now(cx: &Cx) -> Vec<PlanStep> {
    let s = cx.s;
    let (day, favorites) = s.app.with(|a| (a.current_day, a.favorites.clone()));
    let (minutes, focus) = s.practice.with(|p| (p.minutes, p.focus));
    let today = cx.today();
    s.lessons.with(|l| practice_plan(day, i64::from(minutes), focus, &l.sessions, &favorites, &today))
}

/// Today's three steps with timers (`PracticePlan`).
pub fn plan(cx: &Cx) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let open = Signal::new(false);
    let has_timer = move || s.practice.with(|p| p.active.is_some());
    let c = cx.clone();
    let steps = region(
        ui,
        move || {
            plan_now(&c)
                .iter()
                .map(|p| (step_title(c.tr, p), p.minutes, tr.msg(&p.detail), p.to.clone(), p.tool, p.kind))
                .collect::<Vec<_>>()
        },
        {
            let c = cx.clone();
            move |_| {
                let ui = &c.ui;
                let list = w::wrap(ui).gap(u * 3.0).fill_width();
                let starts = [tr.tx("Start warm-up"), tr.tx("Start lesson"), tr.tx("Start music")];
                plan_now(&c).into_iter().enumerate().fold(list, |list, (i, step)| {
                    let title = step_title(tr, &step);
                    let step = Rc::new(step);
                    let (c1, s1, t1) = (c.clone(), step.clone(), title.clone());
                    let start = w::button(ui, starts[i.min(2)].clone(), move || {
                        c1.start_practice(&t1, s1.minutes as f64);
                        open_step(&c1, &s1);
                    })
                    .disabled(has_timer);
                    let (c2, s2) = (c.clone(), step.clone());
                    let item = crate::view::flex_cell(card(ui), 220.0)
                        .child(
                            w::row(ui)
                                .fill_width()
                                .child(small(ui, format!("{}. {}", i + 1, tr.tx(step.kind))).style(remedy_ui::style::Style::new().foreground(remedy_ui::style::ColorRole::Accent)))
                                .child(w::spacer(ui))
                                .child(
                                    // A clock before the minutes (`Clock3`), all in mint.
                                    w::row(ui)
                                        .gap(4.0)
                                        .align(remedy_ui::layout::Align::Center)
                                        .style(remedy_ui::style::Style::new().foreground(remedy_ui::style::ColorRole::Accent))
                                        .child(w::icon(ui, Icon::Clock, 12.0))
                                        .child(small(ui, tr.fx("{n} min", &[("n", step.minutes.to_string())])).style(
                                            remedy_ui::style::Style::new().foreground(remedy_ui::style::ColorRole::Accent),
                                        )),
                                ),
                        )
                        .child(w::heading(ui, 3, title))
                        .child(muted(ui, tr.msg(&step.detail)).grow(1.0))
                        .child(start.fill_width())
                        .child(w::link(ui, tr.tx("Open without timer"), move || open_step(&c2, &s2)));
                    list.child(item)
                })
            }
        },
    );
    let c3 = cx.clone();
    coach_card(ui)
        .semantics(move || {
            let n = s.practice.with(|p| p.minutes).to_string();
            Semantics::new(Role::Region).label(tr.fx("Your {n}-minute practice", &[("n", n)]))
        })
        .child(eyebrow(ui, tr.tx("A little structure. Room to explore.")))
        .child(crate::view::type_role(w::heading(ui, 2, move || tr.fx("Your {n}-minute practice", &[("n", s.practice.with(|p| p.minutes).to_string())])), true, 24.0, 600.0))
        .child(muted(
            ui,
            tr.tx("Start with recall, build one skill, then make music. The timer follows you between pages and pauses when the app is hidden."),
        ))
        .child(w::disclosure(ui, tr.tx("Adjust my practice plan"), preferences(cx), open))
        .child(steps)
        .child(visible_when(
            w::text(ui, tr.tx("A practice timer is already open. Save or discard it before starting another.")).style(remedy_ui::style::Style::new().foreground(remedy_ui::style::ColorRole::Accent)),
            has_timer,
        ))
        .child(w::row(ui).child(w::link(ui, tr.tx("See your practice journal"), move || {
            c3.go_with("/profile", "focus=practice-journal")
        })))
        .padding(Insets::all(u * 5.0))
}

/// The last seven days of timed practice and the saved entries (`PracticeJournal`).
pub fn journal(cx: &Cx) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let c = cx.clone();
    let week = move || s.practice.with(|p| practice_week(&p.entries, &c.today()));
    let goal = move || s.practice.with(|p| (p.minutes, p.days));
    let w1 = week.clone();
    let summary = move || {
        let week = w1();
        let (minutes, days) = goal();
        let done = week.iter().filter(|d| d.seconds >= f64::from(minutes) * 60.0).count();
        let total = (week.iter().map(|d| d.seconds).sum::<f64>() / 60.0).floor();
        (total as i64, done, minutes, days)
    };
    let s1 = summary.clone();
    let s2 = summary.clone();
    let w2 = week.clone();
    let key = move || (w2().iter().map(|d| (d.date.clone(), d.seconds as i64)).collect::<Vec<_>>(), goal().0);
    let days = region(ui, key, {
        let ui = ui.clone();
        let week = week.clone();
        move |_| {
            let minutes = goal().0;
            let grid = w::column(&ui)
                .fill_width()
                .layout(|l| {
                    l.display = Display::Grid;
                    l.columns = vec![crate::view::share(); 7];
                    l.gap = (4.0, 4.0);
                })
                .semantics(Semantics::new(Role::Group).label(tr.tx("Last seven days of timed practice")));
            week().into_iter().fold(grid, |grid, d| {
                let complete = d.seconds >= f64::from(minutes) * 60.0;
                let mins = (d.seconds / 60.0).floor() as i64;
                let cell = w::card(&ui)
                    .align(Align::Center)
                    .gap(u)
                    .padding(Insets::symmetric(u * 2.5, 0.0))
                    .child(small(&ui, tr.weekday_short(d.weekday)))
                    .child(w::heading(&ui, 3, mins.to_string()))
                    .child(small(&ui, tr.tx("min")))
                    .semantics(Semantics::new(Role::Group).label(format!(
                        "{} {mins} {}",
                        d.date,
                        tr.tx("min")
                    )));
                grid.child(if complete { crate::view::accented(cell) } else { cell })
            })
        }
    });
    let entries = region(
        ui,
        move || s.practice.with(|p| p.entries.iter().take(10).map(|e| e.id.clone()).collect::<Vec<_>>()),
        {
            let c = cx.clone();
            move |_| {
                let ui = &c.ui;
                let entries = s.practice.with(|p| p.entries.iter().take(10).cloned().collect::<Vec<_>>());
                if entries.is_empty() {
                    let c2 = c.clone();
                    return w::wrap(ui)
                        .gap(u)
                        .align(Align::Center)
                        .child(muted(ui, tr.tx("Your first saved practice will appear here.")))
                        .child(w::link(ui, tr.tx("Start from your daily plan."), move || c2.go("/")));
                }
                entries.into_iter().fold(w::column(ui).gap(u * 3.0).fill_width(), |list, e| {
                    let id = e.id.clone();
                    let name = tr.fx(
                        "Delete practice entry: {title} on {date}",
                        &[("title", e.title.clone()), ("date", e.date.clone())],
                    );
                    let delete = w::button(ui, tr.tx("Delete"), move || s.practice.update(|p| p.remove(&id)))
                        .variant("quiet")
                        .semantics(Semantics::new(Role::Button).label(name).action(Action::Click));
                    let mins = (e.seconds / 60.0).floor() as i64;
                    let words = w::column(ui)
                        .gap(u)
                        .grow(1.0)
                        .layout(|l| l.min_width = remedy_ui::layout::Length::Px(0.0))
                        .child(w::text(ui, e.title.clone()).data_text())
                        .child(small(
                            ui,
                            format!("{} · {}", e.date, tr.fx("{n} min", &[("n", mins.to_string())])),
                        ));
                    let mut item = w::card(ui).gap(u * 2.0).padding(Insets::all(u * 4.0)).fill_width().child(
                        w::row(ui).gap(u * 3.0).align(Align::Start).fill_width().child(words).child(delete),
                    );
                    if !e.note.is_empty() {
                        item = item.child(w::text(ui, e.note.clone()).data_text());
                    }
                    list.child(item)
                })
            }
        },
    );
    let open = Signal::new(false);
    coach_card(ui)
        .child(eyebrow(ui, tr.tx("Your practice journal")))
        .child(crate::view::type_role(w::heading(ui, 2, move || tr.fx("{n} minutes in the last 7 days", &[("n", s1().0.to_string())])), false, 20.0, 600.0))
        .child(muted(ui, move || {
            let (_, done, minutes, days) = s2();
            tr.fx(
                "{done} of {goal} goal days · {n} minutes makes a goal day. This journal counts saved timer sessions; lesson self-checks stay in your lesson history.",
                &[("done", done.to_string()), ("goal", days.to_string()), ("n", minutes.to_string())],
            )
        }))
        .child(days)
        .child(w::disclosure(ui, tr.tx("Practice goals"), preferences(cx), open))
        .child(entries)
}

/// Lessons whose review has come (`ReviewQueue`); nothing when none has.
pub fn review_queue(cx: &Cx) -> El {
    let (ui, s) = (&cx.ui, cx.s);
    let c = cx.clone();
    region(ui, move || s.lessons.with(|l| due_lessons(&l.sessions, &c.today())), {
        let c = cx.clone();
        move |due: &Vec<u32>| {
            let (ui, tr) = (&c.ui, c.tr);
            if due.is_empty() {
                return w::column(ui);
            }
            let u = ui.theme().spacing.unit;
            let row = w::wrap(ui).gap(u * 2.0).fill_width();
            let row = due.iter().take(3).fold(row, |row, &day| {
                let title = lesson(day).map(|l| present::lesson_title(tr, l)).unwrap_or_default();
                let c2 = c.clone();
                let label = tr.fx("Review day {day}", &[("day", day.to_string())]);
                let hint: Rc<dyn Fn() -> String> = Rc::new(move || title.clone());
                row.child(
                    tile(
                        ui,
                        Icon::Refresh,
                        move || label.clone(),
                        Some(hint),
                        move || c2.go(&format!("/learn/{day}")),
                    )
                    .grow(1.0),
                )
            });
            coach_card(ui)
                .semantics(Semantics::new(Role::Region).label(tr.tx("Practice reviews")))
                .child(eyebrow(ui, tr.fx("Keep what you learned · {n} due for review", &[("n", due.len().to_string())])))
                .child(crate::view::type_role(w::heading(ui, 2, tr.tx("A little recall before something new.")), true, 20.0, 600.0))
                .child(muted(
                    ui,
                    tr.tx("Try a previous target from memory, then save a fresh self-check to plan its next review."),
                ))
                .child(row)
        }
    })
}
