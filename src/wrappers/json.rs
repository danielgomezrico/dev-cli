use serde::ser::{SerializeMap, SerializeSeq};
use serde::Serialize;
use serde_json::{Map, Number, Value};

#[derive(Debug, Default, Clone, PartialEq)]
pub enum JsonVal {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Uint(u64),
    Float(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    pub fn empty_obj() -> Self {
        Self::Obj(Vec::new())
    }

    pub fn empty_arr() -> Self {
        Self::Arr(Vec::new())
    }

    pub fn is_object(&self) -> bool {
        matches!(self, Self::Obj(_))
    }

    pub fn is_array(&self) -> bool {
        matches!(self, Self::Arr(_))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Uint(n) => Some(*n),
            Self::Int(n) if *n >= 0 => Some(*n as u64),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            Self::Uint(n) => i64::try_from(*n).ok(),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Arr(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    pub fn as_array_mut(&mut self) -> Option<&mut Vec<JsonVal>> {
        match self {
            Self::Arr(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, JsonVal)]> {
        match self {
            Self::Obj(entries) => Some(entries.as_slice()),
            _ => None,
        }
    }

    pub fn as_object_mut(&mut self) -> Option<&mut Vec<(String, JsonVal)>> {
        match self {
            Self::Obj(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonVal> {
        self.as_object()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut JsonVal> {
        self.as_object_mut()?
            .iter_mut()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    pub fn set_field(&mut self, key: impl Into<String>, value: impl Into<JsonVal>) {
        if !self.is_object() {
            *self = Self::Obj(Vec::new());
        }
        let k = key.into();
        let v = value.into();
        let entries = self.as_object_mut().unwrap();
        if let Some((_, slot)) = entries.iter_mut().find(|(ek, _)| *ek == k) {
            *slot = v;
        } else {
            entries.push((k, v));
        }
    }

    pub fn entry_or_insert(&mut self, key: &str, default: JsonVal) -> &mut JsonVal {
        if !self.is_object() {
            *self = Self::Obj(Vec::new());
        }
        let entries = self.as_object_mut().unwrap();
        if let Some(pos) = entries.iter().position(|(k, _)| k == key) {
            return &mut entries[pos].1;
        }
        entries.push((key.to_string(), default));
        let last = entries.len() - 1;
        &mut entries[last].1
    }

    pub fn remove_field(&mut self, key: &str) -> Option<JsonVal> {
        let entries = self.as_object_mut()?;
        let pos = entries.iter().position(|(k, _)| k == key)?;
        Some(entries.remove(pos).1)
    }
}

impl From<&str> for JsonVal {
    fn from(s: &str) -> Self {
        Self::Str(s.to_string())
    }
}

impl From<String> for JsonVal {
    fn from(s: String) -> Self {
        Self::Str(s)
    }
}

impl From<&String> for JsonVal {
    fn from(s: &String) -> Self {
        Self::Str(s.clone())
    }
}

impl From<bool> for JsonVal {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}

impl From<i32> for JsonVal {
    fn from(n: i32) -> Self {
        Self::Int(i64::from(n))
    }
}

impl From<i64> for JsonVal {
    fn from(n: i64) -> Self {
        Self::Int(n)
    }
}

impl From<u64> for JsonVal {
    fn from(n: u64) -> Self {
        Self::Uint(n)
    }
}

impl From<usize> for JsonVal {
    fn from(n: usize) -> Self {
        Self::Uint(n as u64)
    }
}

impl From<f64> for JsonVal {
    fn from(n: f64) -> Self {
        Self::Float(n)
    }
}

impl<T: Into<JsonVal>> From<Vec<T>> for JsonVal {
    fn from(items: Vec<T>) -> Self {
        Self::Arr(items.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<JsonVal>> From<Option<T>> for JsonVal {
    fn from(opt: Option<T>) -> Self {
        match opt {
            Some(v) => v.into(),
            None => Self::Null,
        }
    }
}

impl Serialize for JsonVal {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_none(),
            Self::Bool(b) => serializer.serialize_bool(*b),
            Self::Int(n) => serializer.serialize_i64(*n),
            Self::Uint(n) => serializer.serialize_u64(*n),
            Self::Float(n) => serializer.serialize_f64(*n),
            Self::Str(s) => serializer.serialize_str(s),
            Self::Arr(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Self::Obj(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (k, v) in entries {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

fn from_raw(value: Value) -> JsonVal {
    match value {
        Value::Null => JsonVal::Null,
        Value::Bool(b) => JsonVal::Bool(b),
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                JsonVal::Uint(u)
            } else if let Some(i) = n.as_i64() {
                JsonVal::Int(i)
            } else {
                JsonVal::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(s) => JsonVal::Str(s),
        Value::Array(items) => JsonVal::Arr(items.into_iter().map(from_raw).collect()),
        Value::Object(map) => {
            JsonVal::Obj(map.into_iter().map(|(k, v)| (k, from_raw(v))).collect())
        }
    }
}

pub(super) fn to_raw(value: &JsonVal) -> Value {
    match value {
        JsonVal::Null => Value::Null,
        JsonVal::Bool(b) => Value::Bool(*b),
        JsonVal::Int(n) => Value::Number(Number::from(*n)),
        JsonVal::Uint(n) => Value::Number(Number::from(*n)),
        JsonVal::Float(n) => Number::from_f64(*n)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        JsonVal::Str(s) => Value::String(s.clone()),
        JsonVal::Arr(items) => Value::Array(items.iter().map(to_raw).collect()),
        JsonVal::Obj(entries) => {
            let mut map = Map::new();
            for (k, v) in entries {
                map.insert(k.clone(), to_raw(v));
            }
            Value::Object(map)
        }
    }
}

pub fn parse_str(text: &str) -> Result<JsonVal, String> {
    let raw: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON ({e})"))?;
    Ok(from_raw(raw))
}

pub fn to_minified_string(value: &JsonVal) -> String {
    serde_json::to_string(&to_raw(value)).unwrap_or_default()
}

pub fn to_pretty_string(value: &JsonVal) -> String {
    serde_json::to_string_pretty(&to_raw(value)).unwrap_or_default()
}

pub fn obj<I, K>(fields: I) -> JsonVal
where
    I: IntoIterator<Item = (K, JsonVal)>,
    K: Into<String>,
{
    JsonVal::Obj(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject() -> JsonVal {
        obj([
            ("zeta", JsonVal::from(1_u64)),
            ("alpha", JsonVal::from("two")),
        ])
    }

    #[test]
    fn preserves_field_order_and_round_trips_minified_and_pretty() {
        let doc = subject();
        let min = to_minified_string(&doc);
        assert_eq!(min, "{\"zeta\":1,\"alpha\":\"two\"}");
        let parsed = parse_str(&min).unwrap();
        assert_eq!(parsed, doc);
        assert!(to_pretty_string(&doc).contains("  \"zeta\": 1"));
    }
}
