use std::collections::{HashMap, HashSet};

use super::names;
use crate::wrappers::proc_table::ProcInfo;

pub struct ProcTree {
    procs: HashMap<i32, ProcInfo>,
    kids: HashMap<i32, Vec<i32>>,
    caller: HashSet<i32>,
    uid: u32,
}

impl ProcTree {
    pub fn new(list: Vec<ProcInfo>, self_pid: i32, uid: u32) -> Self {
        let mut kids: HashMap<i32, Vec<i32>> = HashMap::new();
        for p in list.iter().filter(|p| p.pid != p.ppid) {
            kids.entry(p.ppid).or_default().push(p.pid);
        }
        let procs: HashMap<i32, ProcInfo> = list.into_iter().map(|p| (p.pid, p)).collect();
        let mut caller = HashSet::new();
        let mut next = self_pid;
        while next > 1 && caller.insert(next) {
            next = procs.get(&next).map_or(0, |p| p.ppid);
        }
        Self {
            procs,
            kids,
            caller,
            uid,
        }
    }

    pub fn get(&self, pid: i32) -> Option<&ProcInfo> {
        self.procs.get(&pid)
    }

    pub fn own(&self) -> impl Iterator<Item = &ProcInfo> {
        self.procs.values().filter(|p| p.uid == self.uid)
    }

    pub fn is_own(&self, pid: i32) -> bool {
        self.get(pid).is_some_and(|p| p.uid == self.uid)
    }

    pub fn is_caller(&self, pid: i32) -> bool {
        self.caller.contains(&pid)
    }

    pub fn children(&self, pid: i32) -> impl Iterator<Item = &ProcInfo> {
        self.kids
            .get(&pid)
            .into_iter()
            .flatten()
            .filter_map(|kid| self.get(*kid))
    }

    pub fn subtree(&self, root: i32) -> Vec<i32> {
        let mut seen = HashSet::from([root]);
        let mut order = vec![root];
        let mut at = 0;
        while at < order.len() {
            for kid in self.kids.get(&order[at]).into_iter().flatten() {
                if seen.insert(*kid) {
                    order.push(*kid);
                }
            }
            at += 1;
        }
        order.reverse();
        order
    }

    pub fn bytes(&self, pids: &[i32]) -> u64 {
        pids.iter()
            .filter_map(|pid| self.get(*pid))
            .map(|p| p.bytes)
            .sum()
    }

    fn upward(&self, pid: i32) -> Vec<&ProcInfo> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let mut next = pid;
        while let Some(p) = self.get(next).filter(|p| p.pid > 1 && seen.insert(p.pid)) {
            out.push(p);
            next = p.ppid;
        }
        out
    }

    pub fn is_under(&self, pid: i32, ancestor: i32) -> bool {
        self.upward(pid).iter().any(|p| p.pid == ancestor)
    }

    pub fn agent_above(&self, pid: i32) -> Option<&'static str> {
        self.upward(pid).into_iter().find_map(names::agent)
    }
}
