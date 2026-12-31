use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use super::names;
use super::sources::{self, AgentRecord, LoadedModel, Sockets, Terminal};
use super::tree::ProcTree;
use crate::engine::config::Config;
use crate::wrappers::clock::Clock;
use crate::wrappers::fs;
use crate::wrappers::parallel;
use crate::wrappers::proc_table::ProcTable;
use crate::wrappers::process::Runner;

const PROBE: Duration = Duration::from_secs(4);
const CPU_SAMPLE: Duration = Duration::from_millis(120);
const BUSY_CPU_NS: u64 = 3_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub idle_s: u64,
    pub orphan_s: u64,
    pub app_min: u64,
    pub llama_port: u64,
    pub protect: Vec<String>,
    pub apps: Vec<String>,
}

impl Limits {
    pub fn of(cfg: &Config) -> Self {
        Self {
            idle_s: cfg.get("ram.idle_hours") * 3600,
            orphan_s: cfg.get("ram.orphan_min") * 60,
            app_min: cfg.get("ram.app_min"),
            llama_port: cfg.get("ram.llama_port"),
            protect: cfg.names("ram.protect"),
            apps: cfg.names("ram.apps"),
        }
    }
}

pub struct Facts {
    pub tree: ProcTree,
    pub now_ms: u64,
    pub limits: Limits,
    pub launchd: HashMap<i32, String>,
    pub login_items: HashSet<String>,
    pub sessions: Vec<AgentRecord>,
    pub terminals: Vec<Terminal>,
    pub models: Vec<LoadedModel>,
    pub sockets: Option<HashMap<i32, Sockets>>,
    pub busy: HashSet<i32>,
}

pub struct Probes<'a> {
    pub table: &'a dyn ProcTable,
    pub runner: &'a (dyn Runner + Sync),
    pub clock: &'a dyn Clock,
    pub home: &'a Path,
}

impl Facts {
    pub fn gather(probes: &Probes<'_>, limits: Limits) -> Self {
        let now_ms = probes.clock.now_secs() * 1000;
        let tree = ProcTree::new(
            probes.table.list(),
            probes.table.self_pid(),
            probes.table.uid(),
        );
        let mut facts = Self {
            now_ms,
            sessions: claude_sessions(probes.home),
            login_items: launch_agents(probes.home),
            tree,
            limits,
            launchd: launchd(probes.runner),
            terminals: Vec::new(),
            models: Vec::new(),
            sockets: None,
            busy: HashSet::new(),
        };
        let watched = facts.watched();
        let port = facts.limits.llama_port;
        let ((sockets, ()), (terminals, models)) = parallel::both(
            || {
                parallel::both(
                    || sockets(probes.runner, &watched),
                    || probes.table.pause(CPU_SAMPLE),
                )
            },
            || parallel::both(|| terminals(probes.runner), || models(probes.runner, port)),
        );
        facts.sockets = sockets;
        facts.terminals = terminals;
        facts.models = models;
        facts.busy = watched
            .into_iter()
            .filter(|pid| {
                let before = facts.tree.get(*pid).map_or(0, |p| p.cpu_ns);
                probes
                    .table
                    .cpu_ns(*pid)
                    .is_some_and(|now| now.saturating_sub(before) > BUSY_CPU_NS)
            })
            .collect();
        facts
    }

    fn watched(&self) -> Vec<i32> {
        let roots: Vec<i32> = self
            .tree
            .own()
            .filter(|p| self.is_orphan(p.pid) || names::is_build_daemon(p))
            .map(|p| p.pid)
            .collect();
        let mut pids: Vec<i32> = roots
            .into_iter()
            .flat_map(|root| self.tree.subtree(root))
            .collect();
        pids.sort_unstable();
        pids.dedup();
        pids
    }

    pub fn is_orphan(&self, pid: i32) -> bool {
        self.tree.get(pid).is_some_and(|p| {
            p.ppid == 1
                && self.tree.is_own(pid)
                && !self.launchd.contains_key(&pid)
                && names::bundle(p).is_none()
                && names::protected(p, &self.limits.protect).is_none()
                && (names::is_runtime(p) || names::is_agent_shell(p))
        })
    }

    pub fn age_s(&self, pid: i32) -> u64 {
        self.tree.get(pid).map_or(0, |p| {
            (self.now_ms / 1000).saturating_sub(p.started_us / 1_000_000)
        })
    }

    pub fn protected_in(&self, pids: &[i32]) -> Option<String> {
        pids.iter()
            .filter_map(|pid| self.tree.get(*pid))
            .find_map(|p| names::protected(p, &self.limits.protect))
    }

    pub fn contains_caller(&self, pids: &[i32]) -> bool {
        pids.iter().any(|pid| self.tree.is_caller(*pid))
    }
}

fn launchd(runner: &dyn Runner) -> HashMap<i32, String> {
    if !cfg!(target_os = "macos") {
        return HashMap::new();
    }
    let out = runner.run_timeout("/bin/launchctl", &["list"], None, PROBE);
    sources::parse_launchd(&out.stdout)
}

fn launch_agents(home: &Path) -> HashSet<String> {
    let Ok(dir) = fs::read_dir(&home.join("Library/LaunchAgents")) else {
        return HashSet::new();
    };
    dir.flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".plist")
                .map(str::to_string)
        })
        .collect()
}

fn claude_sessions(home: &Path) -> Vec<AgentRecord> {
    let Ok(dir) = fs::read_dir(&home.join(".claude/sessions")) else {
        return Vec::new();
    };
    dir.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| sources::parse_claude_session(&fs::read_to_string(&p).ok()?))
        .collect()
}

fn terminals(runner: &(dyn Runner + Sync)) -> Vec<Terminal> {
    let list = runner.run_timeout("herdr-core", &["ls", "--json"], None, PROBE);
    let addresses = sources::parse_terminal_addresses(&list.stdout);
    parallel::map(addresses, |address| {
        let one = runner.run_timeout("herdr-core", &["get", "--json", &address], None, PROBE);
        sources::parse_terminal(&one.stdout)
    })
    .into_iter()
    .flatten()
    .collect()
}

fn fetch(runner: &dyn Runner, url: &str) -> Option<String> {
    let out = runner.run_timeout("curl", &["-sf", "-m", "2", url], None, PROBE);
    out.is_success().then_some(out.stdout)
}

fn models(runner: &dyn Runner, router_port: u64) -> Vec<LoadedModel> {
    let Some(raw) = fetch(runner, &format!("http://127.0.0.1:{router_port}/v1/models")) else {
        return Vec::new();
    };
    sources::parse_loaded_models(&raw)
        .into_iter()
        .map(|(name, port)| LoadedModel {
            busy: !fetch(runner, &format!("http://127.0.0.1:{port}/slots"))
                .is_some_and(|slots| sources::slots_are_idle(&slots)),
            name,
            port,
        })
        .collect()
}

fn sockets(runner: &dyn Runner, pids: &[i32]) -> Option<HashMap<i32, Sockets>> {
    if pids.is_empty() {
        return Some(HashMap::new());
    }
    let list = pids
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let lsof = crate::engine::activity::lsof_path();
    let args = ["-nP", "-w", "-a", "-p", &list, "-iTCP", "-FpnT"];
    let out = runner.run_timeout(lsof, &args, None, PROBE);
    let nothing_open = out.exit_code == 1 && out.stderr.is_empty();
    (out.is_success() || nothing_open || !out.stdout.is_empty())
        .then(|| sources::parse_sockets(&out.stdout))
}
