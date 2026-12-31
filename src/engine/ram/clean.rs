use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::facts::Probes;
use super::item::{Action, Kind, ProcRef, RamItem};
use crate::engine::deletion_log::rfc3339;
use crate::wrappers::fs;
use crate::wrappers::json::{self, JsonVal};
use crate::wrappers::proc_table::Signal;
use crate::wrappers::process::RunResult;

const POLL: Duration = Duration::from_millis(100);
const TERM_POLLS: usize = 30;
const QUIT_POLLS: usize = 80;
const KILL_POLLS: usize = 10;
const COMMAND: Duration = Duration::from_secs(35);
const LOG_NAME: &str = "free-ram-space.log";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreedRow {
    pub id: String,
    pub name: String,
    pub freed: bool,
    pub bytes: u64,
    pub held: u64,
    pub note: String,
}

pub fn lock(cache_dir: &Path) -> Result<fs::FileLock, String> {
    fs::create_dir_all(cache_dir)
        .and_then(|()| fs::lock_file_blocking(&cache_dir.join("ram.lock")))
        .map_err(|e| format!("cannot take the lock: {e}"))
}

pub fn free(probes: &Probes<'_>, items: &[RamItem]) -> Vec<FreedRow> {
    let started: Vec<Result<(), String>> = items.iter().map(|i| start(probes, i)).collect();
    let quits = items
        .iter()
        .zip(&started)
        .any(|(i, s)| s.is_ok() && matches!(i.action, Action::Quit { .. }));
    let forced: Vec<ProcRef> = items
        .iter()
        .zip(&started)
        .filter(|(i, s)| s.is_ok() && may_be_killed(&i.action))
        .flat_map(|(i, _)| i.procs.iter().copied())
        .collect();
    wait_gone(probes, &forced, TERM_POLLS);
    for p in forced.iter().filter(|p| is_same(probes, **p)) {
        probes.table.signal(p.pid, Signal::Kill);
    }
    wait_gone(probes, &forced, KILL_POLLS);
    if quits {
        let polite: Vec<ProcRef> = items
            .iter()
            .filter(|i| matches!(i.action, Action::Quit { .. }))
            .flat_map(|i| i.procs.iter().copied())
            .collect();
        wait_gone(probes, &polite, QUIT_POLLS);
    }
    items
        .iter()
        .zip(started)
        .map(|(item, start)| row(probes, item, start))
        .collect()
}

fn may_be_killed(action: &Action) -> bool {
    matches!(
        action,
        Action::Signal | Action::CloseTerminal { .. } | Action::StopService { .. }
    )
}

fn is_same(probes: &Probes<'_>, p: ProcRef) -> bool {
    probes.table.started_us(p.pid) == Some(p.started_us)
}

fn wait_gone(probes: &Probes<'_>, procs: &[ProcRef], polls: usize) {
    for _ in 0..polls {
        if !procs.iter().any(|p| is_same(probes, *p)) {
            return;
        }
        probes.table.pause(POLL);
    }
}

fn terminate(probes: &Probes<'_>, item: &RamItem) {
    for p in item.procs.iter().filter(|p| is_same(probes, **p)) {
        probes.table.signal(p.pid, Signal::Term);
    }
}

fn run(probes: &Probes<'_>, exe: &str, args: &[&str]) -> Result<(), String> {
    let RunResult {
        exit_code, stderr, ..
    } = probes.runner.run_timeout(exe, args, None, COMMAND);
    if exit_code == 0 {
        return Ok(());
    }
    let first = stderr.lines().next().unwrap_or("").trim();
    Err(format!("{exe} failed: {first}"))
}

fn start(probes: &Probes<'_>, item: &RamItem) -> Result<(), String> {
    match &item.action {
        Action::Signal => {
            terminate(probes, item);
            Ok(())
        }
        Action::CloseTerminal { address } => {
            if run(probes, "herdr-core", &["kill", "--json", address]).is_err() {
                terminate(probes, item);
            }
            Ok(())
        }
        Action::Unload { port, model } => {
            let url = format!("http://127.0.0.1:{port}/models/unload?wait=1");
            let body =
                json::to_minified_string(&json::obj([("model", JsonVal::from(model.as_str()))]));
            let kind = "Content-Type: application/json";
            run(
                probes,
                "curl",
                &[
                    "-sf", "-m", "30", "-X", "POST", &url, "-H", kind, "-d", &body,
                ],
            )
        }
        Action::Quit { app } => {
            let quoted = app.replace('\\', "\\\\").replace('"', "\\\"");
            let script =
                format!("ignoring application responses\nquit app \"{quoted}\"\nend ignoring");
            run(probes, "/usr/bin/osascript", &["-e", &script])
        }
        Action::StopSimulators => run(probes, "/usr/bin/xcrun", &["simctl", "shutdown", "all"]),
        Action::StopService { label } => {
            let target = format!("gui/{}/{label}", probes.table.uid());
            run(probes, "/bin/launchctl", &["bootout", &target])
        }
    }
}

fn row(probes: &Probes<'_>, item: &RamItem, started: Result<(), String>) -> FreedRow {
    let gone = item.procs.iter().all(|p| !is_same(probes, *p));
    let (freed, note) = match (&item.action, started) {
        (_, Err(why)) => (false, why),
        (Action::Unload { .. } | Action::StopSimulators, Ok(())) => (true, String::new()),
        (Action::Quit { .. }, Ok(())) if !gone => {
            (false, "still open; it may ask to save work".into())
        }
        (_, Ok(())) if !gone => (false, "did not stop".into()),
        (Action::StopService { label }, Ok(())) => (
            true,
            format!(
                "back now: launchctl bootstrap gui/{} ~/Library/LaunchAgents/{label}.plist",
                probes.table.uid()
            ),
        ),
        (_, Ok(())) => (true, after_note(item)),
    };
    FreedRow {
        id: item.id.clone(),
        name: item.name.clone(),
        freed,
        bytes: if freed { item.bytes } else { 0 },
        held: item.bytes,
        note,
    }
}

fn after_note(item: &RamItem) -> String {
    match (&item.session, item.kind) {
        (Some(session), _) => format!("resume: {}", session.resume_command()),
        (None, Kind::Mcp) => "run /mcp in that session to reconnect".into(),
        _ => String::new(),
    }
}

pub fn write_log(cache_dir: &Path, now: SystemTime, rows: &[FreedRow]) -> Result<PathBuf, String> {
    let path = cache_dir.join(LOG_NAME);
    for r in rows.iter().filter(|r| r.freed) {
        let line = json::to_minified_string(&json::obj([
            ("ts", JsonVal::from(rfc3339(now))),
            ("name", JsonVal::from(r.name.clone())),
            ("bytes", JsonVal::from(r.bytes)),
            ("note", JsonVal::from(r.note.clone())),
        ]));
        fs::append_line(&path, &line).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(path)
}
