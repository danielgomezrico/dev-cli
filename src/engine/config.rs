use std::path::PathBuf;

use crate::engine::fs_size::{compact_size, parse_size};
use crate::wrappers::json::JsonVal;
use crate::wrappers::toml::{self, TomlDoc};
use crate::wrappers::{env, fs};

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
    KeyDef {
        key: "ram.idle_hours",
        kind: Kind::Int,
        default: 4,
        help: "an agent session idle this long is safe to close",
    },
    KeyDef {
        key: "ram.orphan_min",
        kind: Kind::Int,
        default: 60,
        help: "a process without a parent is a leftover after this many minutes",
    },
    KeyDef {
        key: "ram.app_min",
        kind: Kind::Size,
        default: 200 << 20,
        help: "smaller apps and services are not listed",
    },
    KeyDef {
        key: "ram.llama_port",
        kind: Kind::Int,
        default: 8080,
        help: "port of the llama.cpp server whose idle models are unloaded",
    },
];

#[derive(Debug, Clone, Copy)]
pub struct NamesDef {
    pub key: &'static str,
    pub help: &'static str,
}

pub const NAME_KEYS: &[NamesDef] = &[
    NamesDef {
        key: "ram.apps",
        help: "apps that `dev free-ram-space` lists at any size",
    },
    NamesDef {
        key: "ram.protect",
        help: "processes whose command contains one of these are never freed",
    },
];

pub fn names_def(key: &str) -> Option<&'static NamesDef> {
    NAME_KEYS.iter().find(|k| k.key == key)
}

pub fn split_names(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .collect()
}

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
    KEYS.iter()
        .map(|k| k.key)
        .chain(NAME_KEYS.iter().map(|k| k.key))
        .collect()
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

pub fn value_json(kind: Kind, v: u64) -> JsonVal {
    match kind {
        Kind::Int => JsonVal::from(v),
        _ => JsonVal::from(format_value(kind, v)),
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
    Config::load_from(Config::default_path(), Box::new(env::var))
}

pub fn load_repairable() -> Result<Config, String> {
    Config::load_inner(Config::default_path(), Box::new(env::var), false)
}

pub type EnvFn = Box<dyn Fn(&str) -> Option<String>>;

pub struct Config {
    pub path: PathBuf,
    doc: TomlDoc,
    env: EnvFn,
    overrides: Vec<(&'static str, u64)>,
}

impl Config {
    pub fn default_path() -> PathBuf {
        let base = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| fs::home_dir().join(".config"));
        base.join("dev").join("config.toml")
    }

    pub fn load() -> Result<Self, String> {
        Self::load_from(Self::default_path(), Box::new(env::var))
    }

    pub fn load_lenient() -> Result<Self, String> {
        Self::load_inner(Self::default_path(), Box::new(env::var), false)
    }

    pub fn load_from(path: PathBuf, env: EnvFn) -> Result<Self, String> {
        Self::load_inner(path, env, true)
    }

    fn load_inner(path: PathBuf, env: EnvFn, strict: bool) -> Result<Self, String> {
        let doc = match fs::read_optional(&path)? {
            Some(text) => TomlDoc::parse(&text)
                .map_err(|e| format!("{} is not valid TOML: {e}", path.display()))?,
            None => TomlDoc::new(),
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
        for k in NAME_KEYS {
            if let Some(Err(e)) = cfg.doc.get_scalar_text(k.key) {
                return Err(format!("{}: {}: {e}", cfg.path.display(), k.key));
            }
        }
        if strict {
            validate(&cfg.snapshot()).map_err(|e| format!("{}: {e}", cfg.path.display()))?;
        }
        Ok(cfg)
    }

    pub fn override_with(&mut self, key: &'static str, v: u64) {
        self.overrides.push((key, v));
    }

    fn file_value(&self, k: &KeyDef) -> Option<Result<u64, String>> {
        let text_res = self.doc.get_scalar_text(k.key)?;
        Some(text_res.and_then(|text| parse_value(k.kind, &text)))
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

    pub fn set(&mut self, key: &str, v: u64) -> Result<(), String> {
        let k = def(key).ok_or_else(|| format!("unknown key {key}"))?;
        let mut trial = self.snapshot();
        trial.retain(|(name, _)| *name != key);
        trial.push((k.key, v));
        validate(&trial)?;
        match k.kind {
            Kind::Int => self.doc.set_int(key, v as i64),
            _ => self.doc.set_str(key, &format_value(k.kind, v)),
        }
        Ok(())
    }

    pub fn unset(&mut self, key: &str) -> Result<bool, String> {
        let k = def(key).ok_or_else(|| format!("unknown key {key}"))?;
        let mut trial = self.snapshot();
        trial.retain(|(name, _)| *name != key);
        trial.push((k.key, k.default));
        validate(&trial)?;
        Ok(self.doc.remove_key(key))
    }

    pub fn resolve_names(&self, key: &str) -> (Vec<String>, Source) {
        if let Some(text) = (self.env)(&env_name(key)) {
            return (split_names(&text), Source::Env);
        }
        match self.doc.get_scalar_text(key) {
            Some(Ok(text)) => (split_names(&text), Source::File),
            _ => (Vec::new(), Source::Default),
        }
    }

    pub fn names(&self, key: &str) -> Vec<String> {
        self.resolve_names(key).0
    }

    pub fn set_names(&mut self, key: &str, names: &[String]) {
        self.doc.set_str(key, &names.join(", "));
    }

    pub fn unset_names(&mut self, key: &str) -> bool {
        self.doc.remove_key(key)
    }

    pub fn in_file(&self, key: &str) -> bool {
        self.doc.has_key(key)
    }

    fn snapshot(&self) -> Vec<(&'static str, u64)> {
        KEYS.iter().map(|k| (k.key, self.get(k.key))).collect()
    }

    pub fn save(&self) -> Result<(), String> {
        fs::atomic_write(&self.path, "toml.tmp", &self.doc.render())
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

pub fn ensure_toml_bool(text: &str, table: &str, key: &str) -> Result<Option<String>, String> {
    toml::ensure_bool(text, table, key)
}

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
    use crate::wrappers::test_support::TempSandbox;

    fn load(
        dir: &TempSandbox,
        env_pairs: &'static [(&'static str, &'static str)],
    ) -> Result<Config, String> {
        Config::load_from(
            dir.path().join("dev/config.toml"),
            Box::new(move |k| {
                env_pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| (*v).to_string())
            }),
        )
    }

    #[test]
    fn missing_file_gives_defaults() {
        let d = TempSandbox::new();
        let c = load(&d, &[]).unwrap();
        assert_eq!(c.resolve("disk.warn_free"), (20 * GB, Source::Default));
        assert_eq!(c.get("plan.limit"), 50);
    }

    #[test]
    fn set_save_reload_unset_round_trip() {
        let d = TempSandbox::new();
        let mut c = load(&d, &[]).unwrap();
        c.set("disk.warn_free", 30 * GB).unwrap();
        c.set("plan.limit", 80).unwrap();
        c.save().unwrap();
        let text = fs::read_to_string(&d.path().join("dev/config.toml")).unwrap();
        assert!(text.contains("warn_free = \"30GB\""), "{text}");
        assert!(text.contains("limit = 80"), "{text}");
        let mut c = load(&d, &[]).unwrap();
        assert_eq!(c.resolve("disk.warn_free"), (30 * GB, Source::File));
        assert!(c.unset("disk.warn_free").unwrap());
        assert!(!c.unset("disk.warn_free").unwrap());
        assert_eq!(c.resolve("disk.warn_free").1, Source::Default);
    }

    #[test]
    fn name_lists_survive_a_reload_and_environment_wins() {
        let d = TempSandbox::new();
        let mut c = load(&d, &[]).unwrap();
        assert!(c.names("ram.protect").is_empty());
        c.set_names("ram.protect", &split_names(" my-app, ,Notes "));
        c.save().unwrap();
        let c = load(&d, &[]).unwrap();
        assert_eq!(
            c.resolve_names("ram.protect"),
            (vec!["my-app".into(), "Notes".into()], Source::File)
        );
        let mut c = load(&d, &[("DEV_RAM_PROTECT", "other")]).unwrap();
        assert_eq!(c.names("ram.protect"), ["other"]);
        assert!(c.unset_names("ram.protect") && !c.unset_names("ram.protect"));
    }

    #[test]
    fn precedence_flag_env_file_default() {
        let d = TempSandbox::new();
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
        let d = TempSandbox::new();
        let mut c = load(&d, &[]).unwrap();
        let e = c.set("disk.critical_free", 50 * GB).unwrap_err();
        assert!(e.contains("must not exceed disk.warn_free"), "{e}");
        assert!(c.set("nope.key", 1).is_err());
    }

    #[test]
    fn bad_env_and_inconsistent_file_are_errors() {
        let d = TempSandbox::new();
        let e = load(&d, &[("DEV_DISK_WARN_FREE", "junk")]).err().unwrap();
        assert!(e.contains("DEV_DISK_WARN_FREE"), "{e}");
        fs::create_dir_all(&d.path().join("dev")).unwrap();
        fs::write_string(
            &d.path().join("dev/config.toml"),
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
        let d = TempSandbox::new();
        fs::create_dir_all(&d.path().join("dev")).unwrap();
        fs::write_string(&d.path().join("dev/config.toml"), "[disk\nwarn_free = 1").unwrap();
        let e = load(&d, &[]).err().unwrap();
        assert!(e.contains("not valid TOML"), "{e}");
        fs::write_string(
            &d.path().join("dev/config.toml"),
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
        let d = TempSandbox::new();
        fs::create_dir_all(&d.path().join("dev")).unwrap();
        fs::write_string(
            &d.path().join("dev/config.toml"),
            "# mine\n[disk]\nwarn_pct = \"10%\"\n",
        )
        .unwrap();
        let mut c = load(&d, &[]).unwrap();
        c.set("disk.warn_free", 25 * GB).unwrap();
        c.save().unwrap();
        let text = fs::read_to_string(&d.path().join("dev/config.toml")).unwrap();
        assert!(
            text.starts_with("# mine\n[disk]\nwarn_pct = \"10%\""),
            "{text}"
        );
    }

    crate::wrappers::test_support::prop::proptest! {
        #[test]
        fn pct_and_int_values_round_trip(pct in 1u64..100, count in 1u64..10_000) {
            let fmt_pct = format_value(Kind::Pct, pct);
            crate::wrappers::test_support::prop::prop_assert_eq!(
                parse_value(Kind::Pct, &fmt_pct),
                Ok(pct)
            );
            let fmt_int = format_value(Kind::Int, count);
            crate::wrappers::test_support::prop::prop_assert_eq!(
                parse_value(Kind::Int, &fmt_int),
                Ok(count)
            );
        }
    }
}
