//! Live AI agent sessions and their recent transcripts.
//! Sources are undocumented app internals: read best-effort, never trusted
//! to *allow* a delete — only to block one.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Rollouts / transcripts written within this window count as live.
pub const RECENT: Duration = Duration::from_secs(2 * 3600);
const TAIL_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub agent: &'static str,
    pub cwd: PathBuf,
}

/// Claude Code `~/.claude/sessions/<pid>.json` (pid alive) and Codex
/// rollouts under `~/.codex/sessions` modified within `RECENT`.
pub fn live(home: &Path, now: SystemTime, alive: &dyn Fn(i32) -> bool) -> Vec<Session> {
    let mut out = Vec::new();
    for f in files_in(&home.join(".claude/sessions"), 1, |p| {
        p.extension().is_some_and(|e| e == "json")
    }) {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let pid = v.get("pid").and_then(|p| p.as_i64()).unwrap_or(0) as i32;
        let cwd = v.get("cwd").and_then(|c| c.as_str()).map(PathBuf::from);
        if let (true, Some(cwd)) = (alive(pid), cwd) {
            out.push(Session {
                agent: "claude",
                cwd,
            });
        }
    }
    for f in recent_files(&home.join(".codex/sessions"), 4, now, "jsonl") {
        if let Some(cwd) = first_line(&f).and_then(|l| find_cwd(&l)) {
            out.push(Session {
                agent: "codex",
                cwd,
            });
        }
    }
    out
}

/// Live Claude Code sessions as purge needs them: their ids (which name
/// their transcript, file history, todos…) and the oldest start time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaudeLive {
    pub ids: Vec<String>,
    /// Anything an agent wrote after this may belong to a live session.
    /// `UNIX_EPOCH` when a live session's start is unreadable (fail closed).
    pub since: Option<SystemTime>,
    /// A live session file omitted `sessionId`, so we cannot tell which
    /// transcript UUID it owns and must guard transcripts by `since` too.
    pub unnamed_live: bool,
}

/// `~/.claude/sessions/<pid>.json` whose pid is alive.
pub fn claude_live(home: &Path, alive: &dyn Fn(i32) -> bool) -> ClaudeLive {
    let mut live = ClaudeLive::default();
    for f in files_in(&home.join(".claude/sessions"), 1, |p| {
        p.extension().is_some_and(|e| e == "json")
    }) {
        let Some(v) = std::fs::read_to_string(&f)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        else {
            continue;
        };
        let pid = v.get("pid").and_then(|p| p.as_i64()).unwrap_or(0) as i32;
        if !alive(pid) {
            continue;
        }
        match v
            .get("sessionId")
            .and_then(|i| i.as_str())
            .filter(|s| !s.is_empty())
        {
            Some(id) => live.ids.push(id.to_string()),
            None => live.unnamed_live = true,
        }
        let start = v
            .get("startedAt")
            .and_then(parse_started_at)
            .unwrap_or(SystemTime::UNIX_EPOCH);
        live.since = Some(live.since.map_or(start, |s| s.min(start)));
    }
    live
}

fn parse_started_at(v: &serde_json::Value) -> Option<SystemTime> {
    if let Some(ms) = v.as_u64() {
        return Some(SystemTime::UNIX_EPOCH + Duration::from_millis(ms));
    }
    let s = v.as_str()?.trim();
    if let Ok(ms) = s.parse::<u64>() {
        return Some(SystemTime::UNIX_EPOCH + Duration::from_millis(ms));
    }
    parse_iso8601_utc(s)
}

/// Minimal RFC-3339 / ISO-8601 UTC timestamp parser (`YYYY-MM-DDTHH:MM:SS[.sss]Z`).
fn parse_iso8601_utc(s: &str) -> Option<SystemTime> {
    let (date, rest) = s.split_once('T')?;
    let mut d = date.split('-');
    let y: i64 = d.next()?.parse().ok()?;
    let m: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) || y < 1970 {
        return None;
    }
    let time = rest
        .strip_suffix('Z')
        .unwrap_or_else(|| rest.split(['+', '-']).next().unwrap_or(rest));
    let mut t = time.split(':');
    let hh: u64 = t.next()?.parse().ok()?;
    let mm: u64 = t.next()?.parse().ok()?;
    let sec_part = t.next()?;
    let ss: u64 = sec_part.split('.').next()?.parse().ok()?;
    if hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    let days = days_from_civil(y, m, day)?;
    let secs = (days as u64)
        .checked_mul(86_400)?
        .checked_add(hh * 3600 + mm * 60 + ss)?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
}

/// Howard Hinnant's civil-from-epoch algorithm (days since 1970-01-01).
fn days_from_civil(y: i64, m: u32, d: u32) -> Option<i64> {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u32;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + i64::from(doe) - 719_468;
    (days >= 0).then_some(days)
}

/// Tails of Claude Code and Codex transcripts written within `RECENT`.
pub fn recent_transcripts(home: &Path, now: SystemTime) -> Vec<String> {
    let mut files = recent_files(&home.join(".claude/projects"), 2, now, "jsonl");
    files.extend(recent_files(&home.join(".codex/sessions"), 4, now, "jsonl"));
    files.iter().filter_map(|f| tail(f, TAIL_BYTES)).collect()
}

fn recent_files(dir: &Path, depth: usize, now: SystemTime, ext: &str) -> Vec<PathBuf> {
    files_in(dir, depth, |p| p.extension().is_some_and(|e| e == ext))
        .into_iter()
        .filter(|p| {
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .is_ok_and(|t| now.duration_since(t).map(|d| d < RECENT).unwrap_or(true))
        })
        .collect()
}

/// Files up to `depth` levels below `dir` (dir's own files = depth 1).
/// Directories are pruned by mtime-agnostic walk, bounded to 20k entries.
fn files_in(dir: &Path, depth: usize, keep: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut budget = 20_000usize;
    let mut stack = vec![(dir.to_path_buf(), 1usize)];
    while let Some((d, level)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            if budget == 0 {
                return out;
            }
            budget -= 1;
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() && level < depth => stack.push((p, level + 1)),
                Ok(t) if t.is_file() && keep(&p) => out.push(p),
                _ => {}
            }
        }
    }
    out
}

fn first_line(path: &Path) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let n = f.read(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf[..n]);
    text.lines().next().map(str::to_string)
}

/// First `"cwd":"…"` value anywhere in a JSON line.
fn find_cwd(line: &str) -> Option<PathBuf> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    fn walk(v: &serde_json::Value) -> Option<String> {
        match v {
            serde_json::Value::Object(m) => {
                if let Some(s) = m.get("cwd").and_then(|c| c.as_str()) {
                    return Some(s.to_string());
                }
                m.values().find_map(walk)
            }
            _ => None,
        }
    }
    walk(&v).map(PathBuf::from)
}

fn tail(path: &Path, bytes: u64) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(bytes))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(p: &Path, s: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }

    #[test]
    fn claude_sessions_need_live_pid() {
        let h = TempDir::new().unwrap();
        write(
            &h.path().join(".claude/sessions/11.json"),
            r#"{"pid":11,"cwd":"/w/a"}"#,
        );
        write(
            &h.path().join(".claude/sessions/12.json"),
            r#"{"pid":12,"cwd":"/w/b"}"#,
        );
        let s = live(h.path(), SystemTime::now(), &|pid| pid == 11);
        assert_eq!(
            s,
            vec![Session {
                agent: "claude",
                cwd: PathBuf::from("/w/a")
            }]
        );
    }

    #[test]
    fn claude_live_ids_and_oldest_start() {
        let h = TempDir::new().unwrap();
        write(
            &h.path().join(".claude/sessions/11.json"),
            r#"{"pid":11,"sessionId":"aaa","startedAt":2000}"#,
        );
        write(
            &h.path().join(".claude/sessions/12.json"),
            r#"{"pid":12,"sessionId":"bbb","startedAt":1000}"#,
        );
        write(
            &h.path().join(".claude/sessions/13.json"),
            r#"{"pid":13,"sessionId":"dead","startedAt":10}"#,
        );
        let mut l = claude_live(h.path(), &|pid| pid != 13);
        l.ids.sort();
        assert_eq!(l.ids, vec!["aaa", "bbb"]);
        assert_eq!(
            l.since,
            Some(SystemTime::UNIX_EPOCH + Duration::from_millis(1000))
        );
    }

    #[test]
    fn claude_live_unreadable_start_fails_closed() {
        let h = TempDir::new().unwrap();
        write(&h.path().join(".claude/sessions/11.json"), r#"{"pid":11}"#);
        let l = claude_live(h.path(), &|_| true);
        assert_eq!(l.since, Some(SystemTime::UNIX_EPOCH));
        assert!(l.unnamed_live);
        assert!(claude_live(h.path(), &|_| false).since.is_none());
    }

    #[test]
    fn claude_live_parses_iso8601_started_at() {
        let h = TempDir::new().unwrap();
        write(
            &h.path().join(".claude/sessions/11.json"),
            r#"{"pid":11,"sessionId":"s1","startedAt":"2026-12-28T00:00:00.000Z"}"#,
        );
        let l = claude_live(h.path(), &|_| true);
        assert_eq!(l.ids, vec!["s1"]);
        assert!(!l.unnamed_live);
        assert_eq!(
            l.since,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_416_000))
        );
    }

    #[test]
    fn codex_rollout_cwd_when_recent() {
        let h = TempDir::new().unwrap();
        write(
            &h.path().join(".codex/sessions/2026/12/19/rollout-1.jsonl"),
            "{\"type\":\"session_meta\",\"payload\":{\"cwd\":\"/w/c\"}}\n{}\n",
        );
        let s = live(h.path(), SystemTime::now(), &|_| false);
        assert_eq!(
            s,
            vec![Session {
                agent: "codex",
                cwd: PathBuf::from("/w/c")
            }]
        );
        let later = SystemTime::now() + Duration::from_secs(3 * 3600);
        assert!(live(h.path(), later, &|_| false).is_empty());
    }

    #[test]
    fn transcripts_tail_recent_files() {
        let h = TempDir::new().unwrap();
        write(
            &h.path().join(".claude/projects/-x/abc.jsonl"),
            "cd /repo/wt/feat\n",
        );
        let t = recent_transcripts(h.path(), SystemTime::now());
        assert_eq!(t.len(), 1);
        assert!(t[0].contains("/repo/wt/feat"));
    }
}
