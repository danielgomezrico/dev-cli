use super::config::Server;
use crate::engine::ram::names;
use crate::engine::ram::tree::ProcTree;
use crate::wrappers::proc_table::ProcInfo;

const LAUNCHERS: &[&str] = &[
    "npx", "npm", "bunx", "bun", "node", "uv", "uvx", "python", "python3", "docker", "bash", "sh",
    "env", "cmd",
];

fn marks(server: &Server) -> Vec<&str> {
    if server.words.first().is_some_and(|w| w.starts_with("http")) {
        return Vec::new();
    }
    server
        .words
        .iter()
        .enumerate()
        .map(|(i, w)| match i {
            0 => w.rsplit('/').next().unwrap_or(w),
            _ => w.as_str(),
        })
        .filter(|w| !w.starts_with('-') && !LAUNCHERS.contains(w))
        .collect()
}

fn runs(marks: &[&str], p: &ProcInfo) -> bool {
    !marks.is_empty()
        && names::agent(p).is_none()
        && !names::is_agent_shell(p)
        && marks.iter().all(|m| p.args.contains(m))
}

pub fn copies(server: &Server, tree: &ProcTree) -> (u64, u64) {
    let marks = marks(server);
    let holds = |pid: i32| tree.get(pid).is_some_and(|p| runs(&marks, p));
    let roots: Vec<i32> = tree
        .own()
        .filter(|p| holds(p.pid) && !holds(p.ppid))
        .filter(|p| tree.agent_above(p.pid) == Some(server.tool.as_str()))
        .map(|p| p.pid)
        .collect();
    let bytes = roots.iter().map(|r| tree.bytes(&tree.subtree(*r))).sum();
    (roots.len() as u64, bytes)
}
