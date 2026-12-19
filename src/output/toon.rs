//! The only place that knows about the TOON library.

use serde_json::Value;

pub fn encode(value: &Value) -> String {
    toon_format::encode_default(value)
        .unwrap_or_else(|e| format!("error: output encoding failed: {e}"))
}
