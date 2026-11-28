//! Shared by the parity tests; `audio` holds the audio-specific helpers.

#![allow(dead_code)]

use serde::Serialize;
use serde_json::Value;

pub fn json(v: &impl Serialize) -> Value {
    serde_json::to_value(v).unwrap()
}

/// The first difference between what the shipped code returned and what we did. Numbers
/// compare by value, and a missing field equals `null`.
fn difference(want: &Value, got: &Value, path: &str) -> Option<String> {
    match (want, got) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            ((a - b).abs() > 1e-9 * a.abs().max(1.0)).then(|| format!("{path}: {a} != {b}"))
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{path}: {} items != {} items\n{want}\n{got}", a.len(), b.len()));
            }
            a.iter().zip(b).enumerate().find_map(|(i, (a, b))| difference(a, b, &format!("{path}[{i}]")))
        }
        (Value::Object(a), Value::Object(b)) => a.keys().chain(b.keys()).find_map(|k| {
            let at = |m: &serde_json::Map<String, Value>| m.get(k).cloned().unwrap_or(Value::Null);
            difference(&at(a), &at(b), &format!("{path}.{k}"))
        }),
        _ => (want != got).then(|| format!("{path}: {want} != {got}")),
    }
}

#[track_caller]
pub fn same(want: &Value, got: impl Serialize, what: &str) {
    if let Some(d) = difference(want, &json(&got), what) {
        panic!("shipped != ported at {d}");
    }
}

pub fn list(v: &Value) -> &[Value] {
    v.as_array().expect("a list in the fixture")
}

pub fn from<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("bad fixture value {v}: {e}"))
}

pub fn int(v: &Value) -> i32 {
    v.as_f64().expect("a number") as i32
}

pub fn num(v: &Value) -> f64 {
    v.as_f64().expect("a number")
}

pub fn text(v: &Value) -> &str {
    v.as_str().expect("a string")
}

pub mod audio;
