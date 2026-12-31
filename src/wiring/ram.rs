use crate::commands::free_ram_space::switches::{self, McpArgs, Turn};
use crate::commands::free_ram_space::{self, CleanArgs, ListArgs};
use crate::engine::ram::facts::Probes;
use crate::engine::ram::item::Status;
use crate::engine::ram::mcp::config::Tool;
use crate::wiring::container::RuntimeServices;
use crate::wrappers::cli::{CliMcpTool, CliRamAction, CliRamStatus};
use crate::wrappers::fs;

fn status(s: CliRamStatus) -> Status {
    match s {
        CliRamStatus::Safe => Status::Safe,
        CliRamStatus::Ask => Status::Ask,
        CliRamStatus::Blocked => Status::Blocked,
    }
}

fn tool(t: CliMcpTool) -> Tool {
    match t {
        CliMcpTool::Claude => Tool::Claude,
        CliMcpTool::Codex => Tool::Codex,
        CliMcpTool::Gemini => Tool::Gemini,
        CliMcpTool::Opencode => Tool::Opencode,
    }
}

fn turn(on: bool) -> Turn {
    if on {
        Turn::On
    } else {
        Turn::Off
    }
}

pub(super) fn run(action: CliRamAction, services: &RuntimeServices) -> i32 {
    let home = fs::home_dir();
    let probes = Probes {
        table: services.proc_table.as_ref(),
        runner: services.runner.as_ref(),
        clock: services.clock.as_ref(),
        home: &home,
    };
    match action {
        CliRamAction::List(req) => free_ram_space::list(
            &ListArgs {
                status: req.status.into_iter().map(status).collect(),
                limit: req.limit,
            },
            &probes,
        ),
        CliRamAction::Clean(req) => free_ram_space::clean(
            &CleanArgs {
                ids: req.ids,
                safe: req.safe,
                dry_run: req.dry_run,
            },
            &probes,
        ),
        CliRamAction::History { days, limit } => free_ram_space::show_history(days, limit, &probes),
        CliRamAction::StartupList => switches::startup_list(&probes),
        CliRamAction::Startup { name, on } => switches::startup_switch(&name, turn(on), &probes),
        CliRamAction::McpList { calls_days } => switches::mcp_list(calls_days, &probes),
        CliRamAction::Mcp { req, on } => switches::mcp_switch(
            &McpArgs {
                name: req.name,
                project: req.project,
                tools: req.tools.into_iter().map(tool).collect(),
            },
            turn(on),
            &probes,
        ),
    }
}
