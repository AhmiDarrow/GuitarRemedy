//! Lessons, day by day (`src/pages/LearnPage.tsx`, with `LessonCoach`, `LessonReflection` and
//! `LessonDiagramGallery`).
//!
//! Routes: `/learn` (the current day) and `/learn/:day` (`super::param(route, "/learn/:day", "day")`).

mod coach;
pub mod diagrams;

use std::time::Duration;

use guitar_core::data::{lesson, library_item, phases};
use guitar_core::lesson_store::{LessonPatch, LessonSession};
use remedy_ui::El;
use remedy_ui::a11y::{Action, Current, Role, Semantics};
use remedy_ui::core::Insets;
use remedy_ui::layout::{Align, Display, Justify};
use remedy_ui::reactive::Signal;
use remedy_ui::router::Route;
use remedy_ui::style::{ColorRole, Style};
use remedy_ui::text::{RichText, TextStylePatch};
use remedy_ui::widgets::{self as w, Icon};

use crate::cx::{Cx, Stores};
use crate::i18n::Tr;
use crate::present;
use crate::view::{card, checkbox, eyebrow, muted, region, small, visible_when};

/// The day a route asks for, as the web app reads it: `Number(param ?? currentDay)`, whole,
/// 1–365, and 1 for anything that is not a number.
pub fn day_of(param: Option<&str>, current: u32) -> u32 {
    let raw = match param {
        None => f64::from(current),
        Some(p) => {
            let p = p.trim();
            // shortcut: no hex/binary forms (`0x10`) as JS `Number` reads them; nobody links those.
            if p.is_empty() { 0.0 } else { p.parse::<f64>().unwrap_or(f64::NAN) }
        }
    };
    if raw.is_finite() { raw.floor().clamp(1.0, 365.0) as u32 } else { 1 }
}

/// A grid whose column count follows the window's width (the web's `sm:` / `lg:` columns).
pub fn grid(cx: &Cx, items: Vec<El>, columns: impl Fn(f32) -> usize + 'static) -> El {
    let u = cx.ui.theme().spacing.unit;
    let el = w::column(&cx.ui).fill_width().layout(move |l| {
        l.display = Display::Grid;
        l.gap = (u * 2.0, u * 2.0);
    });
    let (g, ui) = (el.clone(), cx.ui.clone());
    el.children(items).bind(move || {
        let n = columns(ui.window_size().width).max(1);
        let _ = g.clone().layout(move |l| l.columns = vec![crate::view::share(); n]);
    })
}

/// One or two columns: two from `sm` (640 px) up.
pub fn two_up(width: f32) -> usize {
    if width >= 640.0 { 2 } else { 1 }
}

/// A day's saved session (`sessions[day] ?? EMPTY_SESSION`), tracked.
pub fn session(s: Stores, day: u32) -> LessonSession {
    s.lessons.with(|l| l.sessions.get(&day).cloned().unwrap_or_default())
}

/// A bordered box that opens something (`coach-recall` links): a bold line over a small one.
pub fn recall_link(cx: &Cx, title: String, detail: String, role: Role, on_press: impl Fn() + 'static) -> El {
    let (ui, u) = (&cx.ui, cx.ui.theme().spacing.unit);
    let (t, d) = (title.clone(), detail.clone());
    ui.el("button")
        .column()
        .align(Align::Start)
        .gap(u)
        .padding(Insets::symmetric(u * 3.0, u * 3.5))
        .fill_width()
        .child(w::text(ui, title).style(Style::new().weight(600.0)))
        .child(small(ui, detail))
        .on_click(on_press)
        .semantics(Semantics::new(role).label(t).description(d).action(Action::Click))
}

/// A disclosure in a card (`details.card.lesson-disclosure`).
pub fn disclosure(cx: &Cx, title: impl remedy_ui::view::IntoProp<String>, body: El, open: bool) -> El {
    card(&cx.ui).child(w::disclosure(&cx.ui, title, body.fill_width(), Signal::new(open)))
}

/// A bullet list (`list-disc`).
pub fn bullets(cx: &Cx, items: &[String]) -> El {
    let (ui, u) = (&cx.ui, cx.ui.theme().spacing.unit);
    items.iter().fold(w::column(ui).gap(u * 2.0).fill_width(), |col, item| {
        col.child(
            w::row(ui)
                .gap(u * 2.0)
                .align(Align::Start)
                .child(w::text(ui, "•"))
                .child(w::text(ui, item.clone()).grow(1.0)),
        )
    })
}

fn accent_heading(cx: &Cx, level: u8, text: String) -> El {
    w::heading(&cx.ui, level, text).style(Style::new().foreground(ColorRole::Accent).text_size(remedy_ui::style::Dp::Px(14.0)))
}

fn seg_label(tr: Tr, id: &str) -> String {
    match id {
        "arrive" => tr.tx("Get ready"),
        "warmup" => tr.tx("Warm up"),
        "teach" => tr.tx("Understand"),
        "guided" => tr.tx("Practice"),
        "jam" => tr.tx("Make music"),
        "cooldown" => tr.tx("Finish"),
        other => tr.tx(other),
    }
}

/// Opens another day and makes it the current one (`go`), as the path always has: where you
/// are reading is where Home takes you back to.
fn go(cx: &Cx, day: u32) {
    cx.s.app.update(|a| a.set_current_day(day));
    cx.go(&format!("/learn/{day}"));
}

/// The page.
pub fn build(cx: &Cx, route: &Route) -> El {
    let param = super::param(route, "/learn/:day", "day");
    let current = cx.s.app.with_untracked(|a| a.current_day).unwrap_or(1);
    let day = day_of(param.as_deref(), current);
    if param.as_deref() != Some(day.to_string().as_str()) {
        let router = cx.router.clone();
        cx.ui.after(Duration::ZERO, move || router.replace(&format!("/learn/{day}")));
        return w::column(&cx.ui);
    }
    content(cx, day)
}

fn content(cx: &Cx, day: u32) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let Some(source) = lesson(day) else { return w::column(ui) };
    let shown = present::lesson(tr, source);
    let pl = &shown.private_lesson;
    let done = move || s.app.with(|a| a.completed_lessons.contains(&day));

    // Header.
    let (c1, c2) = (cx.clone(), cx.clone());
    let header = w::wrap(ui)
        .fill_width()
        .gap(u * 3.0)
        .justify(Justify::SpaceBetween)
        .align(Align::Center)
        .child(
            w::column(ui)
                .gap(u)
                .child(eyebrow(ui, tr.tx("Your guitar path")))
                .child(super::title(cx, tr.tx("Let’s play.")).style(Style::new().text_size(remedy_ui::style::Dp::Px(24.0))))
                .child(muted(ui, tr.fx("Lesson {day} of 365 · Learn at your own pace", &[("day", day.to_string())]))),
        )
        .child(
            w::row(ui)
                .gap(u * 2.0)
                .child(
                    w::icon_button(ui, Icon::ChevronLeft, tr.tx("Previous lesson"), move || go(&c1, day - 1))
                        .variant("quiet")
                        .disabled(day <= 1),
                )
                .child(
                    w::icon_button(ui, Icon::ChevronRight, tr.tx("Next lesson"), move || go(&c2, day + 1))
                        .variant("quiet")
                        .disabled(day >= 365),
                ),
        );

    // Title, phase and goal.
    let accent = ui.theme().colors.accent;
    let pill = w::text(ui, present::phase_label(tr, source.phase)).variant("small").style(
        Style::new()
            .foreground(ColorRole::Accent)
            .background(accent.with_alpha(0.1))
            .border(accent.with_alpha(0.3))
            .border_width(1.0)
            .radius(999.0)
            .padding(Insets::symmetric(u, u * 3.0)),
    );
    let completed_note = visible_when(
        w::row(ui)
            .gap(u)
            .align(Align::Center)
            .child(w::icon(ui, Icon::Check, ui.theme().type_scale.small + 4.0).style(Style::new().foreground(ColorRole::Accent)))
            .child(small(ui, tr.tx("Completed · practice again anytime")).style(Style::new().foreground(ColorRole::Accent))),
        done,
    );
    let mut goal_patch = TextStylePatch::bold();
    goal_patch.color = Some(accent);
    let goal = ui
        .el("label")
        .text(RichText::new().styled(&tr.tx("Your goal: "), goal_patch).text(&shown.mastery_check))
        .fill_width();
    let intro = w::column(ui)
        .gap(u * 2.0)
        .fill_width()
        .child(w::wrap(ui).gap(u * 2.0).align(Align::Center).child(pill).child(completed_note))
        .child(crate::view::type_role(w::heading(ui, 2, shown.title.clone()), false, 22.0, 600.0))
        .child(goal);

    // The self-check comes first so the coach's links can reach its heading.
    let check_heading = crate::view::type_role(w::heading(ui, 3, tr.tx("Try it on your own.")), false, 20.0, 600.0).focus_target();
    let to_check = {
        let h = check_heading.clone();
        move || {
            h.scroll_into_view();
            h.focus();
        }
    };
    let c3 = cx.clone();
    let reflection = coach::reflection(cx, source, check_heading, move || go(&c3, day + 1));
    let coach = coach::coach(cx, source, to_check.clone());

    let mut article = w::column(ui).gap(u * 5.0).fill_width().child(intro).child(coach);

    // Pictures.
    let pictures: Vec<_> = source.diagrams.clone();
    if let Some(gallery) = diagrams::gallery(
        cx,
        &pictures,
        tr.tx("Your guitar map"),
        tr.tx("Match the string names on the picture to your guitar."),
    ) {
        article = article.child(card(ui).child(gallery).child(muted(
            ui,
            tr.tx("○ = play the string open · × = leave it silent · a dot = press at that fret. Read the string labels beneath each chord picture; e is the thinnest E."),
        )));
    }

    // Lesson materials.
    let related: Vec<_> = source.library_ids.iter().filter_map(|id| library_item(id)).collect();
    if !related.is_empty() {
        let links = related
            .into_iter()
            .map(|item| {
                let (c, id) = (cx.clone(), item.id.clone());
                recall_link(
                    cx,
                    present::library_title(tr, item),
                    tr.fx("{kind} · Open in library", &[("kind", present::kind_label(tr, item.kind))]),
                    Role::Link,
                    move || c.go(&format!("/library?item={}", super::home::encode_component(&id))),
                )
            })
            .collect();
        let body = w::column(ui)
            .gap(u * 3.0)
            .padding(Insets { top: u * 3.0, ..Insets::all(0.0) })
            .child(muted(ui, tr.tx("Open a chord, scale, or song to explore it. Your place in this lesson is saved.")))
            .child(grid(cx, links, two_up));
        article = article.child(disclosure(
            cx,
            tr.tx("Lesson materials · diagrams, tabs, and playback"),
            body,
            day == 12 || day == 16,
        ));
    }

    if let Some(listen) = crate::widgets::listen::check(cx, source) {
        article = article.child(listen);
    }
    article = article.child(reflection);
    article = article.child(full_session(cx, day, pl, to_check));

    // The idea behind it.
    let idea = w::column(ui)
        .gap(u * 2.0)
        .padding(Insets { top: u * 3.0, ..Insets::all(0.0) })
        .child(w::text(ui, shown.theory_bite.clone()))
        .child(accent_heading(cx, 3, tr.tx("What you are learning")))
        .child(bullets(cx, &shown.goals))
        .child(accent_heading(cx, 3, tr.tx("Common problems to check")))
        .child(bullets(cx, &pl.common_mistakes));
    article = article.child(disclosure(cx, tr.tx("Understand the idea behind this lesson"), idea, false));

    w::column(ui)
        .gap(u * 5.0)
        .fill_width()
        .child(header)
        .child(article.semantics(Semantics::new(Role::Article).label(shown.title.clone())))
        .child(progress(cx, day, source.phase))
}

/// The optional long session, a section at a time.
fn full_session(
    cx: &Cx,
    day: u32,
    pl: &guitar_core::data::PrivateLesson,
    to_check: impl Fn() + Clone + 'static,
) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let segments = pl.segments.clone();
    let count = segments.len();
    let active =
        move || (session(s, day).segment as usize).min(count.saturating_sub(1));
    let set_segment = move |i: usize| {
        s.lessons.update(|l| l.update(day, LessonPatch { segment: Some(i as u32), ..LessonPatch::default() }))
    };
    let c = cx.clone();
    let part = region(ui, active, move |&at| {
        let (ui, tr) = (&c.ui, c.tr);
        let nav = segments.iter().enumerate().fold(w::wrap(ui).gap(u * 2.0), |nav, (i, seg)| {
            let label =
                tr.fx("{label} · {n} min", &[("label", seg_label(tr, &seg.id)), ("n", guitar_core::js::num(seg.minutes))]);
            let on = i == at;
            let b = w::button(ui, label.clone(), move || set_segment(i))
                .variant(if on { "" } else { "quiet" })
                .semantics(Semantics::new(Role::Button).label(label).checked(on).action(Action::Click));
            b.state(remedy_ui::style::States::CHECKED, on);
            nav.child(b)
        });
        let nav = nav.semantics(Semantics::new(Role::Navigation).label(tr.tx("Full session sections")));
        let Some(seg) = segments.get(at) else { return nav };
        let checks = seg.you_do.iter().enumerate().fold(w::column(ui).gap(u * 3.0).fill_width(), |col, (i, text)| {
            let key = format!("{}-{i}", seg.id);
            let (k1, k2) = (key.clone(), key);
            let read = move || session(s, day).checked.get(&k1).copied().unwrap_or(false);
            let write = move |on: bool| {
                let mut checked = session(s, day).checked;
                checked.insert(k2.clone(), on);
                s.lessons.update(|l| l.update(day, LessonPatch { checked: Some(checked), ..LessonPatch::default() }));
            };
            let row = checkbox(ui, text.clone(), read.clone(), write);
            let r = row.clone();
            col.child(row.bind(move || {
                let _ = r.clone().style(Style::new().foreground(if read() { ColorRole::Muted } else { ColorRole::Text }));
            }))
        });
        let mut panel = w::column(ui)
            .gap(u * 3.0)
            .padding(Insets::all(u * 4.0))
            .fill_width()
            .style(Style::new().border(ColorRole::Line).border_width(1.0).radius(12.0))
            .child(w::heading(ui, 3, seg_label(tr, &seg.id)))
            .child(w::text(ui, seg.coach.clone()))
            .child(checks);
        if let Some(tip) = &seg.tip {
            panel = panel.child(w::text(ui, tip.clone()).style(Style::new().foreground(ColorRole::Accent)));
        }
        let back = w::button(ui, tr.tx("Previous section"), move || set_segment(at.saturating_sub(1)))
            .variant("quiet")
            .disabled(at == 0);
        let onward = if at + 1 < count {
            w::button(ui, tr.tx("Next section"), move || set_segment(at + 1))
        } else {
            let t = to_check.clone();
            w::button(ui, tr.tx("Return to self-check"), t)
        };
        panel = panel.child(w::wrap(ui).gap(u * 2.0).child(back).child(onward));
        w::column(ui).gap(u * 4.0).fill_width().child(nav).child(panel)
    });
    let body = w::column(ui)
        .gap(u * 4.0)
        .padding(Insets { top: u * 3.0, ..Insets::all(0.0) })
        .child(muted(ui, tr.tx("Optional extra practice. The times are suggestions. You can repeat a section or finish early.")))
        .child(part);
    disclosure(
        cx,
        tr.fx("Want more practice? Full session · about {n} minutes", &[("n", guitar_core::js::num(pl.duration_min))]),
        body,
        false,
    )
}

/// Progress in the phase, the phases and the days around this one.
fn progress(cx: &Cx, day: u32, phase: guitar_core::data::LessonPhase) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let span = phases().iter().find(|p| p.phase == phase).cloned();
    let (start, end) = span.as_ref().map_or((1, 365), |p| (p.start, p.end));
    let total = end - start + 1;
    let in_phase = move || s.app.with(|a| a.completed_lessons.iter().filter(|d| (start..=end).contains(*d)).count());
    let pct = move || (in_phase() as f64 / f64::from(total) * 100.0).round() as f32;
    let bar_value = Signal::new(Some(0.0f32));
    let bar = w::progress(ui, tr.tx("Phase completion"), bar_value).bind(move || bar_value.set(Some(pct() / 100.0)));
    let phase_buttons = phases().iter().fold(w::wrap(ui).gap(u * 2.0), |row, p| {
        let (c, to) = (cx.clone(), p.start);
        row.child(
            w::button(
                ui,
                tr.fx(
                    "{phase} · {start}–{end}",
                    &[("phase", present::phase_label(tr, p.phase)), ("start", p.start.to_string()), ("end", p.end.to_string())],
                ),
                move || go(&c, to),
            )
            .variant("quiet"),
        )
    });
    let nearby = [-2i64, -1, 0, 1, 2]
        .iter()
        .map(|n| i64::from(day) + n)
        .filter(|d| (1..=365).contains(d))
        .map(|d| {
            let d = d as u32;
            let line = move || {
                if s.app.with(|a| a.completed_lessons.contains(&d)) {
                    tr.fx("Lesson {day} · Completed", &[("day", d.to_string())])
                } else {
                    tr.fx("Lesson {day}", &[("day", d.to_string())])
                }
            };
            let title = lesson(d).map(|l| present::lesson_title(tr, l)).unwrap_or_default();
            let c = cx.clone();
            let (l2, t2) = (line, title.clone());
            ui.el("button")
                .column()
                .align(Align::Start)
                .gap(u)
                .padding(Insets::symmetric(u * 3.0, u * 3.5))
                .fill_width()
                .child(w::text(ui, line).style(Style::new().foreground(ColorRole::Accent)))
                .child(w::text(ui, title))
                .on_click(move || go(&c, d))
                .semantics(move || {
                    let sem = Semantics::new(Role::Button).label(l2()).description(t2.clone()).action(Action::Click);
                    if d == day { sem.current(Current::Page) } else { sem }
                })
        })
        .collect();
    let body = w::column(ui)
        .gap(u * 3.0)
        .padding(Insets { top: u * 3.0, ..Insets::all(0.0) })
        .child(muted(ui, move || {
            tr.fx(
                "{phase}: {done} of {total} complete",
                &[
                    ("phase", present::phase_label(tr, phase)),
                    ("done", in_phase().to_string()),
                    ("total", total.to_string()),
                ],
            )
        }))
        .child(bar)
        .child(phase_buttons)
        .child(crate::view::type_role(w::heading(ui, 3, tr.tx("Nearby lessons")), false, 14.0, 600.0))
        .child(grid(cx, nearby, two_up));
    disclosure(
        cx,
        move || {
            tr.fx(
                "Your progress & other lessons · {n} completed",
                &[("n", s.app.with(|a| a.completed_lessons.len()).to_string())],
            )
        },
        body,
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::day_of;

    #[test]
    fn days_as_the_web_reads_them() {
        assert_eq!(day_of(None, 7), 7);
        assert_eq!(day_of(Some("3.5"), 1), 3);
        assert_eq!(day_of(Some("0"), 9), 1);
        assert_eq!(day_of(Some("999"), 9), 365);
        assert_eq!(day_of(Some("abc"), 9), 1);
        assert_eq!(day_of(Some(""), 9), 1);
        assert_eq!(day_of(Some("-4"), 9), 1);
        assert_eq!(day_of(Some("12"), 9), 12);
    }
}
