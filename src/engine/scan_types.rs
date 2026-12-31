use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::engine::candidate::{Candidate, Category, Tier};
use crate::engine::fs_size::SizeMode;
use crate::engine::models::ProjectType;
use crate::engine::safety::SafetyCtx;
use crate::wrappers::{env, fs, process::Runner};

pub const SCAN_TIMEOUT: Duration = Duration::from_secs(10);

pub type ProgressSink<'a> = dyn Fn(&str) + Sync + 'a;

pub fn silent() -> &'static ProgressSink<'static> {
    &|_: &str| {}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanEvent {
    Note(Category, String),
    Done(Category, usize),
    Sized { done: usize, total: usize },
    Warn(Category, String),
}

#[derive(Clone)]
pub struct ScanContext<'a> {
    pub roots: &'a [PathBuf],
    pub projects: &'a [(ProjectType, PathBuf)],
    pub home: PathBuf,
    pub cache_dir: PathBuf,
    pub tmp_roots: Vec<PathBuf>,
    pub app_roots: Vec<PathBuf>,
    pub tmp_age: Duration,
    pub worktree_active: Duration,
    pub now: SystemTime,
    pub runner: &'a (dyn Runner + Sync),
    pub size_mode: SizeMode,
    pub progress: &'a ProgressSink<'a>,
    pub warnings: &'a ProgressSink<'a>,
}

impl<'a> ScanContext<'a> {
    pub fn note(&self, msg: impl AsRef<str>) {
        (self.progress)(msg.as_ref());
    }

    pub fn warn(&self, msg: impl AsRef<str>) {
        (self.warnings)(msg.as_ref());
    }

    pub fn safety(&self) -> SafetyCtx {
        SafetyCtx {
            home: self.home.clone(),
            scan_roots: self.roots.to_vec(),
            project_roots: self.projects.iter().map(|(_, r)| r.clone()).collect(),
            tmp_roots: self.tmp_roots.clone(),
            app_roots: self.app_roots.clone(),
        }
    }
}

pub trait Scanner: Sync {
    fn category(&self) -> Category;
    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate>;
}

pub fn is_heavy_or_owned_dir(name: &str) -> bool {
    matches!(
        name,
        "node_modules"
            | ".git"
            | "target"
            | "build"
            | "dist"
            | "vendor"
            | ".dart_tool"
            | "Pods"
            | "DerivedData"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".gradle"
    )
}

pub fn tmp_roots() -> Vec<PathBuf> {
    let candidates = [
        PathBuf::from("/tmp"),
        PathBuf::from("/private/tmp"),
        PathBuf::from("/var/tmp"),
        env::temp_dir(),
    ];
    let mut seen: HashSet<PathBuf> = HashSet::new();
    candidates
        .into_iter()
        .filter_map(|p| fs::canonicalize(&p).ok())
        .filter(|p| seen.insert(p.clone()))
        .collect()
}

pub fn child_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .filter(|e| {
                e.file_type()
                    .map(|t| t.is_dir() && !t.is_symlink())
                    .unwrap_or(false)
            })
            .map(|e| e.path())
            .collect(),
        Err(_) => Vec::new(),
    };
    out.sort();
    out
}

pub fn process_running(ctx: &ScanContext, pattern: &str) -> bool {
    ctx.runner.which("pgrep").is_none()
        || ctx.runner.run("pgrep", &["-f", pattern], None).is_success()
}

pub fn tier_unless_busy(busy: bool) -> Tier {
    if busy {
        Tier::Global
    } else {
        Tier::Local
    }
}

pub fn default_app_roots() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        existing(vec![PathBuf::from("/Applications")])
    } else {
        Vec::new()
    }
}

pub fn existing(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .filter(|p| fs::symlink_metadata(p).is_ok())
        .collect()
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use crate::wrappers::process::RunResult;
    use std::sync::Mutex;

    pub struct FakeRunner {
        pub tools: Vec<&'static str>,
        pub responses: Vec<(&'static str, RunResult)>,
        pub arg_responses: Vec<(&'static str, &'static str, RunResult)>,
        pub calls: Mutex<Vec<Vec<String>>>,
        pub cwds: Mutex<Vec<Option<String>>>,
        pub timeouts: Mutex<Vec<Duration>>,
    }

    impl FakeRunner {
        pub fn new(tools: &[&'static str]) -> Self {
            Self {
                tools: tools.to_vec(),
                responses: Vec::new(),
                arg_responses: Vec::new(),
                calls: Mutex::new(Vec::new()),
                cwds: Mutex::new(Vec::new()),
                timeouts: Mutex::new(Vec::new()),
            }
        }

        pub fn respond(mut self, exe: &'static str, result: RunResult) -> Self {
            self.responses.push((exe, result));
            self
        }

        pub fn respond_if(
            mut self,
            exe: &'static str,
            needle: &'static str,
            result: RunResult,
        ) -> Self {
            self.arg_responses.push((exe, needle, result));
            self
        }

        pub fn calls(&self) -> Vec<Vec<String>> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Runner for FakeRunner {
        fn run(&self, executable: &str, args: &[&str], cwd: Option<&str>) -> RunResult {
            let mut call = vec![executable.to_string()];
            call.extend(args.iter().map(|a| (*a).to_string()));
            self.calls.lock().unwrap().push(call);
            self.cwds.lock().unwrap().push(cwd.map(str::to_string));
            if let Some((_, _, r)) = self.arg_responses.iter().find(|(exe, needle, _)| {
                *exe == executable && args.iter().any(|a| a.contains(needle))
            }) {
                return r.clone();
            }
            self.responses
                .iter()
                .find(|(exe, _)| *exe == executable)
                .map(|(_, r)| r.clone())
                .unwrap_or_else(|| RunResult::failure(127, format!("{executable}: not scripted")))
        }

        fn run_timeout(
            &self,
            executable: &str,
            args: &[&str],
            cwd: Option<&str>,
            timeout: Duration,
        ) -> RunResult {
            self.timeouts.lock().unwrap().push(timeout);
            self.run(executable, args, cwd)
        }

        fn which(&self, executable: &str) -> Option<String> {
            self.tools
                .contains(&executable)
                .then(|| format!("/usr/bin/{executable}"))
        }
    }

    pub fn empty_fake_runner() -> FakeRunner {
        FakeRunner::new(&[])
    }

    pub fn ctx<'a>(
        roots: &'a [PathBuf],
        projects: &'a [(ProjectType, PathBuf)],
        home: &Path,
        tmp_roots: Vec<PathBuf>,
        runner: &'a (dyn Runner + Sync),
    ) -> ScanContext<'a> {
        ScanContext {
            roots,
            projects,
            home: home.to_path_buf(),
            cache_dir: home.join(".cache/dev"),
            tmp_roots,
            app_roots: Vec::new(),
            tmp_age: Duration::from_secs(3 * 24 * 3600),
            worktree_active: Duration::from_secs(24 * 3600),
            now: SystemTime::now(),
            runner,
            size_mode: SizeMode::Apparent,
            progress: silent(),
            warnings: silent(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    #[test]
    fn tier_unless_busy_and_heavy_dirs_classify_expected_names() {
        assert_eq!(tier_unless_busy(false), Tier::Local);
        assert_eq!(tier_unless_busy(true), Tier::Global);
        assert!(is_heavy_or_owned_dir("node_modules"));
        assert!(is_heavy_or_owned_dir("target"));
        assert!(!is_heavy_or_owned_dir("src"));
    }

    proptest! {
        #[test]
        fn tier_unless_busy_is_global_iff_busy(busy in any::<bool>()) {
            prop_assert_eq!(tier_unless_busy(busy) == Tier::Global, busy);
        }
    }
}
