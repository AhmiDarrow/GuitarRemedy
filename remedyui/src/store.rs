//! The core stores as files in the app's data folder, under the keys the web app used for
//! its local storage. Each write goes to a temporary file first and then replaces the old
//! one, so a crash mid-write never leaves half a file. Damaged or missing files load as the
//! stores' defaults (their `from_saved` keep whatever fields still read).

use std::path::PathBuf;

use guitar_core::{app_store, lesson_store, practice_store, user_tabs_store};

#[derive(Clone, Debug)]
pub struct Files(pub Option<PathBuf>);

pub const APP: &str = app_store::STORAGE_KEY;
pub const LESSONS: &str = lesson_store::STORAGE_KEY;
pub const PRACTICE: &str = practice_store::STORAGE_KEY;
pub const USER_TABS: &str = user_tabs_store::STORAGE_KEY;
pub(crate) const LEGACY_IMPORT: &str = "guitarremedy.legacy-import.v1";

impl Files {
    pub fn path(&self, key: &str) -> Option<PathBuf> {
        Some(self.0.as_ref()?.join(format!("{key}.json")))
    }

    /// The saved text, or nothing when there is none or it cannot be read as text.
    pub fn read(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.path(key)?)
            .ok()
            .or_else(|| self.pending_legacy()?.remove(key))
    }

    pub(crate) fn pending_legacy(&self) -> Option<std::collections::HashMap<String, String>> {
        let text = std::fs::read_to_string(self.path(LEGACY_IMPORT)?).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn write(&self, key: &str, text: &str) -> std::io::Result<()> {
        let no_dir = || std::io::Error::new(std::io::ErrorKind::NotFound, "no data folder");
        let dir = self.0.as_ref().ok_or_else(no_dir)?;
        std::fs::create_dir_all(dir)?;
        let temp = dir.join(format!("{key}.json.tmp"));
        std::fs::write(&temp, text)?;
        std::fs::rename(&temp, dir.join(format!("{key}.json"))).inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
    }
}
