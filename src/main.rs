mod activity;
mod app_detector;
mod cli_error;
mod commands;
mod config;
mod disk;
mod fs_size;
mod logger;
mod models;
mod output;
mod parallel;
mod runner;
mod sys;
mod trash;
mod tui;

use clap::{Parser, Subcommand};
use commands::agent::AgentArgs;
use commands::config_cmd::ConfigArgs;
use commands::install::InstallArgs;
use commands::purge::PurgeArgs;
use runner::ProcessRunner;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Parser)]
#[command(
    name = "dev",
    disable_version_flag = true,
    about = "dev — find and delete build artifacts, caches, temp files, logs, stale worktrees and emulators.\nWith no command: disk status (agents: see `dev agent`).",
    after_help = "Examples:\n  dev                       # disk status + next steps\n  dev purge ~/projects      # interactive tree, then delete\n  dev agent plan            # TOON list for AI agents\n  dev install --agent claude,codex,opencode --yes"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Find and delete build artifacts, caches, temp files, logs, stale worktrees and emulators (interactive)
    #[command(
        visible_alias = "p",
        after_help = "Examples:\n  dev purge\n  dev purge ~/projects --dry-run\n  dev purge --only projects,worktrees --yes\n  dev purge --log            # what the last run deleted"
    )]
    Purge(PurgeArgs),
    /// AI-agent interface: status, plan, clean (TOON output, never prompts)
    Agent(AgentArgs),
    /// Show or change settings (disk thresholds, plan limits)
    Config(ConfigArgs),
    /// Set up AI agents: session hook + a short instructions block
    Install(InstallArgs),
}

/// The full command graph (for error rendering).
pub fn cli_command() -> clap::Command {
    use clap::CommandFactory;
    Cli::command()
}

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    // Version fast path: answered before the command graph is built.
    if argv.len() == 2 && matches!(argv[1].as_str(), "-v" | "-V" | "--version") {
        println!("{VERSION}");
        return;
    }
    let cli = match Cli::try_parse_from(&argv) {
        Ok(c) => c,
        Err(e) => std::process::exit(cli_error::report(e, &argv)),
    };
    let runner = ProcessRunner::new();
    let exit_code = match cli.command {
        None => commands::agent::status(&commands::agent::StatusArgs::default(), true),
        Some(Commands::Purge(ref args)) => commands::purge::run(args, &runner),
        Some(Commands::Agent(ref args)) => commands::agent::run(args, &runner),
        Some(Commands::Config(ref args)) => commands::config_cmd::run(args),
        Some(Commands::Install(ref args)) => commands::install::run(args),
    };
    std::process::exit(exit_code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_is_well_formed() {
        Cli::command().debug_assert();
    }

    #[test]
    fn unknown_flag_lists_valid_flags_of_that_subcommand() {
        let argv: Vec<String> = ["dev", "agent", "plan", "--stat", "x"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let e = Cli::try_parse_from(&argv).err().unwrap();
        let doc = cli_error::render(&e, &argv, &Cli::command());
        assert!(
            doc.contains("error: unknown flag --stat for `dev agent plan`"),
            "{doc}"
        );
        assert!(doc.contains("--status"), "{doc}");
        assert!(doc.contains("--help always allowed"), "{doc}");
    }

    #[test]
    fn renamed_flag_gets_targeted_hint() {
        let argv: Vec<String> = ["dev", "purge", "-v"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let e = Cli::try_parse_from(&argv).err().unwrap();
        let doc = cli_error::render(&e, &argv, &Cli::command());
        assert!(doc.contains("use --verbose"), "{doc}");
    }

    fn err(args: &[&str]) -> String {
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let e = Cli::try_parse_from(&argv).err().unwrap();
        cli_error::render(&e, &argv, &Cli::command())
    }

    #[test]
    fn missing_positional_is_named() {
        let d = err(&["dev", "config", "get"]);
        assert!(
            d.contains("missing required argument(s) for `dev config get`: <KEY>"),
            "{d}"
        );
        assert!(!d.contains("valid flags for `dev config get`:  ("), "{d}");
    }

    #[test]
    fn extra_positional_is_not_a_flag() {
        let d = err(&["dev", "config", "get", "k", "extra"]);
        assert!(d.contains("unexpected argument `extra`"), "{d}");
    }

    #[test]
    fn invalid_value_lists_valid_values() {
        let d = err(&["dev", "agent", "plan", "--fields", "foo"]);
        assert!(d.contains("valid values"), "{d}");
        assert!(d.contains("category"), "{d}");
        let d = err(&["dev", "agent", "hook", "bogus"]);
        assert!(d.contains("session-start"), "{d}");
    }

    #[test]
    fn rename_hint_only_where_it_applies() {
        assert!(!err(&["dev", "-v", "x"]).contains("renamed"));
        assert!(!err(&["dev", "agent", "--version"]).contains("renamed"));
        assert!(err(&["dev", "agent", "--version"]).contains("works only alone"));
    }

    #[test]
    fn version_comes_from_cargo() {
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
    }
}
