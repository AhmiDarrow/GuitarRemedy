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
    /// Bumped when the local date changes while the app is open ([`Cx::watch_day`]).
    day: Signal<u64>,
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
            day: Signal::new(0),
            clock,
        }
    }

    /// Keeps [`Cx::today`] current: what reads it (the streak, the week in the journal,
    /// reviews due) follows midnight while the app stays open. Call once.
    pub fn watch_day(&self) {
        fn next(cx: Cx, last: String) {
            let ui = cx.ui.clone();
            ui.after(std::time::Duration::from_secs(30), move || {
                let today = local_date(cx.now_ms(), cx.ui.local_time().utc_offset);
                if today != last {
                    let _ = cx.day.try_update(|n| *n += 1);
                }
                next(cx, today);
            });
        }
        next(self.clone(), local_date(self.now_ms(), self.ui.local_time().utc_offset));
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

    /// Today on the local calendar, `YYYY-MM-DD` (`localDate()`). Tracked: read in a
    /// closure, it runs again when the date changes.
    pub fn today(&self) -> String {
        let _ = self.day.get();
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

/// Milliseconds since 1970 of an ISO time (`2026-12-08T16:53:03.123Z`, or with `+hh:mm`).
/// `None` when it is not one, or names no zone (then it is already a local time).
pub fn iso_ms(iso: &str) -> Option<f64> {
    let iso = iso.trim();
    let num = |a: usize, b: usize| iso.get(a..b).filter(|t| t.bytes().all(|c| c.is_ascii_digit()))?.parse::<i64>().ok();
    if iso.len() < 16 || iso.as_bytes()[4] != b'-' || iso.as_bytes()[7] != b'-' || iso.as_bytes()[13] != b':' {
        return None;
    }
    if !matches!(iso.as_bytes()[10], b'T' | b't' | b' ') {
        return None;
    }
    let (y, mo, d, h, mi) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 {
        return None;
    }
    let mut rest = &iso[16..];
    let mut secs = 0.0;
    if let Some(r) = rest.strip_prefix(':') {
        let end = r.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(r.len());
        secs = r[..end].parse::<f64>().ok().filter(|s| (0.0..61.0).contains(s))?;
        rest = &r[end..];
    }
    let offset_min = match rest {
        "Z" | "z" => 0,
        _ if rest.len() == 6 && matches!(rest.as_bytes()[0], b'+' | b'-') && rest.as_bytes()[3] == b':' => {
            let (oh, om) = (rest.get(1..3)?.parse::<i64>().ok()?, rest.get(4..6)?.parse::<i64>().ok()?);
            let m = oh * 60 + om;
            if rest.starts_with('-') { -m } else { m }
        }
        _ => return None,
    };
    let days = days_from_civil(y, mo, d);
    let minutes = days * 1440 + h * 60 + mi - offset_min;
    Some(minutes as f64 * 60_000.0 + secs * 1000.0)
}

/// `YYYY-MM-DD` and `HH:MM` of an ISO time on the local clock (`utc_offset` seconds east
/// of UTC). A time with no zone is shown as written.
pub fn local_stamp(iso: &str, utc_offset: i32) -> Option<(String, String)> {
    let local = |ms: f64| {
        let secs = (ms / 1000.0).floor() as i64 + i64::from(utc_offset);
        let (y, m, d) = civil(secs.div_euclid(86_400));
        let s = secs.rem_euclid(86_400);
        (format_date(y, m, d), format!("{:02}:{:02}", s / 3600, s / 60 % 60))
    };
    if let Some(ms) = iso_ms(iso) {
        return Some(local(ms));
    }
    let iso = iso.trim();
    Some((iso.get(..10)?.to_owned(), iso.get(11..16)?.to_owned()))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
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

    #[test]
    fn iso_times_read_back_and_show_on_the_local_clock() {
        for ms in [0.0, 1_764_288_000_123.0, 1_765_212_783_000.0, 951_782_400_000.0] {
            assert_eq!(iso_ms(&iso_time(ms)), Some(ms), "{}", iso_time(ms));
        }
        assert_eq!(iso_ms("2025-11-28T01:00:00+01:00"), Some(1_764_288_000_000.0));
        assert_eq!(iso_ms("2025-11-28T00:00Z"), Some(1_764_288_000_000.0));
        assert_eq!(iso_ms("2025-11-28T00:00:00"), None);
        assert_eq!(iso_ms("not a time at all"), None);
        // Saved at 02:30 UTC on the 9th: the evening before in Chicago (UTC-6).
        let at = "2026-12-09T02:30:00.000Z";
        assert_eq!(local_stamp(at, -6 * 3600), Some(("2026-12-08".into(), "20:30".into())));
        assert_eq!(local_stamp(at, 0), Some(("2026-12-09".into(), "02:30".into())));
        assert_eq!(local_stamp(at, 9 * 3600), Some(("2026-12-09".into(), "11:30".into())));
        // No zone: as written.
        assert_eq!(local_stamp("2026-12-09T02:30:00", -6 * 3600), Some(("2026-12-09".into(), "02:30".into())));
        assert_eq!(local_stamp("2026-12", 0), None);
    }
}
