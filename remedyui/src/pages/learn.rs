//! Lessons, day by day (`src/pages/LearnPage.tsx`).
//!
//! Routes: `/learn` (the current day) and `/learn/:day` (`super::param(route, "/learn/:day", "day")`).

use remedy_ui::El;
use remedy_ui::router::Route;

use crate::cx::Cx;

/// The page. Only its title is here so far.
pub fn build(cx: &Cx, _route: &Route) -> El {
    super::placeholder(cx, cx.tr.tx("Let’s play."))
}
