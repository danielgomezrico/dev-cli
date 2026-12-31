use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use dev::engine::candidate::Category;
use dev::engine::ui::live::LiveBackend;
use dev::engine::ui::shell::Shell;
use dev::wrappers::clock::FakeClock;
use dev::wrappers::env::with_thread_env;
use dev::wrappers::fs;
use dev::wrappers::proc_table::{FakeProcTable, ProcInfo};
use dev::wrappers::process::{RunResult, Runner};
use dev::wrappers::tui::{Flow, Key, TuiApp};
use tempfile::TempDir;

const NOW_S: u64 = 1_800_000_000;
const LEFTOVER: i32 = 2_000_000_011;
const PROTECTED: i32 = 2_000_000_012;
const HOST: i32 = 2_000_000_013;
const CALLER: i32 = 4000;
const PATIENCE: Duration = Duration::from_secs(30);

struct QuietOs;

impl Runner for QuietOs {
    fn run(&self, executable: &str, _args: &[&str], _working_dir: Option<&str>) -> RunResult {
        if executable.ends_with("lsof") {
            return RunResult::success(format!("p{CALLER}\ncdev\n"));
        }
        RunResult::failure(1, String::new())
    }

    fn which(&self, _executable: &str) -> Option<String> {
        None
    }
}

fn process(pid: i32, ppid: i32, args: &str) -> ProcInfo {
    ProcInfo {
        pid,
        ppid,
        uid: FakeProcTable::UID,
        started_us: (NOW_S - 48 * 3600) * 1_000_000,
        name: "node".into(),
        exe: "node".into(),
        args: args.into(),
        bytes: 64 << 20,
        ..ProcInfo::default()
    }
}

pub struct UiRobot {
    _tmp: TempDir,
    home: PathBuf,
    table: Arc<FakeProcTable>,
    shell: Shell,
}

impl UiRobot {
    pub fn with_leftovers() -> Self {
        let tmp = TempDir::new().expect("tempdir");
        let home = fs::canonicalize_or_self(tmp.path()).join("home");
        let project = home.join("workspace/webapp");
        for dir in ["node_modules", "dist"] {
            fs::create_dir_all(&project.join(dir)).expect("mkdir");
            fs::write_string(&project.join(dir).join("a.js"), vec![b'a'; 4096]).expect("file");
            let stale = SystemTime::now() - Duration::from_secs(3600);
            let _ = fs::set_modified_time(&project.join(dir), stale);
        }
        fs::write_string(&project.join("package.json"), "{\"name\":\"webapp\"}\n").expect("pkg");
        fs::create_dir_all(&home.join(".codex")).expect("codex");
        let codex = "[mcp_servers.docs]\ncommand = \"docs-mcp\"\nenabled = true\n";
        fs::write_string(&home.join(".codex/config.toml"), codex).expect("config");
        let table = Arc::new(FakeProcTable::new(
            vec![
                process(LEFTOVER, 1, "node /tmp/leftover-task.js"),
                process(HOST, 1, "node /tmp/host-task.js"),
                process(PROTECTED, HOST, "node /opt/precious/server.js"),
                process(CALLER, 1, "dev ui"),
            ],
            CALLER,
        ));
        let config = home.join(".config/dev/config.toml");
        fs::create_dir_all(config.parent().expect("parent")).expect("config dir");
        fs::write_string(&config, "[ram]\nprotect = \"precious\"\n").expect("dev config");
        let backend = LiveBackend {
            runner: Arc::new(QuietOs),
            clock: Arc::new(FakeClock::new(NOW_S)),
            table: table.clone(),
            home: home.clone(),
            paths: vec![home.join("workspace")],
            only: vec![Category::Projects],
        };
        let shell = in_home(&home, || Shell::new(Arc::new(backend)));
        let mut robot = Self {
            _tmp: tmp,
            home,
            table,
            shell,
        };
        robot.settle();
        robot
    }

    pub fn settle(&mut self) -> Flow {
        let started = Instant::now();
        loop {
            let flow = in_home(&self.home, || self.shell.on_tick());
            if flow == Flow::Abort || !self.shell.is_busy() {
                return flow;
            }
            assert!(started.elapsed() < PATIENCE, "{}", self.screen());
            std::thread::yield_now();
        }
    }

    pub fn screen(&mut self) -> String {
        self.shell.render(140, 40)
    }

    pub fn small_screen(&mut self) -> String {
        self.shell.render(80, 24)
    }

    pub fn press(&mut self, key: Key) -> Flow {
        let _ = self.screen();
        in_home(&self.home, || self.shell.on_key(key))
    }

    pub fn press_and_settle(&mut self, key: Key) {
        assert_eq!(self.press(key), Flow::Continue, "{}", self.screen());
        self.settle();
    }

    pub fn filter(&mut self, text: &str) {
        self.press(Key::Filter);
        for c in text.chars() {
            self.press(Key::Char(c));
        }
        self.press(Key::Enter);
    }

    pub fn report(&self) -> String {
        self.shell.report().join("\n")
    }

    pub fn leftover_runs(&self) -> bool {
        self.table.is_alive(LEFTOVER)
    }

    pub fn protected_runs(&self) -> bool {
        [HOST, PROTECTED]
            .iter()
            .all(|pid| self.table.is_alive(*pid))
    }

    pub fn artifact_exists(&self, name: &str) -> bool {
        self.exists(&self.home.join("workspace/webapp").join(name))
    }

    fn exists(&self, path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok()
    }

    pub fn codex_config(&self) -> String {
        fs::read_to_string(&self.home.join(".codex/config.toml")).expect("codex config")
    }
}

fn in_home<R>(home: &Path, run: impl FnOnce() -> R) -> R {
    let at = |p: &str| home.join(p).to_string_lossy().into_owned();
    let (root, cache, config) = (at(""), at(".cache"), at(".config"));
    let vars = [
        ("HOME", root.trim_end_matches('/')),
        ("XDG_CACHE_HOME", cache.as_str()),
        ("XDG_CONFIG_HOME", config.as_str()),
    ];
    with_thread_env(&vars, run)
}
