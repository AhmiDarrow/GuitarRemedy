//! An article's body (`WikiBody` in `WikiPage.tsx`): the nodes of `guitar_core::wiki_markdown`
//! as headings, paragraphs, lists, tables and code, with inline `code` and **bold**.

use std::collections::HashMap;

use guitar_core::wiki_markdown::{WikiNode, parse_wiki_body};
use remedy_ui::a11y::{Role, Semantics};
use remedy_ui::core::Insets;
use remedy_ui::layout::{Align, Display, Track};
use remedy_ui::style::{ColorRole, Dp, Style};
use remedy_ui::text::{RichText, SpanBackground, TextStylePatch};
use remedy_ui::widgets as w;
use remedy_ui::{El, Ui};

/// A piece of a line: plain, `code` or **bold**.
#[derive(Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Plain(&'a str),
    Code(&'a str),
    Bold(&'a str),
}

/// Splits a line as `text.split(/(`[^`]+`|\*\*[^*]+\*\*)/g)` does.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let (mut from, mut i) = (0, 0);
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let found = if bytes[i] == b'`' {
            text[i + 1..].find('`').filter(|&n| n > 0).map(|n| (Piece::Code(&text[i + 1..i + 1 + n]), i + n + 2))
        } else if text[i..].starts_with("**") {
            let rest = &text[i + 2..];
            let n = rest.find('*').unwrap_or(rest.len());
            (n > 0 && rest[n..].starts_with("**")).then(|| (Piece::Bold(&rest[..n]), i + 2 + n + 2))
        } else {
            None
        };
        match found {
            Some((piece, end)) => {
                if from < i {
                    out.push(Piece::Plain(&text[from..i]));
                }
                out.push(piece);
                (from, i) = (end, end);
            }
            None => i += text[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    if from < text.len() {
        out.push(Piece::Plain(&text[from..]));
    }
    out
}

/// A line with its `code` and **bold** set apart (`renderInline`).
pub fn inline(ui: &Ui, text: &str) -> RichText {
    let t = ui.theme();
    let mut rich = RichText::new();
    for piece in pieces(text) {
        match piece {
            Piece::Plain(s) => rich.push_text(s),
            Piece::Code(s) => {
                let mut p = TextStylePatch::background(SpanBackground::chip(t.colors.panel, t.type_scale.body));
                p.families = Some(t.mono_families.clone());
                p.color = Some(t.colors.accent);
                rich.push_styled(s, p);
            }
            Piece::Bold(s) => {
                let mut p = TextStylePatch::bold();
                p.weight = Some(600.0);
                rich.push_styled(s, p);
            }
        }
    }
    rich
}

fn para(ui: &Ui, text: &str) -> El {
    ui.el("label").text(inline(ui, text)).selectable(true).data_text().fill_width()
}

fn list(ui: &Ui, items: &[String], ordered: bool) -> El {
    let u = ui.theme().spacing.unit;
    let col = w::column(ui).gap(u * 1.5).fill_width().semantics(Semantics::new(Role::List));
    items.iter().enumerate().fold(col, |col, (i, item)| {
        let marker = if ordered { format!("{}.", i + 1) } else { "•".to_owned() };
        col.child(
            w::row(ui)
                .gap(u * 2.0)
                .align(Align::Start)
                .fill_width()
                .semantics(Semantics::new(Role::ListItem))
                .child(w::text(ui, marker).nowrap().layout(|l| l.shrink = 0.0).style(Style::new().foreground(ColorRole::Accent)))
                .child(para(ui, item).grow(1.0).layout(|l| l.min_width = remedy_ui::layout::Length::Px(0.0))),
        )
    })
}

fn table(ui: &Ui, rows: &[Vec<String>]) -> El {
    let n = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let grid = ui
        .el("md_table")
        .layout(move |l| {
            l.display = Display::Grid;
            l.columns = vec![Track::MinMax(Box::new(Track::MinContent), Box::new(Track::MaxContent)); n];
        })
        .fill_width()
        .semantics(Semantics::new(Role::Table));
    let grid = rows.iter().enumerate().fold(grid, |grid, (ri, row)| {
        (0..n).fold(grid, |grid, ci| {
            let text = row.get(ci).map_or("", String::as_str);
            let head = ri == 0;
            let mut cell = ui
                .el("md_cell")
                .variant(if head { "head" } else { "" })
                .text(inline(ui, text))
                .selectable(true)
                .data_text()
                .semantics(Semantics::new(if head { Role::ColumnHeader } else { Role::Cell }).label(text));
            if ci == 0 {
                cell = cell.style(Style::new().weight(600.0));
            }
            if !head && ri % 2 == 0 {
                cell = cell.style(Style::new().background(ColorRole::Panel));
            }
            grid.child(cell)
        })
    });
    ui.el("md_table_scroll").fill_width().scroll_x().child(grid)
}

/// The rendered body, and each section heading by its id (for "On this page").
pub fn body(ui: &Ui, text: &str) -> (El, HashMap<String, El>) {
    let u = ui.theme().spacing.unit;
    let mut headings = HashMap::new();
    let mut col = w::column(ui).gap(u * 4.0).fill_width();
    for (i, node) in parse_wiki_body(text).into_iter().enumerate() {
        let el = match node {
            WikiNode::H2 { text, id } => {
                let h = w::heading(ui, 2, text)
                    .style(Style::new().foreground(ColorRole::Accent).text_size(Dp::Px(20.0)))
                    .focus_target();
                headings.insert(id, h.clone());
                if i > 0 {
                    // The rule above every section but the first (`border-t … first:border-0`).
                    col = col.child(w::divider(ui, false));
                }
                h
            }
            WikiNode::H3 { text, id } => {
                // `font-display text-base font-semibold`.
                let h = crate::view::type_role(w::heading(ui, 3, text), true, 16.0, 600.0);
                headings.insert(id, h.clone());
                h
            }
            WikiNode::P { text } => para(ui, &text),
            WikiNode::Ul { items } => list(ui, &items, false),
            WikiNode::Ol { items } => list(ui, &items, true),
            WikiNode::Table { rows } => table(ui, &rows),
            WikiNode::Pre { text } => ui
                .el("md_code_scroll")
                .fill_width()
                .scroll_x()
                .padding(Insets::ZERO)
                .child(
                    ui.el("md_code")
                        .text(RichText::plain(text))
                        .style(Style::new().foreground(ColorRole::Accent))
                        .selectable(true)
                        .data_text()
                        .nowrap(),
                ),
        };
        col = col.child(el);
    }
    (col, headings)
}

#[cfg(test)]
mod tests {
    use super::{Piece, pieces};

    #[test]
    fn inline_marks_split_as_the_web_regex() {
        use Piece::*;
        assert_eq!(pieces("Play `x32010` **slowly** now"), vec![
            Plain("Play "),
            Code("x32010"),
            Plain(" "),
            Bold("slowly"),
            Plain(" now")
        ]);
        assert_eq!(pieces("a `` b"), vec![Plain("a `` b")]);
        assert_eq!(pieces("**a*b** c"), vec![Plain("**a*b** c")]);
        assert_eq!(pieces("`é` ü"), vec![Code("é"), Plain(" ü")]);
        assert_eq!(pieces(""), vec![]);
    }
}
