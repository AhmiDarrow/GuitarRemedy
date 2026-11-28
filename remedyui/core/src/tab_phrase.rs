//! Practising a phrase of a tab (`src/lib/tabPhrase.ts`).

use crate::score::TabNote;

#[derive(Clone, Debug, PartialEq)]
pub struct TabPhrase<'a> {
    pub columns: &'a [Vec<TabNote>],
    pub first: usize,
    /// Length up to the next attack, or to the end of the last sustained note.
    pub beats: f64,
}

/// Selects the inclusive attack columns `start..=end`, clipped to the tab; the notes of one
/// onset stay together.
pub fn tab_phrase(columns: &[Vec<TabNote>], start: i64, end: i64) -> TabPhrase<'_> {
    if columns.is_empty() {
        return TabPhrase { columns, first: 0, beats: 0.0 };
    }
    let top = columns.len() as i64 - 1;
    let first = start.clamp(0, top) as usize;
    let last = (end.clamp(0, top) as usize).max(first);
    let selected = &columns[first..=last];
    let base = selected[0].first().map_or(0.0, |n| n.time);
    let tail = selected
        .iter()
        .flatten()
        .map(|n| {
            let duration = if n.duration == 0.0 || n.duration.is_nan() { 1.0 } else { n.duration };
            n.time + duration.max(0.125)
        })
        .fold(base, f64::max);
    let boundary = columns.get(last + 1).and_then(|c| c.first()).map(|n| n.time);
    TabPhrase { columns: selected, first, beats: (boundary.unwrap_or(tail) - base).max(0.125) }
}
