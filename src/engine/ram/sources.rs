use std::collections::{HashMap, HashSet};

use crate::wrappers::json::{self, JsonVal};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRecord {
    pub pid: i32,
    pub started_s: Option<u64>,
    pub status: String,
    pub kind: String,
    pub session_id: Option<String>,
    pub cwd: String,
    pub since_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    pub address: String,
    pub pid: i32,
    pub state: String,
    pub since_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedModel {
    pub name: String,
    pub port: u64,
    pub busy: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sockets {
    pub listening: Vec<String>,
    pub connected: bool,
}

fn text(v: &JsonVal, key: &str) -> Option<String> {
    v.get(key)
        .and_then(JsonVal::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn parse_launchd(out: &str) -> HashMap<i32, String> {
    out.lines()
        .filter_map(|line| {
            let mut cols = line.split('\t');
            let pid = cols.next()?.trim().parse::<i32>().ok()?;
            let label = cols.nth(1)?.trim();
            Some((pid, label.to_string()))
        })
        .collect()
}

pub fn parse_claude_session(raw: &str) -> Option<AgentRecord> {
    let v = json::parse_str(raw).ok()?;
    Some(AgentRecord {
        pid: i32::try_from(v.get("pid")?.as_i64()?).ok()?,
        started_s: text(&v, "procStart").and_then(|t| parse_ctime(&t)),
        status: text(&v, "status").unwrap_or_default(),
        kind: text(&v, "kind").unwrap_or_default(),
        session_id: text(&v, "sessionId"),
        cwd: text(&v, "cwd").unwrap_or_default(),
        since_ms: v.get("statusUpdatedAt").and_then(JsonVal::as_u64),
    })
}

fn parse_ctime(t: &str) -> Option<u64> {
    let parts: Vec<&str> = t.split_whitespace().collect();
    let [_, month, day, clock, year] = parts.as_slice() else {
        return None;
    };
    let names = "JanFebMarAprMayJunJulAugSepOctNovDec";
    let month = names.find(month).filter(|at| at % 3 == 0)? / 3 + 1;
    let iso = format!("{year}-{month:02}-{day:0>2}T{clock}Z");
    crate::engine::sessions::parse_iso8601_utc(&iso)?
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

pub fn parse_terminal_addresses(raw: &str) -> Vec<String> {
    let Ok(v) = json::parse_str(raw) else {
        return Vec::new();
    };
    v.get("terminals")
        .and_then(JsonVal::as_array)
        .unwrap_or_default()
        .iter()
        .filter(|t| t.get("agent").and_then(JsonVal::as_str).is_some())
        .filter_map(|t| text(t, "address"))
        .collect()
}

pub fn parse_terminal(raw: &str) -> Option<Terminal> {
    let v = json::parse_str(raw).ok()?;
    Some(Terminal {
        address: text(&v, "address")?,
        pid: i32::try_from(v.get("pid")?.as_i64()?).ok()?,
        state: v
            .get("status")
            .and_then(|s| text(s, "state"))
            .unwrap_or_default(),
        since_ms: v.get("status_ms").and_then(JsonVal::as_u64),
    })
}

pub fn parse_loaded_models(raw: &str) -> Vec<(String, u64)> {
    let Ok(v) = json::parse_str(raw) else {
        return Vec::new();
    };
    v.get("data")
        .and_then(JsonVal::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|m| {
            let status = m.get("status")?;
            if status.get("value")?.as_str()? != "loaded" {
                return None;
            }
            let args = status.get("args")?.as_array()?;
            let at = args.iter().position(|a| a.as_str() == Some("--port"))?;
            let port = args.get(at + 1)?.as_str()?.parse::<u64>().ok()?;
            Some((text(m, "id")?, port))
        })
        .collect()
}

pub fn slots_are_idle(raw: &str) -> bool {
    json::parse_str(raw)
        .ok()
        .and_then(|v| {
            let slots = v.as_array()?;
            Some(
                slots
                    .iter()
                    .all(|s| s.get("is_processing").and_then(JsonVal::as_bool) == Some(false)),
            )
        })
        .unwrap_or(false)
}

pub fn parse_sockets(out: &str) -> HashMap<i32, Sockets> {
    let mut found: HashMap<i32, Sockets> = HashMap::new();
    let mut ports: HashSet<(i32, String)> = HashSet::new();
    let mut pid = 0;
    let mut address = String::new();
    for line in out.lines() {
        let Some((tag, value)) = line.split_at_checked(1) else {
            continue;
        };
        match tag {
            "p" => pid = value.parse().unwrap_or(0),
            "n" => address = value.to_string(),
            "T" if value == "ST=LISTEN" => {
                let port = address.rsplit(':').next().unwrap_or("").to_string();
                if ports.insert((pid, port.clone())) {
                    found.entry(pid).or_default().listening.push(port);
                }
            }
            "T" if value == "ST=ESTABLISHED" => found.entry(pid).or_default().connected = true,
            _ => {}
        }
    }
    found
}
