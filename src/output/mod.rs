//! Agent-facing output: TOON on stdout, built from `serde_json::Value`.
//! Every agent command goes through here; nothing else prints to stdout.

pub mod toon;

use serde_json::{Map, Value};

/// Exit codes shared by every agent command.
pub const EXIT_OK: i32 = 0;
pub const EXIT_ERROR: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

/// Ordered TOON document under construction.
#[derive(Debug, Default, Clone)]
pub struct Doc {
    fields: Map<String, Value>,
}

impl Doc {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.fields.insert(key.to_string(), value.into());
        self
    }

    pub fn put(&mut self, key: &str, value: impl Into<Value>) {
        self.fields.insert(key.to_string(), value.into());
    }

    /// `help[n]` hints; omitted when empty.
    pub fn help(mut self, hints: Vec<String>) -> Self {
        if !hints.is_empty() {
            self.fields.insert(
                "help".to_string(),
                Value::Array(hints.into_iter().map(Value::String).collect()),
            );
        }
        self
    }

    pub fn render(&self) -> String {
        toon::encode(&Value::Object(self.fields.clone()))
    }

    pub fn print(&self) {
        println!("{}", self.render());
    }
}

/// Print a structured error with fix hints; returns `code`.
pub fn error(msg: &str, help: Vec<String>, code: i32) -> i32 {
    Doc::new().set("error", msg).help(help).print();
    code
}

/// Rows of a TOON table: each row an object with the same keys in order.
pub fn table(rows: Vec<Vec<(&str, Value)>>) -> Value {
    Value::Array(
        rows.into_iter()
            .map(|r| {
                Value::Object(
                    r.into_iter()
                        .map(|(k, v)| (k.to_string(), v))
                        .collect::<Map<String, Value>>(),
                )
            })
            .collect(),
    )
}

/// Middle-truncate `s` to `max` chars. Returns the text and whether it was cut.
pub fn truncate_middle(s: &str, max: usize) -> (String, bool) {
    let n = s.chars().count();
    if n <= max || max < 5 {
        return (s.to_string(), false);
    }
    let keep = max - 1;
    let head = keep / 3;
    let tail = keep - head;
    let h: String = s.chars().take(head).collect();
    let t: String = s.chars().skip(n - tail).collect();
    (format!("{h}…{t}"), true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn doc_keeps_insertion_order() {
        let d = Doc::new().set("zeta", 1).set("alpha", 2);
        assert_eq!(d.render(), "zeta: 1\nalpha: 2");
    }

    #[test]
    fn table_renders_tabular() {
        let d = Doc::new().set(
            "items",
            table(vec![
                vec![("id", json!("a1")), ("size", json!("1 GB"))],
                vec![("id", json!("b2")), ("size", json!("2 GB"))],
            ]),
        );
        assert_eq!(d.render(), "items[2]{id,size}:\n  a1,1 GB\n  b2,2 GB");
    }

    #[test]
    fn help_omitted_when_empty() {
        assert_eq!(Doc::new().set("a", 1).help(vec![]).render(), "a: 1");
    }

    #[test]
    fn truncate_middle_keeps_ends() {
        let (t, cut) = truncate_middle("/a/very/long/path/name/here", 12);
        assert!(cut);
        assert_eq!(t.chars().count(), 12);
        assert!(t.starts_with("/a/"));
        assert!(t.ends_with("here"));
        assert_eq!(truncate_middle("short", 12), ("short".to_string(), false));
    }
}
