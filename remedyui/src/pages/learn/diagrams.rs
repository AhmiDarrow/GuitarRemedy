//! Lesson pictures (`components/LessonDiagram.tsx`): chord charts and open strings on the
//! engine's chord box, scale tones on the shared fretboard, intervals on a short neck.

use guitar_core::data::{DiagramDot, LessonDiagram};
use guitar_core::theory::{get_scale, note_to_pc};
use remedy_ui::El;
use remedy_ui::core::Insets;
use remedy_ui::layout::{Align, Justify, Length};
use remedy_ui::music::{
    ChordOptions, ChordShape, FretMark, FretboardOptions, Inlays, MarkKind, StringState, chord_diagram,
    fretboard as neck,
};
use remedy_ui::reactive::Signal;
use remedy_ui::style::{ColorRole, Dp, Style, TextTransform};
use remedy_ui::widgets as w;

use super::grid;
use crate::cx::Cx;
use crate::present;
use crate::view::small;
use crate::widgets::fretboard::{FretboardProps, fretboard};

/// The kinds drawn as a neck picture (`VISUAL_DIAGRAM_KINDS`); the rest are left out.
pub const VISUAL_KINDS: [&str; 5] = ["chord_shape", "open_strings", "scale_tones", "power_chord", "interval"];

pub fn is_visual(d: &LessonDiagram) -> bool {
    VISUAL_KINDS.contains(&d.spec.kind.as_str())
}

/// The rows a chart shows (`chordWindow`): from the nut while every fret is within the first
/// four, else from the lowest fret; four to six rows.
pub fn chord_window(dots: &[DiagramDot]) -> (u32, u32) {
    let fretted: Vec<u32> = dots.iter().filter(|d| !d.muted && d.fret > 0).map(|d| d.fret as u32).collect();
    let (Some(&min), Some(&max)) = (fretted.iter().min(), fretted.iter().max()) else { return (1, 4) };
    let start = if min <= 4 { 1 } else { min };
    (start, (max - start + 1).clamp(4, 6))
}

/// The chart of one dot per string. Strings no dot names are not played (a power chord's
/// upper strings).
pub fn chord_shape(dots: &[DiagramDot]) -> ChordShape {
    let mut strings = vec![StringState::Muted; 6];
    let mut labels: Vec<Option<String>> = vec![None; 6];
    let mut roots = Vec::new();
    for d in dots.iter().filter(|d| d.string < 6) {
        let s = d.string as usize;
        strings[s] = if d.muted {
            StringState::Muted
        } else if d.fret == 0 {
            StringState::Open
        } else {
            StringState::Fretted { fret: d.fret as u32, finger: None }
        };
        // A finger number, else R on a root, else a plain dot.
        let digit = d.label.len() == 1 && d.label.chars().all(|c| c.is_ascii_digit());
        labels[s] = if digit {
            Some(d.label.clone())
        } else {
            d.is_root.then(|| "R".to_owned())
        };
        if d.is_root && !d.muted && d.fret > 0 {
            roots.push(s);
        }
    }
    let (start, rows) = chord_window(dots);
    let mut shape = ChordShape::new(None, strings)
        .with_labels(labels)
        .with_roots(roots)
        .with_string_names(["E", "A", "D", "G", "B", "e"].map(str::to_owned).to_vec())
        .with_base_fret(start);
    shape.rows = Some(rows);
    shape
}

fn chord_chart(cx: &Cx, d: &LessonDiagram, title: &str) -> El {
    let unit = cx.ui.theme().spacing.unit;
    // About the web chart's 11rem box: 29 px between strings.
    let options = ChordOptions::default().show_name(false).fingers(false).scale(29.0 / (4.5 * unit))
        // High e at the left, low E at the right, as the web chart reads.
        .left_handed(true);
    w::row(&cx.ui).fill_width().justify(Justify::Center).child(chord_diagram(
        &cx.ui,
        title.to_owned(),
        Signal::new(chord_shape(&d.dots)),
        options,
    ))
}

fn interval_neck(cx: &Cx, d: &LessonDiagram, title: &str) -> El {
    let top = d.dots.iter().map(|d| d.fret.max(0) as u32).max().unwrap_or(0);
    let frets = d.spec.frets.unwrap_or(5).max(top + 1);
    let marks = d
        .dots
        .iter()
        .filter(|d| !d.muted)
        .map(|dot| {
            let mark = FretMark::at(dot.string as usize, dot.fret.max(0) as u32);
            if dot.is_root { mark.labeled("R").kind(MarkKind::Root) } else { mark }
        })
        .collect();
    let options = FretboardOptions::default()
        .tuning(guitar_core::theory::STANDARD_TUNING.to_vec())
        .frets(frets)
        .inlays(Inlays::Custom { single: vec![3, 5, 7, 9, 15], double: vec![12] })
        .marks(Signal::new(marks))
        .read_only(true);
    w::column(&cx.ui).fill_width().scroll_x().child(neck(&cx.ui, title.to_owned(), Signal::new(None), options))
}

fn scale_board(cx: &Cx, d: &LessonDiagram) -> El {
    // Never the minor pentatonic by default (`lessonImagery`).
    let scale = get_scale(d.spec.scale_id.as_deref().unwrap_or("major"));
    let root = note_to_pc(d.spec.root.as_deref().unwrap_or("C")).unwrap_or(0);
    let mut props = FretboardProps::new(scale, root);
    props.interactive = false;
    fretboard(cx, props)
}

/// One picture with its title and caption (`LessonDiagramView`).
pub fn view(cx: &Cx, d: &LessonDiagram) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let spec = present::diagram(tr, &d.spec);
    let head = w::wrap(ui)
        .fill_width()
        .gap(u * 2.0)
        .justify(Justify::SpaceBetween)
        .align(Align::End)
        .child(crate::view::type_role(w::text(ui, spec.title.clone()), true, 14.0, 600.0));
    let head = match &spec.caption {
        Some(c) => head.child(
            small(ui, c.clone())
                .text_align(remedy_ui::style::TextAlign::End)
                .layout(|l| l.max_width = Length::Px(256.0)),
        ),
        None => head,
    };
    let body = match spec.kind.as_str() {
        "scale_tones" => scale_board(cx, d),
        "interval" => interval_neck(cx, d, &spec.title),
        _ => chord_chart(cx, d, &spec.title),
    };
    w::card(ui).gap(u * 3.0).padding(Insets::all(u * 4.0)).fill_width().child(head).child(body)
}

/// The lesson's pictures under a heading (`LessonDiagramGallery`); `None` with nothing to draw.
pub fn gallery(cx: &Cx, diagrams: &[LessonDiagram], title: String, subtitle: String) -> Option<El> {
    let ui = &cx.ui;
    let shown: Vec<&LessonDiagram> = diagrams.iter().filter(|d| is_visual(d)).collect();
    if shown.is_empty() {
        return None;
    }
    let n = shown.len();
    let views = shown.into_iter().map(|d| view(cx, d)).collect();
    let pictures = grid(cx, views, move |width| match n {
        1 => 1,
        2 if width >= 640.0 => 2,
        _ if width >= 1024.0 => 3,
        _ if width >= 640.0 => 2,
        _ => 1,
    });
    let pictures = if n == 1 { pictures.layout(|l| l.max_width = Length::Px(576.0)) } else { pictures };
    let heading = w::heading(ui, 3, title).style(
        Style::new()
            .text_size(Dp::Px(ui.theme().type_scale.small))
            .text_transform(TextTransform::Upper)
            .foreground(ColorRole::Muted),
    );
    Some(
        w::column(ui)
            .gap(ui.theme().spacing.unit * 3.0)
            .fill_width()
            .child(w::column(ui).gap(2.0).child(heading).child(small(ui, subtitle)))
            .child(pictures),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot(string: u8, fret: i32, label: &str, is_root: bool) -> DiagramDot {
        DiagramDot { string, fret, label: label.to_owned(), is_root, muted: false }
    }

    #[test]
    fn charts_read_like_the_web_ones() {
        // Open G: nut, four rows, fingers 2 1 3, the low-E root.
        let g = [dot(0, 3, "2", true), dot(1, 2, "1", false), dot(2, 0, "o", false), dot(5, 3, "3", false)];
        let shape = chord_shape(&g);
        assert_eq!((shape.base_fret, shape.rows), (1, Some(4)));
        assert_eq!(shape.strings[2], StringState::Open);
        assert_eq!(shape.strings[3], StringState::Muted);
        assert_eq!(shape.labels[0].as_deref(), Some("2"));
        assert_eq!(shape.roots, vec![0]);
        // A power chord high on the neck starts at its lowest fret; R stands for the root.
        let e5 = [dot(1, 7, "R", true), dot(2, 9, "5", false)];
        assert_eq!(chord_window(&e5), (7, 4));
        assert_eq!(chord_shape(&e5).labels[1].as_deref(), Some("R"));
        assert_eq!(chord_shape(&e5).strings[0], StringState::Muted);
        // Up to fret 4 from the nut, at most six rows.
        assert_eq!(chord_window(&[dot(0, 3, "", false), dot(1, 6, "", false)]), (1, 6));
        assert_eq!(chord_window(&[dot(0, 5, "", false), dot(1, 12, "", false)]), (5, 6));
        assert_eq!(chord_window(&[]), (1, 4));
    }
}
