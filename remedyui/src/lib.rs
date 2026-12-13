//! GuitarRemedy on RemedyUI: a local-first guitar school. The logic lives in `guitar_core`;
//! this crate is the interface. See `PAGES.md` for how the pages are put together.

pub mod audio;
pub mod cx;
pub mod fonts;
pub mod i18n;
pub mod legacy;
pub mod pages;
pub mod present;
pub mod shell;
pub mod store;
pub mod update;
pub mod view;
pub mod widgets;

use std::cell::RefCell;
use std::rc::Rc;

use guitar_core::app_store::AppState;
use guitar_core::lesson_store::LessonState;
use guitar_core::practice_store::PracticeState;
use guitar_core::user_tabs_store::UserTabsStore;
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::router::Router;
use remedy_ui::{App, AppConfig, El, Ui, WindowSpec, themes};

use audio::{Audio, Host};
use cx::{Clock, Cx, Stores, system_clock};
use i18n::{LOCALES, Tr};
use store::Files;

pub const APP_NAME: &str = "GuitarRemedy";
/// Not translated (`ABOUT_HELLO`).
pub const ABOUT_HELLO: &str = "Hi I'm Ahmi, hope this helps!";

/// The web app's Dark Forest (`src/index.css`): ink backgrounds, forest panels, mint
/// accent, lime and teal for success and warnings, rounder corners.
pub const FOREST: themes::Palette = themes::Palette {
    id: "guitar-forest",
    name: "Dark Forest",
    dark: true,
    bg: "#030705",
    panel: "#07110c",
    card: "#0e1f18",
    line: "#1a3a2c",
    accent: "#5dffb0",
    text: "#e8f7ee",
    muted: "#8fb3a0",
    faint: "#7a9a88",
    accent_hover: "#8affc8",
    ok: "#2dd4a8",
    danger: "#fb7185",
    warn: "#c8f560",
};

/// The app's theme: [`FOREST`] on the engine's style sheet.
pub fn theme() -> remedy_ui::style::Theme {
    let mut t = themes::theme(&FOREST);
    // Dark text on the mint accent, as the web's primary buttons have it.
    t.colors.on_accent = remedy_ui::core::Color::rgb8(0x03, 0x07, 0x05);
    t.radii.small = 8.0;
    t.radii.medium = 14.0;
    t.radii.large = 20.0;
    // The web's roles: text-sm body, text-xs help, text-xl card titles.
    t.type_scale.small = 12.0;
    t.type_scale.body = 14.0;
    t.type_scale.title = 20.0;
    // Remedy's own faces (`fonts`): Remedy Sans UI until Profile picks another.
    fonts::with_font(t, "")
}

/// The engine's style sheet with the web's type sizes, section labels and gradient buttons.
pub fn sheet(t: &remedy_ui::style::Theme) -> remedy_ui::style::StyleSheet {
    use remedy_ui::core::Color;
    use remedy_ui::style::{Gradient, GradientStop, States, StylePatch};
    let mut s = themes::sheet(t);
    // h1 `text-3xl font-bold`, h2 `text-xl font-bold`, h3 / h4 `font-semibold`.
    for (level, size, weight) in [("1", 30.0, 700.0), ("2", t.type_scale.title, 700.0), ("3", 16.0, 600.0), ("4", 16.0, 600.0)] {
        s.rule("heading", Some(level), States::NONE, StylePatch::default().text_size(size).weight(weight));
    }
    // `.lesson-disclosure > summary`: 0.9rem, medium, text colour.
    s.rule(
        "disclosure_head",
        None,
        States::NONE,
        StylePatch::default().text_size(14.4).weight(500.0).foreground(t.colors.text),
    );
    // `.btn-secondary` / `.btn-primary`: 0.65rem 1rem, 0.9rem, 0.9rem corners, semibold.
    s.rule(
        "button",
        None,
        States::NONE,
        StylePatch::default().padding(remedy_ui::core::Insets::symmetric(10.0, 16.0)).radius(14.0),
    );
    s.rule("button_label", None, States::NONE, StylePatch::default().weight(600.0).text_size(14.4));
    // `.btn-primary`: linear-gradient(135deg, #8affc8, #5dffb0 55%, #2dd4a8).
    let hex = |h: &str| Color::from_hex(h).unwrap_or(Color::BLACK);
    let mint = Gradient::linear(
        135.0,
        [
            GradientStop::new(hex("#8affc8")).at(0.0),
            GradientStop::new(hex("#5dffb0")).at(0.55),
            GradientStop::new(hex("#2dd4a8")).at(1.0),
        ],
    );
    for w in ["button", "icon_button"] {
        s.rule(w, Some("primary"), States::NONE, StylePatch::default().background_layers([mint.clone()]));
    }
    s
}

/// The app's settings for `remedy_ui::run`.
pub fn config() -> AppConfig {
    AppConfig::new(APP_NAME)
        .app_id("com.ahmidarrow.guitarremedy")
        .theme(theme(), sheet)
        .single_instance()
}

/// What [`open`] runs on: sound and the clock, both replaceable in tests.
pub struct Options {
    pub host: Option<Host>,
    pub clock: Clock,
    pub update: update::UpdateOptions,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            host: remedy_ui::playback::platform_host().ok(),
            clock: system_clock(),
            update: update::UpdateOptions::default(),
        }
    }
}

/// Opens the app with the platform's sound, first bringing over 0.3.x's data on a first launch.
pub fn app(app: &App) {
    if let Some(data) = app.data_dir() {
        legacy::import(&Files(Some(data.clone())), &legacy::profiles(&data), &cx::iso_time(system_clock()()));
    }
    open(app, Options::default(), |_| {});
}

/// The saved locale when it is one the app ships (`readPersistedLocale`).
fn saved_locale(text: &str) -> Option<usize> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    i18n::index_of(v.get("state")?.get("locale")?.as_str()?)
}

/// Opens the main window on `options`, handing the context to `ready` (tests drive it).
pub fn open(app: &App, options: Options, ready: impl FnOnce(&Cx) + 'static) {
    let spec = WindowSpec::new(APP_NAME).size(1180.0, 860.0).min_size(320.0, 520.0).persist_geometry("main");
    let handle = app.clone();
    let ready = RefCell::new(Some(ready));
    let options = RefCell::new(Some(options));
    app.open(spec, move |ui: &Ui, window| {
        let Some(Options { host, clock, update: update_options }) = options.borrow_mut().take() else {
            return;
        };
        let files = Files(handle.data_dir());
        let font = fonts::saved(&files);
        if !font.is_empty() {
            fonts::apply(&handle, &font);
        }
        let saved = files.read(store::APP).unwrap_or_default();
        let mut state = AppState::from_saved(&saved);
        // First run: the system's language, kept as the choice from then on.
        let locale = saved_locale(&saved).unwrap_or_else(|| i18n::detect(&handle.preferred_locales()));
        state.locale = LOCALES[locale].0.to_owned();
        let now = (clock)();
        let today_iso = cx::iso_time(now);
        let s = Stores {
            app: Signal::new(state),
            lessons: Signal::new(LessonState::from_saved(&files.read(store::LESSONS).unwrap_or_default())),
            practice: Signal::new(PracticeState::from_saved(
                &files.read(store::PRACTICE).unwrap_or_default(),
            )),
            tabs: Signal::new(UserTabsStore::from_saved(
                &files.read(store::USER_TABS).unwrap_or_default(),
                &today_iso,
            )),
        };
        let tr = Tr::new(locale);
        let audio = Audio::new(host);
        let router = Router::for_window(window, "/");
        let updater = update::Updater::new(update_options);
        let cx = Cx::new(ui.clone(), handle.clone(), router, tr, s, audio, files, clock, updater);
        persist(&cx);
        follow_settings(&cx);
        cx.watch_day();
        let c = cx.clone();
        handle.on_leave(move |_| {
            let t = c.now_ms();
            c.s.practice.update(|p| p.pause(t));
            c.left.update(|n| *n += 1);
        });
        ui.root().child(shell::shell(&cx));
        update::start(&cx);
        if let Some(f) = ready.borrow_mut().take() {
            f(&cx);
        }
    });
}

/// Saves each store whenever it changes, and only then.
fn persist(cx: &Cx) {
    let root: El = cx.ui.root();
    let save = |key: &'static str, text: Rc<dyn Fn() -> String>, done: Option<Rc<dyn Fn(bool)>>| {
        let files = cx.files.clone();
        // What is on disk: a store that differs (a first run's language) is written at once.
        let last = RefCell::new(files.read(key).unwrap_or_default());
        let damaged = !last.borrow().trim().is_empty() && serde_json::from_str::<serde_json::Value>(&last.borrow()).is_err();
        let kept = std::cell::Cell::new(false);
        let _ = root.clone().bind(move || {
            let now = text();
            if *last.borrow() == now {
                return;
            }
            // A file that is there but did not read as this store is kept aside, once.
            if !kept.replace(true) && damaged {
                files.keep_damaged(key);
            }
            let ok = files.write(key, &now).is_ok();
            // A failed write leaves `last` alone, so the next change tries again.
            if ok {
                *last.borrow_mut() = now;
            }
            if let Some(done) = &done {
                untrack(|| done(ok));
            }
        });
    };
    let s = cx.s;
    save(store::APP, Rc::new(move || s.app.with(AppState::to_saved)), None);
    save(store::LESSONS, Rc::new(move || s.lessons.with(LessonState::to_saved)), None);
    save(store::PRACTICE, Rc::new(move || s.practice.with(PracticeState::to_saved)), None);
    save(
        store::USER_TABS,
        Rc::new(move || s.tabs.with(UserTabsStore::to_saved)),
        Some(Rc::new(move |ok| {
            if s.tabs.with_untracked(|t| t.persist_error.is_some() == ok).unwrap_or(false) {
                s.tabs.update(|t| t.persisted(ok));
            }
        })),
    );
}

/// Playback follows the A4 of Profile; the language follows the store.
fn follow_settings(cx: &Cx) {
    let root = cx.ui.root();
    let (s, audio) = (cx.s, cx.audio.clone());
    let _ = root.clone().bind(move || audio.set_a4(s.app.with(|a| a.a4)));
    let (tr, app) = (cx.tr, cx.app.clone());
    let _ = root.bind(move || {
        let i = s.app.with(|a| i18n::index_of(&a.locale).unwrap_or(0));
        untrack(|| {
            if tr.0.get_untracked().ok() != Some(i) {
                tr.0.set(i);
            }
        });
        app.set_locale(Some(LOCALES[i].2.to_owned()));
    });
}

#[cfg(target_os = "android")]
fn android_start() {
    if let Err(e) = remedy_ui::run(config(), app) {
        remedy_ui::android::log(&format!("GuitarRemedy: {e}"));
    }
}

#[cfg(target_os = "android")]
remedy_ui::android::main!(android_start);
