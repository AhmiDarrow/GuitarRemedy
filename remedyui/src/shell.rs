//! The app frame (`App.tsx`, `components/AppShell.tsx`, `AppMenu.tsx`, `Onboarding.tsx`,
//! `PracticeTimer.tsx`): a side rail on wide windows, a header and a bottom bar on narrow
//! ones, the logo menu, the page, the practice timer under it, and the first-run setup.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use guitar_core::practice_store::elapsed_seconds;
use remedy_ui::a11y::{Action, Current, Popup, Role, Semantics};
use remedy_ui::core::Insets;
use remedy_ui::image::{Fit, Source, image};
use remedy_ui::layout::{Align, Justify, Length};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::style::{ColorRole, States, Style};
use remedy_ui::widgets::{self as w, Icon};
use remedy_ui::{El, nav};

use crate::cx::Cx;
use crate::pages;
use crate::view::{card, muted, region, small, text_box, text_field, tile, visible_when};
use crate::widgets::{language_picker, practice_plan};

/// Windows at least this wide get the side rail (`md:`).
pub const WIDE: f32 = 768.0;

/// The brand mark (`public/assets/brand-mark.png`).
pub fn brand_mark() -> Source {
    static BYTES: OnceLock<Arc<[u8]>> = OnceLock::new();
    Source::Bytes(
        BYTES.get_or_init(|| Arc::from(&include_bytes!("../../public/assets/brand-mark.png")[..])).clone(),
    )
}

/// The forest picture behind Home's welcome (`public/assets/hero-dark-forest.png`).
pub fn hero_picture() -> Source {
    static BYTES: OnceLock<Arc<[u8]>> = OnceLock::new();
    Source::Bytes(
        BYTES
            .get_or_init(|| Arc::from(&include_bytes!("../../public/assets/hero-dark-forest.png")[..]))
            .clone(),
    )
}

struct Dest {
    to: &'static str,
    label: &'static str,
    icon: Icon,
}

const NAV: [Dest; 8] = [
    Dest { to: "/", label: "Home", icon: Icon::Home },
    Dest { to: "/learn", label: "Learn", icon: Icon::ListNumber },
    Dest { to: "/library", label: "Library", icon: Icon::Folder },
    Dest { to: "/practice", label: "Practice", icon: Icon::Music },
    Dest { to: "/upload", label: "Upload", icon: Icon::Upload },
    Dest { to: "/wiki", label: "Wiki", icon: Icon::File },
    Dest { to: "/profile", label: "You", icon: Icon::Users },
    Dest { to: "/about", label: "About", icon: Icon::Info },
];

/// The bottom bar leaves Wiki and About to the menu.
const MOBILE: [usize; 6] = [0, 1, 2, 3, 4, 6];

/// Whether `to` is the page shown (`NavLink`, `end` for Home).
fn is_current(path: &str, to: &str) -> bool {
    path == to || (to != "/" && path.strip_prefix(to).is_some_and(|rest| rest.starts_with('/')))
}

/// The whole window.
pub fn shell(cx: &Cx) -> El {
    let ui = &cx.ui;
    let u2 = ui.clone();
    let wide = move || u2.window_size().width >= WIDE;
    let w2 = wide.clone();
    let c = cx.clone();
    let scroller = w::scroll(ui).align(Align::Center);
    let sc = scroller.clone();
    let page = cx.router.view(ui, move |route| {
        // The router lets go of the scroller on every route change: each page takes it again,
        // so a new page starts at its top and Back returns to where it was.
        c.router.remember_scroll(&sc);
        let (c, route) = (c.clone(), route.clone());
        let tr = c.tr;
        region(&c.ui.clone(), move || tr.index(), move |_| pages::page(&c, &route))
    });
    let scroller = scroller.child(
        w::column(ui)
            .fill_width()
            .layout(|l| l.max_width = Length::Px(1152.0))
            .padding(Insets::symmetric(ui.theme().spacing.unit * 6.0, ui.theme().spacing.unit * 4.0))
            .child(page)
            .semantics(Semantics::new(Role::Main)),
    );
    let main = w::column(ui)
        .grow(1.0)
        .layout(|l| {
            l.min_width = Length::Px(0.0);
            l.min_height = Length::Px(0.0);
        })
        .child(visible_when(header(cx), move || !w2()))
        .child(crate::update::banner(cx))
        .child(scroller)
        .child(timer(cx))
        .child(visible_when(bottom_bar(cx), {
            let w3 = wide.clone();
            move || !w3()
        }));
    onboarding(cx);
    // The router listens for the mouse's back and forward buttons on the root; the keyboard
    // does the same with Alt+Left and Alt+Right.
    let _ = ui.root().keyboard_alternative({
        let tr = cx.tr;
        move || tr.tx("Back") + " / Alt+←, Alt+→"
    });
    w::row(ui)
        .grow(1.0)
        .fill_width()
        .align(Align::Stretch)
        .layout(|l| l.min_height = Length::Px(0.0))
        .child(visible_when(rail(cx), wide))
        .child(main)
}

fn streak_text(cx: &Cx) -> impl Fn() -> String + 'static {
    let (tr, s) = (cx.tr, cx.s);
    let c = cx.clone();
    move || tr.count("shell.streak", f64::from(s.app.with(|a| a.streak_on(&c.today()))), &[])
}

fn rail(cx: &Cx) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let path = cx.router.signal();
    let links = NAV.iter().fold(
        w::column(ui)
            .gap(u * 0.5)
            .semantics(move || Semantics::new(Role::Navigation).label(tr.tx("Main navigation"))),
        |col, d| {
            let (c, to) = (cx.clone(), d.to);
            col.child(nav::nav_item(
                ui,
                d.icon,
                move || tr.tx(d.label),
                move || path.with(|r| is_current(r.path(), to)),
                None,
                move || c.go(to),
            ))
        },
    );
    let name = move || {
        let n = s.app.with(|a| a.display_name.trim().to_owned());
        if n.is_empty() { tr.tx("Player") } else { n }
    };
    let streak = w::card(ui)
        .gap(u)
        .padding(Insets::all(u * 4.0))
        .child(
            w::row(ui)
                .gap(u * 2.0)
                .align(Align::Center)
                .child(w::icon(ui, Icon::Star, ui.theme().type_scale.body))
                .child(w::text(ui, streak_text(cx)).style(Style::new().weight(600.0))),
        )
        .child(small(ui, name).data_text());
    w::column(ui)
        .width(240.0)
        .gap(u * 4.0)
        .padding(Insets::all(u * 4.0))
        .style(Style::new().background(ColorRole::Panel))
        .layout(|l| l.shrink = 0.0)
        .child(app_menu(cx, true))
        .child(links)
        .child(w::spacer(ui))
        .child(streak)
}

fn header(cx: &Cx) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let c_label = cx.clone();
    let streak = w::row(ui)
        .gap(u * 1.5)
        .align(Align::Center)
        .child(w::icon(ui, Icon::Star, ui.theme().type_scale.body))
        .child(w::text(ui, {
            let c = cx.clone();
            move || s.app.with(|a| a.streak_on(&c.today())).to_string()
        }))
        .semantics(move || {
            Semantics::new(Role::Status).label(tr.count(
                "shell.streak",
                f64::from(s.app.with(|a| a.streak_on(&c_label.today()))),
                &[],
            ))
        });
    w::row(ui)
        .fill_width()
        .align(Align::Center)
        .gap(u * 2.0)
        .padding(Insets::symmetric(u * 2.5, u * 3.0))
        .style(Style::new().background(ColorRole::Panel))
        .semantics(Semantics::new(Role::Banner))
        .child(app_menu(cx, false))
        .child(w::spacer(ui))
        .child(streak)
}

/// One bottom bar destination: icon over label.
fn bottom_item(cx: &Cx, d: &'static Dest) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let path = cx.router.signal();
    let to = d.to;
    let on = move || path.with(|r| is_current(r.path(), to));
    let c = cx.clone();
    let item = ui
        .el("nav_item")
        .column()
        .align(Align::Center)
        .gap(u * 0.5)
        .padding(Insets::symmetric(u * 1.5, u * 0.5))
        .grow(1.0)
        .layout(|l| {
            l.min_width = Length::Px(0.0);
            l.basis = Length::Px(0.0);
        })
        .child(w::icon(ui, d.icon, ui.theme().type_scale.body + 4.0))
        // Inherits the item's colour: muted grey on the selected tint falls short of contrast.
        .child(
            w::text(ui, move || tr.tx(d.label))
                .style(Style::new().text_size(remedy_ui::style::Dp::Px(ui.theme().type_scale.small)))
                .nowrap()
                .truncate(),
        )
        .on_click(move || c.go(to));
    let me = item.clone();
    item.bind(move || {
        let current = on();
        me.state(States::SELECTED, current);
        let mut sem = Semantics::new(Role::Tab).label(tr.tx(d.label)).selected(current).action(Action::Click);
        if current {
            sem = sem.current(Current::Page);
        }
        let _ = me.clone().semantics(sem);
    })
}

fn bottom_bar(cx: &Cx) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    MOBILE.iter().fold(
        w::row(ui)
            .fill_width()
            .gap(u * 0.5)
            .padding(Insets::all(u))
            .style(Style::new().background(ColorRole::Panel))
            .semantics(move || Semantics::new(Role::Navigation).label(tr.tx("Mobile navigation"))),
        |bar, &i| bar.child(bottom_item(cx, &NAV[i])),
    )
}

struct MenuEntry {
    to: &'static str,
    tool: Option<&'static str>,
    label: &'static str,
    hint: &'static str,
    icon: Icon,
}

const MENU: [(&str, &[MenuEntry]); 4] = [
    (
        "Practice",
        &[
            MenuEntry {
                to: "/practice",
                tool: Some("fretboard"),
                label: "Fretboard",
                hint: "Scales lab · play along",
                icon: Icon::Music,
            },
            MenuEntry {
                to: "/practice",
                tool: Some("metronome"),
                label: "Metronome",
                hint: "BPM · subdivisions · tap",
                icon: Icon::Clock,
            },
            MenuEntry {
                to: "/practice",
                tool: Some("tuner"),
                label: "Tuner",
                hint: "Standalone · own A4 & tuning",
                icon: Icon::AudioLines,
            },
        ],
    ),
    (
        "Learn",
        &[
            MenuEntry {
                to: "/learn",
                tool: None,
                label: "Lessons",
                hint: "Day 1–365 path",
                icon: Icon::ListNumber,
            },
            MenuEntry {
                to: "/library",
                tool: None,
                label: "Library",
                hint: "Scales, chords, free tabs",
                icon: Icon::Folder,
            },
            MenuEntry {
                to: "/wiki",
                tool: None,
                label: "Wiki",
                hint: "Theory & guitar craft",
                icon: Icon::File,
            },
        ],
    ),
    (
        "Create",
        &[MenuEntry {
            to: "/upload",
            tool: None,
            label: "Song → tabs",
            hint: "Audio, MIDI, MusicXML, GP",
            icon: Icon::Upload,
        }],
    ),
    (
        "You",
        &[
            MenuEntry {
                to: "/profile",
                tool: None,
                label: "You",
                hint: "Progress · fretboard prefs",
                icon: Icon::Users,
            },
            MenuEntry {
                to: "/about",
                tool: None,
                label: "About",
                hint: "Ahmi · updates · license",
                icon: Icon::Info,
            },
        ],
    ),
];

/// The logo button and its menu (`AppMenu`). `full` is the rail's larger mark.
fn app_menu(cx: &Cx, full: bool) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let open = Signal::new(false);
    let layer: Rc<RefCell<Option<El>>> = Rc::default();
    let mark = if full { 40.0 } else { 32.0 };
    let title = w::column(ui)
        .gap(u * 0.5)
        .child(
            w::row(ui)
                .gap(u)
                .align(Align::Center)
                .child(
                    // "Guitar" and a mint "Remedy", as the web's logo line sets them.
                    w::row(ui)
                        .child(
                            w::text(ui, "Guitar")
                                .data_text()
                                .style(Style::new().heading(true).weight(700.0).text_size(remedy_ui::style::Dp::Px(18.0))),
                        )
                        .child(
                            w::text(ui, "Remedy").data_text().style(
                                Style::new()
                                    .heading(true)
                                    .weight(700.0)
                                    .text_size(remedy_ui::style::Dp::Px(18.0))
                                    .foreground(ColorRole::Accent),
                            ),
                        )
                        .layout(|l| l.shrink = 0.0),
                )
                .child(w::icon(ui, Icon::ChevronDown, ui.theme().type_scale.small)),
        )
        .child(small(ui, move || tr.tx("Menu · practice · learn")));
    let button = ui
        .el("button")
        .variant("quiet")
        .row()
        .align(Align::Center)
        .gap(u * 2.5)
        .padding(Insets::all(u))
        .child(
            image(ui, brand_mark(), "", Fit::Cover)
                .width(mark)
                .height(mark)
                .style(Style::new().radius(remedy_ui::style::Radius::R2)),
        )
        .child(title)
        .semantics(move || {
            Semantics::new(Role::Button)
                .label(tr.tx("Open app menu"))
                .expanded(open.get())
                .has_popup(Popup::Dialog)
                .action(Action::Click)
        });
    let (c, anchor, l2) = (cx.clone(), button.clone(), layer.clone());
    button.on_click(move || {
        let old = l2.borrow_mut().take();
        if let Some(old) = old {
            old.remove();
            open.set(false);
            return;
        }
        let close: Rc<dyn Fn()> = {
            let l3 = l2.clone();
            Rc::new(move || {
                let el = l3.borrow_mut().take();
                if let Some(el) = el {
                    el.remove();
                }
                open.set(false);
            })
        };
        let content = menu_content(&c, close.clone());
        let l4 = l2.clone();
        let content = content.on_removed(move || {
            l4.borrow_mut().take();
            open.set(false);
        });
        let el = w::popover(&c.ui, &anchor, content);
        *l2.borrow_mut() = Some(el);
        open.set(true);
    })
}

fn menu_content(cx: &Cx, close: Rc<dyn Fn()>) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let col = w::column(ui)
        .gap(u)
        .padding(Insets::all(u * 1.5))
        .width(288.0)
        .semantics(Semantics::new(Role::Group).label(tr.tx("App menu")));
    let col = MENU.iter().enumerate().fold(col, |col, (gi, (group, items))| {
        let col = if gi > 0 { col.child(w::divider(ui, false)) } else { col };
        let col = col.child(small(ui, tr.tx(group)).padding(Insets::symmetric(u, u * 3.0)));
        items.iter().fold(col, |col, e| {
            let (c, close) = (cx.clone(), close.clone());
            let hint: Rc<dyn Fn() -> String> = Rc::new(move || tr.tx(e.hint));
            col.child(
                tile(
                    ui,
                    e.icon,
                    move || tr.tx(e.label),
                    Some(hint),
                    move || {
                        close();
                        match e.tool {
                            Some(tool) => c.go_tool(tool),
                            None => c.go(e.to),
                        }
                    },
                )
                .variant("quiet"),
            )
        })
    });
    let c = cx.clone();
    col.child(w::divider(ui, false)).child(w::link(ui, tr.tx("Check for updates"), move || {
        close();
        c.go("/about");
    }))
}

/// The practice timer under the page (`PracticeTimer`).
fn timer(cx: &Cx) -> El {
    let (ui, s) = (&cx.ui, cx.s);
    let now = Signal::new(cx.now_ms());
    let saved = Signal::new(false);
    let note = Rc::new(RefCell::new(String::new()));
    let ticking = Rc::new(Cell::new(false));
    // A one-second tick while a timer is open: bank the time and move the clock.
    let (c, t) = (cx.clone(), ticking.clone());
    let holder = w::column(ui).fill_width().padding(Insets::symmetric(0.0, ui.theme().spacing.unit * 4.0));
    let holder = holder.bind(move || {
        let on = s.practice.with(|p| p.active.is_some());
        if on {
            untrack(|| saved.set(false));
            if !t.replace(true) {
                arm(c.clone(), now, t.clone());
            }
        }
    });
    let c = cx.clone();
    holder.child(region(
        ui,
        {
            let tr = cx.tr;
            move || (s.practice.with(|p| p.active.is_some()), saved.get(), tr.index())
        },
        move |&(active, was_saved, _)| {
            let (ui, tr) = (&c.ui, c.tr);
            let u = ui.theme().spacing.unit;
            if !active {
                if !was_saved {
                    return w::column(ui);
                }
                return card(ui)
                    .row()
                    .align(Align::Center)
                    .semantics(Semantics::new(Role::Status).label(tr.tx("Practice saved to your journal.")))
                    .child(w::text(ui, tr.tx("Practice saved to your journal.")).grow(1.0))
                    .child(w::button(ui, tr.tx("Dismiss"), move || saved.set(false)).variant("quiet"));
            }
            let c2 = c.clone();
            let elapsed = move || {
                let n = now.get();
                s.practice.with(|p| elapsed_seconds(p.active.as_ref(), p.running_since, n))
            };
            let e1 = elapsed;
            let state = move || {
                let (paused, target) = s.practice.with(|p| {
                    (p.running_since.is_none(), p.active.as_ref().map_or(0.0, |a| a.target_minutes * 60.0))
                });
                tr.tx(if paused {
                    "Paused"
                } else if e1() >= target {
                    "Time target reached · finish when ready"
                } else {
                    "Focused practice"
                })
            };
            let e2 = elapsed;
            let clock = small(ui, "")
                .text(move || {
                    let e = e2() as i64;
                    format!("{:02}:{:02}", e / 60, e % 60)
                })
                .style(Style::new().text_size(remedy_ui::style::Dp::Px(24.0)).mono(true));
            let e3 = elapsed;
            let clock = clock.semantics(move || {
                let e = e3() as i64;
                Semantics::new(Role::Status).label(tr.fx(
                    "{m} minutes {s} seconds",
                    &[("m", (e / 60).to_string()), ("s", (e % 60).to_string())],
                ))
            });
            let paused = move || s.practice.with(|p| p.running_since.is_none());
            let p1 = paused;
            let toggle = w::button(
                ui,
                move || tr.tx(if p1() { "Resume" } else { "Pause" }),
                move || {
                    let t = c2.now_ms();
                    now.set(t);
                    s.practice.update(|p| if p.running_since.is_none() { p.resume(t) } else { p.pause(t) });
                },
            )
            .variant("primary");
            let title =
                s.practice.with_untracked(|p| p.active.as_ref().map(|a| a.title.clone())).ok().flatten();
            let top = w::wrap(ui)
                .gap(u * 3.0)
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .fill_width()
                .child(
                    w::column(ui)
                        .gap(u * 0.5)
                        .grow(1.0)
                        .layout(|l| l.min_width = Length::Px(0.0))
                        .child(small(ui, state))
                        .child(w::text(ui, title.unwrap_or_default()).data_text().truncate()),
                )
                .child(clock)
                .child(toggle);
            let field = text_box(ui, tr.tx("What improved? What needs another try?"), &note.borrow(), {
                let note = note.clone();
                move |v| *note.borrow_mut() = v
            })
            .max_length(500);
            let e4 = elapsed;
            let (c3, n1, f1) = (c.clone(), note.clone(), field.clone());
            let save = w::button(ui, tr.tx("Save practice"), move || {
                let (t, today, id) = (c3.now_ms(), c3.today(), c3.new_id());
                let text = n1.borrow().clone();
                let mut ok = false;
                s.practice.update(|p| ok = p.save(&text, &id, &today, t));
                if ok {
                    c3.record_practice();
                    n1.borrow_mut().clear();
                    f1.set_value("");
                    saved.set(true);
                }
            })
            .variant("primary")
            .disabled(move || e4() < 60.0);
            let (n2, f2) = (note.clone(), field.clone());
            let discard = w::button(ui, tr.tx("Discard timer"), move || {
                s.practice.update(|p| p.discard());
                n2.borrow_mut().clear();
                f2.set_value("");
            })
            .variant("quiet");
            let e5 = elapsed;
            let body = w::column(ui)
                .gap(u * 2.0)
                .fill_width()
                .child(field.el())
                .child(w::wrap(ui).gap(u * 2.0).child(save).child(discard))
                .child(visible_when(
                    muted(ui, tr.tx("Practice for at least one minute before saving.")),
                    move || e5() < 60.0,
                ));
            card(ui)
                .gap(u * 2.0)
                .padding(Insets::all(u * 4.0))
                .style(Style::new().border(ColorRole::Accent))
                .semantics(Semantics::new(Role::Complementary).label(tr.tx("Practice timer")))
                .child(top)
                .child(w::disclosure(ui, tr.tx("Finish & save practice"), body, Signal::new(false)))
        },
    ))
}

/// How often a running timer banks its time to the journal's file. The clock on screen moves
/// every second from the start time; banking only bounds what a crash or power cut can take,
/// and each bank rewrites the whole journal. Leaving the app banks at once.
const BANK_EVERY_MS: f64 = 15_000.0;

fn arm(cx: Cx, now: Signal<f64>, ticking: Rc<Cell<bool>>) {
    let ui = cx.ui.clone();
    ui.after(Duration::from_secs(1), move || {
        let s = cx.s;
        if s.practice.with_untracked(|p| p.active.is_none()).unwrap_or(true) {
            ticking.set(false);
            return;
        }
        let t = cx.now_ms();
        let due = s.practice.with_untracked(|p| p.running_since.is_some_and(|since| t - since >= BANK_EVERY_MS));
        if due.unwrap_or(false) {
            s.practice.update(|p| p.checkpoint(t));
        }
        now.set(t);
        arm(cx, now, ticking);
    });
}

/// The first-run welcome and setup (`Onboarding`), over everything until finished.
fn onboarding(cx: &Cx) {
    let s = cx.s;
    let modal: Rc<RefCell<Option<w::Modal>>> = Rc::default();
    let step = Signal::new(0usize);
    let name = Rc::new(RefCell::new("Player".to_owned()));
    let lefty = Signal::new(false);
    let c = cx.clone();
    let _ = cx.ui.root().bind(move || {
        let done = s.app.with(|a| a.onboarded);
        let open = modal.borrow().as_ref().is_some_and(w::Modal::is_open);
        if done && open {
            let m = modal.borrow_mut().take();
            if let Some(m) = m {
                m.close();
            }
        } else if !done && !open {
            let content = untrack(|| onboarding_content(&c, step, name.clone(), lefty));
            let title = c.tr.tx("Welcome to GuitarRemedy");
            *modal.borrow_mut() = Some(untrack(|| w::modal(&c.ui, title, content, false)));
        }
    });
}

fn onboarding_content(cx: &Cx, step: Signal<usize>, name: Rc<RefCell<String>>, lefty: Signal<bool>) -> El {
    let c = cx.clone();
    let tr = cx.tr;
    region(
        &cx.ui,
        move || (step.get(), tr.index()),
        move |&(at, _)| {
            let (ui, tr) = (&c.ui, c.tr);
            let u = ui.theme().spacing.unit;
            let body = w::column(ui).gap(u * 4.0).width(520.0).layout(|l| l.max_width = Length::Percent(1.0));
            if at == 0 {
                let point = |icon: Icon, text: &str| {
                    w::row(ui)
                        .gap(u * 3.0)
                        .align(Align::Start)
                        .child(w::icon(ui, icon, ui.theme().type_scale.body))
                        .child(w::text(ui, tr.tx(text)).grow(1.0).layout(|l| l.min_width = Length::Px(0.0)))
                };
                return body
                .child(w::heading(ui, 1, tr.tx("Welcome to GuitarRemedy")))
                .child(muted(
                    ui,
                    tr.tx("Scales, tabs, a 365-day path, song upload to tabs, and a full guitar wiki — polished for desktop and phone. Built for real practice, not gimmicks."),
                ))
                .child(point(Icon::Music, "Interactive fretboard, modes, and play-along"))
                .child(point(Icon::Star, "Drop MP3/WAV/MIDI/MusicXML — get editable tabs + scale map"))
                .child(point(Icon::ListNumber, "Day 1–365 private lessons with streaks"))
                .child(w::button(ui, tr.tx("Get started"), move || step.set(1)).variant("primary").fill_width());
            }
            let n = name.clone();
            let field = text_field(ui, tr.tx("Your name"), &name.borrow(), move |v| *n.borrow_mut() = v)
                .placeholder(tr.tx("Player"));
            let (c2, n2) = (c.clone(), name.clone());
            let finish = move || {
                let typed = n2.borrow().trim().to_owned();
                let chosen = if typed.is_empty() { "Player".to_owned() } else { typed };
                let left = lefty.get_untracked().unwrap_or(false);
                c2.s.app.update(|a| a.complete_onboarding(Some(&chosen), Some(left)));
            };
            body.child(w::heading(ui, 2, tr.tx("Quick setup")))
                .child(muted(ui, tr.tx("Saved on this device only.")))
                .child(language_picker(&c))
                .child(w::field(ui, tr.tx("Your name"), field.el()))
                .child(
                    w::column(ui)
                        .gap(u)
                        .child(w::check(ui, tr.tx("Left-handed fretboard"), lefty))
                        .child(small(ui, tr.tx("Mirrors the neck view"))),
                )
                .child(crate::view::type_role(w::heading(ui, 3, tr.tx("Make practice fit your day")), false, 14.0, 600.0))
                .child(practice_plan::preferences(&c))
                .child(small(
                    ui,
                    tr.tx("You can change these anytime. Your plan follows your lesson progress."),
                ))
                .child(
                    w::row(ui)
                        .gap(u * 2.0)
                        .fill_width()
                        .child(w::button(ui, tr.tx("Back"), move || step.set(0)).grow(1.0))
                        .child(w::button(ui, tr.tx("Start learning"), finish).variant("primary").grow(1.0)),
                )
        },
    )
}
