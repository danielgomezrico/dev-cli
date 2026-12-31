use std::collections::BTreeMap;

use super::facts::Facts;
use super::item::{ago, Action, Draft, Kind, RamItem, Status};
use super::names;
use crate::wrappers::proc_table::ProcInfo;

pub fn models(facts: &Facts) -> Vec<RamItem> {
    facts
        .models
        .iter()
        .map(|m| {
            let flag = format!("--port {}", m.port);
            let pids: Vec<i32> = facts
                .tree
                .own()
                .filter(|p| p.args.contains(&flag) && p.args.contains("llama-server"))
                .map(|p| p.pid)
                .collect();
            let verdict = if m.busy {
                (Status::Blocked, "answers a request now".into())
            } else {
                (Status::Safe, "idle; the next request loads it again".into())
            };
            Draft::new(Kind::Model, m.name.clone(), verdict)
                .action(Action::Unload {
                    port: facts.limits.llama_port,
                    model: m.name.clone(),
                })
                .over(&facts.tree, &pids)
        })
        .collect()
}

pub fn simulators(facts: &Facts) -> Vec<RamItem> {
    let pids: Vec<i32> = facts
        .tree
        .own()
        .filter(|p| p.name == "launchd_sim")
        .flat_map(|p| facts.tree.subtree(p.pid))
        .collect();
    if pids.is_empty() {
        return Vec::new();
    }
    let verdict = (Status::Ask, "shuts every booted simulator down".into());
    vec![Draft::new(Kind::Simulator, "iOS simulators", verdict)
        .action(Action::StopSimulators)
        .over(&facts.tree, &pids)]
}

pub fn services(facts: &Facts) -> Vec<RamItem> {
    let mut found: Vec<RamItem> = facts
        .launchd
        .iter()
        .filter(|(pid, label)| facts.login_items.contains(*label) && facts.tree.is_own(**pid))
        .filter_map(|(pid, label)| {
            let pids = facts.tree.subtree(*pid);
            let verdict = (
                Status::Ask,
                format!(
                    "starts at login, up {}; stays off until the next login",
                    ago(facts.age_s(*pid))
                ),
            );
            let item = Draft::new(Kind::Service, label.clone(), verdict)
                .action(Action::StopService {
                    label: label.clone(),
                })
                .over(&facts.tree, &pids);
            (!holds_model(facts, &pids) && item.bytes >= facts.limits.app_min).then_some(item)
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

fn holds_model(facts: &Facts, pids: &[i32]) -> bool {
    !facts.models.is_empty()
        && pids
            .iter()
            .filter_map(|pid| facts.tree.get(*pid))
            .any(|p| p.args.contains("llama-server"))
}

fn is_main(p: &ProcInfo, bundle: &str) -> bool {
    p.ppid == 1 && p.exe[bundle.len()..].starts_with("/Contents/MacOS/")
}

fn app_tree(facts: &Facts, mains: &[i32], bundle: &str) -> Vec<i32> {
    let of_other_app = |pid: &i32| {
        facts
            .tree
            .get(*pid)
            .and_then(names::bundle)
            .is_some_and(|(path, _)| path != bundle)
    };
    mains
        .iter()
        .flat_map(|pid| facts.tree.subtree(*pid))
        .filter(|pid| !of_other_app(pid))
        .collect()
}

pub fn apps(facts: &Facts) -> Vec<RamItem> {
    let mut open: BTreeMap<&str, (&str, Vec<i32>)> = BTreeMap::new();
    for p in facts.tree.own() {
        if let Some((path, name)) = names::bundle(p).filter(|(path, _)| is_main(p, path)) {
            open.entry(path).or_insert((name, Vec::new())).1.push(p.pid);
        }
    }
    let agent_runs = facts.tree.own().any(|p| names::agent(p) == Some("claude"));
    open.into_iter()
        .filter_map(|(path, (name, mut mains))| {
            mains.sort_unstable();
            let pids = app_tree(facts, &mains, path);
            let why = if name == "Claude" && agent_runs {
                "its memory grows next to CLI agents; asks before it loses work"
            } else {
                "quits normally, so it asks before it loses work"
            };
            let item = Draft::new(Kind::App, name, (Status::Ask, why.into()))
                .action(Action::Quit { app: path.into() })
                .over(&facts.tree, &pids);
            let named = facts
                .limits
                .apps
                .iter()
                .any(|a| a.eq_ignore_ascii_case(name));
            (named || item.bytes >= facts.limits.app_min).then_some(item)
        })
        .collect()
}
