//! The wiki's markdown subset (`src/lib/wikiMarkdown.ts`): `##`/`###` headings,
//! paragraphs, lists, tables and fenced code. A list, table or fence on the line right under
//! a heading is kept.

use std::collections::HashSet;

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum WikiNode {
    H2 { text: String, id: String },
    H3 { text: String, id: String },
    P { text: String },
    Ul { items: Vec<String> },
    Ol { items: Vec<String> },
    Table { rows: Vec<Vec<String>> },
    Pre { text: String },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Heading {
    pub text: String,
    pub id: String,
}

const FENCE: &str = "```";

pub fn slugify_heading(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().trim().chars() {
        let c = if c.is_whitespace() { '-' } else { c };
        let word = c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if word && !(c == '-' && out.ends_with('-')) {
            out.push(c);
        }
    }
    let out = out.strip_prefix('-').unwrap_or(&out);
    out.strip_suffix('-').unwrap_or(out).chars().take(80).collect()
}

/// What follows `prefix` once at least one space has followed it.
fn after_spaced<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(prefix)?;
    rest.starts_with(char::is_whitespace).then(|| rest.trim())
}

fn ul_item(line: &str) -> Option<&str> {
    after_spaced(line.trim_start(), "-")
}

fn ol_item(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    if rest.len() == line.len() {
        return None;
    }
    after_spaced(rest, ".")
}

fn is_table_row(line: &str) -> bool {
    line.trim().strip_prefix('|').is_some_and(|rest| rest.contains('|'))
}

fn is_table_sep(line: &str) -> bool {
    // `^\s*\|?[\s:-]+\|` with a `-` somewhere.
    let rule = |s: &str| {
        s.split_once('|').is_some_and(|(cell, _)| {
            !cell.is_empty() && cell.chars().all(|c| c.is_whitespace() || c == ':' || c == '-')
        })
    };
    line.contains('-') && (rule(line) || line.trim_start().strip_prefix('|').is_some_and(rule))
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with(FENCE)
}

fn table_rows(lines: &[&str]) -> Vec<Vec<String>> {
    lines
        .iter()
        .filter(|l| is_table_row(l) && !is_table_sep(l))
        .map(|row| {
            let row = row.trim();
            let row = row.strip_prefix('|').unwrap_or(row);
            let row = row.strip_suffix('|').unwrap_or(row);
            row.split('|').map(|c| c.trim().to_owned()).collect::<Vec<_>>()
        })
        .filter(|cells| cells.iter().any(|c| !c.is_empty()))
        .collect()
}

/// A wiki body as typed nodes, in order.
pub fn parse_wiki_body(body: &str) -> Vec<WikiNode> {
    let body = body.replace("\r\n", "\n");
    let lines: Vec<&str> = body.split('\n').collect();
    let mut nodes = Vec::new();
    let mut used = HashSet::new();
    let mut unique_id = |text: &str| {
        let mut base = slugify_heading(text);
        if base.is_empty() {
            base = "section".to_owned();
        }
        let mut id = base.clone();
        let mut n = 2;
        while !used.insert(id.clone()) {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    };
    // The run of lines from `from` that `keep` accepts.
    let run = |from: usize, keep: &dyn Fn(&str) -> bool| {
        from + lines[from..].iter().take_while(|l| keep(l)).count()
    };
    let starts_block = |l: &str| {
        after_spaced(l, "##").is_some()
            || after_spaced(l, "###").is_some()
            || is_fence(l)
            || is_table_row(l)
            || ul_item(l).is_some()
            || ol_item(l).is_some()
    };

    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            i += 1;
        } else if let Some(text) = after_spaced(line, "##") {
            nodes.push(WikiNode::H2 { text: text.to_owned(), id: unique_id(text) });
            i += 1;
        } else if let Some(text) = after_spaced(line, "###") {
            nodes.push(WikiNode::H3 { text: text.to_owned(), id: unique_id(text) });
            i += 1;
        } else if is_fence(line) {
            let end = run(i + 1, &|l| !is_fence(l));
            nodes.push(WikiNode::Pre { text: lines[i + 1..end].join("\n") });
            i = (end + 1).min(lines.len());
        } else if is_table_row(line) {
            let end = run(i, &|l| is_table_row(l) || is_table_sep(l));
            let rows = table_rows(&lines[i..end]);
            if !rows.is_empty() {
                nodes.push(WikiNode::Table { rows });
            }
            i = end;
        } else if ul_item(line).is_some() {
            let end = run(i, &|l| ul_item(l).is_some());
            let items = lines[i..end].iter().filter_map(|l| ul_item(l)).map(str::to_owned).collect();
            nodes.push(WikiNode::Ul { items });
            i = end;
        } else if ol_item(line).is_some() {
            let end = run(i, &|l| ol_item(l).is_some());
            let items = lines[i..end].iter().filter_map(|l| ol_item(l)).map(str::to_owned).collect();
            nodes.push(WikiNode::Ol { items });
            i = end;
        } else {
            let end = run(i, &|l| !l.trim().is_empty() && !starts_block(l));
            let text = lines[i..end].iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
            nodes.push(WikiNode::P { text });
            i = end;
        }
    }
    nodes
}

/// The body as plain text.
pub fn wiki_body_plain_text(body: &str) -> String {
    parse_wiki_body(body)
        .into_iter()
        .map(|node| match node {
            WikiNode::H2 { text, .. }
            | WikiNode::H3 { text, .. }
            | WikiNode::P { text }
            | WikiNode::Pre { text } => text,
            WikiNode::Ul { items } | WikiNode::Ol { items } => items.join("\n"),
            WikiNode::Table { rows } => rows.iter().map(|r| r.join(" | ")).collect::<Vec<_>>().join("\n"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The first sixteen `##` headings, for the "on this page" links.
pub fn section_headings_from_body(body: &str) -> Vec<Heading> {
    parse_wiki_body(body)
        .into_iter()
        .filter_map(|node| match node {
            WikiNode::H2 { text, id } => Some(Heading { text, id }),
            _ => None,
        })
        .take(16)
        .collect()
}
