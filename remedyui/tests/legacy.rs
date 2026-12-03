//! Carrying over GuitarRemedy 0.3.x's data, from a `localStorage` database that headless
//! Edge wrote (`fixtures/legacy/make-fixture.js`, invented data).

use std::path::{Path, PathBuf};

use guitar_core::app_store::{AppState, NoteSpelling};
use guitar_core::lesson_store::{Confidence, LessonState};
use guitar_core::practice_store::{PracticeFocus, PracticeState};
use guitar_core::user_tabs_store::UserTabsStore;
use guitar_remedy::legacy::{KEYS, TUNER, import};
use guitar_remedy::store::{self, Files};

const NOW: &str = "2026-11-28T09:00:00.000Z";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/legacy/leveldb")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("guitarremedy-legacy-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| (p.clone(), std::fs::read(p).unwrap()))
        .collect();
    all.sort();
    all
}

#[test]
fn a_first_launch_brings_over_checked_data_and_leaves_the_old_alone() {
    let before = files(&fixture());
    let data = scratch("import");
    let f = Files(Some(data.clone()));
    import(&f, &[data.join("no-such-profile"), fixture()], NOW);
    for key in KEYS {
        assert!(f.read(key).is_some(), "{key} carried over");
    }

    // The second browser run's profile, not the first's; read the way the app reads it.
    let app = AppState::from_saved(&f.read(store::APP).unwrap());
    assert_eq!(app.display_name, "Test User");
    assert!(app.onboarded && app.lefty);
    assert_eq!((app.tuning_name.as_str(), app.a4, app.bpm), ("drop_d", 442.0, 96.0));
    assert_eq!((app.streak, app.current_day, app.completed_lessons.clone()), (4, 3, vec![1, 2]));
    assert_eq!(app.last_practice_date.as_deref(), Some("2026-01-02"));
    assert_eq!(app.favorites, ["a-minor-pentatonic"]);
    assert_eq!((app.locale.as_str(), app.note_spelling), ("de", NoteSpelling::German));
    assert!(!app.show_degrees);

    // Stored as Latin-1, with bytes above ASCII.
    let lessons = LessonState::from_saved(&f.read(store::LESSONS).unwrap());
    let day3 = &lessons.sessions[&3];
    assert_eq!((day3.segment, day3.note.as_str(), day3.confidence), (2, "Müde Finger", Some(Confidence::Steady)));
    assert_eq!(day3.review_due.as_deref(), Some("2026-01-05"));
    let practice = PracticeState::from_saved(&f.read(store::PRACTICE).unwrap());
    assert_eq!((practice.minutes, practice.days, practice.focus), (30, 5, PracticeFocus::Lead));
    assert_eq!(practice.entries.len(), 1);
    assert_eq!((practice.entries[0].title.as_str(), practice.entries[0].note.as_str()), ("Café warm-up", "Ünïcode note"));

    // Stored as UTF-16; the entry that is not a tab is left out.
    let tabs = UserTabsStore::from_saved(&f.read(store::USER_TABS).unwrap(), NOW);
    assert_eq!(tabs.tabs.len(), 1);
    assert_eq!(tabs.tabs[0].title, "Test riff ひばり 🎸");
    assert_eq!(tabs.tabs[0].score.notes.len(), 4);
    assert!(!f.read(store::USER_TABS).unwrap().contains("broken"));

    // The tuner's out-of-range A4 and unreadable gate are dropped; the rest is kept.
    let tuner: serde_json::Value = serde_json::from_str(&f.read(TUNER).unwrap()).unwrap();
    assert_eq!(
        tuner,
        serde_json::json!({ "state": {
            "tuningName": "drop_d", "customTuning": [40, 45, 50, 55, 59, 64], "steelStrings": false,
        }, "version": 0 })
    );

    assert_eq!(files(&fixture()), before, "the old profile is untouched");
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn it_runs_only_before_the_app_has_files_of_its_own() {
    let data = scratch("once");
    let f = Files(Some(data.clone()));
    f.write(store::PRACTICE, "{\"state\":{\"minutes\":10},\"version\":0}").unwrap();
    import(&f, &[fixture()], NOW);
    for key in KEYS.iter().filter(|k| **k != store::PRACTICE) {
        assert!(f.read(key).is_none(), "{key}: nothing brought over");
    }
    assert_eq!(PracticeState::from_saved(&f.read(store::PRACTICE).unwrap()).minutes, 10);
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn an_interrupted_import_retries_missing_stores_and_keeps_new_changes() {
    let data = scratch("resume");
    let f = Files(Some(data.clone()));
    let blocked = data.join(format!("{}.json.tmp", store::USER_TABS));
    std::fs::create_dir_all(&blocked).unwrap();

    import(&f, &[fixture()], NOW);
    assert!(!f.path(store::USER_TABS).unwrap().exists());
    let pending = f.read(store::USER_TABS).expect("tabs are available from the import journal");
    f.write(store::PRACTICE, "changed after the first attempt").unwrap();
    std::fs::remove_dir(&blocked).unwrap();

    import(&f, &[], NOW);
    assert_eq!(std::fs::read_to_string(f.path(store::USER_TABS).unwrap()).unwrap(), pending);
    assert_eq!(f.read(store::PRACTICE).as_deref(), Some("changed after the first attempt"));

    std::fs::remove_file(f.path(store::USER_TABS).unwrap()).unwrap();
    import(&f, &[fixture()], NOW);
    assert!(f.read(store::USER_TABS).is_none(), "a completed migration stays complete");
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn a_damaged_database_never_fails_the_start() {
    let (old, data) = (scratch("damaged"), scratch("damaged-data"));
    let log = std::fs::read(fixture().join("000003.log")).unwrap();
    for length in (0..log.len()).step_by(97) {
        std::fs::write(old.join("000003.log"), &log[..length]).unwrap();
        import(&Files(Some(data.clone())), std::slice::from_ref(&old), NOW);
        // Whatever came through reads as a store.
        if let Some(text) = Files(Some(data.clone())).read(store::APP) {
            let _ = AppState::from_saved(&text);
        }
        let _ = std::fs::remove_dir_all(&data);
    }
    std::fs::write(old.join("000003.log"), vec![0xff; 70_000]).unwrap();
    std::fs::write(old.join("000005.ldb"), vec![0xff; 4_000]).unwrap();
    import(&Files(Some(data.clone())), std::slice::from_ref(&old), NOW);
    assert!(!data.join(format!("{}.json", store::APP)).exists());
    import(&Files(None), &[fixture()], NOW);
    std::fs::remove_dir_all(old).unwrap();
}

/// After the carry-over the app opens on the old profile: no onboarding, the old name.
#[test]
fn the_app_opens_on_the_carried_over_data() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let data = scratch("app");
    import(&Files(Some(data.clone())), &[fixture()], NOW);
    let slot: Rc<RefCell<Option<guitar_remedy::cx::Cx>>> = Rc::default();
    let given = slot.clone();
    let mut test = remedy_ui::testing::TestApp::new(guitar_remedy::config().data_dir(&data), move |app| {
        let options = guitar_remedy::Options {
            host: None,
            clock: Rc::new(|| 1_795_856_400_000.0),
            update: guitar_remedy::update::UpdateOptions { automatic: false, ..Default::default() },
        };
        guitar_remedy::open(app, options, move |cx| *given.borrow_mut() = Some(cx.clone()));
    });
    test.frames(3);
    let cx = slot.borrow().clone().unwrap();
    let names: Vec<String> = test.reader_view().into_iter().filter_map(|n| n.name).collect();
    assert!(!names.iter().any(|n| n == "Get started" || n == "Los geht's"), "{names:?}");
    assert_eq!(cx.tr.id(), "de");
    assert!(names.iter().any(|n| n.contains("Test User")), "{names:?}");
    assert_eq!(cx.s.tabs.with_untracked(|t| t.tabs.len()).unwrap(), 1);
    drop(test);
    std::fs::remove_dir_all(data).unwrap();
}
