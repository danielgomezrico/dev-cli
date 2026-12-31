use toml_edit::{DocumentMut, Item, Table, Value};

use super::json::JsonVal;

#[derive(Clone)]
pub struct TomlDoc {
    doc: DocumentMut,
}

impl Default for TomlDoc {
    fn default() -> Self {
        Self::new()
    }
}

fn upsert_in_table(doc: &mut DocumentMut, table: &str, key: &str, val: Item) {
    if doc.get(table).and_then(Item::as_table_like).is_none() {
        let mut tbl = Table::new();
        if doc.as_table().is_empty() {
            if let Some(leading) = doc.trailing().as_str().filter(|s| !s.is_empty()) {
                tbl.decor_mut().set_prefix(leading.to_string());
                doc.set_trailing("");
            }
        }
        doc.insert(table, Item::Table(tbl));
    }
    if let Some(tbl) = doc.get_mut(table).and_then(Item::as_table_like_mut) {
        tbl.insert(key, val);
    }
}

impl TomlDoc {
    pub fn new() -> Self {
        Self {
            doc: DocumentMut::new(),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let doc = text.parse::<DocumentMut>().map_err(|e| {
            e.to_string()
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        })?;
        Ok(Self { doc })
    }

    fn item(&self, dotted_key: &str) -> Option<&Item> {
        let (table, name) = dotted_key.split_once('.')?;
        self.doc.get(table)?.as_table_like()?.get(name)
    }

    pub fn has_key(&self, dotted_key: &str) -> bool {
        self.item(dotted_key).is_some()
    }

    pub fn get_scalar_text(&self, dotted_key: &str) -> Option<Result<String, String>> {
        let item = self.item(dotted_key)?;
        if let Some(s) = item.as_str() {
            Some(Ok(s.to_string()))
        } else if let Some(i) = item.as_integer() {
            Some(Ok(i.to_string()))
        } else {
            Some(Err("expected a string or number".to_string()))
        }
    }

    pub fn set_int(&mut self, dotted_key: &str, value: i64) {
        if let Some((table, name)) = dotted_key.split_once('.') {
            upsert_in_table(&mut self.doc, table, name, toml_edit::value(value));
        }
    }

    pub fn set_str(&mut self, dotted_key: &str, value: &str) {
        if let Some((table, name)) = dotted_key.split_once('.') {
            upsert_in_table(&mut self.doc, table, name, toml_edit::value(value));
        }
    }

    pub fn remove_key(&mut self, dotted_key: &str) -> bool {
        let Some((table, name)) = dotted_key.split_once('.') else {
            return false;
        };
        self.doc
            .get_mut(table)
            .and_then(Item::as_table_like_mut)
            .and_then(|t| t.remove(name))
            .is_some()
    }

    pub fn render(&self) -> String {
        self.doc.to_string()
    }
}

pub fn ensure_bool(text: &str, table: &str, key: &str) -> Result<Option<String>, String> {
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|e| e.to_string().lines().next().unwrap_or("").to_string())?;
    if doc
        .get(table)
        .and_then(Item::as_table_like)
        .and_then(|t| t.get(key))
        .and_then(Item::as_bool)
        == Some(true)
    {
        return Ok(None);
    }
    upsert_in_table(&mut doc, table, key, toml_edit::value(true));
    Ok(Some(doc.to_string()))
}

fn parse_document(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>()
        .map_err(|e| e.to_string().lines().next().unwrap_or("").to_string())
}

pub fn set_bool_in(
    text: &str,
    table: &str,
    child: &str,
    key: &str,
    value: bool,
) -> Result<String, String> {
    let mut doc = parse_document(text)?;
    let missing = || format!("{table} is not a table");
    let parent = doc
        .entry(table)
        .or_insert_with(|| {
            let mut parent = Table::new();
            parent.set_implicit(true);
            Item::Table(parent)
        })
        .as_table_like_mut()
        .ok_or_else(missing)?;
    parent
        .entry(child)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or_else(missing)?
        .insert(key, toml_edit::value(value));
    Ok(doc.to_string())
}

fn value_json(value: &Value) -> JsonVal {
    match value {
        Value::String(s) => JsonVal::Str(s.value().clone()),
        Value::Integer(n) => JsonVal::Int(*n.value()),
        Value::Float(n) => JsonVal::Float(*n.value()),
        Value::Boolean(b) => JsonVal::Bool(*b.value()),
        Value::Datetime(d) => JsonVal::Str(d.value().to_string()),
        Value::Array(items) => JsonVal::Arr(items.iter().map(value_json).collect()),
        Value::InlineTable(t) => JsonVal::Obj(
            t.iter()
                .map(|(k, v)| (k.to_string(), value_json(v)))
                .collect(),
        ),
    }
}

fn table_json(table: &Table) -> JsonVal {
    JsonVal::Obj(
        table
            .iter()
            .map(|(key, item)| {
                let value = match item {
                    Item::None => JsonVal::Null,
                    Item::Value(v) => value_json(v),
                    Item::Table(t) => table_json(t),
                    Item::ArrayOfTables(list) => {
                        JsonVal::Arr(list.iter().map(table_json).collect())
                    }
                };
                (key.to_string(), value)
            })
            .collect(),
    )
}

pub fn to_json(text: &str) -> Result<JsonVal, String> {
    Ok(table_json(parse_document(text)?.as_table()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;
    use std::collections::BTreeMap;

    fn subject(raw: &str) -> TomlDoc {
        TomlDoc::parse(raw).unwrap()
    }

    #[test]
    fn preserves_comments_and_inline_tables_and_updates_keys() {
        let mut doc = subject("# user comment\ndisk = { warn_pct = \"10%\" }\n");
        doc.set_str("disk.warn_free", "25GB");
        doc.set_int("plan.limit", 40);
        assert_eq!(
            doc.get_scalar_text("disk.warn_pct"),
            Some(Ok("10%".to_string()))
        );
        assert_eq!(
            doc.get_scalar_text("disk.warn_free"),
            Some(Ok("25GB".to_string()))
        );
        assert_eq!(
            doc.get_scalar_text("plan.limit"),
            Some(Ok("40".to_string()))
        );
        assert!(doc.render().starts_with("# user comment\n"));
        assert!(doc.remove_key("plan.limit"));
        assert!(!doc.has_key("plan.limit"));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]

        #[test]
        fn crud_operations_round_trip_through_render_and_preserve_header_comments(
            comment in "[A-Za-z0-9 _.-]{1,24}",
            ops in collection::vec(
                (
                    0u8..3,
                    arb_dotted_toml_key(),
                    any::<i64>(),
                    "[A-Za-z0-9_ ./:\"\\\\-]{0,20}",
                ),
                0..10
            )
        ) {
            let header = format!("# {comment}\n");
            let mut doc = subject(&header);
            let mut expected: BTreeMap<String, String> = BTreeMap::new();
            for (kind, dotted, num, text) in ops {
                match kind {
                    0 => {
                        doc.set_int(&dotted, num);
                        expected.insert(dotted, num.to_string());
                    }
                    1 => {
                        doc.set_str(&dotted, &text);
                        expected.insert(dotted, text);
                    }
                    _ => {
                        let existed = expected.remove(&dotted).is_some();
                        prop_assert_eq!(doc.remove_key(&dotted), existed);
                        prop_assert!(!doc.remove_key(&dotted));
                    }
                }
            }
            let rendered = doc.render();
            prop_assert!(rendered.starts_with(&header), "rendered={rendered:?}");
            let reparsed = subject(&rendered);
            for (k, exp) in &expected {
                prop_assert!(doc.has_key(k));
                prop_assert!(reparsed.has_key(k));
                prop_assert_eq!(doc.get_scalar_text(k), Some(Ok(exp.clone())));
                prop_assert_eq!(reparsed.get_scalar_text(k), Some(Ok(exp.clone())));
            }
        }

        #[test]
        fn ensure_bool_is_idempotent_across_standard_and_inline_tables(
            table in arb_toml_ident(),
            key in arb_toml_ident(),
            inline in any::<bool>(),
            sibling_val in 0i64..10_000,
        ) {
            prop_assume!(key != "keep");
            let seed = if inline {
                format!("# keep\n{table} = {{ keep = {sibling_val} }}\n")
            } else {
                format!("# keep\n[{table}]\nkeep = {sibling_val}\n")
            };
            let first = ensure_bool(&seed, &table, &key).unwrap().unwrap();
            prop_assert!(first.starts_with("# keep\n"), "{first}");
            prop_assert_eq!(ensure_bool(&first, &table, &key).unwrap(), None);
            let parsed = subject(&first);
            prop_assert_eq!(
                parsed.get_scalar_text(&format!("{table}.keep")),
                Some(Ok(sibling_val.to_string()))
            );
        }
    }
}
