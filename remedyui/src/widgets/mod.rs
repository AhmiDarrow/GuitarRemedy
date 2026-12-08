//! Widgets several pages share (`src/components`).

pub mod fretboard;
pub mod listen;
pub mod practice_plan;
pub mod scale_picker;
pub mod tab_editor;
pub mod tab_view;

use guitar_core::app_store::NoteSpelling;
use remedy_ui::El;
use remedy_ui::widgets as w;

use crate::cx::Cx;
use crate::i18n::LOCALES;
use crate::view::{choice, muted};

/// The language picker (`LanguagePicker`): native names, switching at once.
pub fn language_picker(cx: &Cx) -> El {
    let (s, names) = (cx.s, LOCALES.iter().map(|l| l.1.to_owned()).collect());
    choice(
        &cx.ui,
        cx.tr.tx("Language"),
        names,
        move || s.app.with(|a| crate::i18n::index_of(&a.locale).unwrap_or(0)),
        move |i| {
            s.app.update(|a| {
                a.set_locale(LOCALES[i.min(LOCALES.len() - 1)].0);
            });
        },
    )
}

/// How pitch names are written (`NoteSpellingPicker`).
pub fn note_spelling_picker(cx: &Cx) -> El {
    let (s, tr) = (cx.s, cx.tr);
    let all = [NoteSpelling::Letters, NoteSpelling::Solfege, NoteSpelling::German];
    let names = vec![tr.tx("Letter names (C D E)"), tr.tx("Solfège (Do Re Mi)"), tr.tx("German (C H)")];
    w::column(&cx.ui)
        .gap(cx.ui.theme().spacing.unit)
        .fill_width()
        .child(choice(
            &cx.ui,
            tr.tx("Note names"),
            names,
            move || s.app.with(|a| all.iter().position(|n| *n == a.note_spelling).unwrap_or(0)),
            move |i| s.app.update(|a| a.note_spelling = all[i.min(2)]),
        ))
        .child(muted(
            &cx.ui,
            tr.tx("How note names appear on the fretboard, in the tuner and when the app listens. Lesson text and tabs keep letter names."),
        ))
}

/// Fixed-do solfège and German names of the twelve pitch classes (`i18n/notes.ts`).
pub fn spell_pitch_class(pc: i32, spelling: NoteSpelling) -> &'static str {
    const SOLFEGE: [&str; 12] =
        ["Do", "Do#", "Re", "Re#", "Mi", "Fa", "Fa#", "Sol", "Sol#", "La", "La#", "Si"];
    const GERMAN: [&str; 12] = ["C", "Cis", "D", "Dis", "E", "F", "Fis", "G", "Gis", "A", "Ais", "H"];
    let i = pc.rem_euclid(12) as usize;
    match spelling {
        NoteSpelling::Letters => guitar_core::theory::NOTE_NAMES[i],
        NoteSpelling::Solfege => SOLFEGE[i],
        NoteSpelling::German => GERMAN[i],
    }
}

/// A note token (`A4`, `C#`, `Bb3`) in the chosen spelling (`spellNoteToken`); anything else
/// passes through.
pub fn spell_note_token(token: &str, spelling: NoteSpelling) -> String {
    if spelling == NoteSpelling::Letters || token.is_empty() {
        return token.to_owned();
    }
    let t = token.trim();
    let mut chars = t.chars();
    let Some(letter) = chars.next().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase())
    else {
        return token.to_owned();
    };
    let rest: String = chars.collect();
    let (acc, octave) = match rest.chars().next() {
        Some(c @ ('#' | 'b')) => (Some(c), &rest[1..]),
        _ => (None, rest.as_str()),
    };
    if !('A'..='G').contains(&letter) || !octave.chars().all(|c| c.is_ascii_digit()) {
        return token.to_owned();
    }
    let name = match acc {
        Some(a) => format!("{letter}{a}"),
        None => letter.to_string(),
    };
    match guitar_core::theory::note_to_pc(&name) {
        Some(pc) => format!("{}{octave}", spell_pitch_class(pc, spelling)),
        None => token.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings() {
        assert_eq!(spell_note_token("A#4", NoteSpelling::German), "Ais4");
        assert_eq!(spell_note_token("B", NoteSpelling::German), "H");
        assert_eq!(spell_note_token("Bb3", NoteSpelling::Solfege), "La#3");
        assert_eq!(spell_note_token("—", NoteSpelling::Solfege), "—");
        assert_eq!(spell_note_token("C4", NoteSpelling::Letters), "C4");
    }
}
