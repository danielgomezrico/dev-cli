use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

pub use super::proc_types::{MemoryState, Pressure, ProcInfo, Signal};

#[cfg(target_os = "linux")]
use super::proc_table_linux as native;
#[cfg(target_os = "macos")]
use super::proc_table_macos as native;
use super::sys;

pub trait ProcTable: Send + Sync {
    fn list(&self) -> Vec<ProcInfo>;
    fn started_us(&self, pid: i32) -> Option<u64>;
    fn cpu_ns(&self, pid: i32) -> Option<u64>;
    fn signal(&self, pid: i32, signal: Signal) -> bool;
    fn memory(&self) -> MemoryState;
    fn uid(&self) -> u32;
    fn self_pid(&self) -> i32;
    fn pause(&self, how_long: Duration);
}

#[derive(Default, Clone, Copy)]
pub struct SystemProcTable;

impl SystemProcTable {
    pub fn new() -> Self {
        Self
    }
}

impl ProcTable for SystemProcTable {
    fn list(&self) -> Vec<ProcInfo> {
        native::list(self.uid())
    }

    fn started_us(&self, pid: i32) -> Option<u64> {
        native::started_us(pid)
    }

    fn cpu_ns(&self, pid: i32) -> Option<u64> {
        native::usage(pid).map(|(_, ticks)| ticks)
    }

    fn signal(&self, pid: i32, signal: Signal) -> bool {
        sys::end_process(pid, signal == Signal::Kill)
    }

    fn memory(&self) -> MemoryState {
        native::memory()
    }

    fn uid(&self) -> u32 {
        sys::own_uid()
    }

    fn self_pid(&self) -> i32 {
        std::process::id() as i32
    }

    fn pause(&self, how_long: Duration) {
        std::thread::sleep(how_long);
    }
}

pub struct FakeProcTable {
    procs: Mutex<BTreeMap<i32, ProcInfo>>,
    stubborn: Mutex<Vec<i32>>,
    signals: Mutex<Vec<(i32, Signal)>>,
    memory: Mutex<MemoryState>,
    self_pid: i32,
}

impl FakeProcTable {
    pub const UID: u32 = 501;

    pub fn new(procs: Vec<ProcInfo>, self_pid: i32) -> Self {
        Self {
            procs: Mutex::new(procs.into_iter().map(|p| (p.pid, p)).collect()),
            stubborn: Mutex::new(Vec::new()),
            signals: Mutex::new(Vec::new()),
            memory: Mutex::new(MemoryState::default()),
            self_pid,
        }
    }

    pub fn ignore_term(&self, pid: i32) {
        self.stubborn.lock().unwrap().push(pid);
    }

    pub fn put(&self, proc_info: ProcInfo) {
        self.procs.lock().unwrap().insert(proc_info.pid, proc_info);
    }

    pub fn set_memory(&self, state: MemoryState) {
        *self.memory.lock().unwrap() = state;
    }

    pub fn signals(&self) -> Vec<(i32, Signal)> {
        self.signals.lock().unwrap().clone()
    }

    pub fn is_alive(&self, pid: i32) -> bool {
        self.procs.lock().unwrap().contains_key(&pid)
    }
}

impl ProcTable for FakeProcTable {
    fn list(&self) -> Vec<ProcInfo> {
        self.procs.lock().unwrap().values().cloned().collect()
    }

    fn started_us(&self, pid: i32) -> Option<u64> {
        self.procs.lock().unwrap().get(&pid).map(|p| p.started_us)
    }

    fn cpu_ns(&self, pid: i32) -> Option<u64> {
        self.procs.lock().unwrap().get(&pid).map(|p| p.cpu_ns)
    }

    fn signal(&self, pid: i32, signal: Signal) -> bool {
        self.signals.lock().unwrap().push((pid, signal));
        if signal == Signal::Term && self.stubborn.lock().unwrap().contains(&pid) {
            return true;
        }
        self.procs.lock().unwrap().remove(&pid).is_some()
    }

    fn memory(&self) -> MemoryState {
        *self.memory.lock().unwrap()
    }

    fn uid(&self) -> u32 {
        Self::UID
    }

    fn self_pid(&self) -> i32 {
        self.self_pid
    }

    fn pause(&self, _how_long: Duration) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject() -> SystemProcTable {
        SystemProcTable::new()
    }

    #[test]
    fn own_process_is_listed_with_memory_start_and_arguments() {
        let table = subject();
        let me = table
            .list()
            .into_iter()
            .find(|p| p.pid == table.self_pid())
            .expect("own process");
        assert_eq!(me.uid, table.uid());
        assert!(me.bytes > 0, "{me:?}");
        assert!(me.args.contains("dev"), "{me:?}");
        assert_eq!(table.started_us(me.pid), Some(me.started_us));
        assert!(table.cpu_ns(me.pid).is_some());
    }

    #[test]
    fn memory_state_is_plausible_and_init_is_never_signalled() {
        let table = subject();
        let state = table.memory();
        assert!(state.total > 0 && state.available <= state.total);
        assert!(!table.signal(1, Signal::Term));
        assert!(!table.signal(0, Signal::Kill));
        assert!(!table.signal(-1, Signal::Kill));
    }
}
