use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use dev::engine::free::Person;
use dev::engine::tree::SelectionTree;
use dev::wiring::container::{dispatch_argv, RuntimeServices};
use dev::wrappers::analytics::{Analytics, LoggerAnalyticsService};
use dev::wrappers::clock::SystemClock;
use dev::wrappers::di::Injector;
use dev::wrappers::env::{self, with_thread_env};
use dev::wrappers::fs;
use dev::wrappers::json::{self, JsonVal};
use dev::wrappers::monitoring::{LoggerMonitoringService, Monitoring};
use dev::wrappers::proc_table::FakeProcTable;
use dev::wrappers::process::{RunResult, Runner};
use dev::wrappers::stdio::with_captured_io;
use dev::wrappers::tui::SelectOutcome;
use tempfile::TempDir;

struct WireMockRunner;

impl Runner for WireMockRunner {
    fn run(&self, executable: &str, _args: &[&str], _working_dir: Option<&str>) -> RunResult {
        if executable.ends_with("lsof") {
            let pid = env::process_id();
            return RunResult::success(format!("p{pid}\ncdev\n"));
        }
        if executable.ends_with("ps") {
            let pid = env::process_id();
            return RunResult::success(format!("{pid} 1 dev\n"));
        }
        RunResult::failure(1, String::new())
    }

    fn which(&self, _executable: &str) -> Option<String> {
        None
    }
}

struct NobodyThere;

impl Person for NobodyThere {
    fn is_there(&self) -> bool {
        false
    }

    fn choose(&self, _: &mut SelectionTree, _: &str) -> std::io::Result<SelectOutcome> {
        unreachable!("nobody is there to ask")
    }
}

pub struct WireRobot {
    _tmp: TempDir,
    home: PathBuf,
    xdg_config: PathBuf,
    xdg_cache: PathBuf,
    workspace: PathBuf,
    injector: Injector,
}

impl WireRobot {
    pub fn new() -> Self {
        let tmp = TempDir::new().expect("tempdir");
        let base = fs::canonicalize_or_self(tmp.path());
        let home = base.join("home");
        let xdg_config = home.join(".config");
        let xdg_cache = home.join(".cache");
        let workspace = home.join("workspace");
        for dir in [&home, &xdg_config, &xdg_cache, &workspace] {
            fs::create_dir_all(dir).expect("mkdir");
        }
        let injector = Injector::new();
        injector.register(RuntimeServices {
            runner: Arc::new(WireMockRunner),
            clock: Arc::new(SystemClock::new()),
            proc_table: Arc::new(FakeProcTable::new(Vec::new(), 1)),
            person: Arc::new(NobodyThere),
            analytics: Analytics::new(vec![Arc::new(LoggerAnalyticsService::new())]),
            monitoring: Monitoring::new(vec![Arc::new(LoggerMonitoringService::new())]),
        });
        Self {
            _tmp: tmp,
            home,
            xdg_config,
            xdg_cache,
            workspace,
            injector,
        }
    }

    pub fn seed_fifty_projects(&self) {
        let stale = SystemTime::now() - Duration::from_secs(3600);
        for idx in 0..50 {
            let proj = self.workspace.join(format!("svc-{idx:02}"));
            let nm = proj.join("node_modules");
            fs::create_dir_all(&nm).expect("mkdir nm");
            fs::write_string(&proj.join("package.json"), "{}\n").expect("pkg");
            let blob = nm.join("index.js");
            fs::write_string(&blob, vec![b'z'; 512]).expect("blob");
            let _ = fs::set_modified_time(&blob, stale);
            let _ = fs::set_modified_time(&nm, stale);
        }
    }

    fn call(&self, args: &[&str], stdin: &str) -> (i32, String) {
        let mut argv = vec!["dev".to_string()];
        argv.extend(args.iter().map(|s| (*s).to_string()));
        let home = self.home.to_string_lossy().into_owned();
        let cfg = self.xdg_config.to_string_lossy().into_owned();
        let cache = self.xdg_cache.to_string_lossy().into_owned();
        let (code, stdout, _stderr) = with_thread_env(
            &[
                ("HOME", &home),
                ("XDG_CONFIG_HOME", &cfg),
                ("XDG_CACHE_HOME", &cache),
            ],
            || with_captured_io(stdin, || dispatch_argv(&argv, &self.injector)),
        );
        (code, stdout)
    }

    pub fn agent_status(&self) -> String {
        let (code, out) = self.call(&["agent", "status"], "");
        assert_eq!(code, 0);
        out
    }

    pub fn agent_plan_fifty(&self) -> String {
        let ws = self.workspace.to_string_lossy().into_owned();
        let (code, out) = self.call(
            &["agent", "plan", &ws, "--only", "projects", "--limit", "50"],
            "",
        );
        assert_eq!(code, 0);
        out
    }

    pub fn free_fifty(&self) -> String {
        let ws = self.workspace.to_string_lossy().into_owned();
        let (code, out) = self.call(&["free", &ws, "--only", "projects"], "");
        assert_eq!(code, 0, "{out}");
        out
    }

    pub fn hook_session_start(&self) -> String {
        let (code, out) = self.call(&["agent", "hook", "session-start"], "");
        assert_eq!(code, 0);
        out
    }

    pub fn hook_enospc(&self, stdin_json: &str) -> String {
        let (code, out) = self.call(&["agent", "hook", "enospc"], stdin_json);
        assert_eq!(code, 0);
        out
    }

    pub fn parse_json(&self, raw: &str) -> JsonVal {
        json::parse_str(raw).expect("valid hook JSON")
    }
}
