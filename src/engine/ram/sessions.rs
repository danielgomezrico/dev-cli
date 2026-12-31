use super::facts::Facts;
use super::item::{ago, Action, Draft, Kind, RamItem, Status};
use super::names;
use super::sources::{AgentRecord, Terminal};
use crate::wrappers::proc_table::ProcInfo;

const HERDR_IDLE: &[&str] = &["idle", "done"];

struct Idle {
    seconds: u64,
}

pub fn find(facts: &Facts) -> Vec<RamItem> {
    let mut agents: Vec<(&ProcInfo, &'static str)> = facts
        .tree
        .own()
        .filter_map(|p| Some((p, names::agent(p)?)))
        .filter(|(p, _)| !has_agent_above(facts, p))
        .collect();
    agents.sort_by_key(|(p, _)| p.pid);
    agents
        .into_iter()
        .flat_map(|(p, agent)| items_of(facts, p, agent))
        .collect()
}

fn has_agent_above(facts: &Facts, p: &ProcInfo) -> bool {
    facts
        .tree
        .get(p.ppid)
        .is_some_and(|parent| names::agent(parent).is_some())
}

fn record_of<'a>(facts: &'a Facts, p: &ProcInfo) -> Option<&'a AgentRecord> {
    facts.sessions.iter().find(|r| {
        r.pid == p.pid
            && r.started_s
                .is_some_and(|s| s.abs_diff(p.started_us / 1_000_000) <= 2)
    })
}

fn terminal_of(facts: &Facts, pid: i32) -> Option<&Terminal> {
    facts
        .terminals
        .iter()
        .find(|t| facts.tree.is_under(pid, t.pid))
}

fn items_of(facts: &Facts, p: &ProcInfo, agent: &'static str) -> Vec<RamItem> {
    let record = record_of(facts, p);
    let terminal = terminal_of(facts, p.pid);
    let pids = facts.tree.subtree(p.pid);
    let name = record
        .and_then(|r| r.cwd.rsplit('/').next())
        .filter(|folder| !folder.is_empty())
        .map_or(agent.to_string(), |folder| format!("{agent} {folder}"));
    let resume = record
        .and_then(|r| r.session_id.as_ref().map(|id| (id, &r.cwd)))
        .map(|(id, cwd)| {
            format!(
                "cd '{}' && claude --resume {id}",
                cwd.replace('\'', "'\\''")
            )
        });
    let idle = idle_of(facts, &pids, record, terminal);
    let verdict = match &idle {
        Err(why) => (Status::Blocked, why.clone()),
        Ok(idle) if idle.seconds < facts.limits.idle_s => (
            Status::Blocked,
            format!("idle for only {}", ago(idle.seconds)),
        ),
        Ok(idle) if resume.is_none() => (
            Status::Ask,
            format!("idle {}, no known way to resume it", ago(idle.seconds)),
        ),
        Ok(idle) => (Status::Safe, format!("idle {}", ago(idle.seconds))),
    };
    let servers = match &idle {
        Ok(idle) if verdict.0 == Status::Blocked => mcp_item(facts, p, &name, idle.seconds),
        _ => None,
    };
    let action = terminal.map_or(Action::Signal, |t| Action::CloseTerminal {
        address: t.address.clone(),
    });
    let kept: std::collections::HashSet<i32> = servers
        .iter()
        .flat_map(|s: &RamItem| s.procs.iter().map(|r| r.pid))
        .collect();
    let rest: Vec<i32> = pids.into_iter().filter(|x| !kept.contains(x)).collect();
    let session = Draft::new(Kind::Session, name, verdict)
        .action(action)
        .resume(resume)
        .over(&facts.tree, &rest);
    std::iter::once(session).chain(servers).collect()
}

fn idle_of(
    facts: &Facts,
    pids: &[i32],
    record: Option<&AgentRecord>,
    terminal: Option<&Terminal>,
) -> Result<Idle, String> {
    if facts.contains_caller(pids) {
        return Err("you run inside it".into());
    }
    if let Some(t) = terminal.filter(|t| !HERDR_IDLE.contains(&t.state.as_str())) {
        return Err(format!("Herdr says {}", non_empty(&t.state, "unknown")));
    }
    if let Some(r) = record {
        if r.status != "idle" {
            return Err(format!("session is {}", non_empty(&r.status, "unknown")));
        }
        if r.kind != "interactive" {
            return Err("background session".into());
        }
    }
    let root = pids.last().copied().unwrap_or(0);
    if let Some(job) = facts
        .tree
        .children(root)
        .find(|kid| !names::is_session_helper(kid))
    {
        return Err(format!("runs {}", names::label(job)));
    }
    let since = [record.map(|r| r.since_ms), terminal.map(|t| t.since_ms)]
        .into_iter()
        .flatten()
        .collect::<Option<Vec<u64>>>()
        .and_then(|all| all.into_iter().max())
        .ok_or("cannot tell if it is idle")?;
    Ok(Idle {
        seconds: facts.now_ms.saturating_sub(since) / 1000,
    })
}

fn non_empty<'a>(text: &'a str, fallback: &'a str) -> &'a str {
    if text.is_empty() {
        fallback
    } else {
        text
    }
}

fn mcp_item(facts: &Facts, session: &ProcInfo, name: &str, idle_s: u64) -> Option<RamItem> {
    let pids: Vec<i32> = facts
        .tree
        .children(session.pid)
        .filter(|kid| names::is_mcp(kid))
        .flat_map(|kid| facts.tree.subtree(kid.pid))
        .collect();
    if pids.is_empty() {
        return None;
    }
    let why = format!("session idle {}; /mcp there reconnects", ago(idle_s));
    Some(
        Draft::new(
            Kind::Mcp,
            format!("MCP servers of {name}"),
            (Status::Ask, why),
        )
        .over(&facts.tree, &pids),
    )
}
