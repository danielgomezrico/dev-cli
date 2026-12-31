use super::cli::{
    RawAgent, RawAgentArgs, RawAgentCmd, RawCategory, RawCli, RawCommands, RawConfigCmd, RawField,
    RawHookKind, RawMcpCmd, RawMcpSwitchArgs, RawMcpTool, RawRamArgs, RawRamCmd, RawRamStatus,
    RawStartupCmd, RawStatusFilter,
};
use super::cli_types::{
    CliAction, CliAgent, CliCategory, CliCleanReq, CliConfigAction, CliField, CliFreeDiskSpaceReq,
    CliFreeReq, CliHookKind, CliInstallReq, CliMcpReq, CliMcpTool, CliPlanReq, CliRamAction,
    CliRamCleanReq, CliRamListReq, CliRamStatus, CliSkillReq, CliStatusFilter, CliStatusReq,
    CliUiReq,
};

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

impl From<RawStatusFilter> for CliStatusFilter {
    fn from(r: RawStatusFilter) -> Self {
        match r {
            RawStatusFilter::Safe => Self::Safe,
            RawStatusFilter::Global => Self::Global,
            RawStatusFilter::Blocked => Self::Blocked,
        }
    }
}

impl From<RawHookKind> for CliHookKind {
    fn from(r: RawHookKind) -> Self {
        match r {
            RawHookKind::SessionStart => Self::SessionStart,
            RawHookKind::Enospc => Self::Enospc,
        }
    }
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

impl From<RawCli> for CliAction {
    fn from(raw: RawCli) -> Self {
        match raw.command {
            None => CliAction::AgentStatus(CliStatusReq {
                warn: None,
                critical: None,
                identify: true,
            }),
            Some(RawCommands::Ui { paths, only }) => CliAction::Ui(CliUiReq {
                paths,
                only: only.into_iter().map(Into::into).collect(),
            }),
            Some(RawCommands::Free(f)) => CliAction::Free(CliFreeReq {
                paths: f.paths,
                only: f.only.into_iter().map(Into::into).collect(),
                skip: f.skip.into_iter().map(Into::into).collect(),
                limit: f.limit,
                dry_run: f.dry_run,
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
            Some(RawCommands::FreeRamSpace(r)) => CliAction::Ram(r.into()),
            Some(RawCommands::Agent(a)) => a.into(),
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
}

impl From<RawAgentArgs> for CliAction {
    fn from(a: RawAgentArgs) -> Self {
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
}

impl From<RawRamStatus> for CliRamStatus {
    fn from(r: RawRamStatus) -> Self {
        match r {
            RawRamStatus::Safe => Self::Safe,
            RawRamStatus::Ask => Self::Ask,
            RawRamStatus::Blocked => Self::Blocked,
        }
    }
}

impl From<RawMcpSwitchArgs> for CliMcpReq {
    fn from(raw: RawMcpSwitchArgs) -> Self {
        Self {
            name: raw.name,
            project: raw.project,
            tools: raw
                .tools
                .into_iter()
                .map(|t| match t {
                    RawMcpTool::Claude => CliMcpTool::Claude,
                    RawMcpTool::Codex => CliMcpTool::Codex,
                    RawMcpTool::Gemini => CliMcpTool::Gemini,
                    RawMcpTool::Opencode => CliMcpTool::Opencode,
                })
                .collect(),
        }
    }
}

impl From<RawRamArgs> for CliRamAction {
    fn from(raw: RawRamArgs) -> Self {
        match raw.cmd {
            None => CliRamAction::List(CliRamListReq {
                status: raw.status.into_iter().map(Into::into).collect(),
                limit: raw.limit,
            }),
            Some(RawRamCmd::Clean(c)) => CliRamAction::Clean(CliRamCleanReq {
                ids: c.ids,
                safe: c.safe,
                dry_run: c.dry_run,
            }),
            Some(RawRamCmd::History { days, limit }) => CliRamAction::History { days, limit },
            Some(RawRamCmd::Startup { cmd }) => match cmd {
                RawStartupCmd::List => CliRamAction::StartupList,
                RawStartupCmd::Disable { name } => CliRamAction::Startup { name, on: false },
                RawStartupCmd::Enable { name } => CliRamAction::Startup { name, on: true },
            },
            Some(RawRamCmd::Mcp { cmd }) => match cmd {
                RawMcpCmd::List { calls_days } => CliRamAction::McpList { calls_days },
                RawMcpCmd::Disable(raw) => CliRamAction::Mcp {
                    req: raw.into(),
                    on: false,
                },
                RawMcpCmd::Enable(raw) => CliRamAction::Mcp {
                    req: raw.into(),
                    on: true,
                },
            },
        }
    }
}
