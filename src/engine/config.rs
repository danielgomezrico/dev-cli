//! User settings: `~/.config/dev/config.toml` (or `$XDG_CONFIG_HOME/dev`).
//! Precedence: flag > env (`DEV_DISK_WARN_FREE`…) > file > default.
//! The only module that knows about the TOML library.

use std::path::PathBuf;

use toml_edit::{DocumentMut, Item, Table};

use crate::engine::fs_size::{compact_size, parse_size};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Size,
    Pct,
    Int,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyDef {
    pub key: &'static str,
    pub kind: Kind,
    pub default: u64,
    pub help: &'static str,
}

const GB: u64 = 1 << 30;

pub const KEYS: &[KeyDef] = &[
    KeyDef {
        key: "disk.warn_free",
        kind: Kind::Size,
        default: 20 * GB,
        help: "warn when free space is below this",
    },
    KeyDef {
        key: "disk.warn_pct",
        kind: Kind::Pct,
        default: 15,
        help: "also warn below this % free…",
    },
    KeyDef {
        key: "disk.warn_cap",
        kind: Kind::Size,
        default: 100 * GB,
        help: "…while free is under this",
    },
    KeyDef {
        key: "disk.critical_free",
        kind: Kind::Size,
        default: 5 * GB,
        help: "critical when free space is below this",
    },
    KeyDef {
        key: "disk.critical_pct",
        kind: Kind::Pct,
        default: 5,
        help: "also critical below this % free…",
    },
    KeyDef {
        key: "disk.critical_cap",
        kind: Kind::Size,
        default: 25 * GB,
        help: "…while free is under this",
    },
    KeyDef {
        key: "worktree.active_hours",
        kind: Kind::Int,
        default: 24,
        help: "worktrees touched more recently are blocked",
    },
    KeyDef {
        key: "plan.ttl_min",
        kind: Kind::Int,
        default: 30,
        help: "minutes a saved plan stays valid",
    },
    KeyDef {
        key: "plan.limit",
        kind: Kind::Int,
        default: 50,
        help: "rows `dev agent plan` shows",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Default,
    File,
    Env,
    Flag,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Default => "default",
            Source::File => "file",
            Source::Env => "env",
            Source::Flag => "flag",
        }
    }
}

pub fn def(key: &str) -> Option<&'static KeyDef> {
    KEYS.iter().find(|k| k.key == key)
}

pub fn key_names() -> Vec<&'static str> {
    KEYS.iter().map(|k| k.key).collect()
}

pub fn env_name(key: &str) -> String {
    format!("DEV_{}", key.replace('.', "_").to_ascii_uppercase())
}

pub fn parse_value(kind: Kind, text: &str) -> Result<u64, String> {
    let t = text.trim();
    match kind {
        Kind::Size => {
            parse_size(t).ok_or_else(|| format!("`{t}` is not a size (e.g. 20GB, 500MB)"))
        }
        Kind::Pct => {
            let n = t.strip_suffix('%').unwrap_or(t).trim();
            match n.parse::<u64>() {
                Ok(v) if v <= 100 => Ok(v),
                _ => Err(format!("`{t}` is not a percentage 0-100 (e.g. 15%)")),
            }
        }
        Kind::Int => match t.parse::<u64>() {
            Ok(v) if v > 0 => Ok(v),
            _ => Err(format!("`{t}` is not a positive whole number")),
        },
    }
}

pub fn format_value(kind: Kind, v: u64) -> String {
    match kind {
        Kind::Size => compact_size(v),
        Kind::Pct => format!("{v}%"),
        Kind::Int => v.to_string(),
    }
}

/// Value for TOON output: ints stay numbers (no quoting), others text.
pub fn value_json(kind: Kind, v: u64) -> serde_json::Value {
    match kind {
        Kind::Int => serde_json::json!(v),
        _ => serde_json::json!(format_value(kind, v)),
    }
}

pub fn example(kind: Kind) -> &'static str {
    match kind {
        Kind::Size => "20GB",
        Kind::Pct => "15%",
        Kind::Int => "24",
    }
}

pub fn load_strict() -> Result<Config, String> {
    Config::load_from(Config::default_path(), Box::new(|k| std::env::var(k).ok()))
}

pub fn load_repairable() -> Result<Config, String> {
    Config::load_inner(
        Config::default_path(),
        Box::new(|k| std::env::var(k).ok()),
        false,
    )
}

/// Environment lookup (injected in tests).
pub type EnvFn = Box<dyn Fn(&str) -> Option<String>>;

/// Loaded settings. `env` is injected so tests don't touch the process env.
pub struct Config {
    pub path: PathBuf,
    doc: DocumentMut,
    env: EnvFn,
    overrides: Vec<(&'static str, u64)>,
}

impl Config {
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".config"));
        base.join("dev").join("config.toml")
    }

    /// Load the user's config; a corrupt file is an error naming the line.
    pub fn load() -> Result<Self, String> {
        Self::load_from(Self::default_path(), Box::new(|k| std::env::var(k).ok()))
    }

    /// Like `load` but keeps an inconsistent file (critical above warn) so
    /// `dev config set/unset` can repair it.
    pub fn load_lenient() -> Result<Self, String> {
        Self::load_inner(
            Self::default_path(),
            Box::new(|k| std::env::var(k).ok()),
            false,
        )
    }

    pub fn load_from(path: PathBuf, env: EnvFn) -> Result<Self, String> {
        Self::load_inner(path, env, true)
    }

    fn load_inner(path: PathBuf, env: EnvFn, strict: bool) -> Result<Self, String> {
        let doc = match std::fs::read_to_string(&path) {
            Ok(text) => text.parse::<DocumentMut>().map_err(|e| {
                format!(
                    "{} is not valid TOML: {}",
                    path.display(),
                    e.to_string().lines().next().unwrap_or("").trim()
                )
            })?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => DocumentMut::new(),
            Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
        };
        let cfg = Self {
            path,
            doc,
            env,
            overrides: Vec::new(),
        };
        for k in KEYS {
            if let Some(Err(e)) = cfg.file_value(k) {
                return Err(format!("{}: {}: {e}", cfg.path.display(), k.key));
            }
            let var = env_name(k.key);
            if let Some(Err(e)) = (cfg.env)(&var).map(|t| parse_value(k.kind, &t)) {
                return Err(format!("environment variable {var}: {e}"));
            }
        }
        if strict {
            validate(&cfg.snapshot()).map_err(|e| format!("{}: {e}", cfg.path.display()))?;
        }
        Ok(cfg)
    }

    /// One-off override from a command-line flag.
    pub fn override_with(&mut self, key: &'static str, v: u64) {
        self.overrides.push((key, v));
    }

    fn file_item(&self, key: &str) -> Option<&Item> {
        let (table, name) = key.split_once('.')?;
        self.doc.get(table)?.as_table_like()?.get(name)
    }

    fn file_value(&self, k: &KeyDef) -> Option<Result<u64, String>> {
        let item = self.file_item(k.key)?;
        let text = if let Some(s) = item.as_str() {
            s.to_string()
        } else if let Some(i) = item.as_integer() {
            i.to_string()
        } else {
            return Some(Err("expected a string or number".to_string()));
        };
        Some(parse_value(k.kind, &text))
    }

    pub fn resolve(&self, key: &str) -> (u64, Source) {
        let k = def(key).expect("known config key");
        if let Some((_, v)) = self.overrides.iter().rev().find(|(name, _)| *name == key) {
            return (*v, Source::Flag);
        }
        if let Some(Ok(v)) = (self.env)(&env_name(key)).map(|t| parse_value(k.kind, &t)) {
            return (v, Source::Env);
        }
        if let Some(Ok(v)) = self.file_value(k) {
            return (v, Source::File);
        }
        (k.default, Source::Default)
    }

    pub fn get(&self, key: &str) -> u64 {
        self.resolve(key).0
    }

    /// Set `key` in the file document (not saved). Returns the old file value.
    pub fn set(&mut self, key: &str, v: u64) -> Result<(), String> {
        let k = def(key).ok_or_else(|| format!("unknown key {key}"))?;
        let mut trial = self.snapshot();
        trial.retain(|(name, _)| *name != key);
        trial.push((k.key, v));
        validate(&trial)?;
        let (table, name) = key.split_once('.').expect("dotted key");
        if self.doc.get(table).and_then(Item::as_table).is_none() {
            self.doc.insert(table, Item::Table(Table::new()));
        }
        let value = match k.kind {
            Kind::Int => toml_edit::value(v as i64),
            _ => toml_edit::value(format_value(k.kind, v)),
        };
        self.doc[table][name] = value;
        Ok(())
    }

    pub fn unset(&mut self, key: &str) -> Result<bool, String> {
        let k = def(key).ok_or_else(|| format!("unknown key {key}"))?;
        let mut trial = self.snapshot();
        trial.retain(|(name, _)| *name != key);
        trial.push((k.key, k.default));
        validate(&trial)?;
        let (table, name) = key.split_once('.').expect("dotted key");
        let removed = self
            .doc
            .get_mut(table)
            .and_then(Item::as_table_like_mut)
            .and_then(|t| t.remove(name))
            .is_some();
        Ok(removed)
    }

    pub fn in_file(&self, key: &str) -> bool {
        self.file_item(key).is_some()
    }

    fn snapshot(&self) -> Vec<(&'static str, u64)> {
        KEYS.iter().map(|k| (k.key, self.get(k.key))).collect()
    }

    pub fn save(&self) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let tmp = self.path.with_extension("toml.tmp");
        std::fs::write(&tmp, self.doc.to_string())
            .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &self.path)
            .map_err(|e| format!("cannot write {}: {e}", self.path.display()))
    }

    pub fn thresholds(&self) -> crate::engine::disk::Thresholds {
        crate::engine::disk::Thresholds {
            warn_free: self.get("disk.warn_free"),
            warn_pct: self.get("disk.warn_pct"),
            warn_cap: self.get("disk.warn_cap"),
            critical_free: self.get("disk.critical_free"),
            critical_pct: self.get("disk.critical_pct"),
            critical_cap: self.get("disk.critical_cap"),
        }
    }
}

/// `[table] key = true` in a TOML text (other content kept). `None` when
/// already set. Used for Codex `[features] hooks = true`.
pub fn ensure_toml_bool(text: &str, table: &str, key: &str) -> Result<Option<String>, String> {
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

/// Cross-key rules: critical never above warn.
fn validate(values: &[(&'static str, u64)]) -> Result<(), String> {
    let get = |k: &str| {
        values
            .iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| *v)
            .unwrap_or(0)
    };
    for (c, w) in [
        ("disk.critical_free", "disk.warn_free"),
        ("disk.critical_pct", "disk.warn_pct"),
        ("disk.critical_cap", "disk.warn_cap"),
    ] {
        if get(c) > get(w) {
            let kind = def(c).map(|d| d.kind).unwrap_or(Kind::Size);
            return Err(format!(
                "{c} ({}) must not exceed {w} ({})",
                format_value(kind, get(c)),
                format_value(kind, get(w))
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn load(dir: &TempDir, env: &'static [(&'static str, &'static str)]) -> Result<Config, String> {
        Config::load_from(
            dir.path().join("dev/config.toml"),
            Box::new(move |k| {
                env.iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| v.to_string())
            }),
        )
    }

    #[test]
    fn missing_file_gives_defaults() {
        let d = TempDir::new().unwrap();
        let c = load(&d, &[]).unwrap();
        assert_eq!(c.resolve("disk.warn_free"), (20 * GB, Source::Default));
        assert_eq!(c.get("plan.limit"), 50);
    }

    #[test]
    fn set_save_reload_unset_round_trip() {
        let d = TempDir::new().unwrap();
        let mut c = load(&d, &[]).unwrap();
        c.set("disk.warn_free", 30 * GB).unwrap();
        c.set("plan.limit", 80).unwrap();
        c.save().unwrap();
        let text = std::fs::read_to_string(d.path().join("dev/config.toml")).unwrap();
        assert!(text.contains("warn_free = \"30GB\""), "{text}");
        assert!(text.contains("limit = 80"), "{text}");
        let mut c = load(&d, &[]).unwrap();
        assert_eq!(c.resolve("disk.warn_free"), (30 * GB, Source::File));
        assert!(c.unset("disk.warn_free").unwrap());
        assert!(!c.unset("disk.warn_free").unwrap());
        assert_eq!(c.resolve("disk.warn_free").1, Source::Default);
    }

    #[test]
    fn precedence_flag_env_file_default() {
        let d = TempDir::new().unwrap();
        let mut c = load(&d, &[("DEV_DISK_WARN_FREE", "40GB")]).unwrap();
        c.set("disk.warn_free", 30 * GB).unwrap();
        assert_eq!(c.resolve("disk.warn_free"), (40 * GB, Source::Env));
        c.override_with("disk.warn_free", 50 * GB);
        assert_eq!(c.resolve("disk.warn_free"), (50 * GB, Source::Flag));
    }

    #[test]
    fn validation_rejects_bad_values_and_order() {
        assert!(parse_value(Kind::Pct, "101%").is_err());
        assert!(parse_value(Kind::Int, "0").is_err());
        assert!(parse_value(Kind::Size, "lots").is_err());
        assert_eq!(parse_value(Kind::Pct, "15%"), Ok(15));
        let d = TempDir::new().unwrap();
        let mut c = load(&d, &[]).unwrap();
        let e = c.set("disk.critical_free", 50 * GB).unwrap_err();
        assert!(e.contains("must not exceed disk.warn_free"), "{e}");
        assert!(c.set("nope.key", 1).is_err());
    }

    #[test]
    fn bad_env_and_inconsistent_file_are_errors() {
        let d = TempDir::new().unwrap();
        let e = load(&d, &[("DEV_DISK_WARN_FREE", "junk")]).err().unwrap();
        assert!(e.contains("DEV_DISK_WARN_FREE"), "{e}");
        std::fs::create_dir_all(d.path().join("dev")).unwrap();
        std::fs::write(
            d.path().join("dev/config.toml"),
            "[disk]\nwarn_pct = \"1%\"\n",
        )
        .unwrap();
        let e = load(&d, &[]).err().unwrap();
        assert!(
            e.contains("disk.critical_pct (5%) must not exceed disk.warn_pct (1%)"),
            "{e}"
        );
    }

    #[test]
    fn corrupt_file_is_an_error_not_ignored() {
        let d = TempDir::new().unwrap();
        std::fs::create_dir_all(d.path().join("dev")).unwrap();
        std::fs::write(d.path().join("dev/config.toml"), "[disk\nwarn_free = 1").unwrap();
        let e = load(&d, &[]).err().unwrap();
        assert!(e.contains("not valid TOML"), "{e}");
        std::fs::write(
            d.path().join("dev/config.toml"),
            "[disk]\nwarn_free = \"huge\"\n",
        )
        .unwrap();
        let e = load(&d, &[]).err().unwrap();
        assert!(e.contains("disk.warn_free"), "{e}");
    }

    #[test]
    fn toml_bool_added_once() {
        let t = "model = \"x\"\n";
        let new = ensure_toml_bool(t, "features", "hooks").unwrap().unwrap();
        assert!(new.starts_with("model = \"x\"\n"));
        assert!(new.contains("[features]\nhooks = true"));
        assert_eq!(ensure_toml_bool(&new, "features", "hooks").unwrap(), None);
        let off = "[features]\nhooks = false\nother = 1\n";
        let on = ensure_toml_bool(off, "features", "hooks").unwrap().unwrap();
        assert_eq!(on, "[features]\nhooks = true\nother = 1\n");
    }

    #[test]
    fn set_keeps_other_content() {
        let d = TempDir::new().unwrap();
        std::fs::create_dir_all(d.path().join("dev")).unwrap();
        std::fs::write(
            d.path().join("dev/config.toml"),
            "# mine\n[disk]\nwarn_pct = \"10%\"\n",
        )
        .unwrap();
        let mut c = load(&d, &[]).unwrap();
        c.set("disk.warn_free", 25 * GB).unwrap();
        c.save().unwrap();
        let text = std::fs::read_to_string(d.path().join("dev/config.toml")).unwrap();
        assert!(
            text.starts_with("# mine\n[disk]\nwarn_pct = \"10%\""),
            "{text}"
        );
    }
}
