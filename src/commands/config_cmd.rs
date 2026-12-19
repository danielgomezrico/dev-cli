//! `dev config` — list / get / set / unset settings. TOON, no prompts,
//! idempotent (setting the current value is a no-op, exit 0).

use clap::{Args, Subcommand};
use serde_json::json;

use crate::config::{self, Config, Source};
use crate::output::{self, Doc};

#[derive(Args, Debug)]
#[command(
    after_help = "Examples:\n  dev config\n  dev config set disk.warn_free 30GB\n  dev config unset disk.warn_free"
)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub cmd: Option<ConfigCmd>,
}

#[derive(Subcommand, Debug)]
pub enum ConfigCmd {
    /// Every key with its value, default and source (default when no subcommand)
    List,
    /// One key's value
    #[command(after_help = "Example:\n  dev config get disk.warn_free")]
    Get { key: String },
    /// Persist a value (sizes take units: 20GB; percentages: 15%)
    #[command(
        after_help = "Examples:\n  dev config set disk.warn_free 30GB\n  dev config set disk.warn_pct 10%\n  dev config set plan.limit 100"
    )]
    Set { key: String, value: String },
    /// Go back to the default
    #[command(after_help = "Example:\n  dev config unset disk.warn_free")]
    Unset { key: String },
}

pub fn run(a: &ConfigArgs) -> i32 {
    let mut cfg = match Config::load_lenient() {
        Ok(c) => c,
        Err(e) => {
            return output::error(
                &e,
                vec![format!(
                    "Fix the line, or delete {} to go back to defaults",
                    Config::default_path().display()
                )],
                output::EXIT_ERROR,
            )
        }
    };
    match &a.cmd {
        None | Some(ConfigCmd::List) => list(&cfg),
        Some(ConfigCmd::Get { key }) => match config::def(key) {
            None => unknown(key),
            Some(d) => {
                let (v, src) = cfg.resolve(key);
                Doc::new()
                    .set("key", key.as_str())
                    .set("value", config::value_json(d.kind, v))
                    .set("default", config::value_json(d.kind, d.default))
                    .set("source", src.as_str())
                    .set("about", d.help)
                    .print();
                output::EXIT_OK
            }
        },
        Some(ConfigCmd::Set { key, value }) => {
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
                    )
                }
            };
            if cfg.in_file(key) && cfg.resolve(key).0 == v && cfg.resolve(key).1 == Source::File {
                return done(
                    &cfg,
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
            done(&cfg, &msg)
        }
        Some(ConfigCmd::Unset { key }) => {
            let Some(d) = config::def(key) else {
                return unknown(key);
            };
            match cfg.unset(key) {
                Ok(false) => done(
                    &cfg,
                    &format!(
                        "{key} already default {} (no-op)",
                        config::format_value(d.kind, d.default)
                    ),
                ),
                Ok(true) => match cfg.save() {
                    Ok(()) => done(
                        &cfg,
                        &format!(
                            "{key} back to default {}",
                            config::format_value(d.kind, d.default)
                        ),
                    ),
                    Err(e) => output::error(&e, vec![], output::EXIT_ERROR),
                },
                Err(e) => output::error(
                    &e,
                    vec![format!("dev config unset <other key> first")],
                    output::EXIT_USAGE,
                ),
            }
        }
    }
}

fn list(cfg: &Config) -> i32 {
    let rows = config::KEYS
        .iter()
        .map(|k| {
            let (v, src) = cfg.resolve(k.key);
            vec![
                ("key", json!(k.key)),
                ("value", config::value_json(k.kind, v)),
                ("default", config::value_json(k.kind, k.default)),
                ("source", json!(src.as_str())),
            ]
        })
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

/// Confirmation plus the resulting disk level for the cwd's volume.
fn done(cfg: &Config, msg: &str) -> i32 {
    let home = dirs::home_dir().unwrap_or_default();
    let vols = crate::commands::agent::watched_volumes(cfg, &[]);
    Doc::new()
        .set("config", msg)
        .set(
            "disk",
            crate::commands::agent::disk_table(&vols[..vols.len().min(1)], &home),
        )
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
