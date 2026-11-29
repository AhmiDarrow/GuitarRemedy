//! The shipped catalogs (`src/i18n/messages` and `src/i18n/content`, packed by `build.rs`)
//! and the lookups of `src/i18n/runtime.ts`: `tx` for interface text keyed by its English,
//! `tx_key` for content keyed by id with the English as fallback, `count` for plurals.

use std::collections::HashMap;
use std::sync::OnceLock;

use guitar_core::Msg;
use remedy_ui::i18n::{CalendarSymbols, Date};
use remedy_ui::reactive::Signal;

/// (id, name in its own language, BCP 47 tag), English first, as `i18n/locales.ts` lists them.
pub const LOCALES: [(&str, &str, &str); 11] = [
    ("en", "English", "en"),
    ("es", "Español", "es"),
    ("fr", "Français", "fr"),
    ("de", "Deutsch", "de"),
    ("pt-BR", "Português (Brasil)", "pt-BR"),
    ("it", "Italiano", "it"),
    ("ru", "Русский", "ru"),
    ("pl", "Polski", "pl"),
    ("ja", "日本語", "ja"),
    ("ko", "한국어", "ko"),
    ("zh-CN", "简体中文", "zh-CN"),
];

macro_rules! pack {
    ($id:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/i18n-", $id, ".bin"))
    };
}

fn packed(i: usize) -> &'static [u8] {
    match i {
        1 => pack!("es"),
        2 => pack!("fr"),
        3 => pack!("de"),
        4 => pack!("pt-BR"),
        5 => pack!("it"),
        6 => pack!("ru"),
        7 => pack!("pl"),
        8 => pack!("ja"),
        9 => pack!("ko"),
        10 => pack!("zh-CN"),
        _ => pack!("en"),
    }
}

type Dict = HashMap<String, String>;

/// A language's messages and content in one map, content last (`{...messages, ...content}`).
/// A damaged file counts as empty, as the web app's loader treats it.
fn unpack(bytes: &[u8]) -> Dict {
    let mut out = Dict::new();
    let Ok(raw) = miniz_oxide::inflate::decompress_to_vec(bytes) else { return out };
    let mut rest = raw.as_slice();
    while rest.len() >= 4 {
        let len = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let Some(file) = rest.get(4..4 + len) else { break };
        rest = &rest[4 + len..];
        if let Ok(map) = serde_json::from_slice::<HashMap<String, serde_json::Value>>(file) {
            out.extend(map.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))));
        }
    }
    out
}

/// The catalog of locale `i`, unpacked the first time it is needed.
pub fn catalog(i: usize) -> &'static Dict {
    static PACKS: [OnceLock<Dict>; 11] = [const { OnceLock::new() }; 11];
    let i = i.min(LOCALES.len() - 1);
    PACKS[i].get_or_init(|| unpack(packed(i)))
}

pub fn index_of(id: &str) -> Option<usize> {
    LOCALES.iter().position(|l| l.0 == id)
}

/// A BCP 47 tag to a shipped locale (`matchLocale`). Traditional Chinese stays unmatched.
pub fn match_locale(tag: &str) -> Option<usize> {
    let lower = tag.trim().replace('_', "-").to_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower == "pt" || lower.starts_with("pt-br") {
        return index_of("pt-BR");
    }
    if lower.starts_with("zh-hant") || ["zh-tw", "zh-hk", "zh-mo"].contains(&lower.as_str()) {
        return None;
    }
    if lower == "zh" || lower.starts_with("zh-hans") || lower.starts_with("zh-cn") {
        return index_of("zh-CN");
    }
    let base = lower.split('-').next().unwrap_or_default();
    ["en", "es", "fr", "de", "it", "ru", "pl", "ja", "ko"].contains(&base).then(|| index_of(base)).flatten()
}

/// First-run language: the first of the system's languages the app speaks, else English.
pub fn detect(tags: &[String]) -> usize {
    tags.iter().find_map(|t| match_locale(t)).unwrap_or(0)
}

/// `Intl.PluralRules` cardinal categories for whole numbers in the shipped languages.
pub fn plural_category(locale: &str, n: f64) -> &'static str {
    let whole = n.fract() == 0.0;
    let i = n.abs().trunc() as u64;
    let (m10, m100) = (i % 10, i % 100);
    match locale {
        "ja" | "ko" | "zh-CN" => "other",
        "fr" | "pt-BR" if whole && i <= 1 => "one",
        "fr" | "pt-BR" => "other",
        "ru" if !whole => "other",
        "ru" if m10 == 1 && m100 != 11 => "one",
        "ru" if (2..=4).contains(&m10) && !(12..=14).contains(&m100) => "few",
        "ru" => "many",
        "pl" if !whole => "other",
        "pl" if i == 1 => "one",
        "pl" if (2..=4).contains(&m10) && !(12..=14).contains(&m100) => "few",
        "pl" => "many",
        _ if whole && i == 1 => "one",
        _ => "other",
    }
}

/// Fills `{name}` placeholders (letters, digits, `_`); unknown ones stay as written.
pub fn interpolate(template: &str, vars: &[(&str, String)]) -> String {
    if vars.is_empty() {
        return template.to_owned();
    }
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let tail = &rest[open + 1..];
        let name_len = tail.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(tail.len());
        let name = &tail[..name_len];
        let closed = tail[name_len..].starts_with('}') && !name.is_empty();
        match vars.iter().find(|(n, _)| *n == name).filter(|_| closed) {
            Some((_, value)) => {
                out.push_str(value);
                rest = &tail[name_len + 1..];
            }
            None => {
                out.push('{');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The chosen language. Reading it subscribes, so text built in a closure follows a switch.
#[derive(Clone, Copy)]
pub struct Tr(pub Signal<usize>);

impl Tr {
    pub fn new(locale: usize) -> Tr {
        Tr(Signal::new(locale))
    }

    /// The locale's index in [`LOCALES`] (tracked).
    pub fn index(self) -> usize {
        self.0.get().min(LOCALES.len() - 1)
    }

    pub fn id(self) -> &'static str {
        LOCALES[self.index()].0
    }

    pub fn bcp47(self) -> &'static str {
        LOCALES[self.index()].2
    }

    pub fn is_english(self) -> bool {
        self.index() == 0
    }

    /// `lookup`: the locale's text, else English, else `fallback`, else the key. Never blank.
    fn lookup(self, key: &str, fallback: Option<&str>) -> String {
        let filled = |d: &'static Dict| d.get(key).filter(|s| !s.is_empty());
        filled(catalog(self.index()))
            .or_else(|| filled(catalog(0)))
            .cloned()
            .or_else(|| fallback.filter(|f| !f.is_empty()).map(str::to_owned))
            .unwrap_or_else(|| key.to_owned())
    }

    /// `t`: a keyed string with its placeholders filled.
    pub fn t(self, key: &str, vars: &[(&str, String)], fallback: Option<&str>) -> String {
        interpolate(&self.lookup(key, fallback), vars)
    }

    /// `tx`: interface text whose key is its English.
    pub fn tx(self, english: &str) -> String {
        self.fx(english, &[])
    }

    /// `tx` with placeholders.
    pub fn fx(self, english: &str, vars: &[(&str, String)]) -> String {
        if english.is_empty() {
            return String::new();
        }
        if self.is_english() {
            return interpolate(english, vars);
        }
        self.t(english, vars, Some(english))
    }

    /// `txKey`: content keyed by id (`lesson.1.title`), the English as fallback.
    pub fn tx_key(self, key: &str, fallback: &str, vars: &[(&str, String)]) -> String {
        let fb = if fallback.is_empty() { key } else { fallback };
        if self.is_english() {
            return interpolate(fb, vars);
        }
        self.t(key, vars, Some(fb))
    }

    /// `tCount`: `{key}.one|few|many|other` by the locale's plural rules; `{n}` and `{count}`
    /// are filled.
    pub fn count(self, key: &str, n: f64, vars: &[(&str, String)]) -> String {
        let category = plural_category(self.id(), n);
        let shown = guitar_core::js::num(n);
        // First, so they win over `vars` as `{ ...vars, n, count }` does.
        let mut merged: Vec<(&str, String)> = vec![("n", shown.clone()), ("count", shown.clone())];
        merged.extend_from_slice(vars);
        let (pack, en) = (catalog(self.index()), catalog(0));
        for cat in [category, "one", "two", "few", "many", "other"] {
            let plural = format!("{key}.{cat}");
            if pack.contains_key(&plural) || en.contains_key(&plural) {
                return self.t(&plural, &merged, None);
            }
        }
        self.t(key, &merged, Some(&shown))
    }

    /// A core message, its nested messages translated first.
    pub fn msg(self, m: &Msg) -> String {
        let mut vars: Vec<(&str, String)> = m.vars.iter().map(|(k, v)| (*k, v.clone())).collect();
        vars.extend(m.nested.iter().map(|(k, nested)| (*k, self.msg(nested))));
        self.fx(m.key, &vars)
    }

    /// A practice date (`YYYY-MM-DD`) as the locale writes it (`formatDayStamp`); other text
    /// is shown as it is.
    pub fn day_stamp(self, iso: &str) -> String {
        match Date::parse_iso(iso).filter(|_| iso.trim().len() == 10) {
            Some(date) => CalendarSymbols::for_locale(self.bcp47()).medium_date(date),
            None => iso.to_owned(),
        }
    }

    /// The short name of a weekday, 0 = Sunday.
    pub fn weekday_short(self, sunday0: u32) -> String {
        let monday0 = ((sunday0 + 6) % 7) as usize;
        let symbols = CalendarSymbols::for_locale(self.bcp47());
        symbols.weekdays.get(monday0).cloned().unwrap_or_default()
    }
}
