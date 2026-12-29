use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub use crate::engine::worktree_rules::stash_branch;
use crate::engine::worktree_rules::{is_artifact_name, is_tool_owned_path};
use crate::wrappers::fs;
use crate::wrappers::process::Runner;

fn is_artifact_at(root: &Path, rel: &str) -> bool {
    if !is_artifact_name(rel) {
        return false;
    }
    is_tool_owned_path(rel) || !holds_repo(&root.join(rel.trim_end_matches('/')))
}

fn holds_repo(dir: &Path) -> bool {
    if !fs::metadata(dir).is_ok_and(|m| m.is_dir()) {
        return false;
    }
    let mut budget = 20_000usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            if budget == 0 {
                return true;
            }
            budget -= 1;
            if e.file_name() == ".git" {
                return true;
            }
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(e.path());
            }
        }
    }
    false
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WtState {
    pub branch: Option<String>,
    pub reasons: Vec<String>,
    pub dirty: bool,
}

impl WtState {
    pub fn safe(&self) -> bool {
        self.reasons.is_empty()
    }
}

pub fn inspect(
    runner: &dyn Runner,
    wt: &Path,
    locked: bool,
    active: Duration,
    now: SystemTime,
) -> WtState {
    let mut st = WtState::default();
    let gitdir = gitdir_of(wt);
    if let Some(g) = &gitdir {
        if recently_active(g, active, now) {
            st.reasons
                .push(format!("active in the last {}h", active.as_secs() / 3600));
        }
    }
    if locked
        || gitdir
            .as_ref()
            .is_some_and(|g| fs::symlink_metadata(&g.join("locked")).is_ok())
    {
        st.reasons.push("locked".to_string());
    }
    let w = wt.to_string_lossy().into_owned();
    let status = run_git_no_locks(
        runner,
        &w,
        &[
            "status",
            "--porcelain=v1",
            "--ignored=matching",
            "--untracked-files=normal",
        ],
    );
    if !status.is_success() {
        st.reasons.push("git status failed".to_string());
        return st;
    }
    record_status_reasons(wt, &status.stdout, &mut st);
    let has_modules = gitdir
        .as_ref()
        .and_then(|g| fs::read_dir(&g.join("modules")).ok())
        .is_some_and(|mut r| r.next().is_some());
    if fs::symlink_metadata(&wt.join(".gitmodules")).is_ok() || has_modules {
        st.reasons.push("contains submodules".to_string());
    }
    inspect_head_and_stashes(runner, &w, &mut st);
    st
}

fn run_git_no_locks(
    runner: &dyn Runner,
    wt: &str,
    args: &[&str],
) -> crate::wrappers::process::RunResult {
    let mut full = vec!["--no-optional-locks", "-C", wt];
    full.extend_from_slice(args);
    runner.run("git", &full, None)
}

fn record_status_reasons(wt: &Path, stdout: &str, st: &mut WtState) {
    let (mut changed, mut untracked, mut extra) = (false, false, Vec::new());
    for line in stdout.lines() {
        let (code, rel) = (line.get(..2).unwrap_or(""), line.get(3..).unwrap_or(""));
        match code {
            "??" => untracked = true,
            "!!" => {
                if !is_artifact_at(wt, rel) {
                    extra.push(rel.to_string());
                }
            }
            _ if !code.trim().is_empty() => changed = true,
            _ => {}
        }
    }
    if changed {
        st.reasons.push("uncommitted changes".to_string());
    }
    if untracked {
        st.reasons.push("untracked files".to_string());
    }
    if let Some(first) = extra.first() {
        st.reasons
            .push(format!("ignored files that are not build output ({first})"));
    }
    st.dirty = changed || untracked || !extra.is_empty();
}

fn inspect_head_and_stashes(runner: &dyn Runner, wt: &str, st: &mut WtState) {
    let head = run_git_no_locks(runner, wt, &["symbolic-ref", "-q", "HEAD"]);
    if head.is_success() {
        st.branch = Some(head.stdout.trim().to_string());
    } else if head.exit_code == 1 {
        let orphan = run_git_no_locks(
            runner,
            wt,
            &[
                "rev-list",
                "--count",
                "HEAD",
                "--not",
                "--branches",
                "--remotes",
            ],
        );
        match orphan.stdout.trim().parse::<u64>() {
            Ok(0) if orphan.is_success() => {}
            Ok(n) if orphan.is_success() => st
                .reasons
                .push(format!("detached HEAD with {n} commit(s) on no branch")),
            _ => st.reasons.push("git rev-list failed".to_string()),
        }
    } else {
        st.reasons.push("git symbolic-ref failed".to_string());
    }

    let stash = run_git_no_locks(runner, wt, &["stash", "list", "--format=%gs"]);
    if !stash.is_success() {
        st.reasons.push("git stash list failed".to_string());
        return;
    }
    for line in stash.stdout.lines().filter(|l| !l.trim().is_empty()) {
        let short = st
            .branch
            .as_deref()
            .map(|b| b.strip_prefix("refs/heads/").unwrap_or(b));
        match stash_branch(line) {
            Some(b) if Some(b) == short => {
                st.reasons.push(format!("stash on branch {b}"));
                break;
            }
            Some(_) => {}
            None => {
                st.reasons
                    .push("repo has a stash not traceable to a branch".to_string());
                break;
            }
        }
    }
}

pub fn verify_linked(runner: &dyn Runner, root: &Path, wt: &Path) -> Result<PathBuf, String> {
    let not_linked = || {
        format!(
            "{} is no longer a linked worktree of {}",
            wt.display(),
            root.display()
        )
    };
    let admin = gitdir_of(wt).ok_or_else(not_linked)?;
    let r = root.to_string_lossy();
    let common = runner.run(
        "git",
        &[
            "--no-optional-locks",
            "-C",
            &r,
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
        ],
        None,
    );
    if !common.is_success() {
        return Err("git rev-parse failed".into());
    }
    let admin = fs::canonicalize_or_self(&admin);
    if admin.parent()
        != Some(
            fs::canonicalize_or_self(&PathBuf::from(common.stdout.trim()).join("worktrees"))
                .as_path(),
        )
    {
        return Err(not_linked());
    }
    let list = runner.run(
        "git",
        &[
            "--no-optional-locks",
            "-C",
            &r,
            "worktree",
            "list",
            "--porcelain",
        ],
        None,
    );
    if !list.is_success() {
        return Err("git worktree list failed".into());
    }
    let want = fs::canonicalize_or_self(wt);
    let listed = list
        .stdout
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .any(|p| fs::canonicalize_or_self(Path::new(p)) == want);
    if listed {
        Ok(admin)
    } else {
        Err(not_linked())
    }
}

pub fn gitdir_of(wt: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(&wt.join(".git")).ok()?;
    let target = PathBuf::from(text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim());
    Some(if target.is_relative() {
        wt.join(target)
    } else {
        target
    })
}

pub fn recently_active(gitdir: &Path, window: Duration, now: SystemTime) -> bool {
    ["HEAD", "index", "logs/HEAD", "commondir", "gitdir"]
        .iter()
        .any(|f| {
            fs::symlink_metadata(&gitdir.join(f))
                .and_then(|m| m.modified())
                .is_ok_and(|t| now.duration_since(t).map(|d| d < window).unwrap_or(true))
        })
}

pub fn only_artifacts(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().all(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        name == ".git" || is_artifact_at(dir, &name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::mothers::FakeRunner;
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;

    const DAY: Duration = Duration::from_secs(24 * 3600);
    fn later() -> SystemTime {
        SystemTime::now() + 2 * DAY
    }

    fn clean_runner() -> FakeRunner {
        FakeRunner::new(&["git"])
            .respond_if(
                "git",
                "status",
                RunResult::success("!! target/\n!! node_modules/\n".into()),
            )
            .respond_if(
                "git",
                "symbolic-ref",
                RunResult::success("refs/heads/feat\n".into()),
            )
            .respond_if(
                "git",
                "stash",
                RunResult::success("WIP on main: 1 x\n".into()),
            )
    }

    #[test]
    fn clean_worktree_with_branch_is_safe() {
        let st = inspect(&clean_runner(), Path::new("/r/wt"), false, DAY, later());
        assert!(st.safe(), "{:?}", st.reasons);
        assert_eq!(st.branch.as_deref(), Some("refs/heads/feat"));
        assert!(!st.dirty);
    }

    #[test]
    fn git_failure_fails_closed() {
        let r = FakeRunner::new(&["git"]);
        let st = inspect(&r, Path::new("/r/wt"), false, DAY, later());
        assert_eq!(st.reasons, vec!["git status failed"]);
    }

    #[test]
    fn dirty_untracked_and_env_block() {
        let r = FakeRunner::new(&["git"])
            .respond_if(
                "git",
                "status",
                RunResult::success(" M a.rs\n?? new.rs\n!! .env\n!! target/\n".into()),
            )
            .respond_if(
                "git",
                "symbolic-ref",
                RunResult::success("refs/heads/feat\n".into()),
            )
            .respond_if("git", "stash", RunResult::success(String::new()));
        let st = inspect(&r, Path::new("/r/wt"), false, DAY, later());
        assert_eq!(
            st.reasons,
            vec![
                "uncommitted changes",
                "untracked files",
                "ignored files that are not build output (.env)"
            ]
        );
        assert!(st.dirty);
    }

    #[test]
    fn detached_head_with_lost_commits_blocks() {
        let r = FakeRunner::new(&["git"])
            .respond_if("git", "status", RunResult::success(String::new()))
            .respond_if("git", "symbolic-ref", RunResult::failure(1, String::new()))
            .respond_if("git", "rev-list", RunResult::success("2\n".into()))
            .respond_if("git", "stash", RunResult::success(String::new()));
        let st = inspect(&r, Path::new("/r/wt"), false, DAY, later());
        assert_eq!(
            st.reasons,
            vec!["detached HEAD with 2 commit(s) on no branch"]
        );
    }

    #[test]
    fn detached_head_on_known_commit_is_safe() {
        let r = FakeRunner::new(&["git"])
            .respond_if("git", "status", RunResult::success(String::new()))
            .respond_if("git", "symbolic-ref", RunResult::failure(1, String::new()))
            .respond_if("git", "rev-list", RunResult::success("0\n".into()))
            .respond_if("git", "stash", RunResult::success(String::new()));
        assert!(inspect(&r, Path::new("/r/wt"), false, DAY, later()).safe());
    }

    #[test]
    fn stash_on_branch_or_untraceable_blocks() {
        let r = FakeRunner::new(&["git"])
            .respond_if("git", "status", RunResult::success(String::new()))
            .respond_if(
                "git",
                "symbolic-ref",
                RunResult::success("refs/heads/feat\n".into()),
            )
            .respond_if("git", "stash", RunResult::success("On feat: wip\n".into()));
        let st = inspect(&r, Path::new("/r/wt"), false, DAY, later());
        assert_eq!(st.reasons, vec!["stash on branch feat"]);
        assert_eq!(stash_branch("weird subject"), None);
        assert_eq!(stash_branch("WIP on (no branch): x"), None);
    }

    #[test]
    fn locked_blocks() {
        let st = inspect(&clean_runner(), Path::new("/r/wt"), true, DAY, later());
        assert_eq!(st.reasons, vec!["locked"]);
    }

    #[test]
    fn recent_gitdir_activity_blocks_and_git_reads_skip_locks() {
        let d = TempSandbox::new();
        let wt = d.path().join("wt");
        let gd = d.path().join("repo/.git/worktrees/wt");
        fs::create_dir_all(&wt).unwrap();
        fs::create_dir_all(&gd).unwrap();
        fs::write_string(&gd.join("HEAD"), "ref: refs/heads/feat\n").unwrap();
        fs::write_string(&wt.join(".git"), format!("gitdir: {}\n", gd.display())).unwrap();
        let r = clean_runner();
        let st = inspect(&r, &wt, false, DAY, SystemTime::now());
        assert_eq!(st.reasons, vec!["active in the last 24h"]);
        assert!(r.calls().iter().all(|c| c[1] == "--no-optional-locks"));
    }

    #[test]
    fn submodules_block() {
        let d = TempSandbox::new();
        fs::write_string(&d.path().join(".gitmodules"), "[submodule \"s\"]").unwrap();
        let st = inspect(
            &clean_runner(),
            d.path(),
            false,
            Duration::from_secs(3600),
            later(),
        );
        assert!(
            st.reasons.contains(&"contains submodules".to_string()),
            "{st:?}"
        );
    }

    #[test]
    fn nested_repo_in_ignored_dir_blocks() {
        let d = TempSandbox::new();
        fs::create_dir_all(&d.path().join("build/scratch/.git")).unwrap();
        fs::create_dir_all(&d.path().join("tmp")).unwrap();
        assert!(!is_artifact_at(d.path(), "build/"));
        assert!(!is_artifact_at(d.path(), "tmp/"));
        fs::create_dir_all(&d.path().join("dist/x")).unwrap();
        assert!(is_artifact_at(d.path(), "dist/"));
        fs::create_dir_all(&d.path().join("node_modules/pkg/.git")).unwrap();
        assert!(is_artifact_at(d.path(), "node_modules/"));
        let o = d.path().join("orphan");
        fs::create_dir_all(&o.join("vendor/lib/.git")).unwrap();
        assert!(!only_artifacts(&o));
    }

    #[test]
    fn orphan_with_only_artifacts() {
        let d = TempSandbox::new();
        fs::create_dir_all(&d.path().join("target")).unwrap();
        fs::write_string(&d.path().join(".git"), "gitdir: /gone").unwrap();
        assert!(only_artifacts(d.path()));
        fs::write_string(&d.path().join("main.rs"), "").unwrap();
        assert!(!only_artifacts(d.path()));
    }

    #[test]
    fn monorepo_nested_build_dirs_and_ktlint_cache_count_as_artifacts() {
        let r = FakeRunner::new(&["git"])
            .respond_if(
                "git",
                "status",
                RunResult::success("!! web/dist/\n!! android/.gradle/\n!! .ktlint/\n".into()),
            )
            .respond_if(
                "git",
                "symbolic-ref",
                RunResult::success("refs/heads/feat\n".into()),
            )
            .respond_if("git", "stash", RunResult::success(String::new()));
        let st = inspect(&r, Path::new("/r/wt"), false, DAY, later());
        assert!(st.safe(), "expected clean artifacts, got {:?}", st.reasons);
    }
}
