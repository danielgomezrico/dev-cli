use std::collections::HashSet;

use super::facts::Facts;
use super::item::{Kind, RamItem, Status};
use super::{apps, orphans, sessions};

type Rule = fn(&Facts) -> Vec<RamItem>;

const RULES: &[Rule] = &[
    sessions::find,
    apps::models,
    orphans::daemons,
    apps::simulators,
    apps::services,
    apps::apps,
    orphans::find,
];

fn guarded(facts: &Facts, item: RamItem) -> RamItem {
    let mut pids: Vec<i32> = item.procs.iter().map(|p| p.pid).collect();
    let reason = if item.status == Status::Blocked {
        None
    } else if facts.contains_caller(&pids) {
        Some("you run inside it".to_string())
    } else if pids.iter().any(|pid| !facts.tree.is_own(*pid)) {
        Some("runs a process of another user".to_string())
    } else {
        if item.kind == Kind::Session {
            pids.pop();
        }
        facts.protected_in(&pids).map(|name| format!("runs {name}"))
    };
    match reason {
        Some(why) => RamItem {
            status: Status::Blocked,
            why,
            ..item
        },
        None => item,
    }
}

fn without(facts: &Facts, mut item: RamItem, claimed: &HashSet<i32>) -> Option<RamItem> {
    let all = item.procs.len();
    item.procs.retain(|p| !claimed.contains(&p.pid));
    if item.procs.len() == all {
        return Some(item);
    }
    if item.status != Status::Blocked {
        item.status = Status::Blocked;
        item.why = "holds another item of this list".into();
    }
    let pids: Vec<i32> = item.procs.iter().map(|p| p.pid).collect();
    item.bytes = facts.tree.bytes(&pids);
    (!pids.is_empty()).then_some(item)
}

pub fn classify(facts: &Facts) -> Vec<RamItem> {
    let mut claimed = HashSet::new();
    let mut out: Vec<RamItem> = Vec::new();
    for rule in RULES {
        for item in rule(facts).into_iter().map(|i| guarded(facts, i)) {
            let Some(item) = without(facts, item, &claimed) else {
                continue;
            };
            claimed.extend(item.procs.iter().map(|p| p.pid));
            out.push(item);
        }
    }
    out.sort_by(|a, b| (a.status, b.bytes, &a.id).cmp(&(b.status, a.bytes, &b.id)));
    out
}
