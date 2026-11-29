//! The guitar wiki (`src/pages/WikiPage.tsx`).
//!
//! Routes: `/wiki` and `/wiki/:slug` (`super::param(route, "/wiki/:slug", "slug")`, an article id or slug for `guitar_core::data::wiki_article`).

pub mod body;

use std::collections::HashSet;

use guitar_core::data::{WikiArticle, wiki_article, wiki_articles, wiki_categories};
use remedy_ui::El;
use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::core::Insets;
use remedy_ui::image::{Fit, image};
use remedy_ui::layout::{Align, Justify, Length, Position};
use remedy_ui::reactive::Signal;
use remedy_ui::router::Route;
use remedy_ui::style::{ColorRole, Dp, States, Style, TextTransform};
use remedy_ui::text::{RichText, TextStylePatch};
use remedy_ui::widgets::{self as w, Icon};

use super::learn::{grid, two_up};
use crate::cx::Cx;
use crate::i18n::Tr;
use crate::present;
use crate::shell::{brand_mark, hero_picture};
use crate::view::{action, card, muted, region, small};

/// `relatedArticles`: the same chapter counts 3, each shared tag 2, a tag in the title 1;
/// best first, then by title.
pub fn related(article: &WikiArticle, limit: usize) -> Vec<&'static WikiArticle> {
    let tags: HashSet<String> = article.tags.iter().map(|t| t.to_lowercase()).collect();
    let mut scored: Vec<(u32, &'static WikiArticle)> = wiki_articles()
        .iter()
        .filter(|a| a.id != article.id)
        .map(|a| {
            let mut score = if a.category == article.category { 3 } else { 0 };
            score += 2 * a.tags.iter().filter(|t| tags.contains(&t.to_lowercase())).count() as u32;
            let title = a.title.to_lowercase();
            if article.tags.iter().any(|t| title.contains(&t.to_lowercase())) {
                score += 1;
            }
            (score, a)
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    // shortcut: titles compare case-folded, not by `localeCompare`'s collation; the English titles sort the same.
    scored.sort_by(|x, y| y.0.cmp(&x.0).then_with(|| x.1.title.to_lowercase().cmp(&y.1.title.to_lowercase())));
    scored.into_iter().take(limit).map(|(_, a)| a).collect()
}

/// `searchWiki`: the English text and tags, and the article in the chosen language.
pub fn search(tr: Tr, query: &str) -> Vec<&'static WikiArticle> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return wiki_articles().iter().collect();
    }
    wiki_articles()
        .iter()
        .filter(|a| {
            let shown = present::article(tr, a);
            format!(
                "{} {} {} {} {} {} {}",
                a.title,
                a.summary,
                a.tags.join(" "),
                a.body,
                shown.title,
                shown.summary,
                shown.body
            )
            .to_lowercase()
            .contains(&q)
        })
        .collect()
}

fn category_chrome(tr: Tr, id: &str) -> (String, String) {
    match wiki_categories().iter().find(|c| c.id == id) {
        Some(c) => present::category(tr, &c.id, &c.label, &c.blurb),
        None => (id.to_owned(), String::new()),
    }
}

fn caps(ui: &remedy_ui::Ui, text: impl remedy_ui::view::IntoProp<String>, accent: bool) -> El {
    w::text(ui, text).style(
        Style::new()
            .weight(600.0)
            .text_size(Dp::Px(ui.theme().type_scale.small - 1.0))
            .text_transform(TextTransform::Upper)
            .foreground(if accent { ColorRole::Accent } else { ColorRole::Muted }),
    )
}

/// A picture laid behind a card's words.
fn backdrop(picture: El, right_strip: Option<f32>) -> El {
    picture.style(Style::new().opacity(0.3)).layout(move |l| {
        l.position = Position::Absolute;
        match right_strip {
            Some(w) => {
                l.inset = Insets { start: remedy_ui::layout::AUTO, ..Insets::all(0.0) };
                l.width = Length::Px(w);
            }
            None => {
                l.inset = Insets::all(0.0);
                l.width = Length::Percent(1.0);
            }
        }
        l.height = Length::Percent(1.0);
    })
}

/// A rounded, linked card (`card … hover:border-mint`): named by `title`, described by
/// `detail`.
fn link_card(ui: &remedy_ui::Ui, title: String, detail: String, content: El, on_press: impl Fn() + 'static) -> El {
    let u = ui.theme().spacing.unit;
    ui.el("button")
        .column()
        .align(Align::Start)
        .padding(Insets::all(u * 4.0))
        .fill_width()
        .child(content)
        .on_click(on_press)
        .semantics(Semantics::new(Role::Link).label(title).description(detail).action(Action::Click))
}

/// The page.
pub fn build(cx: &Cx, route: &Route) -> El {
    match super::param(route, "/wiki/:slug", "slug").and_then(|slug| wiki_article(&slug)) {
        Some(article) => article_page(cx, article),
        None => home(cx),
    }
}

/// The encyclopedia home: chapters, search and the article list.
fn home(cx: &Cx) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let query = Signal::new(String::new());
    let cat: Signal<Option<String>> = Signal::new(None);

    let search_field = w::text_input(ui, tr.tx("Search wiki")).placeholder(tr.tx("Search modes, CAGED, upload…"));
    let f = search_field.clone();
    let search_field = search_field.on_change(move || query.set(f.value()));
    let search_box = w::row(ui)
        .gap(u * 2.0)
        .align(Align::Center)
        .fill_width()
        .child(w::icon(ui, Icon::Search, ui.theme().type_scale.body).style(Style::new().foreground(ColorRole::Muted)))
        .child(search_field.el().grow(1.0));
    let search_box = search_box.layout(|l| l.max_width = Length::Px(320.0));

    let counts = format!(
        "{} · {} · {}",
        tr.count("wiki.articles", wiki_articles().len() as f64, &[]),
        tr.count("wiki.chapters", wiki_categories().len() as f64, &[]),
        tr.tx("free forever")
    );
    let words = w::column(ui)
        .gap(u * 2.0)
        .grow(1.0)
        .layout(|l| {
            l.min_width = Length::Px(260.0);
            l.max_width = Length::Px(672.0);
        })
        .child(
            w::row(ui)
                .gap(u * 2.0)
                .align(Align::Center)
                .child(w::icon(ui, Icon::File, ui.theme().type_scale.body + 2.0).style(Style::new().foreground(ColorRole::Accent)))
                .child(caps(ui, tr.tx("Free encyclopedia"), true)),
        )
        .child(super::title(cx, tr.fx("{app} Wiki", &[("app", crate::APP_NAME.to_owned())])).style(Style::new().text_size(Dp::Px(32.0))))
        .child(muted(ui, tr.tx("One-stop theory, neck craft, practice habits, and app guides — textbook depth in plain English. Offline, searchable, MIT-licensed original teaching text. No paywall, no scraped books.")))
        .child(
            w::row(ui)
                .gap(u * 1.5)
                .align(Align::Center)
                .child(w::icon(ui, Icon::Folder, ui.theme().type_scale.small).style(Style::new().foreground(ColorRole::Accent)))
                .child(small(ui, counts)),
        );
    let hero = w::card(ui)
        .padding(Insets::all(0.0))
        .clip()
        .fill_width()
        .child(backdrop(image(ui, hero_picture(), "", Fit::Cover), None))
        .child(
            w::wrap(ui)
                .padding(Insets::all(u * 6.0))
                .gap(u * 5.0)
                .fill_width()
                .justify(Justify::SpaceBetween)
                .align(Align::End)
                .child(words)
                .child(crate::view::flex_cell(search_box, 240.0).layout(|l| l.max_width = Length::Px(320.0))),
        );

    // Chapter chips.
    let chip = |label: String, id: Option<String>| {
        let target = id.clone();
        let el = w::min_target(ui.el("chip"))
            .row()
            .align(Align::Center)
            .child(ui.el("chip_label").text(RichText::plain(label.clone())).nowrap())
            .on_click(move || cat.set(target.clone()));
        let e2 = el.clone();
        let mine = id.clone();
        el.bind(move || e2.state(States::SELECTED, cat.get() == mine)).semantics(move || {
            Semantics::new(Role::Button).label(label.clone()).selected(cat.get() == id).action(Action::Click)
        })
    };
    let chips = wiki_categories().iter().fold(
        w::wrap(ui).gap(u * 2.0).fill_width().child(chip(tr.tx("All chapters"), None)),
        |row, c| row.child(chip(present::category(tr, &c.id, &c.label, &c.blurb).0, Some(c.id.clone()))),
    );

    // Chapters, the count and the list.
    let c = cx.clone();
    let results = region(ui, move || (query.get(), cat.get()), move |(q, chosen)| {
        let (ui, tr) = (&c.ui, c.tr);
        let mut list: Vec<&'static WikiArticle> = search(tr, q);
        if let Some(id) = chosen {
            list.retain(|a| &a.category == id);
        }
        let mut col = w::column(ui).gap(u * 6.0).fill_width();
        if q.is_empty() && chosen.is_none() {
            let cards = wiki_categories()
                .iter()
                .map(|cat_def| {
                    let n = wiki_articles().iter().filter(|a| a.category == cat_def.id).count();
                    let (label, blurb) = present::category(tr, &cat_def.id, &cat_def.label, &cat_def.blurb);
                    let count = tr.count("wiki.articles", n as f64, &[]);
                    let id = cat_def.id.clone();
                    ui.el("button")
                        .column()
                        .align(Align::Start)
                        .gap(u)
                        .padding(Insets::all(u * 4.0))
                        .fill_width()
                        .child(w::text(ui, label.clone()).style(Style::new().weight(600.0).text_size(Dp::Px(17.0))))
                        .child(small(ui, blurb.clone()))
                        .child(caps(ui, count.clone(), true).padding(Insets { top: u * 2.0, ..Insets::all(0.0) }))
                        .on_click(move || cat.set(Some(id.clone())))
                        .semantics(
                            Semantics::new(Role::Button)
                                .label(label)
                                .description(format!("{blurb} {count}"))
                                .action(Action::Click),
                        )
                })
                .collect();
            col = col.child(grid(&c, cards, |width| {
                if width >= 1024.0 {
                    3
                } else {
                    two_up(width)
                }
            }));
        }
        let mut line = tr.count("wiki.articles", list.len() as f64, &[]);
        if !q.is_empty() {
            line.push_str(&tr.fx(" matching “{query}”", &[("query", q.clone())]));
        } else if let Some(id) = chosen {
            line.push_str(&tr.fx(" in {category}", &[("category", category_chrome(tr, id).0)]));
        }
        let items = list.iter().fold(w::column(ui).gap(u * 2.0).fill_width(), |items, raw| {
            let a = present::article(tr, raw);
            let cat_label = category_chrome(tr, &a.category).0;
            let words = w::column(ui)
                .gap(u)
                .fill_width()
                .child(
                    w::wrap(ui)
                        .gap(u * 2.0)
                        .align(Align::Center)
                        .child(w::text(ui, a.title.clone()).style(Style::new().weight(600.0)))
                        .child(caps(ui, cat_label, true)),
                )
                .child(muted(ui, a.summary.clone()).max_lines(2));
            let content = w::wrap(ui)
                .gap(u * 2.0)
                .align(Align::Center)
                .fill_width()
                .child(crate::view::flex_cell(words, 220.0))
                .child(small(ui, tr.tx("Read →")).style(Style::new().foreground(ColorRole::Accent).weight(500.0)));
            let (cc, id) = (c.clone(), raw.id.clone());
            items.child(link_card(ui, a.title.clone(), a.summary.clone(), content, move || {
                cc.go(&format!("/wiki/{id}"))
            }))
        });
        col = col.child(w::column(ui).gap(u * 2.0).fill_width().child(small(ui, line)).child(items));
        if list.is_empty() {
            col = col.child(
                muted(ui, tr.tx("No articles matched. Try “scale”, “CAGED”, “capo”, or “practice”."))
                    .text_align(remedy_ui::style::TextAlign::Center)
                    .fill_width()
                    .padding(Insets::symmetric(u * 8.0, 0.0)),
            );
        }
        col
    });

    w::column(ui).gap(u * 6.0).fill_width().child(hero).child(chips).child(results)
}

/// One article.
fn article_page(cx: &Cx, article: &'static WikiArticle) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let shown = present::article(tr, article);
    let (cat_label, _) = category_chrome(tr, &article.category);

    let c = cx.clone();
    let back = ui
        .el("button")
        .row()
        .align(Align::Center)
        .gap(u * 1.5)
        .variant("quiet")
        .child(w::icon(ui, Icon::ArrowLeft, ui.theme().type_scale.body))
        .child(ui.el("button_label").text(RichText::plain(tr.tx("Encyclopedia home"))))
        .on_click(move || c.go("/wiki"))
        .semantics(Semantics::new(Role::Button).label(tr.tx("Encyclopedia home")).action(Action::Click));

    let tags = article.tags.iter().fold(w::wrap(ui).gap(u * 1.5), |row, t| {
        row.child(caps(ui, t.clone(), false).style(
            Style::new()
                .foreground(ColorRole::Text)
                .border(ui.theme().colors.accent.with_alpha(0.2))
                .border_width(1.0)
                .radius(999.0)
                .padding(Insets::symmetric(2.0, u * 2.0)),
        ))
    });
    let strip = if ui.window_size().width >= 768.0 { 176.0 } else { 128.0 };
    let hero = w::card(ui)
        .padding(Insets::all(0.0))
        .clip()
        .fill_width()
        .child(backdrop(image(ui, brand_mark(), "", Fit::Cover), Some(strip)))
        .child(
            w::column(ui)
                .gap(u * 2.0)
                .padding(Insets::all(u * 6.0))
                .fill_width()
                .child(caps(ui, cat_label, true))
                .child(super::title(cx, shown.title.clone()).style(Style::new().text_size(Dp::Px(32.0))))
                .child(muted(ui, shown.summary.clone()))
                .child(tags.padding(Insets { top: u * 2.0, ..Insets::all(0.0) })),
        );

    let (text, headings) = body::body(ui, &shown.body);
    let mut page = w::column(ui).gap(u * 6.0).fill_width().child(w::row(ui).child(back)).child(hero);

    // On this page.
    let heads = guitar_core::wiki_markdown::section_headings_from_body(&shown.body);
    if heads.len() > 2 {
        let links = heads
            .iter()
            .enumerate()
            .map(|(i, h)| {
                let target = headings.get(&h.id).cloned();
                w::row(ui)
                    .gap(u * 2.0)
                    .align(Align::Start)
                    .child(small(ui, format!("{}.", i + 1)).style(Style::new().foreground(ColorRole::Accent)))
                    .child(w::link(ui, h.text.clone(), move || {
                        if let Some(t) = &target {
                            t.scroll_into_view();
                            t.focus();
                        }
                    }))
            })
            .collect();
        page = page.child(
            card(ui)
                .gap(u * 2.0)
                .semantics(Semantics::new(Role::Navigation).label(tr.tx("On this page")))
                .child(caps(ui, tr.tx("On this page"), false))
                .child(grid(cx, links, two_up)),
        );
    }

    page = page.child(card(ui).padding(Insets::all(u * 6.0)).child(text).semantics(Semantics::new(Role::Article).label(shown.title.clone())));

    // Keep reading.
    let more = related(article, 6);
    if !more.is_empty() {
        let cards = more
            .into_iter()
            .map(|raw| {
                let a = present::article(tr, raw);
                let content = w::column(ui)
                    .gap(u)
                    .fill_width()
                    .child(w::text(ui, a.title.clone()).style(Style::new().weight(500.0)))
                    .child(small(ui, a.summary.clone()).max_lines(2));
                let (cc, id) = (cx.clone(), raw.id.clone());
                link_card(ui, a.title.clone(), a.summary.clone(), content, move || cc.go(&format!("/wiki/{id}")))
            })
            .collect();
        page = page.child(
            w::column(ui)
                .gap(u * 3.0)
                .fill_width()
                .child(caps(ui, tr.tx("Keep reading"), false).semantics(Semantics::new(Role::Heading(2)).label(tr.tx("Keep reading"))))
                .child(grid(cx, cards, two_up)),
        );
    }

    // The chapter's previous and next.
    let same: Vec<&WikiArticle> = wiki_articles().iter().filter(|a| a.category == article.category).collect();
    let at = same.iter().position(|a| a.id == article.id);
    let prev = at.filter(|&i| i > 0).map(|i| same[i - 1]);
    let next = at.and_then(|i| same.get(i + 1)).copied();
    let mut turn = w::wrap(ui).gap(u * 2.0).fill_width().justify(Justify::SpaceBetween);
    // Next keeps to the right with no previous, as the web's empty `<span />` holds it there.
    if prev.is_none() {
        turn = turn.child(w::column(ui));
    }
    if let Some(p) = prev {
        let (cc, id, t) = (cx.clone(), p.id.clone(), present::article(tr, p).title);
        let label = tr.fx("← {title}", &[("title", t)]);
        turn = turn.child(action(ui, move || label.clone(), false, move || cc.go(&format!("/wiki/{id}"))));
    }
    if let Some(n) = next {
        let (cc, id, t) = (cx.clone(), n.id.clone(), present::article(tr, n).title);
        let label = tr.fx("{title} →", &[("title", t)]);
        turn = turn.child(action(ui, move || label.clone(), false, move || cc.go(&format!("/wiki/{id}"))));
    }
    page = page.child(turn);

    // Where to go next, as links inside the sentence.
    let link_color = remedy_ui::style::ensure_contrast(ui.theme().colors.accent, ui.theme().colors.bg, 4.5);
    let link = |id: u64| {
        let mut p = TextStylePatch::link(id);
        p.color = Some(link_color);
        p
    };
    let words = RichText::new()
        .text(&tr.fx(
            "Free MIT teaching text — original for {app}, not scraped textbooks. Prefer drills?",
            &[("app", crate::APP_NAME.to_owned())],
        ))
        .text(" ")
        .styled(&tr.tx("Learn"), link(1))
        .text(&tr.tx(", "))
        .styled(&tr.tx("Practice"), link(2))
        .text(&tr.tx(", or "))
        .styled(&tr.tx("Library"), link(3))
        .text(".");
    let c = cx.clone();
    let foot = ui.el("label").variant("small").text(words).fill_width().on_link(move |id| {
        c.go(match id {
            1 => "/learn",
            2 => "/practice",
            _ => "/library",
        })
    });

    w::column(ui)
        .fill_width()
        .align(Align::Center)
        .child(page.child(foot).layout(|l| l.max_width = Length::Px(768.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn related_articles_rank_like_the_web() {
        let first = &wiki_articles()[0];
        let more = related(first, 6);
        assert!(!more.is_empty() && more.len() <= 6);
        assert!(more.iter().all(|a| a.id != first.id));
        // An article tagged only with itself relates to nothing outside its chapter.
        let mut lone = first.clone();
        lone.id = "lone".into();
        lone.tags = vec!["zzz-no-such-tag".into()];
        lone.category = "zzz".into();
        assert!(related(&lone, 6).is_empty());
    }
}
