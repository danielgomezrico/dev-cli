use std::collections::{HashMap, HashSet};

use super::facts::{Facts, Limits};
use super::item::{Action, Kind, RamItem, Status};
use super::sources::{AgentRecord, Terminal};
use super::tree::ProcTree;
use crate::wrappers::proc_table::{FakeProcTable, ProcInfo};

pub const NOW_S: u64 = 1_800_000_000;
pub const HOUR: u64 = 3600;

pub struct ProcMother;

impl ProcMother {
    pub fn old(pid: i32, ppid: i32, args: &str) -> ProcInfo {
        Self::aged(pid, ppid, args, 48 * HOUR)
    }

    pub fn aged(pid: i32, ppid: i32, args: &str, age_s: u64) -> ProcInfo {
        let exe = args.split_whitespace().next().unwrap_or_default();
        ProcInfo {
            pid,
            ppid,
            uid: FakeProcTable::UID,
            started_us: (NOW_S - age_s) * 1_000_000,
            name: exe.rsplit('/').next().unwrap_or_default().to_string(),
            exe: exe.to_string(),
            args: args.to_string(),
            bytes: 10 << 20,
            cpu_ns: 0,
        }
    }

    pub fn app(pid: i32, name: &str) -> ProcInfo {
        ProcInfo {
            exe: format!("/Applications/{name}.app/Contents/MacOS/{name}"),
            bytes: 500 << 20,
            ..Self::old(pid, 1, name)
        }
    }
}

pub struct FactsMother;

impl FactsMother {
    pub fn limits() -> Limits {
        Limits {
            idle_s: 4 * HOUR,
            orphan_s: HOUR,
            app_min: 200 << 20,
            llama_port: 8080,
            protect: Vec::new(),
            apps: Vec::new(),
        }
    }

    pub fn of(procs: Vec<ProcInfo>, self_pid: i32) -> Facts {
        Facts {
            tree: ProcTree::new(procs, self_pid, FakeProcTable::UID),
            now_ms: NOW_S * 1000,
            limits: Self::limits(),
            launchd: HashMap::new(),
            login_items: HashSet::new(),
            sessions: Vec::new(),
            terminals: Vec::new(),
            models: Vec::new(),
            sockets: Some(HashMap::new()),
            busy: HashSet::new(),
        }
    }

    pub fn session(p: &ProcInfo, status: &str, idle_s: u64) -> AgentRecord {
        AgentRecord {
            pid: p.pid,
            started_s: Some(p.started_us / 1_000_000),
            status: status.into(),
            kind: "interactive".into(),
            session_id: Some("abc-123".into()),
            cwd: "/work/shop".into(),
            since_ms: Some((NOW_S - idle_s) * 1000),
        }
    }

    pub fn terminal(pid: i32, state: &str, idle_s: u64) -> Terminal {
        Terminal {
            address: format!("t{pid}"),
            pid,
            state: state.into(),
            since_ms: Some((NOW_S - idle_s) * 1000),
        }
    }
}

pub fn item_mother(id: &str, kind: Kind, status: Status) -> RamItem {
    RamItem {
        id: id.into(),
        kind,
        name: format!("program {id}"),
        status,
        why: "idle".into(),
        bytes: 10 << 20,
        procs: Vec::new(),
        action: Action::Signal,
        session: None,
    }
}
