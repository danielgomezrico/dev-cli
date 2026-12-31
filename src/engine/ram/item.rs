use super::tree::ProcTree;
use crate::engine::classify::hash_id;
use crate::engine::closed_sessions::ClosedSession;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Orphan,
    Session,
    Mcp,
    Daemon,
    Model,
    Simulator,
    Service,
    App,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Orphan => "orphan",
            Self::Session => "session",
            Self::Mcp => "mcp",
            Self::Daemon => "daemon",
            Self::Model => "model",
            Self::Simulator => "simulator",
            Self::Service => "service",
            Self::App => "app",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Status {
    Safe,
    Ask,
    Blocked,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Ask => "ask",
            Self::Blocked => "blocked",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcRef {
    pub pid: i32,
    pub started_us: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Signal,
    CloseTerminal { address: String },
    Unload { port: u64, model: String },
    Quit { app: String },
    StopSimulators,
    StopService { label: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RamItem {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub status: Status,
    pub why: String,
    pub bytes: u64,
    pub procs: Vec<ProcRef>,
    pub action: Action,
    pub session: Option<ClosedSession>,
}

pub(crate) struct Draft {
    pub kind: Kind,
    pub name: String,
    pub status: Status,
    pub why: String,
    pub action: Action,
    pub session: Option<ClosedSession>,
}

impl Draft {
    pub fn new(kind: Kind, name: impl Into<String>, verdict: (Status, String)) -> Self {
        Self {
            kind,
            name: name.into(),
            status: verdict.0,
            why: verdict.1,
            action: Action::Signal,
            session: None,
        }
    }

    pub fn action(mut self, action: Action) -> Self {
        self.action = action;
        self
    }

    pub fn session(mut self, session: Option<ClosedSession>) -> Self {
        self.session = session;
        self
    }

    pub fn over(self, tree: &ProcTree, pids: &[i32]) -> RamItem {
        let procs: Vec<ProcRef> = pids
            .iter()
            .filter_map(|pid| tree.get(*pid))
            .map(|p| ProcRef {
                pid: p.pid,
                started_us: p.started_us,
            })
            .collect();
        let root = procs
            .last()
            .map_or(String::new(), |r| format!("{}|{}", r.pid, r.started_us));
        RamItem {
            id: hash_id(&format!("{}|{}|{root}", self.kind.as_str(), self.name)),
            kind: self.kind,
            name: self.name,
            status: self.status,
            why: self.why,
            bytes: tree.bytes(pids),
            procs,
            action: self.action,
            session: self.session,
        }
    }
}

pub fn ago(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3_599 => format!("{}m", seconds / 60),
        3_600..=86_399 => format!("{}h", seconds / 3_600),
        _ => format!("{}d", seconds / 86_400),
    }
}
