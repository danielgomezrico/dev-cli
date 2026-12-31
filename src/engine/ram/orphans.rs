use super::facts::Facts;
use super::item::{ago, Draft, Kind, RamItem, Status};
use super::names;

pub fn find(facts: &Facts) -> Vec<RamItem> {
    sorted_roots(facts, |pid| facts.is_orphan(pid))
        .into_iter()
        .map(|root| {
            let pids = facts.tree.subtree(root);
            let name = facts.tree.get(root).map(names::label).unwrap_or_default();
            Draft::new(Kind::Orphan, name, verdict(facts, root, &pids)).over(&facts.tree, &pids)
        })
        .collect()
}

fn sorted_roots(facts: &Facts, wanted: impl Fn(i32) -> bool) -> Vec<i32> {
    let mut roots: Vec<i32> = facts
        .tree
        .own()
        .map(|p| p.pid)
        .filter(|pid| wanted(*pid))
        .collect();
    roots.sort_unstable();
    roots
}

fn verdict(facts: &Facts, root: i32, pids: &[i32]) -> (Status, String) {
    let age = facts.age_s(root);
    if age < facts.limits.orphan_s {
        return (Status::Blocked, format!("started {} ago", ago(age)));
    }
    if pids.iter().any(|pid| facts.busy.contains(pid)) {
        return (
            Status::Ask,
            format!("parent is gone, but it uses the CPU, {} old", ago(age)),
        );
    }
    let Some(sockets) = &facts.sockets else {
        return (Status::Ask, "cannot check its connections".into());
    };
    let open: Vec<_> = pids.iter().filter_map(|pid| sockets.get(pid)).collect();
    if let Some(port) = open.iter().find_map(|s| s.listening.first()) {
        return (
            Status::Ask,
            format!("parent is gone, serves port {port} for {}", ago(age)),
        );
    }
    if open.iter().any(|s| s.connected) {
        return (
            Status::Ask,
            format!("parent is gone, has an open connection, {} old", ago(age)),
        );
    }
    (
        Status::Safe,
        format!("parent is gone, unused, {} old", ago(age)),
    )
}

pub fn daemons(facts: &Facts) -> Vec<RamItem> {
    let is_daemon = |pid: i32| facts.tree.get(pid).is_some_and(names::is_build_daemon);
    sorted_roots(facts, is_daemon)
        .into_iter()
        .map(|root| {
            let pids = facts.tree.subtree(root);
            let connected = facts
                .sockets
                .as_ref()
                .map(|s| pids.iter().any(|p| s.get(p).is_some_and(|x| x.connected)));
            let verdict = if pids.iter().any(|pid| facts.busy.contains(pid)) {
                (Status::Blocked, "uses the CPU now".into())
            } else {
                match connected {
                    Some(false) => (
                        Status::Safe,
                        format!("no build is connected, {} old", ago(facts.age_s(root))),
                    ),
                    Some(true) => (Status::Blocked, "a build is connected".into()),
                    None => (Status::Blocked, "cannot check its connections".into()),
                }
            };
            Draft::new(Kind::Daemon, "Gradle or Kotlin daemon", verdict).over(&facts.tree, &pids)
        })
        .collect()
}
