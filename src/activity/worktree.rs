//! Is a linked worktree safe to remove? Fails closed: any git error blocks.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::runner::Runner;

/// Ignored paths that are rebuildable artifacts, not work.
fn is_artifact(rel: &str) -> bool {
    let first = rel.trim_end_matches('/').split('/').next().unwrap_or("");
    matches!(
        first,
        "node_modules"
            | "target"
            | "build"
            | "dist"
            | "out"
            | ".dart_tool"
            | "Pods"
            | "DerivedData"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".gradle"
            | ".next"
            | ".nuxt"
            | ".turbo"
            | ".cache"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | ".tox"
            | "coverage"
            | "htmlcov"
            | ".nyc_output"
            | "vendor"
            | ".bundle"
            | "tmp"
            | "log"
            | ".DS_Store"
            | ".idea"
            | ".kotlin"
            | ".cxx"
            | ".expo"
    ) || rel.ends_with(".log")
        || rel.ends_with("/__pycache__/")
        || rel.ends_with(".pyc")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WtState {
    pub branch: Option<String>,
    /// Why agents must not remove it; empty = safe.
    pub reasons: Vec<String>,
    /// Uncommitted or untracked changes (removal needs --force).
    pub dirty: bool,
}

impl WtState {
    pub fn safe(&self) -> bool {
        self.reasons.is_empty()
    }
}

/// Inspect `wt`. Mtimes are read before any git call, and every git read
/// uses `--no-optional-locks`, so inspecting never looks like activity.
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
    // git stores `worktree lock` as `<gitdir>/locked`: re-read at clean time.
    if locked || gitdir.as_ref().is_some_and(|g| g.join("locked").exists()) {
        st.reasons.push("locked".to_string());
    }
    let w = wt.to_string_lossy().into_owned();
    let git = |args: &[&str]| {
        let mut full = vec!["--no-optional-locks", "-C", w.as_str()];
        full.extend_from_slice(args);
        runner.run("git", &full, None)
    };

    let status = git(&[
        "status",
        "--porcelain=v1",
        "--ignored=matching",
        "--untracked-files=normal",
    ]);
    if !status.is_success() {
        st.reasons.push("git status failed".to_string());
        return st;
    }
    let (mut changed, mut untracked, mut extra) = (false, false, Vec::new());
    for line in status.stdout.lines() {
        let (code, rel) = (line.get(..2).unwrap_or(""), line.get(3..).unwrap_or(""));
        match code {
            "??" => untracked = true,
            "!!" => {
                if !is_artifact(rel) {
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

    let head = git(&["symbolic-ref", "-q", "--short", "HEAD"]);
    if head.is_success() {
        st.branch = Some(head.stdout.trim().to_string());
    } else if head.exit_code == 1 {
        let orphan = git(&[
            "rev-list",
            "--count",
            "HEAD",
            "--not",
            "--branches",
            "--remotes",
        ]);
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

    let stash = git(&["stash", "list", "--format=%gs"]);
    if !stash.is_success() {
        st.reasons.push("git stash list failed".to_string());
    } else {
        for line in stash.stdout.lines().filter(|l| !l.trim().is_empty()) {
            match stash_branch(line) {
                Some(b) if Some(b) == st.branch.as_deref() => {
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
    st
}

/// `WIP on feat: …` / `On feat: msg` → `feat`. `(no branch)` counts as untraceable.
pub fn stash_branch(subject: &str) -> Option<&str> {
    let rest = subject
        .strip_prefix("WIP on ")
        .or_else(|| subject.strip_prefix("On "))?;
    let b = rest.split(':').next()?.trim();
    (!b.is_empty() && b != "(no branch)").then_some(b)
}

pub fn gitdir_of(wt: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(wt.join(".git")).ok()?;
    let target = PathBuf::from(text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim());
    Some(if target.is_relative() {
        wt.join(target)
    } else {
        target
    })
}

/// HEAD, index or reflog touched, or the worktree created, within `window`.
pub fn recently_active(gitdir: &Path, window: Duration, now: SystemTime) -> bool {
    ["HEAD", "index", "logs/HEAD", "commondir", "gitdir"]
        .iter()
        .any(|f| {
            std::fs::symlink_metadata(gitdir.join(f))
                .and_then(|m| m.modified())
                .is_ok_and(|t| now.duration_since(t).map(|d| d < window).unwrap_or(true))
        })
}

/// Orphan checkout (gitdir gone) holding nothing but artifacts.
pub fn only_artifacts(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().all(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        name == ".git" || is_artifact(&name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::purge::scan::test_support::FakeRunner;
    use crate::runner::RunResult;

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
            .respond_if("git", "symbolic-ref", RunResult::success("feat\n".into()))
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
        assert_eq!(st.branch.as_deref(), Some("feat"));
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
            .respond_if("git", "symbolic-ref", RunResult::success("feat\n".into()))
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
            .respond_if("git", "symbolic-ref", RunResult::success("feat\n".into()))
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
        let d = tempfile::TempDir::new().unwrap();
        let wt = d.path().join("wt");
        let gd = d.path().join("repo/.git/worktrees/wt");
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::create_dir_all(&gd).unwrap();
        std::fs::write(gd.join("HEAD"), "ref: refs/heads/feat\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gd.display())).unwrap();
        let r = clean_runner();
        let st = inspect(&r, &wt, false, DAY, SystemTime::now());
        assert_eq!(st.reasons, vec!["active in the last 24h"]);
        assert!(r.calls().iter().all(|c| c[1] == "--no-optional-locks"));
    }

    #[test]
    fn orphan_with_only_artifacts() {
        let d = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(d.path().join("target")).unwrap();
        std::fs::write(d.path().join(".git"), "gitdir: /gone").unwrap();
        assert!(only_artifacts(d.path()));
        std::fs::write(d.path().join("main.rs"), "").unwrap();
        assert!(!only_artifacts(d.path()));
    }
}
