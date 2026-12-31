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
    Snapshots,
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
pub struct CliFreeDiskSpaceReq {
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
pub struct CliFreeReq {
    pub paths: Vec<PathBuf>,
    pub only: Vec<CliCategory>,
    pub skip: Vec<CliCategory>,
    pub limit: usize,
    pub dry_run: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliRamStatus {
    Safe,
    Ask,
    Blocked,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliRamListReq {
    pub status: Vec<CliRamStatus>,
    pub limit: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliRamCleanReq {
    pub ids: Vec<String>,
    pub safe: bool,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliMcpTool {
    Claude,
    Codex,
    Gemini,
    Opencode,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliMcpReq {
    pub name: String,
    pub project: Option<PathBuf>,
    pub tools: Vec<CliMcpTool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliRamAction {
    List(CliRamListReq),
    Clean(CliRamCleanReq),
    History { days: u64, limit: usize },
    StartupList,
    Startup { name: String, on: bool },
    McpList { calls_days: Option<u64> },
    Mcp { req: CliMcpReq, on: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliUiReq {
    pub paths: Vec<PathBuf>,
    pub only: Vec<CliCategory>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Free(CliFreeReq),
    Ui(CliUiReq),
    Ram(CliRamAction),
    FreeDiskSpace(CliFreeDiskSpaceReq),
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

pub(super) fn parse_size_arg(text: &str) -> Result<u64, String> {
    let bad = || format!("`{text}` is not a size (e.g. 20GB)");
    let t = text.trim().to_ascii_uppercase();
    let split = t
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(t.len());
    let (num, unit) = t.split_at(split);
    let mult: u64 = match unit.trim() {
        "" | "B" => 1,
        "K" | "KB" => 1 << 10,
        "M" | "MB" => 1 << 20,
        "G" | "GB" => 1 << 30,
        "T" | "TB" => 1 << 40,
        _ => return Err(bad()),
    };
    if !num.is_empty() && !num.contains('.') {
        return num
            .parse::<u64>()
            .map_err(|_| bad())?
            .checked_mul(mult)
            .ok_or_else(bad);
    }
    let n: f64 = num.parse().map_err(|_| bad())?;
    let scaled = (n * mult as f64).round();
    (n >= 0.0 && scaled.is_finite() && scaled <= u64::MAX as f64)
        .then_some(scaled as u64)
        .ok_or_else(bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    #[test]
    fn parses_exact_large_byte_counts_and_rejects_overflow() {
        assert_eq!(
            parse_size_arg("9007199254740993B"),
            Ok(9_007_199_254_740_993)
        );
        assert_eq!(parse_size_arg("1.5GB"), Ok(3 << 29));
        assert!(parse_size_arg("99999999999TB").is_err());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn parse_size_arg_scales_exact_integers_and_rejects_overflow_or_bad_units(
            whole in any::<u64>(),
            unit_idx in 0usize..10,
            pad_left in 0usize..3,
            pad_mid in 0usize..2,
            lower in any::<bool>(),
            bad_unit in "[CDEFHIJLNOPQRSUVWXYZ]{1,3}",
        ) {
            let (raw_unit, shift) = [
                ("", 0u32),
                ("B", 0),
                ("K", 10),
                ("KB", 10),
                ("M", 20),
                ("MB", 20),
                ("G", 30),
                ("GB", 30),
                ("T", 40),
                ("TB", 40),
            ][unit_idx];
            let mult = 1u64 << shift;
            let unit = if lower {
                raw_unit.to_ascii_lowercase()
            } else {
                raw_unit.to_string()
            };
            let formatted = format!(
                "{}{}{}{}",
                " ".repeat(pad_left),
                whole,
                " ".repeat(pad_mid),
                unit
            );
            match whole.checked_mul(mult) {
                Some(expected) => prop_assert_eq!(parse_size_arg(&formatted), Ok(expected)),
                None => prop_assert!(parse_size_arg(&formatted).is_err()),
            }
            let invalid = format!("{whole}{bad_unit}");
            prop_assert!(parse_size_arg(&invalid).is_err());
        }
    }
}
