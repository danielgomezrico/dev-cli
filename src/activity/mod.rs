//! Ongoing-work detection: what must never be deleted right now.
//! One snapshot per command (all processes' cwd + open files, agent
//! sessions, recent transcripts); every check is a pure lookup on it.

pub mod sessions;
pub mod worktree;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::runner::Runner;

/// Build tools and the artifact dirs they write. An artifact name not
/// listed anywhere is guarded by every tool (unknown = careful).
const WRITERS: &[(&[&str], &[&str])] = &[
    (
        &["cargo", "rustc", "cargo-clippy", "rust-analyzer"],
        &["target"],
    ),
    (
        &["java", "gradle", "gradlew", "kotlin", "kotlin-daemon"],
        &[
            "build",
            ".gradle",
            ".kotlin",
            ".cxx",
            ".externalNativeBuild",
        ],
    ),
    (
        &[
            "xcodebuild",
            "swift",
            "swift-build",
            "swift-frontend",
            "clang",
            "ld",
            "pod",
        ],
        &["build", ".build", "DerivedData", "Pods"],
    ),
    (
        &[
            "node", "npm", "npx", "pnpm", "yarn", "bun", "deno", "tsc", "vite", "next", "metro",
            "esbuild", "turbo",
        ],
        &[
            "node_modules",
            ".next",
            ".nuxt",
            "dist",
            "build",
            ".turbo",
            ".cache",
            ".expo",
            "coverage",
            ".nyc_output",
        ],
    ),
    (&["flutter", "dart"], &["build", ".dart_tool"]),
    (
        &[
            "python", "python3", "pip", "pip3", "uv", "poetry", "pytest", "mypy", "ruff", "tox",
        ],
        &[
            "__pycache__",
            ".pytest_cache",
            ".mypy_cache",
            ".ruff_cache",
            ".tox",
            ".venv",
            "venv",
            "env",
            "htmlcov",
            ".coverage",
            "staticfiles",
        ],
    ),
    (&["go"], &["bin"]),
    (
        &["ruby", "bundle", "rails", "rake"],
        &["vendor", ".bundle", "tmp", "log"],
    ),
    (
        &["make", "cmake", "ninja"],
        &["build", "out", "bin", "target", "dist"],
    ),
];

/// Writes newer than this inside an artifact dir mean a build is running.
pub const RECENT_WRITE: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Proc {
    pub pid: i32,
    pub ppid: i32,
    pub comm: String,
    pub cwd: Option<PathBuf>,
    pub files: Vec<PathBuf>,
}

#[derive(Debug)]
pub struct Activity {
    pub procs: Vec<Proc>,
    /// cwd of `dev` and of every ancestor process (the calling agent, its shell…).
    pub caller_cwds: Vec<PathBuf>,
    pub sessions: Vec<sessions::Session>,
    /// Tail of every recently written agent transcript.
    pub transcripts: Vec<String>,
    pub now: SystemTime,
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            procs: Vec::new(),
            caller_cwds: Vec::new(),
            sessions: Vec::new(),
            transcripts: Vec::new(),
            now: SystemTime::now(),
        }
    }
}

impl Activity {
    /// Take the snapshot. `self_pid` is `dev`'s pid.
    pub fn capture(runner: &dyn Runner, home: &Path, self_pid: i32) -> Self {
        let mut procs = parse_lsof(
            &runner
                .run_timeout(
                    "lsof",
                    &["-n", "-P", "-w", "+c", "0", "-Fpcfn"],
                    None,
                    Duration::from_secs(15),
                )
                .stdout,
        );
        let parents = parse_ps(
            &runner
                .run_timeout("ps", &["-axo", "pid=,ppid="], None, Duration::from_secs(5))
                .stdout,
        );
        for p in &mut procs {
            p.ppid = parents.get(&p.pid).copied().unwrap_or(0);
        }
        let now = SystemTime::now();
        let caller_cwds = ancestor_cwds(&procs, &parents, self_pid);
        let sessions = sessions::live(home, now, &|pid| {
            procs.iter().any(|p| p.pid == pid) || crate::sys::pid_alive(pid)
        });
        let transcripts = sessions::recent_transcripts(home, now);
        Self {
            procs,
            caller_cwds,
            sessions,
            transcripts,
            now,
        }
    }

    /// Why `path` is in use right now, if it is.
    pub fn in_use(&self, path: &Path) -> Option<String> {
        for p in &self.procs {
            if p.cwd.as_deref().is_some_and(|c| c.starts_with(path)) {
                return Some(format!("in use: {} pid {} works inside", p.comm, p.pid));
            }
            if p.files.iter().any(|f| f.starts_with(path)) {
                return Some(format!("in use: {} pid {} has files open", p.comm, p.pid));
            }
        }
        if self.caller_cwds.iter().any(|c| c.starts_with(path)) {
            return Some("contains the calling agent's working dir".to_string());
        }
        if let Some(s) = self.sessions.iter().find(|s| s.cwd.starts_with(path)) {
            return Some(format!("contains a live {} session", s.agent));
        }
        None
    }

    /// A tool that writes `artifact` running inside `project`, or recent
    /// writes in `artifact`.
    pub fn build_running(&self, project: &Path, artifact: Option<&Path>) -> Option<String> {
        let dir_name = artifact
            .and_then(|a| a.strip_prefix(project).ok())
            .and_then(|rel| rel.components().next())
            .map(|c| c.as_os_str().to_string_lossy().into_owned());
        if let Some(p) = self.procs.iter().find(|p| {
            writes(&p.comm, dir_name.as_deref())
                && p.cwd.as_deref().is_some_and(|c| c.starts_with(project))
        }) {
            return Some(format!("build running: {} pid {}", p.comm, p.pid));
        }
        if let Some(a) = artifact {
            if recently_written(a, self.now, RECENT_WRITE) {
                return Some("written in the last 10 min (build likely running)".to_string());
            }
        }
        None
    }

    /// Any build tool running anywhere (gates shared global caches).
    pub fn any_build(&self) -> Option<String> {
        self.procs
            .iter()
            .find(|p| {
                is_build_tool(&p.comm) && p.cwd.as_deref().is_some_and(|c| c != Path::new("/"))
            })
            .map(|p| format!("{} pid {}", p.comm, p.pid))
    }

    /// `path` appears in a recent agent transcript (an agent works there).
    pub fn mentioned(&self, path: &Path) -> bool {
        let s = path.to_string_lossy();
        s.len() > 1 && self.transcripts.iter().any(|t| t.contains(s.as_ref()))
    }
}

fn tool_name(comm: &str) -> &str {
    let base = comm.rsplit('/').next().unwrap_or(comm);
    if base.starts_with("python3.") {
        "python3"
    } else if base.starts_with("node-") {
        "node"
    } else {
        base
    }
}

fn is_build_tool(comm: &str) -> bool {
    let t = tool_name(comm);
    WRITERS.iter().any(|(tools, _)| tools.contains(&t))
}

/// Does `comm` write artifact dir `dir`? Unknown dir names: any build tool.
fn writes(comm: &str, dir: Option<&str>) -> bool {
    let t = tool_name(comm);
    match dir {
        Some(d) if WRITERS.iter().any(|(_, dirs)| dirs.contains(&d)) => WRITERS
            .iter()
            .any(|(tools, dirs)| tools.contains(&t) && dirs.contains(&d)),
        _ => is_build_tool(comm),
    }
}

/// `lsof -Fpcfn`: `p<pid>`, `c<command>`, then per file `f<fd>` and `n<name>`.
pub fn parse_lsof(out: &str) -> Vec<Proc> {
    let mut procs: Vec<Proc> = Vec::new();
    let mut fd = String::new();
    for line in out.lines() {
        let (tag, rest) = match line.char_indices().nth(1) {
            Some((i, _)) => (&line[..i], &line[i..]),
            None => continue,
        };
        match tag {
            "p" => {
                if let Ok(pid) = rest.parse() {
                    procs.push(Proc {
                        pid,
                        ..Proc::default()
                    });
                }
            }
            "c" => {
                if let Some(p) = procs.last_mut() {
                    p.comm = rest.to_string();
                }
            }
            "f" => fd = rest.to_string(),
            "n" => {
                let Some(p) = procs.last_mut() else { continue };
                if !rest.starts_with('/') {
                    continue;
                }
                let path = PathBuf::from(rest.split(" (").next().unwrap_or(rest));
                match fd.as_str() {
                    "cwd" => p.cwd = Some(path),
                    "txt" | "rtd" | "mem" => {}
                    _ => p.files.push(path),
                }
            }
            _ => {}
        }
    }
    procs
}

/// `ps -axo pid=,ppid=` → pid → ppid.
pub fn parse_ps(out: &str) -> HashMap<i32, i32> {
    out.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .collect()
}

fn ancestor_cwds(procs: &[Proc], parents: &HashMap<i32, i32>, self_pid: i32) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut pid = self_pid;
    for _ in 0..64 {
        if pid <= 1 {
            break;
        }
        if let Some(c) = procs
            .iter()
            .find(|p| p.pid == pid)
            .and_then(|p| p.cwd.clone())
        {
            if c != Path::new("/") {
                out.push(c);
            }
        }
        pid = parents.get(&pid).copied().unwrap_or(0);
    }
    if let Ok(c) = std::env::current_dir() {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// `dir` or any entry up to two levels below it modified within `window`.
/// Bounded: stops after 5000 entries.
pub fn recently_written(dir: &Path, now: SystemTime, window: Duration) -> bool {
    let fresh = |p: &Path| {
        std::fs::symlink_metadata(p)
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).map(|d| d < window).unwrap_or(true))
    };
    if fresh(dir) {
        return true;
    }
    let mut budget = 5000usize;
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            if budget == 0 {
                return false;
            }
            budget -= 1;
            let p = e.path();
            if fresh(&p) {
                return true;
            }
            if depth < 1 && e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push((p, depth + 1));
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const LSOF: &str = "p100\ncclaude\nfcwd\nn/Users/me/repo/wt/feat\nf3\nn/Users/me/repo/wt/feat/log.txt\np200\nccargo\nfcwd\nn/Users/me/proj\nf4\nn/dev/null\nftxt\nn/usr/bin/cargo\np300\ncbash\nfcwd\nn/\n";

    fn act() -> Activity {
        Activity {
            procs: parse_lsof(LSOF),
            caller_cwds: vec![PathBuf::from("/Users/me/agent/here")],
            now: SystemTime::now(),
            ..Activity::default()
        }
    }

    #[test]
    fn parses_cwd_and_files() {
        let p = parse_lsof(LSOF);
        assert_eq!(p.len(), 3);
        assert_eq!(
            p[0].cwd.as_deref(),
            Some(Path::new("/Users/me/repo/wt/feat"))
        );
        assert_eq!(
            p[0].files,
            vec![PathBuf::from("/Users/me/repo/wt/feat/log.txt")]
        );
        assert_eq!(p[1].files, vec![PathBuf::from("/dev/null")]);
    }

    #[test]
    fn in_use_by_cwd_open_file_or_caller() {
        let a = act();
        assert!(a
            .in_use(Path::new("/Users/me/repo/wt/feat"))
            .unwrap()
            .contains("claude"));
        assert!(a.in_use(Path::new("/Users/me/repo/wt")).is_some());
        assert!(a
            .in_use(Path::new("/Users/me/agent"))
            .unwrap()
            .contains("calling agent"));
        assert!(a.in_use(Path::new("/Users/me/agent/here/target")).is_none());
        assert!(a.in_use(Path::new("/Users/me/other")).is_none());
    }

    #[test]
    fn build_tool_in_project_blocks() {
        let a = act();
        assert!(a
            .build_running(Path::new("/Users/me/proj"), None)
            .unwrap()
            .contains("cargo"));
        assert!(a.build_running(Path::new("/Users/me/repo"), None).is_none());
        assert!(a.any_build().is_some());
    }

    #[test]
    fn only_tools_that_write_the_artifact_block_it() {
        let a = act();
        let proj = Path::new("/Users/me/proj");
        assert!(a
            .build_running(proj, Some(&proj.join("target")))
            .unwrap()
            .contains("cargo"));
        assert!(a
            .build_running(proj, Some(&proj.join("node_modules")))
            .is_none());
        assert!(
            a.build_running(proj, Some(&proj.join("weird-out")))
                .is_some(),
            "unknown dir: careful"
        );
        assert!(writes("python3.13", Some("__pycache__")));
        assert!(!writes("python3.13", Some("target")));
    }

    #[test]
    fn session_cwd_blocks() {
        let mut a = act();
        a.sessions.push(sessions::Session {
            agent: "claude",
            cwd: PathBuf::from("/x/y"),
        });
        assert!(a
            .in_use(Path::new("/x"))
            .unwrap()
            .contains("claude session"));
    }

    #[test]
    fn mention_in_transcript() {
        let mut a = act();
        a.transcripts
            .push("cd /Users/me/repo/.claude/worktrees/feat && cargo test".into());
        assert!(a.mentioned(Path::new("/Users/me/repo/.claude/worktrees/feat")));
        assert!(!a.mentioned(Path::new("/Users/me/repo/.claude/worktrees/other")));
    }

    #[test]
    fn recent_writes_detected() {
        let d = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(d.path().join("debug/deps")).unwrap();
        assert!(recently_written(d.path(), SystemTime::now(), RECENT_WRITE));
        let later = SystemTime::now() + Duration::from_secs(3600);
        assert!(!recently_written(d.path(), later, RECENT_WRITE));
    }

    #[test]
    fn parse_ps_pairs() {
        let m = parse_ps("  1   0\n 42  1\nbad\n");
        assert_eq!(m.get(&42), Some(&1));
    }
}
