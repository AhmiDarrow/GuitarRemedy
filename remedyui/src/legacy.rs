//! Carries over what GuitarRemedy 0.3.x (Tauri on Windows, Capacitor on Android) kept in its
//! WebView's `localStorage`, a Chromium LevelDB: the profile and progress, lesson notes,
//! the practice goal and journal, Your tabs and the tuner's settings. The old files are only
//! read: the reader loads each into memory, takes no lock and writes nothing there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use guitar_core::app_store::AppState;
use guitar_core::lesson_store::LessonState;
use guitar_core::practice_store::PracticeState;
use guitar_core::theory::TUNINGS;
use guitar_core::user_tabs_store::UserTabsStore;
use serde_json::{Map, Value, json};

use crate::store::{APP, Files, LESSONS, PRACTICE, USER_TABS};

/// The tuner's own settings (`tunerStore.ts`), kept under the key 0.3.x used.
pub const TUNER: &str = "guitar-remedy-tuner-v1";

/// Every `localStorage` key 0.3.x wrote; each becomes the file of the same name.
pub const KEYS: [&str; 5] = [APP, LESSONS, PRACTICE, USER_TABS, TUNER];

/// The origins the shipped builds served their page from: Tauri 2 on Windows (either
/// `useHttpsScheme` setting), Tauri elsewhere, and Capacitor's `androidScheme: 'https'`. Any
/// other origin in the profile is used only for a key none of these hold.
const ORIGINS: [&str; 4] =
    ["http://tauri.localhost", "https://tauri.localhost", "tauri://localhost", "https://localhost"];

/// Where 0.3.x's `localStorage` can be, for an app whose data folder is `data`.
pub fn profiles(data: &Path) -> Vec<PathBuf> {
    let leveldb = |base: PathBuf| base.join("Local Storage").join("leveldb");
    if cfg!(target_os = "android") {
        // `data` is the package's `files` folder; the WebView's profile is beside it.
        let Some(webview) = data.parent().map(|p| p.join("app_webview")) else { return Vec::new() };
        vec![leveldb(webview.join("Default")), leveldb(webview)]
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| leveldb(PathBuf::from(d).join("com.ahmidarrow.guitarremedy/EBWebView/Default")))
            .into_iter()
            .collect()
    } else {
        Vec::new()
    }
}

/// Chromium's string encoding: a format byte, then UTF-16LE (0) or Latin-1 (1).
fn text(bytes: &[u8]) -> Option<String> {
    match bytes.split_first()? {
        (0, rest) if rest.len() % 2 == 0 => String::from_utf16(
            &rest.as_chunks().0.iter().map(|&c| u16::from_le_bytes(c)).collect::<Vec<_>>(),
        )
        .ok(),
        (1, rest) => Some(rest.iter().map(|&b| char::from(b)).collect()),
        _ => None,
    }
}

/// The newest value of each of our keys.
fn read(profile: &Path) -> HashMap<&'static str, String> {
    let mut records = leveldb_core::read_dir(profile).unwrap_or_default();
    records.sort_by_key(|r| r.seq);
    // A later write or deletion replaces an earlier one under the same key.
    let latest: HashMap<_, _> =
        records.into_iter().map(|r| (r.key, (!r.deleted).then_some((r.seq, r.value)))).collect();
    let mut best = HashMap::new();
    for (key, value) in latest {
        // `_<origin>\0<encoded name>`
        let Some((seq, value)) = value else { continue };
        let Some(rest) = key.strip_prefix(b"_") else { continue };
        let Some(zero) = rest.iter().position(|&b| b == 0) else { continue };
        let Some(name) = text(&rest[zero + 1..]) else { continue };
        let Some(&file) = KEYS.iter().find(|k| **k == name) else { continue };
        let Some(value) = text(&value) else { continue };
        let known = ORIGINS.iter().any(|o| o.as_bytes() == &rest[..zero]);
        let rank = (known, seq);
        if best.get(file).is_none_or(|(r, _)| *r < rank) {
            best.insert(file, (rank, value));
        }
    }
    best.into_iter().map(|(file, (_, value))| (file, value)).collect()
}

/// The tuner's settings with only the fields its setters would have taken: A4 400–480 Hz,
/// a known tuning, six open strings, the steel-string bias, a noise gate 0.0005–0.05.
fn tuner(fields: &Map<String, Value>, version: u64) -> String {
    let mut out = Map::new();
    if let Some(a4) = fields.get("a4").and_then(Value::as_f64).filter(|a| (400.0..=480.0).contains(a)) {
        out.insert("a4".into(), json!(a4.round()));
    }
    if let Some(name) = fields.get("tuningName").and_then(Value::as_str).filter(|n| TUNINGS.iter().any(|t| t.id == *n)) {
        out.insert("tuningName".into(), json!(name));
    }
    if let Some(list) = fields.get("customTuning").and_then(Value::as_array).filter(|l| l.len() == 6) {
        let midi: Option<Vec<i64>> =
            list.iter().map(|v| v.as_f64().filter(|f| f.is_finite()).map(|f| f.round().clamp(0.0, 127.0) as i64)).collect();
        if let Some(midi) = midi {
            out.insert("customTuning".into(), json!(midi));
        }
    }
    if let Some(steel) = fields.get("steelStrings").and_then(Value::as_bool) {
        out.insert("steelStrings".into(), json!(steel));
    }
    if let Some(gate) = fields.get("rmsGate").and_then(Value::as_f64).filter(|g| g.is_finite()) {
        out.insert("rmsGate".into(), json!(gate.clamp(0.0005, 0.05)));
    }
    json!({ "state": out, "version": version }).to_string()
}

/// A store's text after the checks the app runs on its own files, or `None` when it is not
/// JSON at all.
fn checked(key: &str, value: &str, now: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(value).ok()?;
    Some(match key {
        APP => AppState::from_saved(value).to_saved(),
        LESSONS => LessonState::from_saved(value).to_saved(),
        PRACTICE => PracticeState::from_saved(value).to_saved(),
        USER_TABS => UserTabsStore::from_saved(value, now).to_saved(),
        _ => {
            let fields = parsed.get("state").and_then(Value::as_object).cloned().unwrap_or_default();
            tuner(&fields, parsed.get("version").and_then(Value::as_u64).unwrap_or(0))
        }
    })
}

/// Brings over 0.3.x data on a first launch and resumes any interrupted import.
pub fn import(files: &Files, profiles: &[PathBuf], now: &str) {
    use crate::store::LEGACY_IMPORT;

    let pending = match files.pending_legacy() {
        Some(pending) => pending,
        None => {
            if KEYS.iter().any(|k| files.path(k).is_some_and(|p| p.is_file())) {
                return;
            }
            let Some(found) = profiles.iter().map(|p| read(p)).find(|f| !f.is_empty()) else { return };
            let pending: HashMap<_, _> = found
                .into_iter()
                .filter_map(|(key, value)| Some((key.to_owned(), checked(key, &value, now)?)))
                .collect();
            // Keep a checked copy until every store has reached its own file. The stores can
            // read this copy if startup runs before a failed write can be retried.
            let Ok(journal) = serde_json::to_string(&pending) else { return };
            if files.write(LEGACY_IMPORT, &journal).is_err() {
                return;
            }
            pending
        }
    };
    if pending.is_empty() {
        return;
    }

    let mut complete = true;
    for key in KEYS {
        let Some(text) = pending.get(key) else { continue };
        if files.path(key).is_some_and(|p| p.is_file()) {
            continue;
        }
        complete &= files.write(key, text).is_ok();
    }
    if complete {
        let _ = files.write(LEGACY_IMPORT, "{}");
    }
}
