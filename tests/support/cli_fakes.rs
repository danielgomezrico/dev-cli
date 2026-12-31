use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dev::engine::free::Person;
use dev::engine::tree::SelectionTree;
use dev::engine::tree_ui::{handle, render_app_frame, App};
use dev::wrappers::clock::{Clock, SystemClock};
use dev::wrappers::proc_table::{
    FakeProcTable, MemoryState, ProcInfo, ProcTable, Signal, SystemProcTable,
};
use dev::wrappers::process::{RunResult, Runner};
use dev::wrappers::tui::{Flow, Key, SelectOutcome};
use dev::wrappers::{env, fs};

pub struct MockOsRunner;

impl MockOsRunner {
    fn git_dir_arg<'a>(args: &'a [&'a str]) -> Option<&'a str> {
        args.windows(2).find(|w| w[0] == "-C").map(|w| w[1])
    }

    fn resolve_common_git(dir: &Path) -> Option<PathBuf> {
        let dot_git = dir.join(".git");
        let meta = fs::symlink_metadata(&dot_git).ok()?;
        if meta.is_dir() {
            return Some(fs::canonicalize_or_self(&dot_git));
        }
        let text = fs::read_to_string(&dot_git).ok()?;
        let gitdir = text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim();
        let admin = PathBuf::from(gitdir);
        let worktrees_dir = admin.parent()?;
        (worktrees_dir.file_name().and_then(|n| n.to_str()) == Some("worktrees"))
            .then(|| worktrees_dir.parent().map(fs::canonicalize_or_self))
            .flatten()
    }

    fn mock_worktree_list(dir: &Path) -> RunResult {
        let Some(common_git) = Self::resolve_common_git(dir) else {
            return RunResult::failure(128, "not a git repository".into());
        };
        let Some(repo_root) = common_git.parent() else {
            return RunResult::failure(128, "invalid git dir".into());
        };
        let mut out = format!(
            "worktree {}\nHEAD 0000000000000000000000000000000000000000\nbranch refs/heads/main\n",
            fs::canonicalize_or_self(repo_root).display()
        );
        if let Ok(rd) = fs::read_dir(&common_git.join("worktrees")) {
            for entry in rd.flatten() {
                let admin = entry.path();
                let Ok(gd) = fs::read_to_string(&admin.join("gitdir")) else {
                    continue;
                };
                let wt_dot_git = PathBuf::from(gd.trim());
                let Some(wt_dir) = wt_dot_git.parent() else {
                    continue;
                };
                if fs::symlink_metadata(wt_dir).is_err() {
                    continue;
                }
                let head = fs::read_to_string(&admin.join("HEAD")).unwrap_or_default();
                let branch = head.trim().strip_prefix("ref: ").unwrap_or("refs/heads/wt");
                out.push_str(&format!(
                    "\nworktree {}\nHEAD 0000000000000000000000000000000000000000\nbranch {branch}\n",
                    fs::canonicalize_or_self(wt_dir).display()
                ));
            }
        }
        RunResult::success(out)
    }

    fn mock_symbolic_ref(dir: &Path) -> RunResult {
        let dot_git = dir.join(".git");
        let admin = if fs::symlink_metadata(&dot_git).is_ok_and(|m| m.is_file()) {
            fs::read_to_string(&dot_git)
                .ok()
                .and_then(|t| {
                    t.lines()
                        .find_map(|l| l.strip_prefix("gitdir:"))
                        .map(|s| PathBuf::from(s.trim()))
                })
                .unwrap_or(dot_git)
        } else {
            dot_git
        };
        let Ok(head) = fs::read_to_string(&admin.join("HEAD")) else {
            return RunResult::failure(128, "missing HEAD".into());
        };
        match head.trim().strip_prefix("ref: ") {
            Some(r) => RunResult::success(r.to_string()),
            None => RunResult::failure(1, String::new()),
        }
    }

    fn handle_git(args: &[&str], working_dir: Option<&str>) -> RunResult {
        let dir = Self::git_dir_arg(args)
            .or(working_dir)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        if args.windows(2).any(|w| w == ["worktree", "list"]) {
            return Self::mock_worktree_list(&dir);
        }
        if args.contains(&"status") {
            return RunResult::success(String::new());
        }
        if args.contains(&"symbolic-ref") {
            return Self::mock_symbolic_ref(&dir);
        }
        if args.contains(&"stash") {
            return RunResult::success(String::new());
        }
        if args.contains(&"--git-common-dir") {
            return match Self::resolve_common_git(&dir) {
                Some(g) => RunResult::success(g.display().to_string()),
                None => RunResult::failure(128, "not a git repo".into()),
            };
        }
        if args.contains(&"show-ref") {
            let Some(common) = Self::resolve_common_git(&dir) else {
                return RunResult::failure(1, String::new());
            };
            let ref_name = args.last().copied().unwrap_or("");
            return if fs::symlink_metadata(&common.join(ref_name)).is_ok() {
                RunResult::success(String::new())
            } else {
                RunResult::failure(1, String::new())
            };
        }
        RunResult::failure(1, "unsupported mock git subcommand".into())
    }
}

impl Runner for MockOsRunner {
    fn run(&self, executable: &str, args: &[&str], working_dir: Option<&str>) -> RunResult {
        if executable.ends_with("lsof") {
            let pid = env::process_id();
            return RunResult::success(format!("p{pid}\ncdev\n"));
        }
        if executable.ends_with("ps") {
            let pid = env::process_id();
            return RunResult::success(format!("{pid} 1 dev\n"));
        }
        if executable == "git" {
            return Self::handle_git(args, working_dir);
        }
        RunResult::failure(1, String::new())
    }

    fn which(&self, executable: &str) -> Option<String> {
        (executable == "git").then(|| "/usr/bin/git".to_string())
    }
}

#[derive(Default)]
pub struct ScriptedPerson {
    pub keys: Mutex<Option<Vec<Key>>>,
    pub screens: Mutex<Vec<String>>,
}

impl Person for ScriptedPerson {
    fn is_there(&self) -> bool {
        self.keys.lock().unwrap().is_some()
    }

    fn choose(&self, tree: &mut SelectionTree, title: &str) -> std::io::Result<SelectOutcome> {
        let mut app = App::new(std::mem::take(tree), title);
        let mut outcome = Err(std::io::Error::other("the terminal went away"));
        for key in self.keys.lock().unwrap().take().unwrap_or_default() {
            let screen = render_app_frame(&mut app, 130, 26);
            self.screens.lock().unwrap().push(screen);
            match handle(&mut app, key) {
                Flow::Continue => continue,
                Flow::Confirm => outcome = Ok(SelectOutcome::Confirm),
                Flow::Abort => outcome = Ok(SelectOutcome::Abort),
            }
            break;
        }
        *tree = app.tree;
        outcome
    }
}

pub struct OwnProcesses {
    pub real: SystemProcTable,
    pub seen: Arc<Mutex<Vec<i32>>>,
}

impl ProcTable for OwnProcesses {
    fn list(&self) -> Vec<ProcInfo> {
        let seen = self.seen.lock().unwrap().clone();
        let mut all = self.real.list();
        all.retain(|p| p.pid == self.self_pid() || seen.contains(&p.pid));
        all
    }

    fn started_us(&self, pid: i32) -> Option<u64> {
        self.real.started_us(pid)
    }

    fn cpu_ns(&self, pid: i32) -> Option<u64> {
        self.real.cpu_ns(pid)
    }

    fn signal(&self, pid: i32, signal: Signal) -> bool {
        self.seen.lock().unwrap().contains(&pid) && self.real.signal(pid, signal)
    }

    fn memory(&self) -> MemoryState {
        self.real.memory()
    }

    fn uid(&self) -> u32 {
        self.real.uid()
    }

    fn self_pid(&self) -> i32 {
        self.real.self_pid()
    }

    fn pause(&self, how_long: Duration) {
        self.real.pause(how_long);
    }
}

pub fn mock_processes(orphan_name: &str) -> Vec<ProcInfo> {
    let started_us = SystemClock::new().now_secs() * 1_000_000;
    [
        (4000, 1, "dev"),
        (4001, 1, orphan_name),
        (4002, 1, "node host.js"),
        (4003, 4002, "qemu-system-aarch64"),
    ]
    .into_iter()
    .map(|(pid, ppid, args)| ProcInfo {
        pid,
        ppid,
        uid: FakeProcTable::UID,
        started_us,
        args: args.into(),
        bytes: 64 << 20,
        ..ProcInfo::default()
    })
    .collect()
}
