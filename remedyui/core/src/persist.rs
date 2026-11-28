//! The stores' saved form, `{"state": {…}, "version": 0}` (what the shipped app wrote), so
//! earlier saves keep loading.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

pub(crate) fn save(state: &impl Serialize) -> String {
    json!({ "state": state, "version": 0 }).to_string()
}

/// The saved fields; empty when the text is unreadable.
pub(crate) fn load(text: &str) -> Map<String, Value> {
    match serde_json::from_str::<Value>(text).ok().and_then(|mut v| v.get_mut("state").map(Value::take)) {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// Overwrites `slot` when the saved field exists and has the right type.
pub(crate) fn take<T: DeserializeOwned>(map: &Map<String, Value>, key: &str, slot: &mut T) {
    if let Some(value) = map.get(key).and_then(|v| T::deserialize(v).ok()) {
        *slot = value;
    }
}
