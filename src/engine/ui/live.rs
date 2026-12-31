use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::shell::Shell;
use super::work::{Applied, Backend, Health, ResultRow, Say, Step, SwitchItem, SwitchKind};
use crate::engine::agent_service::{load_config, watched_volumes};
use crate::engine::candidate::Category;
use crate::engine::config::Config;
use crate::engine::free_disk_space_service::{collect_live, delete_selected, Live, ScanRequest};
use crate::engine::fs_size::human_size;
use crate::engine::output::Failure;
use crate::engine::ram::facts::Probes;
use crate::engine::ram::item::RamItem;
use crate::engine::ram::mcp::config::Tool;
use crate::engine::ram::mcp::running;
use crate::engine::ram::mcp::switch::{Outcome, Switchboard};
use crate::engine::ram::startup::{self, Switched};
use crate::engine::ram::tree::ProcTree;
use crate::engine::ram::{clean, service};
use crate::engine::safety::SafetyCtx;
use crate::engine::scan::ScanEvent;
use crate::engine::trash;
use crate::engine::tree::SelectionTree;
use crate::logger::{self, e, LogSink};
use crate::wrappers::clock::Clock;
use crate::wrappers::proc_table::ProcTable;
use crate::wrappers::process::Runner;
use crate::wrappers::stdio::{println_out, ConsoleLogSink};
use crate::wrappers::tui::run_app;

const TMP_AGE_DAYS: u64 = 3;
const WALK_NEWS: usize = 200;

pub struct LiveBackend {
    pub runner: Arc<dyn Runner + Sync>,
    pub clock: Arc<dyn Clock>,
    pub table: Arc<dyn ProcTable>,
    pub home: PathBuf,
    pub paths: Vec<PathBuf>,
    pub only: Vec<Category>,
}

fn why(failure: Failure) -> String {
    failure.message
}

impl LiveBackend {
    fn probes(&self) -> Probes<'_> {
        Probes {
            table: self.table.as_ref(),
            runner: self.runner.as_ref(),
            clock: self.clock.as_ref(),
            home: &self.home,
        }
    }

    fn processes(&self) -> ProcTree {
        ProcTree::new(self.table.list(), self.table.self_pid(), self.table.uid())
    }

    fn board(&self) -> Switchboard<'_> {
        Switchboard {
            runner: self.runner.as_ref(),
            home: &self.home,
            store: Config::default_path().with_file_name("mcp-off.json"),
        }
    }

    fn startup(&self, tree: &ProcTree) -> Vec<startup::StartupItem> {
        if !cfg!(target_os = "macos") {
            return Vec::new();
        }
        let uid = self.table.uid();
        startup::list(self.runner.as_ref(), Path::new("/"), &self.home, uid, tree)
    }

    fn turn_startup(&self, name: &str, on: bool) -> Switched {
        let items = self.startup(&self.processes());
        startup::switch(self.runner.as_ref(), &items, self.table.uid(), name, on)
    }

    fn turn_mcp(&self, tool: Tool, name: &str, on: bool) -> Result<ResultRow, String> {
        let _lock = clean::lock(&trash::cache_dir())?;
        let rows = self.board().switch(&[tool], name, on, None);
        let row = rows
            .first()
            .ok_or_else(|| format!("no MCP server named {name}"))?;
        Ok(ResultRow {
            ok: row.outcome != Outcome::Failed,
            what: name.to_string(),
            note: format!("{} {}", row.outcome.as_str(), row.note),
            bytes: 0,
        })
    }
}

fn scan_step(news: Live) -> Option<Step> {
    match news {
        Live::Walked(n) if n % WALK_NEWS == 0 => {
            Some(Step::new("Folders", format!("{n} walked"), false))
        }
        Live::Scan(ScanEvent::Note(cat, msg)) => Some(Step::new(cat.label(), msg, false)),
        Live::Scan(ScanEvent::Done(cat, found)) => {
            Some(Step::new(cat.label(), format!("{found} found"), true))
        }
        Live::Scan(ScanEvent::Sized { done, total }) => Some(Step::new(
            "Sizes",
            format!("{done} of {total}"),
            done == total,
        )),
        Live::Walked(_) | Live::Scan(ScanEvent::Warn(..)) => None,
    }
}

impl Backend for LiveBackend {
    fn health(&self) -> Health {
        Health {
            volume: load_config(None, None)
                .ok()
                .and_then(|cfg| watched_volumes(&cfg, &[]).into_iter().next()),
            memory: self.table.memory(),
        }
    }

    fn scan_disk(&self, say: Say<'_>) -> Result<(SelectionTree, SafetyCtx), String> {
        let request = ScanRequest {
            paths: &self.paths,
            only: &self.only,
            skip: &[],
            tmp_age_days: TMP_AGE_DAYS,
        };
        let found = collect_live(&request, self.runner.as_ref(), &|news| {
            if let Some(step) = scan_step(news) {
                say(step);
            }
        });
        for warning in &found.warnings {
            logger::w(warning);
        }
        Ok((SelectionTree::build(found.candidates), found.safety))
    }

    fn free_disk(
        &self,
        tree: &SelectionTree,
        safety: SafetyCtx,
        say: Say<'_>,
    ) -> Result<Applied, String> {
        let items = tree.selected_items();
        let planned = human_size(tree.totals().selected_bytes);
        let deleted = delete_selected(tree, &items, safety, self.runner.as_ref(), &|o, freed| {
            let what = tree.candidate(o.item).label.clone();
            say(Step::new("Now", what, false));
            let text = format!("{} of ~{planned}", human_size(freed));
            say(Step::new("Freed", text, false));
        })?;
        let rows = deleted
            .outcomes
            .iter()
            .map(|o| ResultRow {
                ok: o.error.is_none(),
                what: tree.candidate(o.item).display_label(),
                note: o.error.clone().unwrap_or_default(),
                bytes: o.bytes_freed,
            })
            .collect();
        let log = match deleted.log_error {
            None => format!("Deletion log: {}", deleted.log.display()),
            Some(err) => format!("The deletion log could not be written: {err}"),
        };
        Ok(Applied {
            rows,
            notes: vec![log],
        })
    }

    fn scan_memory(&self) -> Result<Vec<RamItem>, String> {
        service::scan(&self.probes()).map_err(why)
    }

    fn free_memory(&self, ids: &[String]) -> Result<Applied, String> {
        let args = service::CleanArgs {
            ids: ids.to_vec(),
            ..service::CleanArgs::default()
        };
        let done = service::clean(&args, &self.probes()).map_err(why)?;
        let rows = done
            .rows
            .iter()
            .map(|r| ResultRow {
                ok: r.freed,
                what: if r.name.is_empty() { &r.id } else { &r.name }.clone(),
                note: r.note.clone(),
                bytes: r.held,
            })
            .collect();
        let resumes = done.rows.iter().filter(|r| r.freed && !r.note.is_empty());
        let mut notes: Vec<String> = resumes.map(|r| format!("{}: {}", r.name, r.note)).collect();
        match done.log {
            Some(Ok(path)) => notes.push(format!("Memory log: {}", path.display())),
            Some(Err(err)) => notes.push(format!("The memory log could not be written: {err}")),
            None => {}
        }
        Ok(Applied { rows, notes })
    }

    fn switches(&self) -> Result<Vec<SwitchItem>, String> {
        let tree = self.processes();
        let uid = self.table.uid();
        let startup = self.startup(&tree).into_iter().map(|item| {
            let sudo = match item.owner {
                startup::Owner::User => None,
                startup::Owner::System => Some(startup::sudo_command(&item, uid)),
            };
            SwitchItem {
                kind: SwitchKind::Startup { sudo },
                on: item.on,
                bytes: item.bytes,
                name: item.name,
            }
        });
        let (servers, errors) = self.board().servers();
        for error in &errors {
            logger::w(error);
        }
        let servers = servers.into_iter().map(|server| {
            let (copies, bytes) = running::copies(&server, &tree);
            SwitchItem {
                kind: SwitchKind::Mcp {
                    tool: server.tool,
                    copies,
                },
                on: server.on,
                bytes: Some(bytes),
                name: server.name,
            }
        });
        Ok(startup.chain(servers).collect())
    }

    fn flip(&self, item: &SwitchItem) -> Result<Applied, String> {
        let on = !item.on;
        let row = match &item.kind {
            SwitchKind::Mcp { tool, .. } => self.turn_mcp(*tool, &item.name, on)?,
            SwitchKind::Startup { .. } => {
                let (ok, note) = match self.turn_startup(&item.name, on) {
                    Switched::Changed => (true, "applies at the next login".to_string()),
                    Switched::Already => (true, "was already so".to_string()),
                    Switched::NeedsSudo(command) => (false, format!("run `{command}` yourself")),
                    Switched::Unknown => (false, "is not there any more".to_string()),
                    Switched::Failed(error) => (false, error),
                };
                ResultRow {
                    ok,
                    what: item.name.clone(),
                    note,
                    bytes: 0,
                }
            }
        };
        Ok(Applied {
            rows: vec![row],
            notes: Vec::new(),
        })
    }
}

#[derive(Default)]
struct HeldLogs(Mutex<Vec<(&'static str, String)>>);

impl LogSink for HeldLogs {
    fn write(&self, level: &'static str, line: &str) {
        if let Ok(mut lines) = self.0.lock() {
            lines.push((level, line.to_string()));
        }
    }
}

impl HeldLogs {
    fn replay(&self, to: &dyn LogSink) {
        if let Ok(mut lines) = self.0.lock() {
            lines.dedup();
            for (level, line) in lines.drain(..) {
                to.write(level, &line);
            }
        }
    }
}

pub fn open(backend: Arc<dyn Backend>) -> bool {
    let held = Arc::new(HeldLogs::default());
    logger::set_sink(held.clone());
    let mut shell = Shell::new(backend);
    let outcome = run_app(&mut shell);
    logger::set_sink(Arc::new(ConsoleLogSink));
    held.replay(&ConsoleLogSink);
    let report = shell.report();
    if report.is_empty() {
        println_out("Nothing changed.");
    }
    report.iter().for_each(|line| println_out(line));
    let failure = shell
        .failure
        .or_else(|| outcome.err().map(|err| format!("terminal error: {err}")));
    if let Some(text) = &failure {
        e(text);
    }
    failure.is_none()
}
