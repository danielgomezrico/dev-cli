use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::{closed_sessions, sessions, trash};
use crate::wrappers::process::Runner;
use crate::wrappers::{env, fs, sys};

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

const INTERPRETERS: &[&str] = &[
    "node", "python", "python3", "ruby", "java", "dart", "deno", "bun",
];

pub const FRESH: Duration = Duration::from_secs(2);
pub const RECENT_WRITE: Duration = Duration::from_secs(10 * 60);
const WRITE_SCAN_BUDGET: usize = 50_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Proc {
    pub pid: i32,
    pub ppid: i32,
    pub comm: String,
    pub args: String,
    pub cwd: Option<PathBuf>,
    pub files: Vec<PathBuf>,
}

impl Proc {
    pub fn of(pid: i32, comm: impl Into<String>) -> Self {
        Self {
            pid,
            comm: comm.into(),
            ..Self::default()
        }
    }

    pub fn with_args(mut self, args: impl Into<String>) -> Self {
        self.args = args.into();
        self
    }

    pub fn with_cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }
}

#[derive(Debug)]
pub struct Activity {
    pub procs: Vec<Proc>,
    pub caller_cwds: Vec<PathBuf>,
    pub sessions: Vec<sessions::Session>,
    pub transcripts: Vec<String>,
    pub now: SystemTime,
    pub blind: Option<String>,
}

impl Activity {
    pub fn idle() -> Self {
        Self::default()
    }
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
        .find(|p| fs::metadata(Path::new(p)).is_ok_and(|m| m.is_file()))
        .unwrap_or(fallback)
}

pub fn lsof_path() -> &'static str {
    tool_path(&["/usr/sbin/lsof", "/usr/bin/lsof", "/bin/lsof"], "lsof")
}

pub fn snapshot_procs(runner: &dyn Runner, self_pid: i32) -> Result<Vec<Proc>, String> {
    let out = runner.run_timeout(
        lsof_path(),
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
        let mut sessions = sessions::live(home, now, &|pid| {
            procs.iter().any(|p| p.pid == pid) || sys::pid_alive(pid)
        });
        sessions.extend(
            closed_sessions::read(&trash::cache_dir(), now)
                .into_iter()
                .map(|s| sessions::Session::closed("claude", s.cwd)),
        );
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

    pub fn refresh_procs_after(&mut self, max_age: Duration, runner: &dyn Runner, self_pid: i32) {
        if self.now.elapsed().is_ok_and(|age| age < max_age) {
            return;
        }
        match snapshot_procs(runner, self_pid) {
            Ok(p) => {
                self.procs = p;
                self.blind = None;
            }
            Err(e) => self.blind = Some(e),
        }
        self.now = SystemTime::now();
    }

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
            return Some(if s.live {
                format!("contains a live {} session", s.agent)
            } else {
                format!("a {} session that dev closed can resume here", s.agent)
            });
        }
        None
    }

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

fn writes(comm: &str, dir: Option<&str>) -> bool {
    let t = tool_name(comm);
    match dir {
        Some(d) if WRITERS.iter().any(|(_, dirs)| dirs.contains(&d)) => WRITERS
            .iter()
            .any(|(tools, dirs)| tools.contains(&t) && dirs.contains(&d)),
        _ => is_build_tool(comm),
    }
}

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

pub fn parse_ps(out: &str) -> HashMap<i32, i32> {
    out.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .collect()
}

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
    if let Some(c) = env::current_dir() {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

pub fn recently_written(dir: &Path, now: SystemTime, window: Duration) -> Option<&'static str> {
    recently_written_with_budget(dir, now, window, WRITE_SCAN_BUDGET)
}

pub fn recently_written_with_budget(
    dir: &Path,
    now: SystemTime,
    window: Duration,
    mut budget: usize,
) -> Option<&'static str> {
    const WRITTEN: &str = "written in the last 10 min (build likely running)";
    let fresh = |p: &Path| {
        fs::symlink_metadata(p)
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).map(|d| d < window).unwrap_or(true))
    };
    if fresh(dir) {
        return Some(WRITTEN);
    }
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            if budget == 0 {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::FakeRunner;
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::{prop::*, TempSandbox};

    const LSOF: &str = "p100\ncclaude\nfcwd\nn/Users/me/repo/wt/feat\nf3\nn/Users/me/repo/wt/feat/log.txt\np200\nccargo\nfcwd\nn/Users/me/proj\nf4\nn/dev/null\nftxt\nn/usr/bin/cargo\np300\ncbash\nfcwd\nn/\n";

    type Act = Activity;

    fn subject() -> Act {
        let mut a = Activity::idle();
        a.procs = parse_lsof(LSOF);
        a.caller_cwds = vec![PathBuf::from("/Users/me/agent/here")];
        a
    }

    fn capture_subject(runner: &dyn Runner, home: &Path, self_pid: i32) -> Act {
        Activity::capture(runner, home, self_pid)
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
        let a = subject();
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
        let a = subject();
        assert!(a
            .build_running(Path::new("/Users/me/proj"), None)
            .unwrap()
            .contains("cargo"));
        assert!(a.build_running(Path::new("/Users/me/repo"), None).is_none());
        assert!(a.any_build(&[]).unwrap().contains("cargo"));
        let mut b = Activity::idle();
        b.procs.push(Proc::of(5, "node").with_cwd("/Users/me/mcp"));
        assert!(b.any_build(&[PathBuf::from("/Users/me/proj")]).is_none());
        assert!(b.any_build(&[PathBuf::from("/Users/me/mcp")]).is_some());
        b.procs[0] = Proc::of(6, "java").with_cwd("/Users/me/.gradle/daemon/8.5");
        assert!(b.any_build(&[]).unwrap().contains("java"));
    }

    #[test]
    fn only_tools_that_write_the_artifact_block_it() {
        let a = subject();
        let proj = Path::new("/Users/me/proj");
        assert!(a
            .build_running(proj, Some(&proj.join("target")))
            .unwrap()
            .contains("cargo"));
        assert!(a
            .build_running(proj, Some(&proj.join("node_modules")))
            .is_none());
        assert!(a
            .build_running(proj, Some(&proj.join("weird-out")))
            .is_some());
        assert!(writes("python3.13", Some("__pycache__")));
        assert!(!writes("python3.13", Some("target")));
    }

    #[test]
    fn session_cwd_blocks() {
        let mut a = subject();
        a.sessions.push(sessions::Session::of("claude", "/x/y"));
        assert!(a
            .in_use(Path::new("/x"))
            .unwrap()
            .contains("claude session"));
    }

    #[test]
    fn mention_in_transcript() {
        let mut a = subject();
        a.transcripts
            .push("cd /Users/me/repo/.claude/worktrees/feat && cargo test".into());
        assert!(a.mentioned(Path::new("/Users/me/repo/.claude/worktrees/feat")));
        assert!(!a.mentioned(Path::new("/Users/me/repo/.claude/worktrees/other")));
    }

    #[test]
    fn recent_writes_detected() {
        let d = TempSandbox::new();
        fs::create_dir_all(&d.path().join("debug/deps")).unwrap();
        assert!(recently_written(d.path(), SystemTime::now(), RECENT_WRITE).is_some());
        let later = SystemTime::now() + Duration::from_secs(3600);
        assert!(recently_written(d.path(), later, RECENT_WRITE).is_none());
    }

    #[test]
    fn too_many_entries_fails_closed() {
        let d = TempSandbox::new();
        let sub = d.path().join("s0");
        fs::create_dir_all(&sub).unwrap();
        for j in 0..30 {
            fs::create_empty_file(&sub.join(j.to_string())).unwrap();
        }
        let later = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(
            recently_written_with_budget(d.path(), later, RECENT_WRITE, 25),
            Some("too many files to check for recent writes")
        );
        assert_eq!(
            recently_written_with_budget(d.path(), later, RECENT_WRITE, 100),
            None
        );
    }

    #[test]
    fn lsof_failure_blocks_everything() {
        let r = FakeRunner::new(&[]);
        let a = capture_subject(&r, Path::new("/nonexistent-home"), 4242);
        assert!(a.blind.is_some());
        assert!(a
            .in_use(Path::new("/any/path"))
            .unwrap()
            .contains("cannot check"));
        assert!(a.any_build(&[]).is_some());
    }

    #[test]
    fn processes_are_read_again_only_when_the_last_read_is_old() {
        let r = FakeRunner::new(&[]);
        let mut a = subject();
        a.now = SystemTime::now();
        a.refresh_procs_after(Duration::from_secs(3600), &r, 1);
        assert!(r.calls().is_empty() && a.blind.is_none());
        for stale in [
            SystemTime::now() - FRESH,
            SystemTime::now() + Duration::from_secs(3600),
        ] {
            a.now = stale;
            a.refresh_procs_after(FRESH, &r, 1);
        }
        assert_eq!(r.calls().len(), 2);
        assert!(a.blind.is_some());
    }

    #[test]
    fn lsof_output_without_own_pid_is_unusable() {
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
        let mut a = Activity::idle();
        a.procs = vec![
            Proc::of(10, "dart")
                .with_args("/sdk/bin/dart language-server --client-id=vscode")
                .with_cwd(proj.clone()),
            Proc::of(11, "dart")
                .with_args("/sdk/bin/dart mcp-server")
                .with_cwd(proj.clone()),
            Proc::of(12, "node")
                .with_args("/usr/local/bin/node /opt/gitnexus/mcp.js")
                .with_cwd(proj.clone()),
        ];
        assert!(a.build_running(&proj, Some(&proj.join("build"))).is_none());
        assert!(a
            .build_running(&proj, Some(&proj.join(".dart_tool")))
            .is_none());
        assert!(a.any_build(std::slice::from_ref(&proj)).is_none());

        a.procs.push(
            Proc::of(13, "dart")
                .with_args("dart run build_runner build")
                .with_cwd(proj.clone()),
        );
        assert!(a
            .build_running(&proj, Some(&proj.join(".dart_tool")))
            .unwrap()
            .contains("dart pid 13"));
        assert!(a.any_build(std::slice::from_ref(&proj)).is_some());
    }

    proptest! {
        #[test]
        fn parse_ps_records_valid_pid_ppid_pairs(pairs in collection::vec((1i32..99_999, 0i32..99_999), 0..20)) {
            let text: String = pairs
                .iter()
                .map(|(pid, ppid)| format!(" {pid} {ppid} /bin/tool\n"))
                .collect();
            let parsed = parse_ps(&text);
            for (pid, ppid) in pairs {
                prop_assert!(parsed.contains_key(&pid));
                let _ = ppid;
            }
        }
    }
}
