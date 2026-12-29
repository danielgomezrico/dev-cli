use toml_edit::{DocumentMut, Item, Table};

#[derive(Clone)]
pub struct TomlDoc {
    doc: DocumentMut,
}

impl Default for TomlDoc {
    fn default() -> Self {
        Self::new()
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
            if self.doc.get(table).and_then(Item::as_table).is_none() {
                self.doc.insert(table, Item::Table(Table::new()));
            }
            self.doc[table][name] = toml_edit::value(value);
        }
    }

    pub fn set_str(&mut self, dotted_key: &str, value: &str) {
        if let Some((table, name)) = dotted_key.split_once('.') {
            if self.doc.get(table).and_then(Item::as_table).is_none() {
                self.doc.insert(table, Item::Table(Table::new()));
            }
            self.doc[table][name] = toml_edit::value(value);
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
        .and_then(|t| t.get(key))
        .and_then(Item::as_bool)
        == Some(true)
    {
        return Ok(None);
    }
    if doc.get(table).and_then(Item::as_table_like).is_none() {
        doc.insert(table, Item::Table(Table::new()));
    }
    doc[table][key] = toml_edit::value(true);
    Ok(Some(doc.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(raw: &str) -> TomlDoc {
        TomlDoc::parse(raw).unwrap()
    }

    #[test]
    fn preserves_comments_and_updates_keys() {
        let mut doc = subject("# user comment\n[disk]\nwarn_pct = \"10%\"\n");
        doc.set_str("disk.warn_free", "25GB");
        doc.set_int("plan.limit", 40);
        assert_eq!(
            doc.get_scalar_text("plan.limit"),
            Some(Ok("40".to_string()))
        );
        assert!(doc.render().starts_with("# user comment\n[disk]"));
        assert!(doc.remove_key("plan.limit"));
        assert!(!doc.has_key("plan.limit"));
    }
}
