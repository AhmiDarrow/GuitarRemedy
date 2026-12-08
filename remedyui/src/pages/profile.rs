//! You (`src/pages/ProfilePage.tsx`): progress, the practice journal, shortcuts, the
//! player's name and language, and the fretboard and play-along settings.

use std::time::Duration;

use guitar_core::data::{lesson, lessons};
use guitar_core::theory::TUNINGS;
use remedy_ui::El;
use remedy_ui::core::Insets;
use remedy_ui::layout::{Align, Length};
use remedy_ui::reactive::Signal;
use remedy_ui::router::Route;
use remedy_ui::style::Style;
use remedy_ui::widgets::{self as w, Icon};

use crate::cx::Cx;
use crate::pages::home::{progress_percent, tiles};
use crate::present;
use crate::view::{
    action, card, checkbox, choice, eyebrow, muted, region, small, stat, text_field, tile, whole_number,
};
use crate::widgets::{language_picker, note_spelling_picker, practice_plan};

/// The page. A route state of `focus=practice-journal` brings the journal into view.
pub fn build(cx: &Cx, _route: &Route) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let c = cx.clone();
    let name = move || {
        let n = s.app.with(|a| a.display_name.trim().to_owned());
        if n.is_empty() { tr.tx("Player") } else { n }
    };

    let day = cx.clone();
    let hero = card(ui)
        .child(eyebrow(ui, tr.tx("You")))
        .child(w::heading(ui, 1, name).data_text())
        .child(muted(ui, tr.tx("Progress, fretboard prefs, and shortcuts. Everything stays on this device.")))
        .child(small(
            ui,
            tr.fx(
                "{name} · v{version} · local-first",
                &[("name", crate::APP_NAME.to_owned()), ("version", env!("CARGO_PKG_VERSION").to_owned())],
            ),
        ));

    let current = move || s.app.with(|a| a.current_day);
    let completed = move || s.app.with(|a| a.completed_lessons.len());
    let pct = move || progress_percent(completed());
    let stats = w::wrap(ui)
        .gap(u * 3.0)
        .fill_width()
        .child(stat(ui, tr.tx("Streak"), move || {
            tr.fx("{n}d", &[("n", s.app.with(|a| a.streak_on(&day.today())).to_string())])
        }))
        .child(stat(ui, tr.tx("Day"), move || current().to_string()))
        .child(stat(ui, tr.tx("Done"), move || completed().to_string()))
        .child(stat(ui, tr.tx("Path"), move || tr.fx("{n}%", &[("n", pct().to_string())])));

    let journal = practice_plan::journal(cx);
    if cx.route_state("focus").as_deref() == Some("practice-journal") {
        let j = journal.clone();
        cx.ui.after(Duration::from_millis(50), move || j.scroll_into_view());
    }

    // The path and the next lesson.
    let shown = move || lesson(current()).or_else(|| lesson(1));
    let total = lessons().len();
    let path_line = move || {
        let phase = shown().map_or_else(|| tr.tx("Path"), |l| present::phase_label(tr, l.phase));
        let mut vars =
            vec![("done", completed().to_string()), ("total", total.to_string()), ("phase", phase)];
        match s.app.with(|a| a.last_practice_date.clone()) {
            Some(d) => {
                vars.push(("date", tr.day_stamp(&d)));
                tr.fx("{done} of {total} lessons · {phase} · last practice {date}", &vars)
            }
            None => tr.fx("{done} of {total} lessons · {phase}", &vars),
        }
    };
    let bar = Signal::new(Some(0.0f32));
    let next = region(ui, current, {
        let c = c.clone();
        move |&day| {
            let (ui, tr) = (&c.ui, c.tr);
            let Some(source) = lesson(day).or_else(|| lesson(1)) else { return w::column(ui) };
            let l = present::lesson(tr, source);
            let (c2, open) = (c.clone(), l.day);
            w::card(ui)
                .gap(u * 2.0)
                .padding(Insets::symmetric(u * 3.0, u * 4.0))
                .fill_width()
                .child(eyebrow(ui, tr.fx("Up next · Day {day}", &[("day", l.day.to_string())])))
                .child(w::text(ui, l.title.clone()).style(Style::new().weight(600.0)))
                .child(small(ui, l.theory_bite.clone()).max_lines(2))
                .child(w::row(ui).child(action(
                    ui,
                    move || tr.tx("Open lesson"),
                    true,
                    move || c2.go(&format!("/learn/{open}")),
                )))
        }
    });
    let c3 = c.clone();
    let counts = w::wrap(ui)
        .gap(u * 2.0)
        .align(Align::Center)
        .child(
            w::row(ui)
                .gap(u * 1.5)
                .align(Align::Center)
                .child(w::icon(ui, Icon::Star, ui.theme().type_scale.small))
                .child(small(ui, move || {
                    tr.count("favorites", s.app.with(|a| a.favorites.len()) as f64, &[])
                })),
        )
        .child(w::link(
            ui,
            move || tr.count("savedTabs", s.tabs.with(|t| t.tabs.len()) as f64, &[]),
            move || c3.go("/library?mine=1"),
        ));
    let path = card(ui)
        .child(
            w::row(ui)
                .fill_width()
                .gap(u * 3.0)
                .align(Align::Start)
                .child(
                    w::column(ui)
                        .gap(u * 0.5)
                        .grow(1.0)
                        .layout(|l| l.min_width = Length::Px(0.0))
                        .child(crate::view::type_role(w::heading(ui, 2, tr.tx("365-day path")), true, 16.0, 600.0))
                        .child(small(ui, path_line)),
                )
                .child(
                    // `text-sm font-display font-bold text-mint`.
                    crate::view::type_role(w::text(ui, move || tr.fx("{n}%", &[("n", pct().to_string())])), true, 14.0, 700.0)
                        .style(Style::new().foreground(remedy_ui::style::ColorRole::Accent)),
                ),
        )
        .child(w::progress(ui, tr.tx("Lesson path progress"), bar))
        .child(next)
        .child(counts);
    let path = path.bind(move || bar.set(Some(pct() as f32 / 100.0)));

    // Shortcuts.
    let shortcuts: [(&'static str, Icon, &'static str, Option<&'static str>); 6] = [
        ("Metronome", Icon::Clock, "/practice", Some("metronome")),
        ("Tuner", Icon::AudioLines, "/practice", Some("tuner")),
        ("Fretboard", Icon::Music, "/practice", Some("fretboard")),
        ("Library", Icon::Folder, "/library", None),
        ("Upload", Icon::Upload, "/upload", None),
        ("Wiki", Icon::File, "/wiki", None),
    ];
    let shortcut_tiles = shortcuts
        .into_iter()
        .map(|(label, icon, to, tool)| {
            let c4 = c.clone();
            tile(
                ui,
                icon,
                move || tr.tx(label),
                None,
                move || match tool {
                    Some(t) => c4.go_tool(t),
                    None => c4.go(to),
                },
            )
        })
        .collect();
    let shortcuts = card(ui).child(crate::view::type_role(w::heading(ui, 2, tr.tx("Shortcuts")), true, 16.0, 600.0)).child(tiles(cx, 3, shortcut_tiles));

    // The player.
    let start_name = s.app.with_untracked(|a| a.display_name.clone()).unwrap_or_default();
    let name_field = text_field(ui, tr.tx("Display name"), &start_name, move |v| {
        s.app.update(|a| a.set_display_name(&v));
    })
    .placeholder(tr.tx("Your name"));
    let player = card(ui)
        .child(crate::view::type_role(w::heading(ui, 2, tr.tx("Player")), true, 16.0, 600.0))
        .child(language_picker(cx))
        .child(crate::fonts::picker(cx))
        .child(note_spelling_picker(cx))
        .child(w::field(ui, tr.tx("Display name"), name_field.el()));

    // Fretboard and play-along.
    let tuning_names: Vec<String> = TUNINGS.iter().map(|t| present::tuning_name(tr, t.id, t.name)).collect();
    let tuning_choice = choice(
        ui,
        tr.tx("Tuning"),
        tuning_names,
        move || s.app.with(|a| TUNINGS.iter().position(|t| t.id == a.tuning_name).unwrap_or(0)),
        move |i| s.app.update(|a| a.set_tuning_name(TUNINGS[i.min(TUNINGS.len() - 1)].id)),
    );
    let active_tuning = small(ui, move || {
        let id = s.app.with(|a| a.tuning_name.clone());
        let name = TUNINGS.iter().find(|t| t.id == id).map_or(id.clone(), |t| t.name.to_owned());
        tr.fx("Active: {tuning}", &[("tuning", present::tuning_name(tr, &id, &name))])
    });
    let custom = region(ui, move || s.app.with(|a| a.tuning_name == "custom"), {
        let c = c.clone();
        move |&on: &bool| {
            let ui = &c.ui;
            if !on {
                return w::column(ui);
            }
            let strings = ["E", "A", "D", "G", "B", "e"].iter().enumerate().fold(
                w::wrap(ui).gap(u * 2.0),
                |row, (i, label)| {
                    let read = move || {
                        s.app
                            .with(|a| a.custom_tuning.get(i).copied().unwrap_or_else(|| a.tuning()[i]) as f64)
                    };
                    let write = move |n: f64| {
                        s.app.update(|a| {
                            let mut next: Vec<f64> = if a.custom_tuning.len() == 6 {
                                a.custom_tuning.iter().map(|&m| f64::from(m)).collect()
                            } else {
                                a.tuning().iter().map(|&m| f64::from(m)).collect()
                            };
                            next[i] = n;
                            a.set_custom_tuning(&next);
                        })
                    };
                    row.child(whole_number(ui, *label, 28, 88, read, write).width(96.0))
                },
            );
            w::column(ui)
                .gap(u * 2.0)
                .fill_width()
                .child(small(ui, c.tr.tx("Custom open-string MIDI (low E → high e). Fretboard and play-along only — not the tuner.")))
                .child(strings)
        }
    });
    let (c5, c6) = (c.clone(), c.clone());
    let instrument = card(ui)
        .child(crate::view::type_role(w::heading(ui, 2, tr.tx("Fretboard & play-along")), true, 16.0, 600.0))
        .child(small(
            ui,
            tr.tx("Scales, tabs, and Library tones. The chromatic tuner keeps its own A4 and open-string map under Practice → Tuner."),
        ))
        .child(checkbox(ui, tr.tx("Left-handed fretboard"), move || s.app.with(|a| a.lefty), move |on| {
            s.app.update(|a| a.set_lefty(on))
        }))
        .child(tuning_choice)
        .child(active_tuning)
        .child(custom)
        .child(whole_number(ui, tr.tx("Play-along A4 (Hz)"), 400, 480, move || s.app.with(|a| a.a4), move |hz| {
            s.app.update(|a| {
                a.set_a4(hz);
            })
        }))
        .child(small(ui, tr.tx("Scales, tabs, and tones. Tuner A4 is set inside the tuner.")))
        .child(checkbox(ui, tr.tx("Show scale degrees on fretboard"), move || s.app.with(|a| a.show_degrees), move |on| {
            s.app.update(|a| a.show_degrees = on)
        }))
        .child(whole_number(ui, tr.tx("Default BPM"), 30, 300, move || s.app.with(|a| a.bpm), move |bpm| {
            s.app.update(|a| a.set_bpm(bpm))
        }))
        .child(small(ui, tr.tx("Shared by metronome, scale play, and tab playback (30–300).")))
        .child(
            w::wrap(ui)
                .gap(u * 2.0)
                .child(action(ui, move || tr.tx("Open tuner"), false, move || c5.go_tool("tuner")))
                .child(action(ui, move || tr.tx("Open metronome"), false, move || c6.go_tool("metronome"))),
        );

    // Song import, in short.
    let (c7, c8) = (c.clone(), c.clone());
    let import = card(ui)
        .child(crate::view::type_role(w::heading(ui, 2, tr.tx("Song → tabs")), true, 16.0, 600.0))
        .child(muted(ui, format!(
            "{} {}",
            tr.tx("MIDI / MusicXML"),
            tr.tx("land as solid tabs. Audio is a lead-biased assist you always edit by ear. Guitar Pro is best-effort and never auto-saves placeholders.")
        )))
        .child(small(ui, tr.tx("Your tabs stay on this device — export .grtab.json, ASCII, or MIDI anytime.")))
        .child(
            w::wrap(ui)
                .gap(u * 2.0)
                .child(action(ui, move || tr.tx("Upload a song"), false, move || c7.go("/upload")))
                .child(action(ui, move || tr.tx("Your tabs"), false, move || c8.go("/library?mine=1"))),
        );

    // About.
    let (c9, c10) = (c.clone(), c.clone());
    let about = card(ui)
        .child(
            w::row(ui)
                .gap(u * 3.0)
                .align(Align::Start)
                .fill_width()
                .child(w::icon(ui, Icon::Info, ui.theme().type_scale.body + 6.0))
                .child(
                    w::column(ui)
                        .gap(u)
                        .grow(1.0)
                        .layout(|l| l.min_width = Length::Px(0.0))
                        .child(w::heading(
                            ui,
                            2,
                            tr.fx("About {name}", &[("name", crate::APP_NAME.to_owned())]),
                        ))
                        .child(small(
                            ui,
                            format!(
                                "{} {}",
                                crate::ABOUT_HELLO,
                                tr.tx("Version, links, wiki, and desktop updates live on the About page.")
                            ),
                        )),
                ),
        )
        .child(
            w::wrap(ui)
                .gap(u * 2.0)
                .child(action(ui, move || tr.tx("Wiki"), false, move || c9.go("/wiki")))
                .child(action(ui, move || tr.tx("About"), true, move || c10.go("/about"))),
        );

    w::column(ui)
        .gap(u * 6.0)
        .fill_width()
        .layout(|l| l.max_width = Length::Px(576.0))
        .child(hero)
        .child(stats)
        .child(journal)
        .child(path)
        .child(shortcuts)
        .child(player)
        .child(instrument)
        .child(import)
        .child(about)
}
