use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::engine::config::Config;
use crate::engine::output::{self, Doc, JsonVal};
use crate::engine::ram::clean;
use crate::engine::ram::facts::Probes;
use crate::engine::ram::mcp::config::{Tool, TOOLS};
use crate::engine::ram::mcp::switch::{self, Outcome, Row, Switchboard};
use crate::engine::ram::mcp::{calls, running};
use crate::engine::ram::report::mb;
use crate::engine::ram::startup::{self, Owner, StartupItem, Switched};
use crate::engine::ram::tree::ProcTree;
use crate::engine::trash;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    On,
    Off,
}

#[derive(Debug, Clone, Default)]
pub struct McpArgs {
    pub name: String,
    pub project: Option<PathBuf>,
    pub tools: Vec<Tool>,
}

const ROOT: &str = "/";

fn tree(probes: &Probes<'_>) -> ProcTree {
    ProcTree::new(
        probes.table.list(),
        probes.table.self_pid(),
        probes.table.uid(),
    )
}

fn only_macos(what: &str) -> Option<i32> {
    (!cfg!(target_os = "macos")).then(|| {
        output::error(
            &format!("{what} works on macOS only"),
            vec![],
            output::EXIT_ERROR,
        )
    })
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn startup_items(probes: &Probes<'_>) -> Vec<StartupItem> {
    startup::list(
        probes.runner,
        Path::new(ROOT),
        probes.home,
        probes.table.uid(),
        &tree(probes),
    )
}

pub fn startup_list(probes: &Probes<'_>) -> i32 {
    if let Some(code) = only_macos("startup") {
        return code;
    }
    let rows = startup_items(probes)
        .into_iter()
        .map(|i| {
            vec![
                ("name", JsonVal::from(i.name)),
                ("state", JsonVal::from(on_off(i.on))),
                ("mb", i.bytes.map_or(JsonVal::Null, |b| mb(b).into())),
                (
                    "needs",
                    JsonVal::from(if i.owner == Owner::System { "sudo" } else { "" }),
                ),
            ]
        })
        .collect();
    Doc::new()
        .set("items", output::table(rows))
        .help(vec![
            "Run `dev free-ram-space startup disable <name>` to keep one from starting at login"
                .into(),
            "Apps that open at login are in System Settings > General > Login Items".into(),
        ])
        .print();
    output::EXIT_OK
}

pub fn startup_switch(name: &str, turn: Turn, probes: &Probes<'_>) -> i32 {
    if let Some(code) = only_macos("startup") {
        return code;
    }
    let on = turn == Turn::On;
    let items = startup_items(probes);
    match startup::switch(probes.runner, &items, probes.table.uid(), name, on) {
        Switched::Changed | Switched::Already if on => switched(name, "on", "startup disable"),
        Switched::Changed | Switched::Already => switched(name, "off", "startup enable"),
        Switched::NeedsSudo(command) => output::error(
            &format!("{name} belongs to the system"),
            vec![format!("Ask the user to run `{command}`")],
            output::EXIT_ERROR,
        ),
        Switched::Unknown => output::error(
            &format!("no startup item named {name}"),
            vec!["Run `dev free-ram-space startup list` to get names".into()],
            output::EXIT_ERROR,
        ),
        Switched::Failed(why) => output::error(&why, vec![], output::EXIT_ERROR),
    }
}

fn switched(name: &str, state: &str, undo: &str) -> i32 {
    Doc::new()
        .set("name", name)
        .set("state", state)
        .set("applies", "at the next login")
        .help(vec![format!(
            "Run `dev free-ram-space {undo} {name}` to undo"
        )])
        .print();
    output::EXIT_OK
}

fn board<'a>(probes: &'a Probes<'_>) -> Switchboard<'a> {
    Switchboard {
        runner: probes.runner,
        home: probes.home,
        store: Config::default_path().with_file_name("mcp-off.json"),
    }
}

pub fn mcp_list(calls_days: Option<u64>, probes: &Probes<'_>) -> i32 {
    let (servers, errors) = board(probes).servers();
    let tree = tree(probes);
    let used: Option<HashMap<String, u64>> =
        calls_days.map(|days| calls::count(probes.home, probes.clock.now_system(), days));
    let rows = servers
        .iter()
        .map(|s| {
            let (copies, bytes) = running::copies(s, &tree);
            let mut row = vec![
                ("tool", JsonVal::from(s.tool.as_str())),
                ("name", JsonVal::from(s.name.as_str())),
                ("state", JsonVal::from(on_off(s.on))),
                ("copies", JsonVal::from(copies)),
                ("mb", JsonVal::from(mb(bytes))),
            ];
            if let Some(used) = &used {
                let calls = used.get(&calls::tool_key(&s.name)).copied().unwrap_or(0);
                let known = s.tool == Tool::Claude;
                row.push(("calls", if known { calls.into() } else { JsonVal::Null }));
            }
            row
        })
        .collect();
    let mut doc = Doc::new().set("servers", output::table(rows));
    if !errors.is_empty() {
        doc = doc.set("unreadable", errors.join("; "));
    }
    let mut help = vec![
        "Run `dev free-ram-space mcp disable <name>` to turn one off everywhere".to_string(),
        "Run `dev free-ram-space mcp enable <name> --project <path>` where it is needed".into(),
    ];
    if used.is_none() {
        help.push("Run with --calls-days 3 to count the calls that Claude made".into());
    }
    doc.help(help).print();
    output::EXIT_OK
}

pub fn mcp_switch(args: &McpArgs, turn: Turn, probes: &Probes<'_>) -> i32 {
    let _lock = match clean::lock(&trash::cache_dir()) {
        Ok(lock) => lock,
        Err(e) => return output::error(&e, vec![], output::EXIT_ERROR),
    };
    let project = match args.project.as_deref().map(switch::project) {
        Some(Err(e)) => return output::error(&e, vec![], output::EXIT_USAGE),
        Some(Ok(path)) => Some(path),
        None => None,
    };
    let tools = if args.tools.is_empty() {
        TOOLS.to_vec()
    } else {
        args.tools.clone()
    };
    let rows = board(probes).switch(&tools, &args.name, turn == Turn::On, project.as_deref());
    if rows.is_empty() {
        return output::error(
            &format!("no MCP server named {}", args.name),
            vec!["Run `dev free-ram-space mcp list` to get names".into()],
            output::EXIT_ERROR,
        );
    }
    print_switch(args, turn, &rows);
    if rows.iter().all(|r| r.outcome == Outcome::Failed) {
        output::EXIT_ERROR
    } else {
        output::EXIT_OK
    }
}

fn print_switch(args: &McpArgs, turn: Turn, rows: &[Row]) {
    let table = rows
        .iter()
        .map(|r| {
            vec![
                ("tool", JsonVal::from(r.tool.as_str())),
                ("result", JsonVal::from(r.outcome.as_str())),
                ("note", JsonVal::from(r.note.as_str())),
            ]
        })
        .collect();
    Doc::new()
        .set("name", args.name.as_str())
        .set("state", on_off(turn == Turn::On))
        .set("tools", output::table(table))
        .print();
}
