//! Updates: a check 20 s after start and every 4 h (sooner again after failures, backing
//! off). A newer release is only offered: nothing is downloaded or installed until the
//! player presses Install. That one press downloads, verifies, installs silently and the app
//! reopens. Pressed over work in progress (a running practice timer, sound playing, or
//! anything a page holds with [`Cx::hold`]: a microphone, a song conversion, an unsaved tab),
//! it says so and installs as soon as the work ends; Cancel drops it.
//!
//! What is trusted: a download signed with the update key GuitarRemedy 0.3.x (Tauri) already
//! checks, so one `latest.json` serves both apps. Nothing else is run.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use remedy_ui::El;
use remedy_ui::layout::Align;
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::update::{self as up, BannerText, Feed, Release, UpdateConfig, UpdateState};
use remedy_ui::widgets as w;

use crate::audio::Owner;
use crate::cx::Cx;
use crate::view::small;

/// The public half of the update key, as `src-tauri/tauri.conf.json` has it (the base64 line
/// of its minisign `.pub`). Releases are signed with the private half.
pub const PUBLIC_KEY: &str = "RWRA/eisHF3VpWoHmYIZ4e7po+iBrFRIgozZeE6wd0IUKM3SkYPMm1xP";
/// The newest release's list of downloads; GuitarRemedy 0.3.x reads this file too.
pub const FEED: &str = "https://github.com/AhmiDarrow/GuitarRemedy/releases/latest/download/latest.json";
pub const RELEASES: &str = "https://github.com/AhmiDarrow/GuitarRemedy/releases";
pub const FIRST_CHECK: Duration = Duration::from_secs(20);
pub const EVERY: Duration = Duration::from_secs(4 * 3600);
/// Setup runs with no window, closes the app if it is still open, and reopens it.
#[cfg(windows)]
const INSTALLER_ARGS: [&str; 6] = [
    "/VERYSILENT",
    "/SUPPRESSMSGBOXES",
    "/NORESTART",
    "/CLOSEAPPLICATIONS",
    "/FORCECLOSEAPPLICATIONS",
    "/CURRENTUSER",
];

/// Where the feed is: `GUITARREMEDY_UPDATE_FEED` (https, or http on this machine) for the
/// release tests, else [`FEED`]. A download from there must still be signed with the key.
pub fn feed_url() -> String {
    #[cfg(target_os = "android")]
    let asked = remedy_ui::android::launch_extra("GUITARREMEDY_UPDATE_FEED");
    #[cfg(not(target_os = "android"))]
    let asked = std::env::var("GUITARREMEDY_UPDATE_FEED").ok();
    asked.filter(|f| !f.trim().is_empty()).unwrap_or_else(|| FEED.into())
}

/// `GUITARREMEDY_NO_UPDATE=1` turns the automatic checks off.
fn checks_off() -> bool {
    std::env::var("GUITARREMEDY_NO_UPDATE")
        .is_ok_and(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

/// The wait before the next automatic check after `failures` failed ones in a row.
pub fn next_check(failures: u32) -> Duration {
    if failures == 0 {
        return EVERY;
    }
    Duration::from_secs(15 * 60).saturating_mul(1u32 << (failures - 1).min(16)).min(EVERY)
}

/// Runs a verified download; the default runs Setup (Windows) or swaps the program, then
/// quits. Tests give their own.
pub type Installer = Rc<dyn Fn(&Path, &Release) -> Result<(), String>>;

/// How the updater is set up (tests change it).
#[derive(Clone)]
pub struct UpdateOptions {
    /// Check by itself (20 s after start, then every 4 h).
    pub automatic: bool,
    pub feed: String,
    pub public_key: String,
    pub version: String,
    /// Where downloads go.
    pub folder: Option<PathBuf>,
    pub installer: Option<Installer>,
}

impl Default for UpdateOptions {
    fn default() -> Self {
        UpdateOptions {
            automatic: !checks_off(),
            feed: feed_url(),
            public_key: PUBLIC_KEY.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            folder: download_folder(),
            installer: None,
        }
    }
}

struct Inner {
    options: UpdateOptions,
    state: Signal<UpdateState>,
    release: RefCell<Option<Release>>,
    downloaded: RefCell<Option<PathBuf>>,
    failures: Cell<u32>,
    /// `--install-update`: press Install once the check finds the release.
    asked: Cell<bool>,
    /// The failure shown is a check that could not reach the feed, not an install.
    check_failed: Cell<bool>,
}

/// The updater. Cheap to clone.
#[derive(Clone)]
pub struct Updater(Rc<Inner>);

impl Updater {
    /// An older build's saved "Install updates automatically" choice
    /// (`guitarremedy.update.v1`) is no longer read: there is no such setting now.
    pub fn new(options: UpdateOptions) -> Updater {
        Updater(Rc::new(Inner {
            options,
            state: Signal::new(UpdateState::Idle),
            release: RefCell::default(),
            downloaded: RefCell::default(),
            failures: Cell::new(0),
            asked: Cell::new(false),
            check_failed: Cell::new(false),
        }))
    }

    pub fn config(&self) -> UpdateConfig {
        let o = &self.0.options;
        UpdateConfig::new(o.version.clone(), Feed::Json(o.feed.clone()), o.public_key.clone())
    }

    /// What the updater is doing (tracked).
    pub fn state(&self) -> Signal<UpdateState> {
        self.0.state
    }

    fn busy(&self) -> bool {
        matches!(
            self.0.state.get_untracked(),
            Ok(UpdateState::Checking | UpdateState::Downloading(_) | UpdateState::Ready)
        )
    }
}

/// Starts the automatic checks, and installs an update the player asked for as soon as
/// nothing is in progress. Call once, after the window is built.
pub fn start(cx: &Cx) {
    let u = cx.update.clone();
    let c = cx.clone();
    let _ = cx.ui.root().bind(move || {
        // Work finishing lets an update the player pressed Install for go ahead.
        if !c.in_progress() {
            let c = c.clone();
            untrack(move || install_when_safe(&c));
        }
    });
    // `--install-update` (the release tests) checks at once and presses Install itself.
    if u.0.options.automatic && std::env::args().any(|a| a == "--install-update") {
        u.0.asked.set(true);
        check(cx, true);
    }
    if u.0.options.automatic {
        schedule(cx, FIRST_CHECK);
    }
}

fn schedule(cx: &Cx, after: Duration) {
    let c = cx.clone();
    cx.app.after(after, move || {
        if checks_off() {
            schedule(&c, EVERY);
        } else {
            check(&c, false);
        }
    });
}

/// "Check for updates": the answer is always shown.
pub fn check_now(cx: &Cx) {
    check(cx, true);
}

fn check(cx: &Cx, by_hand: bool) {
    let u = cx.update.clone();
    if u.busy() {
        if !by_hand && u.0.options.automatic {
            schedule(cx, EVERY);
        }
        return;
    }
    // An automatic check says nothing until it finds something.
    if by_hand && u.0.release.borrow().is_none() {
        u.0.state.set(UpdateState::Checking);
    }
    let config = u.config();
    let c = cx.clone();
    cx.app.background(
        move || up::check(&config),
        move |found| {
            let u = c.update.clone();
            // An install started while the check was out: its state stands.
            let installing =
                matches!(u.0.state.get_untracked(), Ok(UpdateState::Downloading(_) | UpdateState::Ready));
            // An update already offered stays offered when a later check finds nothing or fails.
            let offered = u.0.release.borrow().clone();
            let failures = match found {
                Ok(Some(release)) => {
                    *u.0.release.borrow_mut() = Some(release.clone());
                    if !installing {
                        u.0.check_failed.set(false);
                        u.0.state.set(UpdateState::Available(release));
                        if u.0.asked.replace(false) {
                            install_now(&c);
                        }
                    }
                    0
                }
                Ok(None) => {
                    if !installing && offered.is_none() {
                        u.0.check_failed.set(false);
                        u.0.state.set(if by_hand { UpdateState::UpToDate } else { UpdateState::Idle });
                    }
                    0
                }
                Err(e) => {
                    if !installing && offered.is_none() && by_hand {
                        u.0.check_failed.set(true);
                        u.0.state.set(UpdateState::Failed(e.to_string()));
                    }
                    u.0.failures.get() + 1
                }
            };
            u.0.failures.set(failures);
            if !by_hand && u.0.options.automatic {
                schedule(&c, next_check(failures));
            }
        },
    );
}

#[cfg(not(target_os = "android"))]
fn download_folder() -> Option<PathBuf> {
    Some(std::env::temp_dir().join("GuitarRemedy-update"))
}

#[cfg(target_os = "android")]
fn cache_folder() -> Option<PathBuf> {
    Some(remedy_ui::android::data_dir()?.parent()?.join("cache"))
}

#[cfg(target_os = "android")]
fn download_folder() -> Option<PathBuf> {
    Some(cache_folder()?.join("GuitarRemedy-update"))
}

/// Downloads and verifies the release found, then installs it when nothing is in progress.
fn download(cx: &Cx) {
    let u = cx.update.clone();
    let Some(release) = u.0.release.borrow().clone() else { return };
    u.0.state.set(UpdateState::Downloading(None));
    let state = u.0.state;
    let waker = remedy_ui::reactive::waker().ok();
    let Some(folder) = u.0.options.folder.clone() else {
        return fail(cx, "there is nowhere to download to");
    };
    let config = u.config();
    let c = cx.clone();
    cx.app.background(
        move || {
            up::download(&config, &release, &folder, |got, total| {
                if let (Some(waker), Some(total)) = (&waker, total.filter(|t| *t > 0)) {
                    let fraction = (got as f64 / total as f64) as f32;
                    let _ = waker.post(move || {
                        // Only while still downloading: a late report must not undo the end.
                        if matches!(state.get_untracked(), Ok(UpdateState::Downloading(_))) {
                            let _ = state.try_set(UpdateState::Downloading(Some(fraction)));
                        }
                    });
                }
            })
        },
        move |file| match file {
            Ok(file) => {
                *c.update.0.downloaded.borrow_mut() = Some(file);
                c.update.0.state.set(UpdateState::Ready);
                install_when_safe(&c);
            }
            Err(e) => fail(&c, &e.to_string()),
        },
    );
}

/// Installs a downloaded update (only ever one the player pressed Install for) unless that
/// would interrupt work in progress. Runs again by itself when the work ends.
pub fn install_when_safe(cx: &Cx) {
    let u = cx.update.clone();
    if !matches!(u.0.state.get_untracked(), Ok(UpdateState::Ready)) || cx.in_progress_untracked() {
        return;
    }
    let (Some(file), Some(release)) = (u.0.downloaded.borrow_mut().take(), u.0.release.borrow().clone())
    else {
        return;
    };
    let result = match &u.0.options.installer {
        Some(f) => f(&file, &release),
        None => install(cx, &file, &release),
    };
    if let Err(e) = result {
        fail(cx, &e);
    }
}

/// "Install" (and its retry after a failure): one press downloads, verifies and installs,
/// and the app reopens. Over work in progress it waits for the work to end.
pub fn install_now(cx: &Cx) {
    match cx.update.0.state.get_untracked() {
        Ok(UpdateState::Available(_) | UpdateState::Failed(_)) if cx.update.0.release.borrow().is_some() => {
            download(cx)
        }
        Ok(UpdateState::Ready) => install_when_safe(cx),
        _ => {}
    }
}

/// Cancel while an update waits for work to end: nothing installs, Install is offered again.
pub fn cancel(cx: &Cx) {
    let u = &cx.update.0;
    if !matches!(u.state.get_untracked(), Ok(UpdateState::Ready)) {
        return;
    }
    u.downloaded.borrow_mut().take();
    if let Some(release) = u.release.borrow().clone() {
        u.state.set(UpdateState::Available(release));
    }
}

#[cfg(not(target_os = "android"))]
fn install(cx: &Cx, file: &Path, _release: &Release) -> Result<(), String> {
    #[cfg(windows)]
    let how = up::Apply::RunInstaller(INSTALLER_ARGS.iter().map(|a| (*a).to_owned()).collect());
    // Elsewhere the new program takes this one's place and starts as this one exits.
    #[cfg(not(windows))]
    let how = up::Apply::ReplaceExecutable;
    up::apply(file, &how).map_err(|e| e.to_string())?;
    cx.app.quit();
    Ok(())
}

/// Android installs nothing without the player's yes, and ends the app once they give it.
#[cfg(target_os = "android")]
fn install(cx: &Cx, file: &Path, release: &Release) -> Result<(), String> {
    const REQUEST: &str = "1000001";
    let name = "GuitarRemedy.apk";
    let folder =
        cache_folder().ok_or("there is no cache folder")?.join("remedy-share").join(REQUEST).join("0");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    std::fs::copy(file, folder.join(name)).map_err(|e| e.to_string())?;
    match remedy_ui::android::install_apk(REQUEST, 0, "application/vnd.android.package-archive", name)? {
        remedy_ui::android::ApkInstall::Started | remedy_ui::android::ApkInstall::NeedPermission => {
            cx.update.0.state.set(UpdateState::Available(release.clone()));
            Ok(())
        }
    }
}

/// Says what went wrong, and opens the download page so the update can be done by hand.
fn fail(cx: &Cx, detail: &str) {
    cx.update.0.check_failed.set(false);
    cx.update.0.state.set(UpdateState::Failed(detail.to_owned()));
    if cx.update.0.options.installer.is_none() {
        cx.app.open_url(RELEASES, |_| {});
    }
}

/// One line for the state (About, the banner's failure text).
pub fn describe(cx: &Cx, state: &UpdateState) -> String {
    let tr = cx.tr;
    match state {
        UpdateState::Checking => tr.tx("Checking…"),
        UpdateState::UpToDate => {
            tr.fx("You're on the latest version ({version}).", &[("version", env!("CARGO_PKG_VERSION").into())])
        }
        UpdateState::Available(r) => {
            tr.fx("Update {version} is ready to install.", &[("version", r.version.trim_start_matches('v').into())])
        }
        UpdateState::Downloading(Some(f)) => {
            tr.fx("Downloading update… {pct}%", &[("pct", ((f * 100.0).round() as i64).to_string())])
        }
        UpdateState::Downloading(None) => tr.tx("Downloading update…"),
        UpdateState::Ready => tr.tx("Update downloaded. It installs when you finish what you are doing."),
        UpdateState::Failed(_) if cx.update.0.check_failed.get() => {
            tr.tx("Could not reach GitHub Releases. Check your network and try again.")
        }
        UpdateState::Failed(why) => tr.fx(
            "The update could not finish ({detail}). The download page is opening so you can install it yourself.",
            &[("detail", why.clone())],
        ),
        _ => String::new(),
    }
}

/// The strip over the page: what an update is doing, with Install when one waits.
pub fn banner(cx: &Cx) -> El {
    let c = cx.clone();
    crate::view::region(&cx.ui, move || c.tr.index(), {
        let c = cx.clone();
        move |_| {
            let mut words = BannerText::localized(c.tr.bcp47());
            // The banner fills `{version}` itself.
            words.install = c.tr.fx("Install {version} & restart", &[("version", "{version}".into())]);
            words.ready = c.tr.tx("Update downloaded. It installs when you finish what you are doing.");
            // Setup reopens the app, so the button beside "ready" (shown only while it waits
            // for work to end) cancels instead.
            words.restart = Some(c.tr.tx("Cancel"));
            let c2 = c.clone();
            let tr = c.tr;
            let c5 = c.clone();
            words.failure = Rc::new(move |why: &str| {
                if c5.update.0.check_failed.get() {
                    return tr.tx("Could not reach GitHub Releases. Check your network and try again.");
                }
                tr.fx(
                    "The update could not finish ({detail}). The download page is opening so you can install it yourself.",
                    &[("detail", why.to_owned())],
                )
            });
            let (c3, c4) = (c.clone(), c.clone());
            up::update_banner_with(&c.ui, c2.update.state(), &words, move || install_now(&c3), move || cancel(&c4))
        }
    })
}

/// The About page's update section (`AboutPage.tsx` "Updates"): the state, "Check for
/// updates", and Install when a newer version is offered (again after a failure, to retry).
pub fn section(cx: &Cx) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = cx.update.clone();
    let state = u.state();
    let c = cx.clone();
    let line = move || describe(&c, &state.get());
    let c1 = cx.clone();
    let checking = move || matches!(state.get(), UpdateState::Checking | UpdateState::Downloading(_));
    let check = w::button(
        ui,
        move || tr.tx(if checking() { "Checking…" } else { "Check for updates" }),
        move || check_now(&c1),
    )
    .disabled({
        let c = checking;
        move || c()
    });
    let c2 = cx.clone();
    let u2 = u.clone();
    let install = crate::view::visible_when(
        w::button(
            ui,
            // The release offered, also after a failure (then the press retries).
            move || match (state.get(), u2.0.release.borrow().as_ref()) {
                (UpdateState::Available(_) | UpdateState::Failed(_), Some(r)) => tr.fx(
                    "Install {version} & restart",
                    &[("version", r.version.trim_start_matches('v').into())],
                ),
                _ => tr.tx("Installing…"),
            },
            move || install_now(&c2),
        )
        .variant("primary"),
        move || {
            matches!(state.get(), UpdateState::Available(_) | UpdateState::Failed(_))
                && u.0.release.borrow().is_some()
        },
    );
    crate::view::card(ui)
        .child(crate::view::type_role(w::heading(ui, 2, tr.tx("Updates")), true, 16.0, 600.0))
        .child(small(
            ui,
            tr.tx("Signed installs from GitHub Releases. Check anytime; install restarts the app."),
        ))
        .child(
            w::wrap(ui).gap(ui.theme().spacing.unit * 2.0).align(Align::Center).child(check).child(install),
        )
        .child(crate::view::visible_when(w::text(ui, line.clone()), move || !line().is_empty()))
}

/// Whether sound or a practice timer is under way (the app's own reasons not to restart).
pub fn own_work(cx: &Cx) -> bool {
    let timer = cx.s.practice.with(|p| p.active.is_some() && p.running_since.is_some());
    timer || cx.audio.owner() != Owner::Idle || cx.audio.metronome_running()
}
