//! "Your tabs" as the interface holds them (`src/store/userTabsStore.ts`). After a call that
//! changes the list, write [`UserTabsStore::to_saved`] and report the outcome with
//! [`UserTabsStore::persisted`].

use crate::score::RemedyBreakdown;
use crate::user_tabs::{
    UserTab, breakdown_to_user_tab, load_user_tabs, parse_imported_tab_file, remove_user_tab, upsert_user_tab,
};

pub const STORAGE_KEY: &str = "guitarremedy.userTabs.v1";

/// A catalog key.
pub const PERSIST_ERROR: &str = "Could not save Your tabs on this device (storage full or blocked). Export a .grtab.json copy so nothing is lost, or delete old tabs and try again.";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserTabsStore {
    pub tabs: Vec<UserTab>,
    pub active_tab_id: Option<String>,
    /// Set when the last write to device storage failed.
    pub persist_error: Option<&'static str>,
}

impl UserTabsStore {
    pub fn from_saved(text: &str, now: &str) -> Self {
        UserTabsStore { tabs: load_user_tabs(text, now), ..Self::default() }
    }

    /// The stored form: a plain list of tabs.
    pub fn to_saved(&self) -> String {
        // Strings and finite numbers always serialize.
        serde_json::to_string(&self.tabs).unwrap_or_else(|_| "[]".to_owned())
    }

    pub fn persisted(&mut self, ok: bool) {
        self.persist_error = (!ok).then_some(PERSIST_ERROR);
    }

    pub fn upsert_tab(&mut self, tab: UserTab, now: &str) {
        self.active_tab_id = Some(tab.id.clone());
        upsert_user_tab(&mut self.tabs, tab, now);
    }

    /// Saves an import, over `replace_id` if given; see [`breakdown_to_user_tab`].
    pub fn save_from_breakdown(
        &mut self,
        b: &RemedyBreakdown,
        source_name: Option<&str>,
        replace_id: Option<&str>,
        random: &str,
        now: &str,
    ) -> Option<UserTab> {
        let replace_id = replace_id.filter(|id| !id.is_empty());
        let tab = breakdown_to_user_tab(b, source_name, replace_id, random, now)?;
        self.upsert_tab(tab.clone(), now);
        Some(tab)
    }

    pub fn remove_tab(&mut self, id: &str) {
        remove_user_tab(&mut self.tabs, id);
        if self.active_tab_id.as_deref() == Some(id) {
            self.active_tab_id = None;
        }
    }

    pub fn import_gr_tab_json(&mut self, text: &str, now: &str) -> Option<UserTab> {
        let tab = parse_imported_tab_file(text, now)?;
        self.upsert_tab(tab.clone(), now);
        Some(tab)
    }

    pub fn get(&self, id: &str) -> Option<&UserTab> {
        self.tabs.iter().find(|t| t.id == id)
    }
}
