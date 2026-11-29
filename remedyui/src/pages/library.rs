//! The library and Your tabs (`src/pages/LibraryPage.tsx`).
//!
//! Routes: `/library`, `/library?item=<id>` (`route.query("item")`) and `/library?mine=1` (`route.query("mine")`).

use remedy_ui::El;
use remedy_ui::router::Route;

use crate::cx::Cx;

/// The page. Only its title is here so far.
pub fn build(cx: &Cx, _route: &Route) -> El {
    super::placeholder(cx, cx.tr.tx("Library"))
}
