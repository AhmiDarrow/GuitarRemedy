//! About (`src/pages/AboutPage.tsx`): who made the app and where it lives, the links out,
//! updates (`crate::update::section`), how song → tabs works, and shortcuts into the app.
//!
//! Routes: `/about`.

use remedy_ui::El;
use remedy_ui::core::Insets;
use remedy_ui::image::{Fit, image};
use remedy_ui::layout::{Align, Length};
use remedy_ui::reactive::Signal;
use remedy_ui::router::Route;
use remedy_ui::style::{ColorRole, Gradient, Style, TextTransform};
use remedy_ui::view::RichText;
use remedy_ui::widgets::{self as w, Icon};

use crate::cx::Cx;
use crate::pages::upload::{icon_button_with_label, rich_label};
use crate::shell::brand_mark;
use crate::view::{card, muted, small, tile, visible_when};

pub const GITHUB_PROFILE: &str = "https://github.com/AhmiDarrow";
pub const GITHUB_REPO: &str = "https://github.com/AhmiDarrow/GuitarRemedy";
pub const GITHUB_RELEASES: &str = "https://github.com/AhmiDarrow/GuitarRemedy/releases";
pub const GITHUB_ISSUES: &str = "https://github.com/AhmiDarrow/GuitarRemedy/issues";
pub const PATREON_URL: &str = "https://www.patreon.com/AhmiDarrow";
/// The family sign-off: the same characters in every language (`ABOUT_SIGN_OFF`).
pub const ABOUT_SIGN_OFF: &str = "\"Hope this helps\" - Ahmi";

/// Where the app runs (`isTauri() ? 'Windows desktop' : 'Web / PWA'`).
fn shell_label(cx: &Cx) -> String {
    if cfg!(windows) {
        cx.tr.tx("Windows desktop")
    } else if cfg!(target_os = "android") {
        "Android".into()
    } else if cfg!(target_arch = "wasm32") {
        cx.tr.tx("Web / PWA")
    } else {
        "Linux".into()
    }
}

/// The page.
pub fn build(cx: &Cx, _route: &Route) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let link_error = Signal::new(String::new());
    let open = {
        let c = cx.clone();
        move |url: &'static str| {
            link_error.set(String::new());
            c.app.open_url(url, move |r| {
                if let Err(e) = r {
                    link_error.set(e.to_string());
                }
            });
        }
    };

    // The hero.
    let chips = ["Listens", "Scales", "Tabs", "365 path", "Song → tabs", "MIT"].into_iter().fold(
        w::wrap(ui).gap(u * 1.5),
        |row, label| {
            row.child(
                w::text(ui, tr.tx(label))
                    .padding(Insets::symmetric(u * 0.5, u * 2.0))
                    .style(
                        Style::new()
                            .text_size(remedy_ui::style::Dp::Px(10.0))
                            .text_transform(TextTransform::Upper)
                            .letter_spacing(remedy_ui::style::LetterSpacing::Px(0.8))
                            .radius(999.0)
                            .border(ColorRole::Line)
                            .border_width(1.0)
                            .foreground(ColorRole::Text),
                    ),
            )
        },
    );
    let o1 = open.clone();
    let words = w::column(ui)
        .gap(u * 3.0)
        .padding(Insets::all(u * 5.0))
        .fill_width()
        .child(crate::view::eyebrow(ui, tr.tx("About")))
        .child(w::heading(ui, 1, crate::APP_NAME).style(Style::new().text_size(remedy_ui::style::Dp::Px(30.0))))
        .child(w::text(ui, crate::ABOUT_HELLO).style(Style::new().weight(500.0).foreground(ColorRole::Accent)))
        .child(
            muted(
                ui,
                tr.tx("Lessons that listen to you play, interactive scales, full tabs, a free open library, song → tabs, and a Day 1–365 path — everything stays on your device."),
            )
            .layout(|l| l.max_width = Length::Px(448.0)),
        )
        .child(small(
            ui,
            tr.fx(
                "v{version} · {shell} · local-first",
                &[("version", env!("CARGO_PKG_VERSION").to_owned()), ("shell", shell_label(cx))],
            ),
        ))
        .child(w::row(ui).child(w::link(ui, GITHUB_REPO, move || o1(GITHUB_REPO))))
        .child(w::text(ui, ABOUT_SIGN_OFF).style(Style::new().weight(500.0)))
        .child(chips);
    // The mark at the right edge, under the shade.
    let picture = ui
        .el("art")
        .row()
        .justify(remedy_ui::layout::Justify::End)
        .pass_through()
        .layout(|l| {
            l.position = remedy_ui::layout::Position::Absolute;
            l.inset = Insets::all(0.0);
            l.width = Length::Percent(1.0);
            l.height = Length::Percent(1.0);
        })
        .child(image(ui, brand_mark(), "", Fit::Cover).style(Style::new().opacity(0.35)).layout(|l| {
            l.width = Length::Px(144.0);
            l.height = Length::Percent(1.0);
        }));
    let shade = ui.el("shade").pass_through().layout(|l| {
        l.position = remedy_ui::layout::Position::Absolute;
        l.inset = Insets::all(0.0);
        l.width = Length::Percent(1.0);
        l.height = Length::Percent(1.0);
    });
    // `bg-gradient-to-r from-[#030705] via-[#030705]/92 to-transparent`.
    let shade = shade.style(Style::new().background_layers(
        Gradient::parse_layers("linear-gradient(to right, #030705, rgba(3,7,5,0.92), transparent)").unwrap_or_default(),
    ));
    let hero = w::card(ui)
        .padding(Insets::all(0.0))
        .clip()
        .fill_width()
        .semantics(
            remedy_ui::a11y::Semantics::new(remedy_ui::a11y::Role::Region)
                .label(tr.fx("About {name}", &[("name", crate::APP_NAME.to_owned())])),
        )
        .child(picture)
        .child(shade)
        .child(words);

    // Links out.
    let links: [(&str, &'static str, Icon, bool); 5] = [
        ("GitHub", GITHUB_PROFILE, Icon::Users, true),
        ("Repo", GITHUB_REPO, Icon::External, false),
        ("Releases", GITHUB_RELEASES, Icon::Download, false),
        ("Patreon", PATREON_URL, Icon::Star, false),
        ("Issues", GITHUB_ISSUES, Icon::External, false),
    ];
    let buttons = links.into_iter().fold(w::wrap(ui).gap(u * 2.0), |row, (label, url, glyph, primary)| {
        let o = open.clone();
        let b = icon_button_with_label(ui, glyph, tr.tx(label), move || o(url));
        row.child(if primary { b.variant("primary") } else { b })
    });
    let connect = card(ui)
        .child(
            w::column(ui)
                .gap(u * 0.5)
                .child(crate::view::type_role(w::heading(ui, 2, tr.tx("Connect")), true, 16.0, 600.0))
                .child(small(ui, tr.tx("Source, releases, support — opens in your browser."))),
        )
        .child(buttons)
        .child(visible_when(
            small(ui, move || link_error.get()).style(Style::new().foreground(ColorRole::Danger)),
            move || link_error.with(|e| !e.is_empty()),
        ));

    // How song → tabs works.
    let lead = |ui: &remedy_ui::Ui, head: &str, body: &str| {
        let bold = crate::pages::upload::run(Some(600.0), Some(ui.theme().colors.text));
        rich_label(ui, RichText::new().styled(&tr.tx(head), bold).text(" ").text(&tr.tx(body))).variant("muted")
    };
    let (c1, c2) = (cx.clone(), cx.clone());
    let how = card(ui)
        .child(crate::view::type_role(w::heading(ui, 2, tr.tx("How song → tabs works")), true, 16.0, 600.0))
        .child(lead(
            ui,
            "Solid path:",
            "MIDI and MusicXML become deterministic tabs with key/scale analysis and a practice plan. Guitar Pro is best-effort (GPIF/zip often works; classic binary may stay a placeholder and never auto-saves — export MIDI/MusicXML from your DAW or GP).",
        ))
        .child(lead(
            ui,
            "Audio path:",
            "MP3/WAV and friends → lead-biased multipitch assist → MIDI → guitar tabs. Always editable; not multi-voice studio transcription. Use stems, tempo, trim, Clean up, and the tab editor to finish by ear.",
        ))
        .child(small(ui, tr.tx("Your tabs stay on this device. Export .grtab.json, ASCII, or MIDI anytime.")))
        .child(
            w::wrap(ui)
                .gap(u * 2.0)
                .child(icon_button_with_label(ui, Icon::Upload, tr.tx("Upload a song"), move || c1.go("/upload")))
                .child(icon_button_with_label(ui, Icon::Folder, tr.tx("Your tabs"), move || {
                    c2.go("/library?mine=1")
                })),
        );

    // In the app (never a link back to About).
    let places: [(&str, Icon, &str); 4] = [
        ("Lessons", Icon::ListNumber, "/learn"),
        ("Wiki", Icon::File, "/wiki"),
        ("Practice", Icon::Refresh, "/practice"),
        ("You", Icon::Users, "/profile"),
    ];
    let grid = w::column(ui).fill_width().layout(move |l| {
        l.display = remedy_ui::layout::Display::Grid;
        l.gap = (u * 2.0, u * 2.0);
        l.columns = vec![crate::view::share(); 2];
    });
    let grid = places.into_iter().fold(grid, |g, (label, glyph, to)| {
        let c = cx.clone();
        g.child(w::card(ui).padding(Insets::all(0.0)).child(tile(ui, glyph, move || tr.tx(label), None, move || c.go(to))))
    });
    let inside = card(ui)
        .child(
            w::column(ui)
                .gap(u * 0.5)
                .child(crate::view::type_role(w::heading(ui, 2, tr.tx("In the app")), true, 16.0, 600.0))
                .child(small(ui, tr.tx("Jump to practice surfaces — this page stays About only."))),
        )
        .child(grid);

    let footer = small(ui, tr.tx("MIT · local-first · free-license content only · signed desktop updates via GitHub Releases"))
        .style(Style::new().text_align(remedy_ui::style::TextAlign::Center))
        .fill_width();

    w::column(ui)
        .gap(u * 6.0)
        .fill_width()
        .align(Align::Stretch)
        .layout(|l| l.max_width = Length::Px(576.0))
        .child(hero)
        .child(connect)
        .child(crate::update::section(cx))
        .child(how)
        .child(inside)
        .child(footer)
}
