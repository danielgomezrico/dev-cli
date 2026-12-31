pub use crate::wrappers::json::{obj, JsonVal};
use crate::wrappers::stdio::println_out;
use crate::wrappers::toon;

pub const EXIT_OK: i32 = 0;
pub const EXIT_ERROR: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

#[derive(Debug, Default, Clone)]
pub struct Doc {
    fields: Vec<(String, JsonVal)>,
}

impl Doc {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(mut self, key: &str, value: impl Into<JsonVal>) -> Self {
        self.put(key, value);
        self
    }

    pub fn put(&mut self, key: &str, value: impl Into<JsonVal>) {
        let val = value.into();
        if let Some((_, slot)) = self.fields.iter_mut().find(|(k, _)| k == key) {
            *slot = val;
        } else {
            self.fields.push((key.to_string(), val));
        }
    }

    pub fn help(mut self, hints: Vec<String>) -> Self {
        if !hints.is_empty() {
            self.put("help", JsonVal::from(hints));
        }
        self
    }

    pub fn render(&self) -> String {
        toon::encode(&JsonVal::Obj(self.fields.clone()))
    }

    pub fn print(&self) {
        println_out(&self.render());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    pub help: Vec<String>,
    pub code: i32,
}

impl Failure {
    pub fn error(message: impl Into<String>, help: Vec<String>) -> Self {
        Self {
            message: message.into(),
            help,
            code: EXIT_ERROR,
        }
    }

    pub fn usage(message: impl Into<String>, help: Vec<String>) -> Self {
        Self {
            code: EXIT_USAGE,
            ..Self::error(message, help)
        }
    }

    pub fn print(&self) -> i32 {
        error(&self.message, self.help.clone(), self.code)
    }
}

pub fn error(msg: &str, help: Vec<String>, code: i32) -> i32 {
    Doc::new().set("error", msg).help(help).print();
    code
}

pub fn table(rows: Vec<Vec<(&str, JsonVal)>>) -> JsonVal {
    JsonVal::Arr(
        rows.into_iter()
            .map(|r| JsonVal::Obj(r.into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
            .collect(),
    )
}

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
    use crate::wrappers::test_support::prop::*;

    fn subject() -> Doc {
        Doc::new()
    }

    #[test]
    fn doc_keeps_insertion_order() {
        let d = subject().set("zeta", 1).set("alpha", 2);
        assert_eq!(d.render(), "zeta: 1\nalpha: 2");
    }

    #[test]
    fn table_renders_tabular() {
        let d = subject().set(
            "items",
            table(vec![
                vec![("id", JsonVal::from("a1")), ("size", JsonVal::from("1 GB"))],
                vec![("id", JsonVal::from("b2")), ("size", JsonVal::from("2 GB"))],
            ]),
        );
        assert_eq!(d.render(), "items[2]{id,size}:\n  a1,1 GB\n  b2,2 GB");
    }

    #[test]
    fn help_omitted_when_empty() {
        assert_eq!(subject().set("a", 1).help(vec![]).render(), "a: 1");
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

    proptest! {
        #[test]
        fn truncate_middle_never_exceeds_bound(s in "[a-z/._-]{0,60}", max in 5usize..40) {
            let (t, cut) = truncate_middle(&s, max);
            prop_assert!(t.chars().count() <= max);
            prop_assert_eq!(cut, s.chars().count() > max);
        }
    }
}
