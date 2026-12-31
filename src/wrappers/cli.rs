use std::path::PathBuf;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Args, Command, CommandFactory, Parser, Subcommand, ValueEnum};

use super::cli_types::parse_size_arg;
pub use super::cli_types::{
    CliAction, CliAgent, CliCategory, CliCleanReq, CliConfigAction, CliField, CliFreeDiskSpaceReq,
    CliFreeReq, CliHookKind, CliInstallReq, CliMcpReq, CliMcpTool, CliParseOutcome, CliPlanReq,
    CliRamAction, CliRamCleanReq, CliRamListReq, CliRamStatus, CliSkillReq, CliStatusFilter,
    CliStatusReq,
};
use super::json::{obj, JsonVal};
use super::toon;

const RENAMED: &[(&str, &str, &str)] =
    &[("dev free-disk-space", "-v", "-v was renamed; use --verbose")];

pub fn argv() -> Vec<String> {
    std::env::args().collect()
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum RawCategory {
    Projects,
    Extras,
    Worktrees,
    Temp,
    Logs,
    AgentData,
    Apps,
    Xcode,
    Android,
    Emulators,
    PackageCaches,
    Docker,
    Snapshots,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum RawField {
    Id,
    Size,
    Path,
    Status,
    Category,
    Tier,
    Volume,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum RawStatusFilter {
    Safe,
    Global,
    Blocked,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum RawHookKind {
    SessionStart,
    Enospc,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum RawAgent {
    Claude,
    Codex,
    Opencode,
    Gemini,
    Cursor,
    Aider,
    Copilot,
}

#[derive(Parser)]
#[command(
    name = "dev",
    disable_version_flag = true,
    about = "dev — find and delete build artifacts, caches, temp files, logs, stale worktrees and emulators.\nWith no command: disk status (agents: see `dev agent`).",
    after_help = "Examples:\n  dev                       # disk status + next steps\n  dev free                  # free memory now, choose on a screen what to delete from the disk\n  dev free-disk-space ~/projects      # interactive tree, then delete\n  dev free-ram-space        # memory that can be freed\n  dev ui                    # all of it on one screen\n  dev agent plan            # TOON list for AI agents\n  dev install --agent claude,codex,opencode --yes"
)]
pub(super) struct RawCli {
    #[command(subcommand)]
    pub(super) command: Option<RawCommands>,
}

#[derive(Subcommand)]
pub(super) enum RawCommands {
    #[command(
        about = "Free safe memory now and ask on a screen before anything is deleted from the disk",
        after_help = "Disk items are deleted only after a yes; no flag skips the question. Without a terminal they are only listed.\nNever touches work in progress, apps or shared caches.\n\nExamples:\n  dev free                    # projects under . + home-wide leftovers + idle processes\n  dev free --dry-run          # show it, free nothing\n  dev free ~/projects --only projects,worktrees"
    )]
    Free(RawFreeArgs),
    #[command(
        about = "Find and delete build artifacts, caches, temp files, logs, stale worktrees and emulators (interactive)",
        after_help = "Examples:\n  dev free-disk-space\n  dev free-disk-space ~/projects --dry-run\n  dev free-disk-space --only projects,worktrees --yes\n  dev free-disk-space --log            # what the last run deleted"
    )]
    FreeDiskSpace(RawFreeDiskSpaceArgs),
    #[command(
        about = "Find and free memory held by leftover processes, idle agent sessions, daemons, models and apps (TOON output, never prompts)",
        after_help = "Examples:\n  dev free-ram-space                    # what can be freed, with ids\n  dev free-ram-space clean --safe       # free every safe item\n  dev free-ram-space clean <id>...      # free chosen items\n  dev free-ram-space startup list       # what starts at login\n  dev free-ram-space mcp list           # MCP servers, their copies and memory\n  dev free-ram-space history            # what filled memory before"
    )]
    FreeRamSpace(RawRamArgs),
    #[command(
        about = "Open one full-screen view to free disk and memory and to switch startup items and MCP servers",
        after_help = "Needs a terminal. Agents: see `dev agent` and `dev free`.\n\nExamples:\n  dev ui\n  dev ui ~/projects      # where the Disk tab looks for projects"
    )]
    Ui {
        #[arg(help = "Folders to search for projects (default: the current one)")]
        paths: Vec<PathBuf>,
        #[arg(
            long,
            value_enum,
            value_delimiter = ',',
            help = "Show only these categories in the Disk tab"
        )]
        only: Vec<RawCategory>,
    },
    #[command(about = "AI-agent interface: status, plan, clean (TOON output, never prompts)")]
    Agent(RawAgentArgs),
    #[command(about = "Show or change settings (disk thresholds, plan limits)")]
    Config(RawConfigArgs),
    #[command(about = "Set up AI agents: session hook + a short instructions block")]
    Install(RawInstallArgs),
}

#[derive(Args)]
pub(super) struct RawFreeArgs {
    #[arg(help = "Folders to search for projects (default: the current one)")]
    pub(super) paths: Vec<PathBuf>,
    #[arg(short = 'n', long, help = "Show what would be freed and free nothing")]
    pub(super) dry_run: bool,
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        conflicts_with = "skip",
        help = "Free only these disk categories (memory is always freed)"
    )]
    pub(super) only: Vec<RawCategory>,
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        help = "Leave these disk categories alone"
    )]
    pub(super) skip: Vec<RawCategory>,
    #[arg(long, default_value_t = 20, help = "Rows to print")]
    pub(super) limit: usize,
}

#[derive(Args)]
pub(super) struct RawFreeDiskSpaceArgs {
    pub(super) paths: Vec<PathBuf>,
    #[arg(short = 'n', long)]
    pub(super) dry_run: bool,
    #[arg(short = 'y', long)]
    pub(super) yes: bool,
    #[arg(long)]
    pub(super) all: bool,
    #[arg(long, value_enum, value_delimiter = ',', conflicts_with = "skip")]
    pub(super) only: Vec<RawCategory>,
    #[arg(long, value_enum, value_delimiter = ',')]
    pub(super) skip: Vec<RawCategory>,
    #[arg(long, default_value_t = 3)]
    pub(super) tmp_age: u64,
    #[arg(long)]
    pub(super) verbose: bool,
    #[arg(long, conflicts_with_all = ["dry_run", "yes", "all"])]
    pub(super) log: bool,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  dev agent              # disk status per volume\n  dev agent plan         # what can be cleaned, with ids\n  dev agent clean --safe # delete every safe item"
)]
pub(super) struct RawAgentArgs {
    #[command(subcommand)]
    pub(super) cmd: Option<RawAgentCmd>,
}

#[derive(Subcommand)]
pub(super) enum RawAgentCmd {
    #[command(
        about = "Free space per volume (ok / warn / critical). Default when no subcommand.",
        after_help = "Examples:\n  dev agent status\n  dev agent status --warn 50GB"
    )]
    Status(RawStatusArgs),
    #[command(
        about = "List what can be cleaned, each with an id and a status (safe | global | blocked)",
        after_help = "Examples:\n  dev agent plan\n  dev agent plan ~/projects --only projects,worktrees\n  dev agent plan --status blocked --fields id,size,path,status,category"
    )]
    Plan(RawPlanArgs),
    #[command(
        about = "Delete items from the last plan by id, or every safe item with --safe",
        after_help = "Examples:\n  dev agent clean kpqwhmzt abcdefgh\n  dev agent clean --safe\n  dev agent clean --safe --path ~/projects/app --dry-run"
    )]
    Clean(RawCleanArgs),
    #[command(
        about = "Print SKILL.md (generated from the same guidance as the home view)",
        after_help = "Examples:\n  dev agent skill > skills/dev/SKILL.md\n  dev agent skill --check skills/dev/SKILL.md"
    )]
    Skill(RawSkillArgs),
    #[command(
        about = "Entry points for agent hooks installed by `dev install`",
        after_help = "Examples:\n  dev agent hook session-start\n  echo '{\"hook_event_name\":\"PostToolUseFailure\",\"error\":\"No space left on device\"}' | dev agent hook enospc"
    )]
    Hook(RawHookArgs),
}

#[derive(Args, Default)]
pub(super) struct RawStatusArgs {
    #[arg(long, value_parser = parse_size_arg)]
    pub(super) warn: Option<u64>,
    #[arg(long, value_parser = parse_size_arg)]
    pub(super) critical: Option<u64>,
}

#[derive(Args)]
pub(super) struct RawPlanArgs {
    pub(super) paths: Vec<PathBuf>,
    #[arg(long, value_enum, value_delimiter = ',', conflicts_with = "skip")]
    pub(super) only: Vec<RawCategory>,
    #[arg(long, value_enum, value_delimiter = ',')]
    pub(super) skip: Vec<RawCategory>,
    #[arg(long)]
    pub(super) limit: Option<usize>,
    #[arg(long, value_enum, value_delimiter = ',')]
    pub(super) fields: Vec<RawField>,
    #[arg(long, value_enum, value_delimiter = ',')]
    pub(super) status: Vec<RawStatusFilter>,
    #[arg(long)]
    pub(super) full: bool,
    #[arg(long, default_value_t = 3)]
    pub(super) tmp_age: u64,
    #[arg(long, value_parser = parse_size_arg)]
    pub(super) warn: Option<u64>,
    #[arg(long, value_parser = parse_size_arg)]
    pub(super) critical: Option<u64>,
}

#[derive(Args)]
pub(super) struct RawCleanArgs {
    pub(super) ids: Vec<String>,
    #[arg(long, conflicts_with = "ids")]
    pub(super) safe: bool,
    #[arg(long, requires = "safe")]
    pub(super) path: Vec<PathBuf>,
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        requires = "safe",
        conflicts_with = "skip"
    )]
    pub(super) only: Vec<RawCategory>,
    #[arg(long, value_enum, value_delimiter = ',', requires = "safe")]
    pub(super) skip: Vec<RawCategory>,
    #[arg(long)]
    pub(super) global: bool,
    #[arg(short = 'n', long)]
    pub(super) dry_run: bool,
}

#[derive(Args)]
pub(super) struct RawSkillArgs {
    #[arg(long, value_name = "FILE")]
    pub(super) check: Option<PathBuf>,
}

#[derive(Args)]
pub(super) struct RawHookArgs {
    pub(super) kind: RawHookKind,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  dev config\n  dev config set disk.warn_free 30GB\n  dev config unset disk.warn_free"
)]
pub(super) struct RawConfigArgs {
    #[command(subcommand)]
    pub(super) cmd: Option<RawConfigCmd>,
}

#[derive(Subcommand)]
pub(super) enum RawConfigCmd {
    List,
    #[command(after_help = "Example:\n  dev config get disk.warn_free")]
    Get {
        key: String,
    },
    #[command(
        after_help = "Examples:\n  dev config set disk.warn_free 30GB\n  dev config set disk.warn_pct 10%\n  dev config set plan.limit 100"
    )]
    Set {
        key: String,
        value: String,
    },
    #[command(after_help = "Example:\n  dev config unset disk.warn_free")]
    Unset {
        key: String,
    },
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  dev install                                   # pick agents interactively\n  dev install --agent claude,codex,opencode --yes\n  dev install --agent claude --dry-run\n  dev install --uninstall --agent claude,codex,opencode --yes"
)]
pub(super) struct RawInstallArgs {
    #[arg(long, value_enum, value_delimiter = ',')]
    pub(super) agent: Vec<RawAgent>,
    #[arg(short = 'y', long)]
    pub(super) yes: bool,
    #[arg(short = 'n', long)]
    pub(super) dry_run: bool,
    #[arg(long)]
    pub(super) uninstall: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum RawRamStatus {
    Safe,
    Ask,
    Blocked,
}

#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub(super) struct RawRamArgs {
    #[command(subcommand)]
    pub(super) cmd: Option<RawRamCmd>,
    #[arg(long, value_enum, value_delimiter = ',')]
    pub(super) status: Vec<RawRamStatus>,
    #[arg(long, default_value_t = 40)]
    pub(super) limit: usize,
}

#[derive(Subcommand)]
pub(super) enum RawRamCmd {
    #[command(
        about = "Free items by id, or every safe item with --safe",
        after_help = "Examples:\n  dev free-ram-space clean --safe\n  dev free-ram-space clean kpqwhmzt abcdefgh\n  dev free-ram-space clean --safe --dry-run"
    )]
    Clean(RawRamCleanArgs),
    #[command(about = "List what starts at login, or switch one item off and on (macOS)")]
    Startup {
        #[command(subcommand)]
        cmd: RawStartupCmd,
    },
    #[command(
        about = "List the MCP servers of Claude, Codex, Gemini and opencode, or switch one off and on",
        after_help = "Examples:\n  dev free-ram-space mcp list --calls-days 3\n  dev free-ram-space mcp disable firebase\n  dev free-ram-space mcp enable firebase --project ~/projects/app"
    )]
    Mcp {
        #[command(subcommand)]
        cmd: RawMcpCmd,
    },
    #[command(about = "Show which programs filled memory, from the low-memory reports of macOS")]
    History {
        #[arg(long, default_value_t = 7, value_parser = clap::value_parser!(u64).range(1..=365))]
        days: u64,
        #[arg(long, default_value_t = 15)]
        limit: usize,
    },
}

#[derive(Subcommand)]
pub(super) enum RawStartupCmd {
    List,
    Disable { name: String },
    Enable { name: String },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum RawMcpTool {
    Claude,
    Codex,
    Gemini,
    Opencode,
}

#[derive(Args)]
pub(super) struct RawMcpSwitchArgs {
    pub(super) name: String,
    #[arg(long, help = "Switch it only in this project")]
    pub(super) project: Option<PathBuf>,
    #[arg(long = "tool", value_enum, value_delimiter = ',')]
    pub(super) tools: Vec<RawMcpTool>,
}

#[derive(Subcommand)]
pub(super) enum RawMcpCmd {
    List {
        #[arg(long, help = "Also count the calls Claude made in this many days (reads every transcript)", value_parser = clap::value_parser!(u64).range(1..=365))]
        calls_days: Option<u64>,
    },
    Disable(RawMcpSwitchArgs),
    Enable(RawMcpSwitchArgs),
}

#[derive(Args)]
pub(super) struct RawRamCleanArgs {
    pub(super) ids: Vec<String>,
    #[arg(long, conflicts_with = "ids")]
    pub(super) safe: bool,
    #[arg(short = 'n', long)]
    pub(super) dry_run: bool,
}

pub fn parse_argv(argv: &[String]) -> CliParseOutcome {
    if argv.len() == 2 && matches!(argv[1].as_str(), "-v" | "-V" | "--version") {
        return CliParseOutcome::Version;
    }
    match RawCli::try_parse_from(argv) {
        Ok(raw) => CliParseOutcome::Action(raw.into()),
        Err(err) => match err.kind() {
            ErrorKind::DisplayHelp
            | ErrorKind::DisplayVersion
            | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                CliParseOutcome::HelpPrinted(err.render().to_string())
            }
            _ => CliParseOutcome::UsageError(render_parse_error(&err, argv, &RawCli::command())),
        },
    }
}

fn ctx_strings(err: &clap::Error, kind: ContextKind) -> Vec<String> {
    match err.get(kind) {
        Some(ContextValue::String(s)) => vec![s.clone()],
        Some(ContextValue::Strings(v)) => v.clone(),
        _ => Vec::new(),
    }
}

fn describe_error_kind(err: &clap::Error, path: &str, help: &mut Vec<String>) -> String {
    let invalid = ctx_strings(err, ContextKind::InvalidArg);
    match err.kind() {
        ErrorKind::UnknownArgument => {
            let token = invalid
                .first()
                .map(|s| s.split_whitespace().next().unwrap_or(s).to_string())
                .unwrap_or_default();
            if let Some((_, _, hint)) = RENAMED
                .iter()
                .find(|(p, old, _)| *p == path && *old == token)
            {
                help.push((*hint).to_string());
            }
            if token == "--version" || token == "-V" {
                help.push("the version flag works only alone: `dev --version`".into());
            }
            if token.starts_with('-') {
                format!("unknown flag {token} for `{path}`")
            } else {
                format!("unexpected argument `{token}` for `{path}`")
            }
        }
        ErrorKind::MissingRequiredArgument => {
            format!(
                "missing required argument(s) for `{path}`: {}",
                invalid.join(", ")
            )
        }
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            let value = ctx_strings(err, ContextKind::InvalidValue).join(", ");
            let valid = ctx_strings(err, ContextKind::ValidValue);
            if !valid.is_empty() {
                help.push(format!(
                    "valid values for {}: {}",
                    invalid.join(", "),
                    valid.join(", ")
                ));
            }
            match err.kind() {
                ErrorKind::ValueValidation => first_line(err),
                _ => format!("invalid value `{value}` for {}", invalid.join(", ")),
            }
        }
        ErrorKind::InvalidSubcommand => {
            let sub = ctx_strings(err, ContextKind::InvalidSubcommand).join(", ");
            format!("unknown subcommand `{sub}` for `{path}`")
        }
        _ => first_line(err),
    }
}

fn render_parse_error(err: &clap::Error, argv: &[String], root: &Command) -> String {
    let (path, cmd) = subcommand_in_play(root, argv);
    let flags = valid_flags(&cmd);
    let mut help: Vec<String> = Vec::new();
    let msg = describe_error_kind(err, &path, &mut help);
    if !flags.is_empty() {
        help.push(format!(
            "valid flags for `{path}`: {} (--help always allowed)",
            flags.join(", ")
        ));
    }
    let subs: Vec<String> = cmd
        .get_subcommands()
        .map(|s| s.get_name().to_string())
        .filter(|n| n != "help")
        .collect();
    if !subs.is_empty() {
        help.push(format!("subcommands: {}", subs.join(", ")));
    }
    if let Some(u) = usage(&cmd, &path) {
        help.push(u);
    }
    let mut fields = vec![("error".to_string(), JsonVal::from(msg))];
    if !help.is_empty() {
        fields.push(("help".to_string(), JsonVal::from(help)));
    }
    toon::encode(&obj(fields))
}

fn first_line(err: &clap::Error) -> String {
    let text = err.render().to_string();
    text.lines()
        .next()
        .unwrap_or("invalid arguments")
        .trim_start_matches("error: ")
        .replace('\'', "`")
}

fn subcommand_in_play(root: &Command, argv: &[String]) -> (String, Command) {
    let mut cmd = root.clone();
    let mut path = vec!["dev".to_string()];
    for arg in argv.iter().skip(1) {
        if arg.starts_with('-') {
            continue;
        }
        let next = cmd
            .get_subcommands()
            .find(|s| s.get_name() == arg || s.get_all_aliases().any(|al| al == arg))
            .cloned();
        match next {
            Some(s) => {
                path.push(s.get_name().to_string());
                cmd = s;
            }
            None => break,
        }
    }
    (path.join(" "), cmd)
}

fn valid_flags(cmd: &Command) -> Vec<String> {
    cmd.get_arguments()
        .filter(|a| !a.is_positional() && a.get_id() != "help")
        .map(|a| match (a.get_long(), a.get_short()) {
            (Some(l), Some(s)) => format!("--{l}/-{s}"),
            (Some(l), None) => format!("--{l}"),
            (None, Some(s)) => format!("-{s}"),
            (None, None) => a.get_id().to_string(),
        })
        .collect()
}

fn usage(cmd: &Command, path: &str) -> Option<String> {
    let mut c = cmd.clone().bin_name(path);
    let u = c.render_usage().to_string();
    let u = u.trim_start_matches("Usage: ").trim();
    (!u.is_empty()).then(|| format!("usage: {u}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn parse_err(args: &[&str]) -> String {
        let argv: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        match parse_argv(&argv) {
            CliParseOutcome::UsageError(doc) => doc,
            other => panic!("expected UsageError, got {other:?}"),
        }
    }

    #[test]
    fn cli_command_tree_is_well_formed() {
        RawCli::command().debug_assert();
    }

    #[test]
    fn unknown_flag_lists_valid_flags_and_rename_hints() {
        let doc = parse_err(&["dev", "agent", "plan", "--stat", "x"]);
        assert!(doc.contains("error: unknown flag --stat for `dev agent plan`"));
        assert!(doc.contains("--status"));
        assert!(doc.contains("--help always allowed"));
        assert!(parse_err(&["dev", "free-disk-space", "-v"]).contains("use --verbose"));
        assert!(!parse_err(&["dev", "-v", "x"]).contains("renamed"));
        assert!(parse_err(&["dev", "agent", "--version"]).contains("works only alone"));
    }

    #[test]
    fn missing_and_extra_positionals_and_invalid_enum_values_are_explained() {
        let d = parse_err(&["dev", "config", "get"]);
        assert!(d.contains("missing required argument(s) for `dev config get`: <KEY>"));
        assert!(parse_err(&["dev", "config", "get", "k", "extra"])
            .contains("unexpected argument `extra`"));
        assert!(parse_err(&["dev", "agent", "plan", "--fields", "foo"]).contains("valid values"));
        assert!(parse_err(&["dev", "agent", "hook", "bogus"]).contains("session-start"));
        assert_eq!(
            parse_argv(&["dev".into(), "--version".into()]),
            CliParseOutcome::Version
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]

        #[test]
        fn unknown_flags_across_subcommands_always_emit_structured_toon_errors(
            sub_idx in 0usize..6,
            flag_name in "[a-z]{4,10}",
        ) {
            let prefix: &[&str] = match sub_idx {
                0 => &["dev"],
                1 => &["dev", "free-disk-space"],
                2 => &["dev", "agent", "status"],
                3 => &["dev", "agent", "plan"],
                4 => &["dev", "agent", "clean"],
                _ => &["dev", "install"],
            };
            let bogus = format!("--zz-{flag_name}");
            let mut argv: Vec<String> = prefix.iter().map(|s| (*s).to_string()).collect();
            argv.push(bogus.clone());
            match parse_argv(&argv) {
                CliParseOutcome::UsageError(doc) => {
                    let expected_path = prefix.join(" ");
                    prop_assert!(
                        doc.contains(&format!("error: unknown flag {bogus} for `{expected_path}`")),
                        "{doc}"
                    );
                    let is_json = doc.trim_start().starts_with('{');
                    prop_assert!(!is_json);
                }
                other => prop_assert!(false, "expected UsageError, got {other:?}"),
            }
        }
    }
}
