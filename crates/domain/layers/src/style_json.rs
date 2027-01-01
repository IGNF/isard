//! A layer's style read from the page's object as JSON, what it refuses told by the name of the option

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// The style `json` holds (a struct whose fields have defaults: `#[serde(default)]`)
///
/// # Errors
///
/// `json` is not such an object: the error names the option refused (`opacity: invalid type: …`)
pub(crate) fn read<T: DeserializeOwned>(json: &str) -> Result<T, String> {
    serde_json::from_str(json).map_err(|error| refused_option::<T>(json).unwrap_or_else(|| error.to_string()))
}

/// The first option of `json` refused when read alone, and why: serde's own error gives a place in a JSON the page never
/// wrote
fn refused_option<T: DeserializeOwned>(json: &str) -> Option<String> {
    let Value::Object(options) = serde_json::from_str(json).ok()? else {
        return None;
    };

    options.into_iter().find_map(|(name, value)| {
        // Written again rather than read from the value: no second reader of each style in the module
        let alone = Value::Object(Map::from_iter([(name.clone(), value)])).to_string();
        let error = serde_json::from_str::<T>(&alone).err()?.to_string();
        let reason = error.split(" at line ").next().unwrap_or(&error);

        Some(format!("{name}: {reason}"))
    })
}
