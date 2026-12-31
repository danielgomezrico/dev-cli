use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::wrappers::fs;
use crate::wrappers::parallel;

const MARK: &str = "\"name\":\"mcp__";

pub fn tool_key(server: &str) -> String {
    server
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' => c,
            _ => '_',
        })
        .collect()
}

pub fn count_in(line: &str, counts: &mut HashMap<String, u64>) {
    for (at, _) in line.match_indices(MARK) {
        let rest = &line[at + MARK.len()..];
        let Some(end) = rest.find('"') else { continue };
        if let Some((server, _)) = rest[..end].split_once("__") {
            *counts.entry(server.to_string()).or_default() += 1;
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

fn count_files(files: &[PathBuf]) -> HashMap<String, u64> {
    let mut counts = HashMap::new();
    for file in files {
        let _ = fs::each_line(file, |line| count_in(line, &mut counts));
    }
    counts
}

pub fn count(home: &Path, now: SystemTime, days: u64) -> HashMap<String, u64> {
    let mut files = Vec::new();
    let oldest = now.checked_sub(Duration::from_secs(days * 86_400));
    transcripts(&home.join(".claude/projects"), oldest, &mut files);
    let (left, right): (Vec<_>, Vec<_>) =
        files.into_iter().enumerate().partition(|(i, _)| i % 2 == 0);
    let paths = |half: Vec<(usize, PathBuf)>| half.into_iter().map(|(_, p)| p).collect::<Vec<_>>();
    let (left, right) = (paths(left), paths(right));
    let (mut counts, more) = parallel::both(|| count_files(&left), || count_files(&right));
    for (name, n) in more {
        *counts.entry(name).or_default() += n;
    }
    counts
}
