//! The practice room: fretboard lab, metronome and tuner (`src/pages/PracticePage.tsx`).
//!
//! Routes: `/practice`, with the tool asked for in the route state: `cx.route_tool()` is `fretboard`, `metronome` or `tuner`.

use remedy_ui::El;
use remedy_ui::router::Route;

use crate::cx::Cx;

/// The page. Only its title is here so far.
pub fn build(cx: &Cx, _route: &Route) -> El {
    super::placeholder(cx, cx.tr.tx("Practice room"))
}
