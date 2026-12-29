use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliCategory {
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliField {
    Id,
    Size,
    Path,
    Status,
    Category,
    Tier,
    Volume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliStatusFilter {
    Safe,
    Global,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliHookKind {
    SessionStart,
    Enospc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliAgent {
    Claude,
    Codex,
    Opencode,
    Gemini,
    Cursor,
    Aider,
    Copilot,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliPurgeReq {
    pub paths: Vec<PathBuf>,
    pub dry_run: bool,
    pub yes: bool,
    pub all: bool,
    pub only: Vec<CliCategory>,
    pub skip: Vec<CliCategory>,
    pub tmp_age: u64,
    pub verbose: bool,
    pub log: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliStatusReq {
    pub warn: Option<u64>,
    pub critical: Option<u64>,
    pub identify: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliPlanReq {
    pub paths: Vec<PathBuf>,
    pub only: Vec<CliCategory>,
    pub skip: Vec<CliCategory>,
    pub limit: Option<usize>,
    pub fields: Vec<CliField>,
    pub status: Vec<CliStatusFilter>,
    pub full: bool,
    pub tmp_age: u64,
    pub warn: Option<u64>,
    pub critical: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliCleanReq {
    pub ids: Vec<String>,
    pub safe: bool,
    pub path: Vec<PathBuf>,
    pub only: Vec<CliCategory>,
    pub skip: Vec<CliCategory>,
    pub global: bool,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliSkillReq {
    pub check: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliConfigAction {
    List,
    Get { key: String },
    Set { key: String, value: String },
    Unset { key: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliInstallReq {
    pub agent: Vec<CliAgent>,
    pub yes: bool,
    pub dry_run: bool,
    pub uninstall: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Purge(CliPurgeReq),
    AgentStatus(CliStatusReq),
    AgentPlan(CliPlanReq),
    AgentClean(CliCleanReq),
    AgentSkill(CliSkillReq),
    AgentHook(CliHookKind),
    Config(CliConfigAction),
    Install(CliInstallReq),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliParseOutcome {
    Version,
    HelpPrinted(String),
    UsageError(String),
    Action(CliAction),
}
