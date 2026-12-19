use crate::json::Fields;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

pub(super) fn rows<T: DeserializeOwned>(
    doc: &mut Map<String, Value>,
    key: &str,
    valid: fn(&Value) -> bool,
    dropped: &mut usize,
) -> Vec<T> {
    let list = match doc.shift_remove(key) {
        Some(Value::Array(list)) => list,
        Some(_) => {
            *dropped += 1;
            return Vec::new();
        }
        None => return Vec::new(),
    };
    let total = list.len();
    let parsed: Vec<T> = list
        .into_iter()
        .filter(valid)
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect();
    *dropped += total - parsed.len();
    parsed
}

pub(super) fn ids<T: From<String>>(doc: &mut Map<String, Value>, key: &str) -> Vec<T> {
    crate::json::strings(doc.shift_remove(key).as_ref())
        .into_iter()
        .filter(|id| crate::ids::is_own_id(id))
        .map(T::from)
        .collect()
}

pub(super) fn own_id<T: From<String>>(doc: &mut Map<String, Value>, key: &str) -> Option<T> {
    doc.shift_remove(key).and_then(|v| {
        v.as_str()
            .filter(|id| crate::ids::is_own_id(id))
            .map(|id| T::from(id.to_owned()))
    })
}

pub(super) fn object(doc: &mut Map<String, Value>, key: &str) -> Fields {
    match doc.shift_remove(key) {
        Some(Value::Object(fields)) => fields,
        _ => Fields::new(),
    }
}
