//! The typeface, as Remedy's other apps choose it (Hearth's `look::FONTS`): one of Ahmi
//! Darrow's own four families, all bundled by the engine (`remedy-ui-fonts`), Remedy Sans UI by
//! default for the whole app, headings included. Fixed-width text (the tab grid, timers)
//! stays in Ahmi Print; letters a face lacks come from Remedy Sans UI. The choice applies to
//! every window at once, is kept in the data folder beside the stores, and is on Profile.

use remedy_ui::El;
use remedy_ui::style::Theme;

use crate::cx::Cx;

/// The typefaces offered: the setting's id, the family, the name shown. The first is the
/// default.
pub const FONTS: [(&str, &str, &str); 4] = [
    ("", "Remedy Sans UI", "Remedy Sans UI"),
    ("remedy-sans", "Remedy Sans", "Remedy Sans"),
    ("ahmi-print", "AhmiPrint", "Ahmi Print"),
    ("ahmi-pixel", "Ahmi Pixel", "Ahmi Pixel"),
];

/// The file in the data folder that keeps the choice (`{"font": "<id>"}`).
pub const KEY: &str = "guitarremedy-font";

/// The setting's label and hint in each shipped language, in `i18n::LOCALES` order. Kept
/// here, not in the web app's catalogs, which the web app ships as they are.
const WORDS: [(&str, &str); 11] = [
    ("Font", "The typeface the app is drawn in. The change applies at once."),
    ("Fuente", "La tipografía con la que se dibuja la app. El cambio se aplica al instante."),
    ("Police", "La police dans laquelle l’app est affichée. Le changement s’applique aussitôt."),
    ("Schrift", "Die Schrift, in der die App dargestellt wird. Die Änderung gilt sofort."),
    ("Fonte", "A fonte em que o app é exibido. A mudança vale na hora."),
    ("Carattere", "Il carattere con cui è disegnata l’app. La modifica vale subito."),
    ("Шрифт", "Шрифт, которым отображается приложение. Изменение применяется сразу."),
    ("Czcionka", "Krój pisma, którym rysowana jest aplikacja. Zmiana działa od razu."),
    ("フォント", "アプリの表示に使う書体です。変更はすぐに反映されます。"),
    ("글꼴", "앱을 표시하는 서체입니다. 변경 사항은 바로 적용됩니다."),
    ("字体", "应用显示所用的字体。更改会立即生效。"),
];

/// `t` drawn in the typeface with the id `font` (an unknown id is the default one).
pub fn with_font(mut t: Theme, font: &str) -> Theme {
    let family = FONTS.iter().find(|f| f.0 == font).map_or(FONTS[0].1, |f| f.1);
    t.font_families = vec![family.to_owned(), FONTS[0].1.to_owned()];
    t.font_families.dedup();
    t.heading_families = Vec::new();
    t.mono_families = vec!["AhmiPrint".to_owned(), FONTS[0].1.to_owned()];
    t
}

/// The saved choice's id; the default for none, a damaged file or an id this version lacks.
pub fn saved(files: &crate::store::Files) -> String {
    let id = files
        .read(KEY)
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("font")?.as_str().map(str::to_owned))
        .unwrap_or_default();
    if FONTS.iter().any(|f| f.0 == id) { id } else { String::new() }
}

/// Draws every window in the typeface `id`.
pub fn apply(app: &remedy_ui::App, id: &str) {
    app.set_theme(with_font(crate::theme(), id));
}

/// Keeps `id` and draws the app in it.
pub fn choose(cx: &Cx, id: &str) {
    // A choice that cannot be written still applies for this run.
    let _ = cx.files.write(KEY, &serde_json::json!({ "font": id }).to_string());
    apply(&cx.app, id);
}

/// The picker on Profile, beside the language.
pub fn picker(cx: &Cx) -> El {
    let (label, hint) = WORDS[cx.tr.0.get_untracked().unwrap_or(0).min(WORDS.len() - 1)];
    let names = FONTS.iter().map(|f| f.2.to_owned()).collect();
    let files = cx.files.clone();
    let c = cx.clone();
    remedy_ui::widgets::column(&cx.ui)
        .gap(cx.ui.theme().spacing.unit)
        .fill_width()
        .child(crate::view::choice(
            &cx.ui,
            label,
            names,
            move || {
                let id = saved(&files);
                FONTS.iter().position(|f| f.0 == id).unwrap_or(0)
            },
            move |i| choose(&c, FONTS[i.min(FONTS.len() - 1)].0),
        ))
        .child(crate::view::muted(&cx.ui, hint))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_typeface_offered_is_bundled_and_the_default_is_remedy_sans_ui() {
        let bundled: Vec<&str> = remedy_ui_fonts::all().iter().map(|f| f.family).collect();
        for (id, family, _) in super::FONTS {
            assert!(bundled.contains(&family), "{family} is in the program");
            let t = super::with_font(crate::theme(), id);
            assert_eq!(t.font_families.first().map(String::as_str), Some(family));
            assert_eq!(t.mono_families.first().map(String::as_str), Some("AhmiPrint"));
            assert!(t.heading_families.is_empty(), "headings in the chosen face");
        }
        assert_eq!(super::with_font(crate::theme(), "gone").font_families, ["Remedy Sans UI"]);
    }
}
