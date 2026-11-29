//! What every page is handed: the window, navigation, language, the stores and the audio
//! service.

use std::hash::{BuildHasher, Hasher};
use std::rc::Rc;

use guitar_core::app_store::AppState;
use guitar_core::lesson_store::{LessonState, format_date};
use guitar_core::practice_store::PracticeState;
use guitar_core::user_tabs_store::UserTabsStore;
use remedy_ui::reactive::Signal;
use remedy_ui::router::Router;
use remedy_ui::{App, Ui};

use crate::audio::Audio;
use crate::i18n::Tr;
use crate::store::Files;

/// Milliseconds since 1970 (`Date.now()`); tests give their own.
pub type Clock = Rc<dyn Fn() -> f64>;

/// The wall clock.
pub fn system_clock() -> Clock {
    Rc::new(|| {
        remedy_ui::core::time::SystemTime::now()
            .duration_since(remedy_ui::core::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
    })
}

/// The core stores, as signals: read them in a closure to follow them, change them with
/// `update`. Every change is saved to the data folder.
#[derive(Clone, Copy)]
pub struct Stores {
    /// Profile and preferences (`appStore`).
    pub app: Signal<AppState>,
    /// Lesson drafts, self-checks and reviews (`lessonStore`).
    pub lessons: Signal<LessonState>,
    /// The practice goal, timer and journal (`practiceStore`).
    pub practice: Signal<PracticeState>,
    /// Your tabs (`userTabsStore`).
    pub tabs: Signal<UserTabsStore>,
}

/// The shared context. Cheap to clone.
#[derive(Clone)]
pub struct Cx {
    pub ui: Ui,
    pub app: App,
    pub router: Router,
    pub tr: Tr,
    pub s: Stores,
    pub audio: Audio,
    pub files: Rc<Files>,
    /// Counts the times the app was put away (hidden, suspended, closing): bind to it to
    /// stop a microphone or playback, as the web app did on `visibilitychange`.
    pub left: Signal<u64>,
    /// The updater (`crate::update`).
    pub update: crate::update::Updater,
    /// Work in progress pages declared with [`Cx::hold`].
    holds: Signal<Vec<&'static str>>,
    clock: Clock,
}

impl Cx {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ui: Ui,
        app: App,
        router: Router,
        tr: Tr,
        s: Stores,
        audio: Audio,
        files: Files,
        clock: Clock,
        update: crate::update::Updater,
    ) -> Cx {
        Cx {
            ui,
            app,
            router,
            tr,
            s,
            audio,
            files: Rc::new(files),
            left: Signal::new(0),
            update,
            holds: Signal::new(Vec::new()),
            clock,
        }
    }

    // ---- work in progress ----------------------------------------------------------------

    /// Says that `reason` is under way (`true`) or over (`false`): a microphone listening, a
    /// song conversion, an unsaved tab edit. While anything is held the app does not install
    /// an update (it would restart). Release what you hold when the work ends and when your
    /// page goes (`El::on_removed`). The practice timer and the audio session count already.
    pub fn hold(&self, reason: &'static str, on: bool) {
        let has = self.holds.with_untracked(|h| h.contains(&reason)).unwrap_or(false);
        if on && !has {
            self.holds.update(|h| h.push(reason));
        } else if !on && has {
            self.holds.update(|h| h.retain(|r| *r != reason));
        }
    }

    /// Whether any work is in progress (tracked): what [`Cx::hold`] holds, a running
    /// practice timer, sound playing.
    pub fn in_progress(&self) -> bool {
        !self.holds.with(Vec::is_empty) || crate::update::own_work(self)
    }

    pub fn in_progress_untracked(&self) -> bool {
        remedy_ui::reactive::untrack(|| self.in_progress())
    }

    /// Milliseconds since 1970.
    pub fn now_ms(&self) -> f64 {
        (self.clock)()
    }

    /// Today on the local calendar, `YYYY-MM-DD` (`localDate()`).
    pub fn today(&self) -> String {
        let offset = self.ui.local_time().utc_offset;
        local_date(self.now_ms(), offset)
    }

    /// Now as `toISOString()` writes it (UTC, milliseconds, `Z`).
    pub fn iso_now(&self) -> String {
        iso_time(self.now_ms())
    }

    /// A fresh random id (`crypto.randomUUID()` form).
    pub fn new_id(&self) -> String {
        random_uuid(self.now_ms())
    }

    // ---- navigation --------------------------------------------------------------------

    /// Opens a route (`navigate(to)`): `/learn/3`, `/library?item=…`, `/wiki/<slug>`.
    pub fn go(&self, path: &str) {
        self.router.push(path);
    }

    /// Opens a route with the web app's `location.state`, written `key=value&key=value`
    /// (`{ tool: 'tuner' }` is `tool=tuner`).
    pub fn go_with(&self, path: &str, state: &str) {
        if state.is_empty() { self.router.push(path) } else { self.router.push_with(path, state) }
    }

    /// Opens Practice on one of its tools (`fretboard`, `metronome`, `tuner`).
    pub fn go_tool(&self, tool: &str) {
        self.go_with("/practice", &format!("tool={tool}"));
    }

    /// A value of the shown route's state ([`Cx::go_with`]).
    pub fn route_state(&self, key: &str) -> Option<String> {
        self.router.state().split('&').find_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (k == key).then(|| v.to_owned())
        })
    }

    /// The Practice tool the route asks for.
    pub fn route_tool(&self) -> Option<String> {
        self.route_state("tool")
    }

    // ---- practice ----------------------------------------------------------------------

    /// Starts the practice timer for `title` (`start`), unless one is open.
    pub fn start_practice(&self, title: &str, minutes: f64) {
        let now = self.now_ms();
        self.s.practice.update(|p| p.start(title, minutes, now));
    }

    /// Counts today towards the streak (`recordPractice`).
    pub fn record_practice(&self) {
        let today = self.today();
        self.s.app.update(|a| a.record_practice(&today));
    }
}

/// `YYYY-MM-DD` of `ms` at `utc_offset` seconds east of UTC.
pub fn local_date(ms: f64, utc_offset: i32) -> String {
    let days = ((ms / 1000.0).floor() as i64 + i64::from(utc_offset)).div_euclid(86_400);
    let (y, m, d) = civil(days);
    format_date(y, m, d)
}

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

pub fn iso_time(ms: f64) -> String {
    let ms = ms.max(0.0) as i64;
    let (secs, milli) = (ms.div_euclid(1000), ms.rem_euclid(1000));
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{milli:03}Z", s / 3600, s / 60 % 60, s % 60)
}

fn random_uuid(seed: f64) -> String {
    let word = |salt: u64| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(seed.to_bits() ^ salt);
        h.finish()
    };
    let (a, b) = (word(0x9e37_79b9), word(0x7f4a_7c15));
    let b = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0x0fff,
        b >> 48,
        b & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_ids() {
        assert_eq!(local_date(0.0, 0), "1970-01-01");
        assert_eq!(local_date(1_764_288_000_000.0, 3600), "2025-11-28");
        assert_eq!(local_date(1_764_288_000_000.0, -3600), "2025-11-27");
        assert_eq!(iso_time(1_764_288_000_123.0), "2025-11-28T00:00:00.123Z");
        let (a, b) = (random_uuid(1.0), random_uuid(1.0));
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
    }
}
