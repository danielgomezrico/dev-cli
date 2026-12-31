use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use dev::wiring::container::{dispatch_argv, RuntimeServices};
use dev::wrappers::analytics::{Analytics, LoggerAnalyticsService};
use dev::wrappers::clock::{Clock, FakeClock, SystemClock};
use dev::wrappers::di::Injector;
use dev::wrappers::env::{self, with_thread_env};
use dev::wrappers::fs;
use dev::wrappers::json::{self, JsonVal};
use dev::wrappers::monitoring::{LoggerMonitoringService, Monitoring};
use dev::wrappers::proc_table::{FakeProcTable, ProcTable, Signal, SystemProcTable};
use dev::wrappers::process::{ProcessRunner, Runner};
use dev::wrappers::stdio::with_captured_io;
use dev::wrappers::tui::Key;
use tempfile::TempDir;

#[path = "cli_fakes.rs"]
mod cli_fakes;
use cli_fakes::{mock_processes, MockOsRunner, OwnProcesses, ScriptedPerson};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum E2eMode {
    Mock,
    Real,
}

impl E2eMode {
    pub fn current() -> Self {
        match env::var("DEV_E2E_MODE").as_deref() {
            Some("real") => Self::Real,
            _ => Self::Mock,
        }
    }
}

pub struct CliOut {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub struct RecordedRun {
    pub command: String,
    pub exit: i64,
    pub output: String,
}

pub struct CliRobot {
    _tmp: TempDir,
    home: PathBuf,
    xdg_config: PathBuf,
    xdg_cache: PathBuf,
    workspace: PathBuf,
    mode: E2eMode,
    runner: Arc<dyn Runner + Sync>,
    injector: Injector,
    proc_table: Arc<dyn ProcTable>,
    person: Arc<ScriptedPerson>,
    orphan_name: String,
    own: Arc<Mutex<Vec<i32>>>,
}

impl CliRobot {
    pub fn new() -> Self {
        Self::at(Arc::new(SystemClock::new()), false)
    }

    pub fn hours_from_now(hours: u64) -> Self {
        let later = SystemClock::new().now_secs() + hours * 3600;
        Self::at(Arc::new(FakeClock::new(later)), false)
    }

    pub fn alone_hours_from_now(hours: u64) -> Self {
        let later = SystemClock::new().now_secs() + hours * 3600;
        let robot = Self::at(Arc::new(FakeClock::new(later)), true);
        let set = robot.config_set("ram.llama_port", "1");
        assert_eq!(set.code, 0, "{}", set.stdout);
        robot
    }

    fn at(clock: Arc<dyn Clock>, alone: bool) -> Self {
        let tmp = TempDir::new().expect("tempdir");
        let base = fs::canonicalize_or_self(tmp.path());
        let home = base.join("home");
        let xdg_config = home.join(".config");
        let xdg_cache = home.join(".cache");
        let workspace = home.join("workspace");
        for dir in [&home, &xdg_config, &xdg_cache, &workspace] {
            fs::create_dir_all(dir).expect("create isolated dir");
        }
        let mode = E2eMode::current();
        let runner: Arc<dyn Runner + Sync> = match mode {
            E2eMode::Mock => Arc::new(MockOsRunner),
            E2eMode::Real => Arc::new(ProcessRunner::new()),
        };
        let folder = tmp.path().file_name().unwrap_or_default();
        let orphan_name = format!("node dev-e2e{}.js", folder.to_string_lossy());
        let own = Arc::new(Mutex::new(Vec::new()));
        let proc_table: Arc<dyn ProcTable> = match mode {
            E2eMode::Mock => Arc::new(FakeProcTable::new(mock_processes(&orphan_name), 4000)),
            E2eMode::Real if alone => Arc::new(OwnProcesses {
                real: SystemProcTable::new(),
                seen: Arc::clone(&own),
            }),
            E2eMode::Real => Arc::new(SystemProcTable::new()),
        };
        let person = Arc::new(ScriptedPerson::default());
        let injector = Injector::new();
        injector.register(RuntimeServices {
            runner: Arc::clone(&runner),
            clock,
            proc_table: Arc::clone(&proc_table),
            person: person.clone(),
            analytics: Analytics::new(vec![Arc::new(LoggerAnalyticsService::new())]),
            monitoring: Monitoring::new(vec![Arc::new(LoggerMonitoringService::new())]),
        });
        Self {
            _tmp: tmp,
            home,
            xdg_config,
            xdg_cache,
            workspace,
            mode,
            runner,
            injector,
            proc_table,
            person,
            orphan_name,
            own,
        }
    }

    pub fn start_orphan(&self) -> i32 {
        if self.mode == E2eMode::Mock {
            return 4001;
        }
        let name = &self.orphan_name;
        let script = format!("exec -a '{name}' tail -f /dev/null >/dev/null 2>&1 & echo $!");
        let out = self.runner.run("bash", &["-c", &script], None);
        let pid = out.stdout.trim().parse().expect("pid of the orphan");
        self.own.lock().unwrap().push(pid);
        let has_its_name = || {
            let list = self.proc_table.list();
            list.iter()
                .any(|p| p.pid == pid && p.ppid == 1 && p.args.contains(name.as_str()))
        };
        for _ in 0..200 {
            if has_its_name() {
                return pid;
            }
            self.proc_table.pause(Duration::from_millis(10));
        }
        panic!("orphan {pid} did not start");
    }

    pub fn end_orphan(&self, pid: i32) {
        assert!(self.proc_table.signal(pid, Signal::Kill));
    }

    pub fn is_running(&self, pid: i32) -> bool {
        self.proc_table.started_us(pid).is_some()
    }

    pub fn orphan_file(&self) -> &str {
        self.orphan_name.trim_start_matches("node ")
    }

    pub fn ram_id_of_orphan(&self, list: &CliOut) -> String {
        list.stdout
            .lines()
            .find(|l| l.contains(self.orphan_file()))
            .and_then(|l| l.trim().split(',').next())
            .unwrap_or_else(|| panic!("orphan not listed: {}", list.stdout))
            .to_string()
    }

    pub fn seed_project_artifact(
        &self,
        project_rel: &str,
        marker: &str,
        artifact_rel: &str,
        bytes: usize,
    ) -> PathBuf {
        let proj = self.workspace.join(project_rel);
        fs::create_dir_all(&proj).expect("create project");
        fs::write_string(&proj.join(marker), "{}\n").expect("write marker");
        let art = proj.join(artifact_rel);
        fs::create_dir_all(&art).expect("create artifact");
        let payload = art.join("blob.bin");
        fs::write_string(&payload, vec![b'x'; bytes]).expect("write artifact payload");
        let stale = SystemTime::now() - Duration::from_secs(3600);
        let _ = fs::set_modified_time(&payload, stale);
        let _ = fs::set_modified_time(&art, stale);
        art
    }

    pub fn seed_linked_worktree(&self, repo_rel: &str, branch: &str) -> PathBuf {
        let repo = self.workspace.join(repo_rel);
        let wt = repo.join(".worktrees").join(branch);
        fs::create_dir_all(wt.parent().unwrap()).expect("create .worktrees");
        match self.mode {
            E2eMode::Real => self.seed_real_worktree(&repo, &wt, branch),
            E2eMode::Mock => self.seed_mock_worktree(&repo, &wt, branch),
        }
        let old = SystemTime::now() - Duration::from_secs(48 * 3600);
        let admin = repo.join(".git/worktrees").join(branch);
        for name in ["HEAD", "index", "logs/HEAD", "commondir", "gitdir"] {
            let p = admin.join(name);
            if fs::metadata(&p).is_ok() {
                let _ = fs::set_modified_time(&p, old);
            }
        }
        wt
    }

    fn seed_real_worktree(&self, repo: &Path, wt: &Path, branch: &str) {
        fs::create_dir_all(repo).expect("create real repo");
        fs::write_string(
            &repo.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .expect("write manifest");
        let r = repo.to_string_lossy().into_owned();
        let w = wt.to_string_lossy().into_owned();
        for args in [
            vec!["init", "-b", "main"],
            vec!["config", "user.email", "robot@example.com"],
            vec!["config", "user.name", "Robot"],
            vec!["add", "Cargo.toml"],
            vec!["commit", "-m", "init"],
            vec!["worktree", "add", "-b", branch, &w],
        ] {
            let res = self.runner.run("git", &args, Some(&r));
            assert!(res.is_success(), "git {args:?} failed: {}", res.stderr);
        }
    }

    fn seed_mock_worktree(&self, repo: &Path, wt: &Path, branch: &str) {
        let admin = repo.join(".git/worktrees").join(branch);
        fs::create_dir_all(&repo.join(".git/refs/heads")).expect("create refs");
        fs::create_dir_all(&admin).expect("create admin");
        fs::create_dir_all(wt).expect("create wt");
        let manifest = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n";
        fs::write_string(&repo.join("Cargo.toml"), manifest).expect("repo manifest");
        fs::write_string(&wt.join("Cargo.toml"), manifest).expect("wt manifest");
        fs::write_string(
            &repo.join(".git/refs/heads").join(branch),
            "0000000000000000000000000000000000000000\n",
        )
        .expect("branch ref");
        fs::write_string(&admin.join("HEAD"), format!("ref: refs/heads/{branch}\n"))
            .expect("admin HEAD");
        fs::write_string(&admin.join("commondir"), "../..\n").expect("commondir");
        let wt_git = fs::canonicalize_or_self(wt).join(".git");
        fs::write_string(&admin.join("gitdir"), format!("{}\n", wt_git.display()))
            .expect("admin gitdir");
        let admin_canon = fs::canonicalize_or_self(&admin);
        fs::write_string(&wt_git, format!("gitdir: {}\n", admin_canon.display())).expect("wt .git");
    }

    fn invoke(&self, args: &[&str]) -> CliOut {
        let mut argv = vec!["dev".to_string()];
        argv.extend(args.iter().map(|s| (*s).to_string()));
        let home = self.home.to_string_lossy().into_owned();
        let cfg = self.xdg_config.to_string_lossy().into_owned();
        let cache = self.xdg_cache.to_string_lossy().into_owned();
        let (code, stdout, stderr) = with_thread_env(
            &[
                ("HOME", &home),
                ("XDG_CONFIG_HOME", &cfg),
                ("XDG_CACHE_HOME", &cache),
            ],
            || with_captured_io("", || dispatch_argv(&argv, &self.injector)),
        );
        CliOut {
            code,
            stdout,
            stderr,
        }
    }

    pub fn ui_without_a_terminal(&self) -> CliOut {
        self.invoke(&["ui"])
    }

    pub fn agent_plan_workspace(&self, categories_csv: &str) -> CliOut {
        let ws = self.workspace.to_string_lossy().into_owned();
        self.invoke(&["agent", "plan", &ws, "--only", categories_csv])
    }

    pub fn agent_clean_safe_workspace(&self, categories_csv: &str) -> CliOut {
        let ws = self.workspace.to_string_lossy().into_owned();
        self.invoke(&[
            "agent",
            "clean",
            "--safe",
            "--path",
            &ws,
            "--only",
            categories_csv,
        ])
    }

    pub fn free(&self, args: &[&str]) -> CliOut {
        let mut argv = vec!["free"];
        argv.extend(args);
        self.invoke(&argv)
    }

    pub fn free_all_but_the_first_item(&self) -> (CliOut, String) {
        self.free_workspace_and_answer(&[Key::Down, Key::Space, Key::Enter, Key::Char('y')])
    }

    pub fn free_and_quit_the_screen(&self) -> CliOut {
        self.free_workspace_and_answer(&[Key::Quit]).0
    }

    pub fn free_and_lose_the_screen(&self) -> CliOut {
        self.free_workspace_and_answer(&[Key::Down]).0
    }

    pub fn delete_listed_item(&self, list: &CliOut, name: &str) -> CliOut {
        let row = list.stdout.lines().find(|l| l.contains(name));
        let id = row.and_then(|l| l.trim().split(',').nth(1)).expect("id");
        self.invoke(&["agent", "clean", id])
    }

    fn free_workspace_and_answer(&self, keys: &[Key]) -> (CliOut, String) {
        *self.person.keys.lock().unwrap() = Some(keys.to_vec());
        let out = self.free_workspace(&[]);
        *self.person.keys.lock().unwrap() = None;
        let screens = std::mem::take(&mut *self.person.screens.lock().unwrap());
        (out, screens.join("\n"))
    }

    pub fn free_workspace(&self, flags: &[&str]) -> CliOut {
        let ws = self.workspace.to_string_lossy().into_owned();
        let mut args = vec![ws.as_str(), "--only", "projects"];
        args.extend(flags);
        self.free(&args)
    }

    pub fn free_ram(&self, args: &[&str]) -> CliOut {
        let mut argv = vec!["free-ram-space"];
        argv.extend(args);
        self.invoke(&argv)
    }

    pub fn read(&self, path: &Path) -> String {
        fs::read_to_string(path).expect("read file")
    }

    pub fn seed_home_file(&self, rel: &str, text: &str) -> PathBuf {
        let path = self.home.join(rel);
        fs::atomic_write(&path, "seed", text).expect("seed file");
        path
    }

    pub fn config_set(&self, key: &str, value: &str) -> CliOut {
        self.invoke(&["config", "set", key, value])
    }

    pub fn config_get(&self, key: &str) -> CliOut {
        self.invoke(&["config", "get", key])
    }

    pub fn config_unset(&self, key: &str) -> CliOut {
        self.invoke(&["config", "unset", key])
    }

    pub fn free_disk_space(&self, args: &[&str]) -> CliOut {
        let ws = self.workspace.to_string_lossy().into_owned();
        let mut argv = vec!["free-disk-space", &ws];
        argv.extend(args);
        self.invoke(&argv)
    }

    pub fn recorded_runs(&self) -> Vec<RecordedRun> {
        let path = self.xdg_cache.join("dev").join("free-runs.log");
        fs::read_lines(&path)
            .expect("read the run log")
            .iter()
            .map(|line| {
                let run = json::parse_str(line).expect("one JSON object for each run");
                let args = run.get("args").and_then(JsonVal::as_array);
                let args = args.expect("args").iter().filter_map(JsonVal::as_str);
                RecordedRun {
                    command: args.collect::<Vec<_>>().join(" "),
                    exit: run.get("exit").and_then(JsonVal::as_i64).expect("exit"),
                    output: run
                        .get("output")
                        .and_then(JsonVal::as_str)
                        .expect("output")
                        .to_string(),
                }
            })
            .collect()
    }

    pub fn free_disk_space_log(&self) -> CliOut {
        self.invoke(&["free-disk-space", "--log"])
    }

    pub fn path_exists(&self, path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok()
    }

    pub fn assert_mode_backend_calls(&self) {
        let count = self.runner.call_count();
        match self.mode {
            E2eMode::Mock => assert_eq!(count, 0, "mock mode must spawn 0 OS subprocesses"),
            E2eMode::Real => assert!(count > 0, "real mode must reach OS subprocesses"),
        }
    }
}
