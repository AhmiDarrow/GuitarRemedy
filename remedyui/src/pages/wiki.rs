//! The guitar wiki (`src/pages/WikiPage.tsx`).
//!
//! Routes: `/wiki` and `/wiki/:slug` (`super::param(route, "/wiki/:slug", "slug")`, an article id or slug for `guitar_core::data::wiki_article`).

use remedy_ui::El;
use remedy_ui::router::Route;

use crate::cx::Cx;

/// The page. Only its title is here so far.
pub fn build(cx: &Cx, _route: &Route) -> El {
    super::placeholder(cx, cx.tr.fx("{app} Wiki", &[("app", crate::APP_NAME.to_owned())]))
}
