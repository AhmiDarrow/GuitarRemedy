//! Home (`src/pages/HomePage.tsx`): the welcome, today's plan, reviews, progress, the next
//! lesson, a few library picks and the quick launch.

use std::rc::Rc;

use guitar_core::data::{LibraryKind, lesson, lessons, library};
use remedy_ui::El;
use remedy_ui::a11y::{Role, Semantics};
use remedy_ui::core::Insets;
use remedy_ui::image::{Fit, image};
use remedy_ui::layout::{Align, Length};
use remedy_ui::reactive::Signal;
use remedy_ui::router::Route;
use remedy_ui::style::Style;
use remedy_ui::widgets::{self as w, Icon};

use crate::cx::Cx;
use crate::present;
use crate::shell::hero_picture;
use crate::view::{action, card, eyebrow, muted, region, small, stat, tile};
use crate::widgets::practice_plan;

/// The path's progress, 0–100 (`Math.round(completed / CURRICULUM.length * 100)`).
pub fn progress_percent(completed: usize) -> u32 {
    let total = lessons().len().max(1);
    (completed as f64 / total as f64 * 100.0).round() as u32
}

/// A grid of tiles: `wide` columns on a wide window (`lg`), three on a middling one (`sm`),
/// two on a phone, as the web's `grid-cols-2 sm:grid-cols-3 lg:grid-cols-4`.
pub fn tiles(cx: &Cx, wide: usize, items: Vec<El>) -> El {
    let u = cx.ui.theme().spacing.unit;
    let grid = w::column(&cx.ui).fill_width().layout(move |l| {
        l.display = remedy_ui::layout::Display::Grid;
        l.gap = (u * 2.0, u * 2.0);
    });
    let (g, ui) = (grid.clone(), cx.ui.clone());
    grid.children(items).bind(move || {
        let width = ui.window_size().width;
        let n = if width >= 1024.0 {
            wide
        } else if width >= 640.0 {
            3.min(wide)
        } else {
            2
        };
        let _ = g.clone().layout(move |l| l.columns = vec![crate::view::share(); n]);
    })
}

/// The page.
pub fn build(cx: &Cx, _route: &Route) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let c = cx.clone();

    let current = move || s.app.with(|a| a.current_day);
    let shown = move || lesson(current()).or_else(|| lesson(1));
    let shown_title = move || shown().map(|l| present::lesson_title(tr, l));

    // Welcome.
    let name = move || {
        let n = s.app.with(|a| a.display_name.trim().to_owned());
        if n.is_empty() { tr.tx("Player") } else { n }
    };
    let c1 = c.clone();
    let open_day = action(
        ui,
        move || match shown_title() {
            Some(t) => tr.fx("Day {day}: {title}", &[("day", current().to_string()), ("title", t)]),
            None => tr.fx("Day {day}", &[("day", current().to_string())]),
        },
        true,
        move || c1.go(&format!("/learn/{}", current())),
    );
    let c2 = c.clone();
    let c3 = c.clone();
    let size = ui.clone();
    let wide = move || size.window_size().width >= crate::shell::WIDE;
    let w1 = wide.clone();
    // Asked each time it is shown: the page may stay open past midnight.
    let (day1, day2) = (cx.clone(), cx.clone());
    let welcome = w::column(ui)
        .gap(u * 2.0)
        .padding(Insets::all(u * 7.0))
        .justify(remedy_ui::layout::Justify::End)
        .layout(|l| l.min_height = Length::Px(250.0))
        .child(eyebrow(ui, crate::APP_NAME))
        .child(muted(ui, move || tr.fx("Welcome back, {name}", &[("name", name())])))
        .child(
            w::heading(ui, 1, move || {
                tr.tx(if s.app.with(|a| a.streak_on(&day1.today())) > 0 {
                    "A little practice. A little progress."
                } else {
                    "Your next song starts here."
                })
            })
            // `text-3xl md:text-4xl`, `max-w-xl`.
            .style(move || Style::new().text_size(remedy_ui::style::Dp::Px(if w1() { 36.0 } else { 30.0 })))
            .layout(|l| l.max_width = Length::Px(576.0)),
        )
        .child(
            muted(
                ui,
                tr.tx("Tune up, find your rhythm, and learn something you can play today. Your next lesson is ready when you are."),
            )
            // `max-w-lg text-sm md:text-base`.
            .style(move || Style::new().text_size(remedy_ui::style::Dp::Px(if wide() { 16.0 } else { 14.0 })))
            .layout(|l| l.max_width = Length::Px(512.0)),
        )
        .child(
            w::wrap(ui)
                .gap(u * 2.5)
                .child(open_day)
                .child(action(ui, move || tr.tx("Tune up first"), false, move || c2.go_tool("tuner")))
                .child(action(ui, move || tr.tx("Song → tabs"), false, move || c3.go("/upload"))),
        );
    // The picture lies behind the words and takes the card's size from them.
    let picture = image(ui, hero_picture(), "", Fit::Cover).style(Style::new().opacity(0.4)).layout(|l| {
        l.position = remedy_ui::layout::Position::Absolute;
        l.inset = Insets::all(0.0);
        l.width = Length::Percent(1.0);
        l.height = Length::Percent(1.0);
    });
    // `bg-gradient-to-r from-[#030705] via-[#030705]/88 to-[#030705]/35`: the words stay
    // on ink, the art shows on the right.
    let ink = remedy_ui::core::Color::rgb8(0x03, 0x07, 0x05);
    let veil = w::column(ui)
        .style(Style::new().background_layers([remedy_ui::style::Gradient::linear(
            90.0,
            [
                remedy_ui::style::GradientStop::new(ink).at(0.0),
                remedy_ui::style::GradientStop::new(ink).alpha(0.88).at(0.5),
                remedy_ui::style::GradientStop::new(ink).alpha(0.35).at(1.0),
            ],
        )]))
        .layout(|l| {
            l.position = remedy_ui::layout::Position::Absolute;
            l.inset = Insets::all(0.0);
            l.width = Length::Percent(1.0);
            l.height = Length::Percent(1.0);
        });
    let hero = w::card(ui)
        .padding(Insets::all(0.0))
        .clip()
        .fill_width()
        .semantics(Semantics::new(Role::Region).label(tr.tx("Welcome")))
        .child(picture)
        .child(veil)
        .child(welcome.fill_width());

    // Stats and the path bar.
    let completed = move || s.app.with(|a| a.completed_lessons.len());
    let progress = move || progress_percent(completed());
    let phase = move || shown().map_or_else(|| tr.tx("Path"), |l| present::phase_label(tr, l.phase));
    let stats = w::wrap(ui)
        .gap(u * 3.0)
        .fill_width()
        .child(stat(ui, tr.tx("Streak"), move || {
            tr.fx("{n}d", &[("n", s.app.with(|a| a.streak_on(&day2.today())).to_string())])
        }))
        .child(stat(ui, tr.tx("Path day"), move || current().to_string()))
        .child(stat(ui, tr.tx("Completed"), move || completed().to_string()))
        .child(stat(ui, tr.tx("Progress"), move || tr.fx("{n}%", &[("n", progress().to_string())])));
    let bar_value = Signal::new(Some(0.0f32));
    let p1 = phase;
    let path_line = move || {
        let mut line = tr.fx("365-day path · {phase}", &[("phase", p1())]);
        if let Some(d) = s.app.with(|a| a.last_practice_date.clone()) {
            line.push_str(&tr.fx(" · last practice {date}", &[("date", tr.day_stamp(&d))]));
        }
        line
    };
    let path_bar = card(ui)
        .gap(u * 2.0)
        .padding(Insets::symmetric(u * 3.0, u * 4.0))
        .child(
            w::row(ui)
                .fill_width()
                .gap(u * 3.0)
                .child(small(ui, path_line).grow(1.0))
                // `font-display font-bold text-mint`.
                .child(
                    crate::view::type_role(w::text(ui, move || tr.fx("{n}%", &[("n", progress().to_string())])), true, 14.0, 700.0)
                        .style(Style::new().foreground(remedy_ui::style::ColorRole::Accent)),
                ),
        )
        .child(w::progress(ui, tr.tx("Lesson path progress"), bar_value));
    let path_bar = path_bar.bind(move || bar_value.set(Some(progress() as f32 / 100.0)));

    // The next lesson.
    let next = region(ui, current, {
        let c = c.clone();
        move |&day| {
            let (ui, tr) = (&c.ui, c.tr);
            let Some(source) = lesson(day).or_else(|| lesson(1)) else {
                return card(ui).child(crate::view::type_role(w::heading(ui, 2, tr.tx("Open your path")), true, 18.0, 600.0));
            };
            let l = present::lesson(tr, source);
            let goals = l.goals.iter().take(3).fold(w::column(ui).gap(u * 1.5), |col, g| {
                col.child(
                    w::row(ui).gap(u * 2.0).child(w::text(ui, "•")).child(w::text(ui, g.clone()).grow(1.0)),
                )
            });
            let c4 = c.clone();
            let open_day = l.day;
            card(ui)
                .grow(1.0)
                .child(eyebrow(ui, tr.fx("Up next · Day {day}", &[("day", l.day.to_string())])))
                .child(crate::view::type_role(w::heading(ui, 2, l.title.clone()), true, 18.0, 600.0))
                .child(small(
                    ui,
                    format!(
                        "{}{}",
                        present::phase_label(tr, l.phase),
                        tr.fx(" · ~{n} min", &[("n", guitar_core::js::num(l.duration_min))])
                    ),
                ))
                .child(muted(ui, l.theory_bite.clone()).max_lines(4))
                .child(goals)
                .child(w::row(ui).child(action(
                    ui,
                    move || tr.tx("Open lesson"),
                    true,
                    move || c4.go(&format!("/learn/{open_day}")),
                )))
        }
    });

    // From the library.
    let picks = region(ui, move || s.app.with(|a| a.favorites.clone()), {
        let c = c.clone();
        move |favorites: &Vec<String>| {
            let (ui, tr) = (&c.ui, c.tr);
            let mut featured: Vec<_> =
                library().iter().filter(|i| favorites.contains(&i.id)).take(3).collect();
            if featured.len() < 3 {
                featured.extend(library().iter().filter(|i| !favorites.contains(&i.id)).filter(|i| {
                    matches!(i.kind, LibraryKind::Scale | LibraryKind::Riff | LibraryKind::Song)
                }));
                featured.truncate(3);
            }
            featured.into_iter().fold(w::column(ui).gap(u * 2.5).fill_width(), |col, item| {
                let (kind, skill) =
                    (present::kind_label(tr, item.kind), present::skill_label(tr, item.skill));
                let line = if favorites.contains(&item.id) {
                    tr.fx("{kind} · {skill} · favorite", &[("kind", kind), ("skill", skill)])
                } else {
                    tr.fx("{kind} · {skill}", &[("kind", kind), ("skill", skill)])
                };
                let title = present::library_title(tr, item);
                let (c5, id) = (c.clone(), item.id.clone());
                let hint: Rc<dyn Fn() -> String> = Rc::new(move || line.clone());
                col.child(tile(
                    ui,
                    Icon::Music,
                    move || title.clone(),
                    Some(hint),
                    move || c5.go(&format!("/library?item={}", encode_component(&id))),
                ))
            })
        }
    });
    let lib_sub = move || {
        let n = s.app.with(|a| a.favorites.len());
        if n > 0 {
            tr.fx("{favorites} · free-license only", &[("favorites", tr.count("favorites", n as f64, &[]))])
        } else {
            tr.tx("Open scales, riffs, and songs")
        }
    };
    let (c6, c7, c8) = (c.clone(), c.clone(), c.clone());
    let your_tabs = move || {
        let n = s.tabs.with(|t| t.tabs.len());
        if n > 0 { tr.fx("Your tabs ({n})", &[("n", n.to_string())]) } else { tr.tx("Your tabs") }
    };
    let from_library = card(ui)
        .grow(1.0)
        .child(
            w::row(ui)
                .fill_width()
                .gap(u * 2.0)
                .align(Align::Start)
                .child(
                    w::column(ui)
                        .gap(u * 0.5)
                        .grow(1.0)
                        .layout(|l| l.min_width = Length::Px(0.0))
                        .child(crate::view::type_role(w::heading(ui, 2, tr.tx("From the library")), true, 18.0, 600.0))
                        .child(small(ui, lib_sub)),
                )
                // At least a 24 px target where the word is short (Russian "Все").
                .child(
                    w::link(ui, tr.tx("See all"), move || c6.go("/library"))
                        .layout(|l| l.min_width = Length::Px(24.0)),
                ),
        )
        .child(picks)
        .child(
            w::wrap(ui)
                .gap(u * 2.0)
                .child(action(ui, your_tabs, false, move || c7.go("/library?mine=1")))
                .child(action(ui, move || tr.tx("Break down a song"), false, move || c8.go("/upload"))),
        );
    let today = w::wrap(ui)
        .gap(u * 4.0)
        .fill_width()
        .children([next, from_library].into_iter().map(|el| crate::view::flex_cell(el, 280.0)));

    // Quick launch, in the logo menu's order.
    let quick: [(&'static str, &'static str, Icon, &'static str, Option<&'static str>); 7] = [
        ("Lessons", "Day 1–365", Icon::ListNumber, "/learn", None),
        ("Fretboard", "Scales lab", Icon::Music, "/practice", Some("fretboard")),
        ("Metronome", "Keep time", Icon::Clock, "/practice", Some("metronome")),
        ("Tuner", "Chromatic", Icon::AudioLines, "/practice", Some("tuner")),
        ("Library", "Free tabs", Icon::Folder, "/library", None),
        ("Song → tabs", "Convert", Icon::Upload, "/upload", None),
        ("Wiki", "Theory", Icon::File, "/wiki", None),
    ];
    let launch = quick
        .into_iter()
        .map(|(label, hint, icon, to, tool)| {
            let c9 = c.clone();
            let hint: Rc<dyn Fn() -> String> = Rc::new(move || tr.tx(hint));
            tile(
                ui,
                icon,
                move || tr.tx(label),
                Some(hint),
                move || match tool {
                    Some(t) => c9.go_tool(t),
                    None => c9.go(to),
                },
            )
        })
        .collect();
    let jump = card(ui)
        .child(crate::view::type_role(w::heading(ui, 2, tr.tx("Jump in")), true, 16.0, 600.0))
        .child(small(ui, tr.tx("Everything you need for a good practice, one click away.")))
        .child(tiles(cx, 4, launch));

    w::column(ui)
        .gap(u * 6.0)
        .fill_width()
        .child(hero)
        .child(practice_plan::plan(cx))
        .child(practice_plan::review_queue(cx))
        .child(w::column(ui).gap(u * 3.0).fill_width().child(stats).child(path_bar))
        .child(today)
        .child(jump)
}

/// `encodeURIComponent`.
pub fn encode_component(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
