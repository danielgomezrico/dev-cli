//! `dev agent …` — the AI-facing surface: TOON on stdout, no prompts,
//! nothing deleted that is in use, unpushed, recent or shared mid-build.

pub mod cache;
pub mod classify;
pub mod clean;
pub mod guide;
pub mod hook;
pub mod plan;

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use serde_json::json;

use crate::config::Config;
use crate::disk::{self, Level, Volume};
use crate::fs_size::compact_size;
use crate::output::{self, Doc};
use crate::runner::Runner;

#[derive(Args, Debug)]
#[command(
    after_help = "Examples:\n  dev agent              # disk status per volume\n  dev agent plan         # what can be cleaned, with ids\n  dev agent clean --safe # delete every safe item"
)]
pub struct AgentArgs {
    #[command(subcommand)]
    pub cmd: Option<AgentCmd>,
}

#[derive(Subcommand, Debug)]
pub enum AgentCmd {
    /// Free space per volume (ok / warn / critical). Default when no subcommand.
    #[command(after_help = "Examples:\n  dev agent status\n  dev agent status --warn 50GB")]
    Status(StatusArgs),
    /// List what can be cleaned, each with an id and a status (safe | global | blocked)
    #[command(
        after_help = "Examples:\n  dev agent plan\n  dev agent plan ~/projects --only projects,worktrees\n  dev agent plan --status blocked --fields id,size,path,status,category"
    )]
    Plan(plan::PlanArgs),
    /// Delete items from the last plan by id, or every safe item with --safe
    #[command(
        after_help = "Examples:\n  dev agent clean kpqwhmzt abcdefgh\n  dev agent clean --safe\n  dev agent clean --safe --path ~/projects/app --dry-run"
    )]
    Clean(clean::CleanArgs),
    /// Print SKILL.md (generated from the same guidance as the home view)
    #[command(
        after_help = "Examples:\n  dev agent skill > skills/dev/SKILL.md\n  dev agent skill --check skills/dev/SKILL.md"
    )]
    Skill(SkillArgs),
    /// Entry points for agent hooks installed by `dev install`
    #[command(
        after_help = "Examples:\n  dev agent hook session-start\n  echo '{\"hook_event_name\":\"PostToolUseFailure\",\"error\":\"No space left on device\"}' | dev agent hook enospc"
    )]
    Hook(hook::HookArgs),
}

#[derive(Args, Debug, Default)]
pub struct StatusArgs {
    /// One-off override of disk.warn_free (e.g. 50GB)
    #[arg(long, value_parser = parse_size_arg)]
    pub warn: Option<u64>,
    /// One-off override of disk.critical_free (e.g. 10GB)
    #[arg(long, value_parser = parse_size_arg)]
    pub critical: Option<u64>,
}

#[derive(Args, Debug)]
pub struct SkillArgs {
    /// Compare with this file instead of printing; exit 1 when stale
    #[arg(long, value_name = "FILE")]
    pub check: Option<PathBuf>,
}

pub fn parse_size_arg(s: &str) -> Result<u64, String> {
    crate::fs_size::parse_size(s).ok_or_else(|| format!("`{s}` is not a size (e.g. 20GB)"))
}

pub fn run(args: &AgentArgs, runner: &(dyn Runner + Sync)) -> i32 {
    match &args.cmd {
        None => status(&StatusArgs::default(), false),
        Some(AgentCmd::Status(a)) => status(a, false),
        Some(AgentCmd::Plan(a)) => plan::run(a, runner),
        Some(AgentCmd::Clean(a)) => clean::run(a, runner),
        Some(AgentCmd::Skill(a)) => skill(a),
        Some(AgentCmd::Hook(a)) => hook::run(a),
    }
}

/// Config with `--warn/--critical` applied, or a printed error.
pub fn load_config(warn: Option<u64>, critical: Option<u64>) -> Result<Config, i32> {
    let mut cfg = Config::load().map_err(|e| {
        output::error(
            &e,
            vec![format!(
                "Fix that value, or delete {} to go back to defaults",
                Config::default_path().display()
            )],
            output::EXIT_ERROR,
        )
    })?;
    if let Some(w) = warn {
        cfg.override_with("disk.warn_free", w);
    }
    if let Some(c) = critical {
        cfg.override_with("disk.critical_free", c);
    }
    Ok(cfg)
}

/// Volumes holding the cwd, the home and any extra paths.
pub fn watched_volumes(cfg: &Config, extra: &[PathBuf]) -> Vec<Volume> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut paths = vec![
        std::env::current_dir().unwrap_or_else(|_| home.clone()),
        home,
    ];
    paths.extend(extra.iter().cloned());
    disk::volumes(&paths, &cfg.thresholds())
}

pub fn disk_table(vols: &[Volume], home: &Path) -> serde_json::Value {
    output::table(
        vols.iter()
            .map(|v| {
                vec![
                    (
                        "volume",
                        json!(crate::commands::purge::candidate::display_path(
                            &v.mount, home
                        )),
                    ),
                    ("free", json!(compact_size(v.free))),
                    ("pct", json!(format!("{}%", v.pct_free()))),
                    ("level", json!(v.level.as_str())),
                ]
            })
            .collect(),
    )
}

pub fn worst(vols: &[Volume]) -> Level {
    vols.iter().map(|v| v.level).max().unwrap_or(Level::Ok)
}

/// Home view (`dev`) when `identify`, else `dev agent status`.
pub fn status(a: &StatusArgs, identify: bool) -> i32 {
    let cfg = match load_config(a.warn, a.critical) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let home = dirs::home_dir().unwrap_or_default();
    let vols = watched_volumes(&cfg, &[]);
    let mut doc = Doc::new();
    if identify {
        doc.put("bin", json!(bin_display(&home)));
        doc.put("description", json!(guide::DESCRIPTION));
    }
    doc.put("disk", disk_table(&vols, &home));
    let mut hints = guide::home_hints();
    if worst(&vols) == Level::Ok {
        hints.retain(|h| !h.contains("agent clean"));
    }
    doc.help(hints).print();
    output::EXIT_OK
}

fn bin_display(home: &Path) -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .map(|p| crate::commands::purge::candidate::display_path(&p, home))
        .unwrap_or_else(|| "dev".into())
}

fn skill(a: &SkillArgs) -> i32 {
    let md = guide::skill_md();
    match &a.check {
        None => {
            print!("{md}");
            output::EXIT_OK
        }
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) if text == md => {
                Doc::new()
                    .set("skill", format!("{} is up to date", path.display()))
                    .print();
                output::EXIT_OK
            }
            Ok(_) => output::error(
                &format!("{} is stale", path.display()),
                vec![format!("Run `dev agent skill > {}`", path.display())],
                output::EXIT_ERROR,
            ),
            Err(e) => output::error(
                &format!("cannot read {}: {e}", path.display()),
                vec![format!("Run `dev agent skill > {}`", path.display())],
                output::EXIT_ERROR,
            ),
        },
    }
}
