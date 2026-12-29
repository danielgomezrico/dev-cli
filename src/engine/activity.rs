//! Ongoing-work detection: what must never be deleted right now.
//! One snapshot per command (all processes' cwd + open files, agent
//! sessions, recent transcripts); every check is a pure lookup on it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::sessions;
use crate::wrappers::process::Runner;

/// Build tools and the artifact dirs they write. An artifact name not
/// listed anywhere is guarded by every tool (unknown = careful).
const WRITERS: &[(&[&str], &[&str])] = &[
    (&["cargo", "rustc", "cargo-clippy"], &["target"]),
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

/// Runtimes that also host long-lived servers (MCP, LSP, IDE helpers).
const INTERPRETERS: &[&str] = &[
    "node", "python", "python3", "ruby", "java", "dart", "deno", "bun",
];

/// Writes newer than this inside an artifact dir mean a build is running.
pub const RECENT_WRITE: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Proc {
    pub pid: i32,
    pub ppid: i32,
    pub comm: String,
    pub args: String,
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
    /// Set when the process list could not be read: then everything is in
    /// use (fail closed).
    pub blind: Option<String>,
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            procs: Vec::new(),
            caller_cwds: Vec::new(),
            sessions: Vec::new(),
            transcripts: Vec::new(),
            now: SystemTime::now(),
            blind: None,
        }
    }
}

fn tool_path(candidates: &[&'static str], fallback: &'static str) -> &'static str {
    candidates
        .iter()
        .copied()
        .find(|p| Path::new(p).is_file())
        .unwrap_or(fallback)
}

/// All processes with cwd + open files; `Err` when the list is unusable
/// (lsof missing, timed out, or our own pid absent from its output).
pub fn snapshot_procs(runner: &dyn Runner, self_pid: i32) -> Result<Vec<Proc>, String> {
    let lsof = tool_path(&["/usr/sbin/lsof", "/usr/bin/lsof", "/bin/lsof"], "lsof");
    let out = runner.run_timeout(
        lsof,
        &["-n", "-P", "-w", "+c", "0", "-Fpcfn"],
        None,
        Duration::from_secs(15),
    );
    let procs = parse_lsof(&out.stdout);
    if procs.iter().any(|p| p.pid == self_pid) {
        Ok(procs)
    } else {
        Err("cannot check running processes (lsof failed or timed out)".to_string())
    }
}

pub fn capture_live(runner: &dyn Runner, home: &Path, self_pid: i32) -> Activity {
    Activity::capture_snapshot(runner, home, self_pid)
}

impl Activity {
    pub fn capture(runner: &dyn Runner, home: &Path, self_pid: i32) -> Self {
        Self::capture_snapshot(runner, home, self_pid)
    }

    pub(crate) fn capture_snapshot(runner: &dyn Runner, home: &Path, self_pid: i32) -> Self {
        let (mut procs, blind) = match snapshot_procs(runner, self_pid) {
            Ok(p) => (p, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let ps = tool_path(&["/bin/ps", "/usr/bin/ps"], "ps");
        let ps_out = runner
            .run_timeout(
                ps,
                &["-axo", "pid=,ppid=,args="],
                None,
                Duration::from_secs(5),
            )
            .stdout;
        let parents = parse_ps(&ps_out);
        let cmdlines = parse_ps_args(&ps_out);
        for p in &mut procs {
            p.ppid = parents.get(&p.pid).copied().unwrap_or(0);
            if let Some(a) = cmdlines.get(&p.pid) {
                p.args = a.clone();
            }
        }
        let now = SystemTime::now();
        let caller_cwds = ancestor_cwds(&procs, &parents, self_pid);
        let sessions = sessions::live(home, now, &|pid| {
            procs.iter().any(|p| p.pid == pid) || crate::wrappers::sys::pid_alive(pid)
        });
        let transcripts = sessions::recent_transcripts(home, now);
        Self {
            procs,
            caller_cwds,
            sessions,
            transcripts,
            now,
            blind,
        }
    }

    /// Re-read processes right before a delete (cheap: one lsof).
    pub fn refresh_procs(&mut self, runner: &dyn Runner, self_pid: i32) {
        match snapshot_procs(runner, self_pid) {
            Ok(p) => {
                self.procs = p;
                self.blind = None;
            }
            Err(e) => self.blind = Some(e),
        }
        self.now = SystemTime::now();
    }

    /// Why `path` is in use right now, if it is.
    pub fn in_use(&self, path: &Path) -> Option<String> {
        if let Some(b) = &self.blind {
            return Some(b.clone());
        }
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
            !is_non_build_daemon(&p.comm, &p.args)
                && writes(&p.comm, dir_name.as_deref())
                && p.cwd.as_deref().is_some_and(|c| c.starts_with(project))
        }) {
            return Some(format!("build running: {} pid {}", p.comm, p.pid));
        }
        if let Some(a) = artifact {
            if let Some(why) = recently_written(a, self.now, RECENT_WRITE) {
                return Some(why.to_string());
            }
        }
        None
    }

    /// A build running (gates shared caches): a dedicated build tool
    /// anywhere, a Gradle daemon, or an interpreter (node, python…) working
    /// inside one of `projects`. Long-lived servers elsewhere don't count.
    pub fn any_build(&self, projects: &[PathBuf]) -> Option<String> {
        if let Some(b) = &self.blind {
            return Some(b.clone());
        }
        self.procs
            .iter()
            .find(|p| {
                let Some(cwd) = p.cwd.as_deref() else {
                    return false;
                };
                if is_non_build_daemon(&p.comm, &p.args) {
                    return false;
                }
                let t = tool_name(&p.comm);
                if INTERPRETERS.contains(&t) {
                    projects.iter().any(|r| cwd.starts_with(r))
                        || (t == "java" && cwd.components().any(|c| c.as_os_str() == ".gradle"))
                } else {
                    is_build_tool(&p.comm)
                }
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

/// Long-lived IDE language servers, MCP servers and tooling daemons share an
/// interpreter/SDK binary name (`dart`, `node`, `python`, `java`, `flutter`)
/// with actual build commands, and keep their `cwd` on the project all day.
/// Open files (`lsof`) and recent writes still protect active work.
fn is_non_build_daemon(comm: &str, args: &str) -> bool {
    let t = tool_name(comm);
    if t == "rust-analyzer" {
        return true;
    }
    if args.is_empty() {
        return false;
    }
    let a = args.to_ascii_lowercase();
    match t {
        "dart" => [
            "language-server",
            "analysis_server",
            "mcp-server",
            "dart_mcp",
            "tooling-daemon",
            "devtools",
        ]
        .iter()
        .any(|k| a.contains(k)),
        "flutter" => a.contains(" daemon") || a.ends_with("flutter_tools.snapshot daemon"),
        "node" | "bun" | "deno" => [
            "mcp",
            "tsserver",
            "typescript-language-server",
            "vtsls",
            "eslint_d",
            "vscode-eslint",
            "eslint-server",
            "tailwind",
            "vscode-",
            "copilot",
            "gitnexus",
            "pyright",
            "svelte-language-server",
            "vue-language-server",
            "astro-ls",
            "biome lsp-proxy",
        ]
        .iter()
        .any(|k| a.contains(k)),
        "python" | "python3" => [
            "mcp",
            "pylsp",
            "pyright",
            "basedpyright",
            "jedi-language-server",
            "ruff server",
            "dmypy",
        ]
        .iter()
        .any(|k| a.contains(k)),
        "java" => ["jdtls", "eclipse.jdt.ls", "kotlin-language-server"]
            .iter()
            .any(|k| a.contains(k)),
        _ => false,
    }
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

/// `ps -axo pid=,ppid=[,args=]` → pid → ppid.
pub fn parse_ps(out: &str) -> HashMap<i32, i32> {
    out.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .collect()
}

/// `ps -axo pid=,ppid=,args=` → pid → args text.
pub fn parse_ps_args(out: &str) -> HashMap<i32, String> {
    out.lines()
        .filter_map(|l| {
            let trimmed = l.trim_start();
            let (pid_s, rest) = trimmed.split_once(char::is_whitespace)?;
            let pid: i32 = pid_s.parse().ok()?;
            let rest = rest.trim_start();
            let (_ppid_s, args) = rest.split_once(char::is_whitespace)?;
            let args = args.trim();
            (!args.is_empty()).then(|| (pid, args.to_string()))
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
pub fn recently_written(dir: &Path, now: SystemTime, window: Duration) -> Option<&'static str> {
    const WRITTEN: &str = "written in the last 10 min (build likely running)";
    let fresh = |p: &Path| {
        std::fs::symlink_metadata(p)
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).map(|d| d < window).unwrap_or(true))
    };
    if fresh(dir) {
        return Some(WRITTEN);
    }
    let mut budget = WRITE_SCAN_BUDGET;
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            if budget == 0 {
                // Unchecked entries could be fresh: fail closed.
                return Some("too many files to check for recent writes");
            }
            budget -= 1;
            let p = e.path();
            if fresh(&p) {
                return Some(WRITTEN);
            }
            if depth < 1 && e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push((p, depth + 1));
            }
        }
    }
    None
}

/// Entries `recently_written` may stat before giving up (and blocking).
const WRITE_SCAN_BUDGET: usize = 50_000;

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
        assert!(
            a.any_build(&[]).unwrap().contains("cargo"),
            "cargo counts anywhere"
        );
        let mut b = Activity::default();
        b.procs.push(Proc {
            pid: 5,
            comm: "node".into(),
            cwd: Some("/Users/me/mcp".into()),
            ..Proc::default()
        });
        assert!(
            b.any_build(&[PathBuf::from("/Users/me/proj")]).is_none(),
            "MCP server elsewhere"
        );
        assert!(b.any_build(&[PathBuf::from("/Users/me/mcp")]).is_some());
        b.procs[0] = Proc {
            pid: 6,
            comm: "java".into(),
            cwd: Some("/Users/me/.gradle/daemon/8.5".into()),
            ..Proc::default()
        };
        assert!(b.any_build(&[]).unwrap().contains("java"), "gradle daemon");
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
        assert!(recently_written(d.path(), SystemTime::now(), RECENT_WRITE).is_some());
        let later = SystemTime::now() + Duration::from_secs(3600);
        assert!(recently_written(d.path(), later, RECENT_WRITE).is_none());
    }

    #[test]
    fn too_many_entries_fails_closed() {
        let d = tempfile::TempDir::new().unwrap();
        for i in 0..(WRITE_SCAN_BUDGET / 1000 + 1) {
            let sub = d.path().join(format!("s{i}"));
            std::fs::create_dir(&sub).unwrap();
            for j in 0..1000 {
                std::fs::File::create(sub.join(j.to_string())).unwrap();
            }
        }
        let later = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(
            recently_written(d.path(), later, RECENT_WRITE),
            Some("too many files to check for recent writes")
        );
    }

    #[test]
    fn lsof_failure_blocks_everything() {
        use crate::engine::mothers::FakeRunner;
        let r = FakeRunner::new(&[]);
        let a = Activity::capture(&r, Path::new("/nonexistent-home"), 4242);
        assert!(a.blind.is_some());
        assert!(a
            .in_use(Path::new("/any/path"))
            .unwrap()
            .contains("cannot check"));
        assert!(a.any_build(&[]).is_some());
    }

    #[test]
    fn lsof_output_without_own_pid_is_unusable() {
        use crate::engine::mothers::FakeRunner;
        use crate::wrappers::process::RunResult;
        let r = FakeRunner::new(&[]).respond_if(
            "/usr/sbin/lsof",
            "-Fpcfn",
            RunResult::success(LSOF.into()),
        );
        assert!(snapshot_procs(&r, 4242).is_err());
        let ok = format!("{LSOF}p4242\ncdev\n");
        let r = FakeRunner::new(&[]).respond_if("/usr/sbin/lsof", "-Fpcfn", RunResult::success(ok));
        assert_eq!(snapshot_procs(&r, 4242).unwrap().len(), 4);
    }

    #[test]
    fn parse_ps_pairs() {
        let m = parse_ps("  1   0\n 42  1\nbad\n");
        assert_eq!(m.get(&42), Some(&1));
        let full = "  1   0 /sbin/launchd\n 77  42 /sdk/bin/dart language-server --protocol=lsp\n";
        assert_eq!(parse_ps(full).get(&77), Some(&42));
        assert_eq!(
            parse_ps_args(full).get(&77).map(String::as_str),
            Some("/sdk/bin/dart language-server --protocol=lsp")
        );
    }

    #[test]
    fn idle_lsp_and_mcp_daemons_do_not_block_project_artifacts() {
        let proj = PathBuf::from("/Users/me/projects/med");
        let mut a = Activity {
            procs: vec![
                Proc {
                    pid: 10,
                    comm: "dart".into(),
                    args: "/sdk/bin/dart language-server --client-id=vscode".into(),
                    cwd: Some(proj.clone()),
                    ..Proc::default()
                },
                Proc {
                    pid: 11,
                    comm: "dart".into(),
                    args: "/sdk/bin/dart mcp-server".into(),
                    cwd: Some(proj.clone()),
                    ..Proc::default()
                },
                Proc {
                    pid: 12,
                    comm: "node".into(),
                    args: "/usr/local/bin/node /opt/gitnexus/mcp.js".into(),
                    cwd: Some(proj.clone()),
                    ..Proc::default()
                },
            ],
            now: SystemTime::now(),
            ..Activity::default()
        };
        assert!(a.build_running(&proj, Some(&proj.join("build"))).is_none());
        assert!(a
            .build_running(&proj, Some(&proj.join(".dart_tool")))
            .is_none());
        assert!(a.any_build(std::slice::from_ref(&proj)).is_none());

        // Real `dart run build_runner` or `flutter build` still blocks!
        a.procs.push(Proc {
            pid: 13,
            comm: "dart".into(),
            args: "dart run build_runner build".into(),
            cwd: Some(proj.clone()),
            ..Proc::default()
        });
        assert!(a
            .build_running(&proj, Some(&proj.join(".dart_tool")))
            .unwrap()
            .contains("dart pid 13"));
        assert!(a.any_build(std::slice::from_ref(&proj)).is_some());
    }
}
