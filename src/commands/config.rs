use crate::engine::agent_service::{disk_table, home_dir, watched_volumes, ConfigReq};
use crate::engine::config::{self, Config, Source};
use crate::engine::output::{self, Doc, JsonVal};

pub fn run(req: &ConfigReq) -> i32 {
    let mut cfg = match config::load_repairable() {
        Ok(c) => c,
        Err(e) => {
            return output::error(
                &e,
                vec![format!(
                    "Fix the line, or delete {} to go back to defaults",
                    Config::default_path().display()
                )],
                output::EXIT_ERROR,
            );
        }
    };
    match req {
        ConfigReq::List => list_keys(&cfg),
        ConfigReq::Get { key } => get_key(&cfg, key),
        ConfigReq::Set { key, value } => set_key(&mut cfg, key, value),
        ConfigReq::Unset { key } => unset_key(&mut cfg, key),
    }
}

fn names_json(names: &[String]) -> JsonVal {
    JsonVal::from(names.join(", "))
}

fn get_names(cfg: &Config, d: &config::NamesDef) -> i32 {
    let (names, src) = cfg.resolve_names(d.key);
    Doc::new()
        .set("key", d.key)
        .set("value", names_json(&names))
        .set("default", names_json(&[]))
        .set("source", src.as_str())
        .set("about", d.help)
        .print();
    output::EXIT_OK
}

fn write_names(cfg: &mut Config, d: &config::NamesDef, value: Option<&str>) -> i32 {
    let msg = match value {
        Some(text) => {
            let names = config::split_names(text);
            cfg.set_names(d.key, &names);
            format!("{} = {}", d.key, names.join(", "))
        }
        None if !cfg.unset_names(d.key) => {
            return done(cfg, &format!("{} already empty (no-op)", d.key));
        }
        None => format!("{} back to empty", d.key),
    };
    match cfg.save() {
        Ok(()) => done(cfg, &msg),
        Err(e) => output::error(&e, vec![], output::EXIT_ERROR),
    }
}

fn get_key(cfg: &Config, key: &str) -> i32 {
    if let Some(d) = config::names_def(key) {
        return get_names(cfg, d);
    }
    match config::def(key) {
        None => unknown(key),
        Some(d) => {
            let (v, src) = cfg.resolve(key);
            Doc::new()
                .set("key", key)
                .set("value", config::value_json(d.kind, v))
                .set("default", config::value_json(d.kind, d.default))
                .set("source", src.as_str())
                .set("about", d.help)
                .print();
            output::EXIT_OK
        }
    }
}

fn set_key(cfg: &mut Config, key: &str, value: &str) -> i32 {
    if let Some(d) = config::names_def(key) {
        return write_names(cfg, d, Some(value));
    }
    let Some(d) = config::def(key) else {
        return unknown(key);
    };
    let v = match config::parse_value(d.kind, value) {
        Ok(v) => v,
        Err(e) => {
            return output::error(
                &format!("{key}: {e}"),
                vec![format!("dev config set {key} {}", config::example(d.kind))],
                output::EXIT_USAGE,
            );
        }
    };
    if cfg.in_file(key) && cfg.resolve(key) == (v, Source::File) {
        return done(
            cfg,
            &format!("{key} already {} (no-op)", config::format_value(d.kind, v)),
        );
    }
    if let Err(e) = cfg.set(key, v) {
        return output::error(
            &e,
            vec![format!("dev config set {key} <value>")],
            output::EXIT_USAGE,
        );
    }
    if let Err(e) = cfg.save() {
        return output::error(&e, vec![], output::EXIT_ERROR);
    }
    let mut msg = format!("{key} = {}", config::format_value(d.kind, v));
    if let (_, Source::Env) = cfg.resolve(key) {
        msg.push_str(&format!(
            " (but env {} overrides it)",
            config::env_name(key)
        ));
    }
    done(cfg, &msg)
}

fn unset_key(cfg: &mut Config, key: &str) -> i32 {
    if let Some(d) = config::names_def(key) {
        return write_names(cfg, d, None);
    }
    let Some(d) = config::def(key) else {
        return unknown(key);
    };
    match cfg.unset(key) {
        Ok(false) => done(
            cfg,
            &format!(
                "{key} already default {} (no-op)",
                config::format_value(d.kind, d.default)
            ),
        ),
        Ok(true) => match cfg.save() {
            Ok(()) => done(
                cfg,
                &format!(
                    "{key} back to default {}",
                    config::format_value(d.kind, d.default)
                ),
            ),
            Err(e) => output::error(&e, vec![], output::EXIT_ERROR),
        },
        Err(e) => output::error(
            &e,
            vec!["dev config unset <other key> first".to_string()],
            output::EXIT_USAGE,
        ),
    }
}

fn list_keys(cfg: &Config) -> i32 {
    let names = config::NAME_KEYS.iter().map(|k| {
        let (names, src) = cfg.resolve_names(k.key);
        vec![
            ("key", JsonVal::from(k.key)),
            ("value", names_json(&names)),
            ("default", names_json(&[])),
            ("source", JsonVal::from(src.as_str())),
        ]
    });
    let rows = config::KEYS
        .iter()
        .map(|k| {
            let (v, src) = cfg.resolve(k.key);
            vec![
                ("key", JsonVal::from(k.key)),
                ("value", config::value_json(k.kind, v)),
                ("default", config::value_json(k.kind, k.default)),
                ("source", JsonVal::from(src.as_str())),
            ]
        })
        .chain(names)
        .collect();
    Doc::new()
        .set("file", cfg.path.display().to_string())
        .set("config", output::table(rows))
        .help(vec![
            "Run `dev config set <key> <value>` to change one (e.g. disk.warn_free 30GB)".into(),
            "Run `dev config unset <key>` to go back to the default".into(),
        ])
        .print();
    output::EXIT_OK
}

fn done(cfg: &Config, msg: &str) -> i32 {
    let home = home_dir();
    let vols = watched_volumes(cfg, &[]);
    Doc::new()
        .set("config", msg)
        .set("disk", disk_table(&vols[..vols.len().min(1)], &home))
        .print();
    output::EXIT_OK
}

fn unknown(key: &str) -> i32 {
    output::error(
        &format!("unknown key {key}"),
        vec![format!("valid keys: {}", config::key_names().join(", "))],
        output::EXIT_USAGE,
    )
}
