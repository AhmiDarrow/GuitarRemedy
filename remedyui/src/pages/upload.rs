//! Song import and the tab editor (`components/TabEditor.tsx`) (`src/pages/UploadPage.tsx`).
//!
//! Routes: `/upload`.

use remedy_ui::El;
use remedy_ui::router::Route;

use crate::cx::Cx;

/// The page. Only its title is here so far.
pub fn build(cx: &Cx, _route: &Route) -> El {
    super::placeholder(cx, cx.tr.tx("Song → tabs"))
}
