use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::engine::sessions::parse_iso8601_utc;
use crate::wrappers::fs;
use crate::wrappers::json::{self, JsonVal};
use crate::wrappers::parallel;

const MARK: &str = "\"name\":\"mcp__";
const CALL: &str = "\"type\":\"tool_use\"";

pub fn tool_key(server: &str) -> String {
    server
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' => c,
            _ => '_',
        })
        .collect()
}

type Calls = HashMap<String, String>;

fn collect_calls(line: &str, oldest: Option<SystemTime>, calls: &mut Calls) {
    if !line.contains(MARK) || !line.contains(CALL) {
        return;
    }
    let Ok(entry) = json::parse_str(line) else {
        return;
    };
    let made = entry
        .get("timestamp")
        .and_then(JsonVal::as_str)
        .and_then(parse_iso8601_utc);
    if made.is_some() && made < oldest {
        return;
    }
    let blocks = entry.get("message").and_then(|m| m.get("content"));
    for block in blocks.and_then(JsonVal::as_array).unwrap_or_default() {
        let text = |key: &str| block.get(key).and_then(JsonVal::as_str);
        let server = text("name")
            .and_then(|name| name.strip_prefix("mcp__"))
            .and_then(|name| name.split_once("__"));
        if let (Some("tool_use"), Some(id), Some((server, _))) = (text("type"), text("id"), server)
        {
            calls.insert(id.to_string(), server.to_string());
        }
    }
}

fn transcripts(dir: &Path, oldest: Option<SystemTime>, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let path = entry.path();
        if meta.is_dir() {
            transcripts(&path, oldest, out);
        } else if path.extension().is_some_and(|x| x == "jsonl") && meta.modified().ok() >= oldest {
            out.push(path);
        }
    }
}

fn calls_in(files: &[PathBuf], oldest: Option<SystemTime>) -> Calls {
    let mut calls = Calls::new();
    for file in files {
        let _ = fs::each_line(file, |line| collect_calls(line, oldest, &mut calls));
    }
    calls
}

pub fn count(home: &Path, now: SystemTime, days: u64) -> HashMap<String, u64> {
    let mut files = Vec::new();
    let oldest = now.checked_sub(Duration::from_secs(days * 86_400));
    transcripts(&home.join(".claude/projects"), oldest, &mut files);
    let (left, right): (Vec<_>, Vec<_>) =
        files.into_iter().enumerate().partition(|(i, _)| i % 2 == 0);
    let paths = |half: Vec<(usize, PathBuf)>| half.into_iter().map(|(_, p)| p).collect::<Vec<_>>();
    let (left, right) = (paths(left), paths(right));
    let (mut calls, more) = parallel::both(|| calls_in(&left, oldest), || calls_in(&right, oldest));
    calls.extend(more);
    let mut counts = HashMap::new();
    for server in calls.into_values() {
        *counts.entry(server).or_default() += 1;
    }
    counts
}
