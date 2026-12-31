use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use dev::engine::candidate::Category;
use dev::engine::executor::{execute, ExecOptions};
use dev::engine::free_disk_space_service::{collect, ScanRequest};
use dev::engine::router::{Router, TuiScreen};
use dev::engine::tree::SelectionTree;
use dev::engine::tree_ui::{handle, render_app_frame, App};
use dev::wrappers::env::{self, with_thread_env};
use dev::wrappers::fs;
use dev::wrappers::process::{ProcessRunner, RunResult, Runner};
use dev::wrappers::tui::{Flow, Key, TuiCursor};
use tempfile::TempDir;

struct SilentMockRunner;

impl Runner for SilentMockRunner {
    fn run(&self, _executable: &str, _args: &[&str], _working_dir: Option<&str>) -> RunResult {
        RunResult::failure(1, String::new())
    }

    fn which(&self, _executable: &str) -> Option<String> {
        None
    }
}

pub struct SeededArtifacts {
    pub node_modules: PathBuf,
    pub dist: PathBuf,
}

pub struct TuiRobot {
    _tmp: TempDir,
    home: PathBuf,
    runner: Arc<dyn Runner + Sync>,
    is_real: bool,
    tree: SelectionTree,
    cursor: TuiCursor,
    filter: String,
    router: Router<TuiScreen>,
}

impl TuiRobot {
    pub fn from_seeded_projects() -> (Self, SeededArtifacts) {
        let tmp = TempDir::new().expect("tempdir");
        let base = fs::canonicalize_or_self(tmp.path());
        let home = base.join("home");
        let workspace = home.join("workspace");
        let proj = workspace.join("webapp");
        let node_modules = proj.join("node_modules");
        let dist = proj.join("dist");
        for dir in [&home, &node_modules, &dist] {
            fs::create_dir_all(dir).expect("mkdir");
        }
        fs::write_string(&proj.join("package.json"), "{\"name\":\"webapp\"}\n").expect("pkg");
        fs::write_string(&node_modules.join("pkg.js"), vec![b'a'; 4096]).expect("nm");
        fs::write_string(&dist.join("bundle.js"), vec![b'b'; 2048]).expect("dist");
        let stale = SystemTime::now() - Duration::from_secs(3600);
        let _ = fs::set_modified_time(&node_modules, stale);
        let _ = fs::set_modified_time(&dist, stale);

        let is_real = env::var("DEV_E2E_MODE").as_deref() == Some("real");
        let runner: Arc<dyn Runner + Sync> = if is_real {
            Arc::new(ProcessRunner::new())
        } else {
            Arc::new(SilentMockRunner)
        };
        let home_str = home.to_string_lossy().into_owned();
        let roots = [workspace];
        let only = [Category::Projects, Category::Worktrees];
        let collected = with_thread_env(&[("HOME", &home_str)], || {
            collect(
                &ScanRequest {
                    paths: &roots,
                    only: &only,
                    skip: &[],
                    tmp_age_days: 3,
                },
                runner.as_ref(),
            )
        });
        let mut tree = SelectionTree::build(collected.candidates);
        let init_app = App::new(&mut tree, "dev free-disk-space");
        let cursor = init_app.cursor;
        let filter = init_app.filter;
        let router = init_app.router;
        (
            Self {
                _tmp: tmp,
                home,
                runner,
                is_real,
                tree,
                cursor,
                filter,
                router,
            },
            SeededArtifacts { node_modules, dist },
        )
    }

    pub fn screen(&mut self) -> String {
        let mut app = App::new(&mut self.tree, "dev free-disk-space");
        app.cursor = std::mem::take(&mut self.cursor);
        app.filter = std::mem::take(&mut self.filter);
        app.router = self.router.clone();
        let text = render_app_frame(&mut app, 130, 26);
        self.cursor = app.cursor;
        self.filter = app.filter;
        self.router = app.router;
        text
    }

    fn send_key(&mut self, key: Key) -> Flow {
        let mut app = App::new(&mut self.tree, "dev free-disk-space");
        app.cursor = std::mem::take(&mut self.cursor);
        app.filter = std::mem::take(&mut self.filter);
        app.router = self.router.clone();
        let _ = render_app_frame(&mut app, 130, 26);
        let flow = handle(&mut app, key);
        self.cursor = app.cursor;
        self.filter = app.filter;
        self.router = app.router;
        flow
    }

    pub fn move_down(&mut self) {
        self.send_key(Key::Down);
    }

    pub fn expand(&mut self) {
        self.send_key(Key::Right);
    }

    pub fn toggle_current(&mut self) {
        self.send_key(Key::Space);
    }

    pub fn select_none(&mut self) {
        self.send_key(Key::SelectNone);
    }

    pub fn open_filter(&mut self) {
        self.send_key(Key::Filter);
    }

    pub fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.send_key(Key::Char(ch));
        }
    }

    pub fn press_enter(&mut self) -> bool {
        self.send_key(Key::Enter) == Flow::Confirm
    }

    pub fn press_escape(&mut self) {
        self.send_key(Key::Esc);
    }

    pub fn confirm_and_delete(&mut self) -> usize {
        let flow = self.send_key(Key::Char('y'));
        assert_eq!(
            flow,
            Flow::Confirm,
            "expected confirmation modal to accept y"
        );
        let items = self.tree.selected_items();
        let opts = ExecOptions::for_home(&self.home);
        let outcomes = execute(&self.tree, &items, self.runner.as_ref(), &opts, &|_| {});
        for outcome in &outcomes {
            assert!(
                outcome.error.is_none(),
                "delete failed: {:?}",
                outcome.error
            );
        }
        outcomes.len()
    }

    pub fn path_exists(&self, path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok()
    }

    pub fn assert_mode_backend_calls(&self) {
        let count = self.runner.call_count();
        if self.is_real {
            assert!(count > 0, "real mode must invoke OS process runner");
        } else {
            assert_eq!(count, 0, "mock mode must invoke 0 OS subprocesses");
        }
    }
}
