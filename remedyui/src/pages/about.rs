//! About, updates and licenses (`src/pages/AboutPage.tsx`).
//!
//! Routes: `/about`.

use remedy_ui::El;
use remedy_ui::router::Route;

use crate::cx::Cx;

/// The page. Only its title and the update section (`crate::update::section`, the web
/// page's "Updates" card) are here so far.
pub fn build(cx: &Cx, _route: &Route) -> El {
    super::placeholder(cx, crate::APP_NAME.to_owned()).child(crate::update::section(cx))
}
