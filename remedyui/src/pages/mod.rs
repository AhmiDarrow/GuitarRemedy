//! The pages, one module each, and the routes of `App.tsx` that lead to them.

pub mod about;
pub mod home;
pub mod learn;
pub mod library;
pub mod practice;
pub mod profile;
pub mod upload;
pub mod wiki;

use std::time::Duration;

use remedy_ui::El;
use remedy_ui::router::Route;
use remedy_ui::widgets as w;

use crate::cx::Cx;

/// The page for `route`; anything unknown goes home (`<Navigate to="/" replace />`).
pub fn page(cx: &Cx, route: &Route) -> El {
    let first = route.segments().first().cloned().unwrap_or_default();
    let depth = route.segments().len();
    match (first.as_str(), depth) {
        ("", _) | (_, 0) => home::build(cx, route),
        ("learn", 1 | 2) => learn::build(cx, route),
        ("library", 1) => library::build(cx, route),
        ("practice", 1) => practice::build(cx, route),
        ("upload", 1) => upload::build(cx, route),
        ("wiki", 1 | 2) => wiki::build(cx, route),
        ("profile", 1) => profile::build(cx, route),
        ("about", 1) => about::build(cx, route),
        _ => {
            let router = cx.router.clone();
            cx.ui.after(Duration::ZERO, move || router.replace("/"));
            w::column(&cx.ui)
        }
    }
}

/// A route's `:name` under `pattern` (`/learn/:day` → `day`).
pub fn param(route: &Route, pattern: &str, name: &str) -> Option<String> {
    route.matches(pattern)?.get(name).cloned()
}

/// The page heading every page starts with.
pub fn title(cx: &Cx, text: impl Into<String>) -> El {
    w::heading(&cx.ui, 1, text.into())
}

/// A page that shows only its title, for a module still to be filled.
fn placeholder(cx: &Cx, text: String) -> El {
    w::column(&cx.ui).gap(cx.ui.theme().spacing.unit * 4.0).fill_width().child(title(cx, text))
}
