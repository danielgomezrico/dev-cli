use std::path::PathBuf;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Args, Command, CommandFactory, Parser, Subcommand, ValueEnum};

use super::cli_types::parse_size_arg;
pub use super::cli_types::{
    CliAction, CliAgent, CliCategory, CliCleanReq, CliConfigAction, CliField, CliFreeDiskSpaceReq,
    CliHookKind, CliInstallReq, CliParseOutcome, CliPlanReq, CliSkillReq, CliStatusFilter,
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
enum RawCategory {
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

impl From<RawCategory> for CliCategory {
    fn from(r: RawCategory) -> Self {
        match r {
            RawCategory::Projects => Self::Projects,
            RawCategory::Extras => Self::Extras,
            RawCategory::Worktrees => Self::Worktrees,
            RawCategory::Temp => Self::Temp,
            RawCategory::Logs => Self::Logs,
            RawCategory::AgentData => Self::AgentData,
            RawCategory::Apps => Self::Apps,
            RawCategory::Xcode => Self::Xcode,
            RawCategory::Android => Self::Android,
            RawCategory::Emulators => Self::Emulators,
            RawCategory::PackageCaches => Self::PackageCaches,
            RawCategory::Docker => Self::Docker,
            RawCategory::Snapshots => Self::Snapshots,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum RawField {
    Id,
    Size,
    Path,
    Status,
    Category,
    Tier,
    Volume,
}

impl From<RawField> for CliField {
    fn from(r: RawField) -> Self {
        match r {
            RawField::Id => Self::Id,
            RawField::Size => Self::Size,
            RawField::Path => Self::Path,
            RawField::Status => Self::Status,
            RawField::Category => Self::Category,
            RawField::Tier => Self::Tier,
            RawField::Volume => Self::Volume,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum RawStatusFilter {
    Safe,
    Global,
    Blocked,
}

impl From<RawStatusFilter> for CliStatusFilter {
    fn from(r: RawStatusFilter) -> Self {
        match r {
            RawStatusFilter::Safe => Self::Safe,
            RawStatusFilter::Global => Self::Global,
            RawStatusFilter::Blocked => Self::Blocked,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum RawHookKind {
    SessionStart,
    Enospc,
}

impl From<RawHookKind> for CliHookKind {
    fn from(r: RawHookKind) -> Self {
        match r {
            RawHookKind::SessionStart => Self::SessionStart,
            RawHookKind::Enospc => Self::Enospc,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum RawAgent {
    Claude,
    Codex,
    Opencode,
    Gemini,
    Cursor,
    Aider,
    Copilot,
}

impl From<RawAgent> for CliAgent {
    fn from(r: RawAgent) -> Self {
        match r {
            RawAgent::Claude => Self::Claude,
            RawAgent::Codex => Self::Codex,
            RawAgent::Opencode => Self::Opencode,
            RawAgent::Gemini => Self::Gemini,
            RawAgent::Cursor => Self::Cursor,
            RawAgent::Aider => Self::Aider,
            RawAgent::Copilot => Self::Copilot,
        }
    }
}

#[derive(Parser)]
#[command(
    name = "dev",
    disable_version_flag = true,
    about = "dev — find and delete build artifacts, caches, temp files, logs, stale worktrees and emulators.\nWith no command: disk status (agents: see `dev agent`).",
    after_help = "Examples:\n  dev                       # disk status + next steps\n  dev free-disk-space ~/projects      # interactive tree, then delete\n  dev agent plan            # TOON list for AI agents\n  dev install --agent claude,codex,opencode --yes"
)]
struct RawCli {
    #[command(subcommand)]
    command: Option<RawCommands>,
}

#[derive(Subcommand)]
enum RawCommands {
    #[command(
        about = "Find and delete build artifacts, caches, temp files, logs, stale worktrees and emulators (interactive)",
        after_help = "Examples:\n  dev free-disk-space\n  dev free-disk-space ~/projects --dry-run\n  dev free-disk-space --only projects,worktrees --yes\n  dev free-disk-space --log            # what the last run deleted"
    )]
    FreeDiskSpace(RawFreeDiskSpaceArgs),
    #[command(about = "AI-agent interface: status, plan, clean (TOON output, never prompts)")]
    Agent(RawAgentArgs),
    #[command(about = "Show or change settings (disk thresholds, plan limits)")]
    Config(RawConfigArgs),
    #[command(about = "Set up AI agents: session hook + a short instructions block")]
    Install(RawInstallArgs),
}

#[derive(Args)]
struct RawFreeDiskSpaceArgs {
    paths: Vec<PathBuf>,
    #[arg(short = 'n', long)]
    dry_run: bool,
    #[arg(short = 'y', long)]
    yes: bool,
    #[arg(long)]
    all: bool,
    #[arg(long, value_enum, value_delimiter = ',', conflicts_with = "skip")]
    only: Vec<RawCategory>,
    #[arg(long, value_enum, value_delimiter = ',')]
    skip: Vec<RawCategory>,
    #[arg(long, default_value_t = 3)]
    tmp_age: u64,
    #[arg(long)]
    verbose: bool,
    #[arg(long, conflicts_with_all = ["dry_run", "yes", "all"])]
    log: bool,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  dev agent              # disk status per volume\n  dev agent plan         # what can be cleaned, with ids\n  dev agent clean --safe # delete every safe item"
)]
struct RawAgentArgs {
    #[command(subcommand)]
    cmd: Option<RawAgentCmd>,
}

#[derive(Subcommand)]
enum RawAgentCmd {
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
struct RawStatusArgs {
    #[arg(long, value_parser = parse_size_arg)]
    warn: Option<u64>,
    #[arg(long, value_parser = parse_size_arg)]
    critical: Option<u64>,
}

#[derive(Args)]
struct RawPlanArgs {
    paths: Vec<PathBuf>,
    #[arg(long, value_enum, value_delimiter = ',', conflicts_with = "skip")]
    only: Vec<RawCategory>,
    #[arg(long, value_enum, value_delimiter = ',')]
    skip: Vec<RawCategory>,
    #[arg(long)]
    limit: Option<usize>,
    #[arg(long, value_enum, value_delimiter = ',')]
    fields: Vec<RawField>,
    #[arg(long, value_enum, value_delimiter = ',')]
    status: Vec<RawStatusFilter>,
    #[arg(long)]
    full: bool,
    #[arg(long, default_value_t = 3)]
    tmp_age: u64,
    #[arg(long, value_parser = parse_size_arg)]
    warn: Option<u64>,
    #[arg(long, value_parser = parse_size_arg)]
    critical: Option<u64>,
}

#[derive(Args)]
struct RawCleanArgs {
    ids: Vec<String>,
    #[arg(long, conflicts_with = "ids")]
    safe: bool,
    #[arg(long, requires = "safe")]
    path: Vec<PathBuf>,
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        requires = "safe",
        conflicts_with = "skip"
    )]
    only: Vec<RawCategory>,
    #[arg(long, value_enum, value_delimiter = ',', requires = "safe")]
    skip: Vec<RawCategory>,
    #[arg(long)]
    global: bool,
    #[arg(short = 'n', long)]
    dry_run: bool,
}

#[derive(Args)]
struct RawSkillArgs {
    #[arg(long, value_name = "FILE")]
    check: Option<PathBuf>,
}

#[derive(Args)]
struct RawHookArgs {
    kind: RawHookKind,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  dev config\n  dev config set disk.warn_free 30GB\n  dev config unset disk.warn_free"
)]
struct RawConfigArgs {
    #[command(subcommand)]
    cmd: Option<RawConfigCmd>,
}

#[derive(Subcommand)]
enum RawConfigCmd {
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
struct RawInstallArgs {
    #[arg(long, value_enum, value_delimiter = ',')]
    agent: Vec<RawAgent>,
    #[arg(short = 'y', long)]
    yes: bool,
    #[arg(short = 'n', long)]
    dry_run: bool,
    #[arg(long)]
    uninstall: bool,
}

pub fn parse_argv(argv: &[String]) -> CliParseOutcome {
    if argv.len() == 2 && matches!(argv[1].as_str(), "-v" | "-V" | "--version") {
        return CliParseOutcome::Version;
    }
    match RawCli::try_parse_from(argv) {
        Ok(raw) => CliParseOutcome::Action(into_action(raw)),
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

fn into_action(raw: RawCli) -> CliAction {
    match raw.command {
        None => CliAction::AgentStatus(CliStatusReq {
            warn: None,
            critical: None,
            identify: true,
        }),
        Some(RawCommands::FreeDiskSpace(p)) => CliAction::FreeDiskSpace(CliFreeDiskSpaceReq {
            paths: p.paths,
            dry_run: p.dry_run,
            yes: p.yes,
            all: p.all,
            only: p.only.into_iter().map(Into::into).collect(),
            skip: p.skip.into_iter().map(Into::into).collect(),
            tmp_age: p.tmp_age,
            verbose: p.verbose,
            log: p.log,
        }),
        Some(RawCommands::Agent(a)) => into_agent_action(a),
        Some(RawCommands::Config(c)) => {
            let act = match c.cmd {
                None | Some(RawConfigCmd::List) => CliConfigAction::List,
                Some(RawConfigCmd::Get { key }) => CliConfigAction::Get { key },
                Some(RawConfigCmd::Set { key, value }) => CliConfigAction::Set { key, value },
                Some(RawConfigCmd::Unset { key }) => CliConfigAction::Unset { key },
            };
            CliAction::Config(act)
        }
        Some(RawCommands::Install(i)) => CliAction::Install(CliInstallReq {
            agent: i.agent.into_iter().map(Into::into).collect(),
            yes: i.yes,
            dry_run: i.dry_run,
            uninstall: i.uninstall,
        }),
    }
}

fn into_agent_action(a: RawAgentArgs) -> CliAction {
    match a.cmd {
        None => CliAction::AgentStatus(CliStatusReq {
            warn: None,
            critical: None,
            identify: false,
        }),
        Some(RawAgentCmd::Status(s)) => CliAction::AgentStatus(CliStatusReq {
            warn: s.warn,
            critical: s.critical,
            identify: false,
        }),
        Some(RawAgentCmd::Plan(p)) => CliAction::AgentPlan(CliPlanReq {
            paths: p.paths,
            only: p.only.into_iter().map(Into::into).collect(),
            skip: p.skip.into_iter().map(Into::into).collect(),
            limit: p.limit,
            fields: p.fields.into_iter().map(Into::into).collect(),
            status: p.status.into_iter().map(Into::into).collect(),
            full: p.full,
            tmp_age: p.tmp_age,
            warn: p.warn,
            critical: p.critical,
        }),
        Some(RawAgentCmd::Clean(c)) => CliAction::AgentClean(CliCleanReq {
            ids: c.ids,
            safe: c.safe,
            path: c.path,
            only: c.only.into_iter().map(Into::into).collect(),
            skip: c.skip.into_iter().map(Into::into).collect(),
            global: c.global,
            dry_run: c.dry_run,
        }),
        Some(RawAgentCmd::Skill(s)) => CliAction::AgentSkill(CliSkillReq { check: s.check }),
        Some(RawAgentCmd::Hook(h)) => CliAction::AgentHook(h.kind.into()),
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
