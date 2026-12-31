use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::engine::activity::Activity;
use crate::engine::agent_service::{path_exists, remove_dir_raw, CmdRunner};
use crate::engine::candidate::{Category, ItemId, Target};
use crate::engine::classify::{self, Item, Status};
use crate::engine::deletion_log::{Entry, Status as LogStatus};
use crate::engine::disk::Level;
use crate::engine::executor::{self, ExecOptions};
use crate::engine::fs_size::SizeMode;
use crate::engine::preview;
use crate::engine::safety::{assert_deletable, SafetyCtx};
use crate::engine::tree::SelectionTree;
use crate::engine::worktree_inspect as worktree;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Go { branch: Option<String> },
    NoOp(String),
    Refused(String),
}

pub struct CleanRow {
    pub id: String,
    pub what: String,
    pub result: String,
    pub freed: u64,
}

impl CleanRow {
    pub fn new(id: &str, result: impl Into<String>, freed: u64) -> Self {
        Self {
            id: id.to_string(),
            what: String::new(),
            result: result.into(),
            freed,
        }
    }

    pub fn is_done(&self) -> bool {
        self.result == "deleted" || self.result == "would delete"
    }

    pub fn is_noop(&self) -> bool {
        self.result.starts_with("no-op")
    }
}

pub struct Ctx<'a> {
    pub projects: &'a [PathBuf],
    pub safety: &'a SafetyCtx,
    pub runner: &'a dyn CmdRunner,
    pub active: Duration,
    pub allow_global: bool,
}

pub fn log_clean_entry(item: &Item, row: &CleanRow) -> Option<Entry> {
    let status = if row.result == "deleted" {
        LogStatus::Deleted
    } else if row.result.starts_with("refused") {
        LogStatus::Refused
    } else if row.result.starts_with("failed") {
        LogStatus::Failed
    } else {
        return None;
    };
    Some(Entry {
        category: item.candidate.category,
        label: format!("{} {}", item.id, item.candidate.label),
        target: preview::describe(&item.candidate),
        bytes_freed: row.freed,
        status,
        error: (status != LogStatus::Deleted).then(|| row.result.clone()),
    })
}

pub fn action_root(c: &crate::engine::candidate::Candidate) -> PathBuf {
    match &c.target {
        Target::Action { args, .. } => args
            .windows(2)
            .find(|w| w[0] == "-C")
            .map(|w| PathBuf::from(&w[1]))
            .unwrap_or_default(),
        _ => PathBuf::new(),
    }
}

pub fn recheck(item: &Item, act: &Activity, level: Level, ctx: &Ctx) -> Verdict {
    let c = &item.candidate;
    let paths = classify::freed_paths(c);
    if !paths.is_empty() && paths.iter().all(|p| !path_exists(p)) {
        return Verdict::NoOp("already gone".into());
    }
    let mut verified_wt: Option<&Path> = None;
    let mut branch = None;
    if classify::is_worktree_removal(c) {
        let Some(wt) = paths.first() else {
            return Verdict::Refused("worktree path unknown".into());
        };
        let main_root = action_root(c);
        if let Err(e) = worktree::verify_linked(ctx.runner, &main_root, wt) {
            return Verdict::Refused(e);
        }
        let st = worktree::inspect(ctx.runner, wt, false, ctx.active, SystemTime::now());
        if !st.safe() {
            return Verdict::Refused(st.reasons.join(", "));
        }
        if wt != &main_root {
            verified_wt = Some(wt.as_path());
        }
        branch = st.branch;
    } else if c.category == Category::Worktrees {
        if let Some(p) = paths.first() {
            if !worktree::only_artifacts(p) {
                return Verdict::Refused(
                    "orphaned checkout now has files besides build output".into(),
                );
            }
        }
    }
    match classify::classify(c, act, ctx.projects) {
        Status::Blocked(r) => return Verdict::Refused(r),
        Status::Global => {
            if let Err(e) = classify::global_allowed(level, ctx.allow_global, act, ctx.projects) {
                return Verdict::Refused(e);
            }
        }
        Status::Safe => {}
    }
    let mut check: Vec<PathBuf> = c
        .target
        .removed_paths()
        .iter()
        .map(|p| p.to_path_buf())
        .collect();
    if matches!(c.target, Target::Action { .. }) {
        check.extend(paths.iter().cloned());
    }
    let adjusted_safety;
    let safety_ref = if let Some(wt_path) = verified_wt {
        adjusted_safety = SafetyCtx {
            project_roots: ctx
                .safety
                .project_roots
                .iter()
                .filter(|r| r.as_path() != wt_path)
                .cloned()
                .collect(),
            ..ctx.safety.clone()
        };
        &adjusted_safety
    } else {
        ctx.safety
    };
    for p in check.iter().filter(|p| path_exists(p)) {
        if let Err(e) = assert_deletable(p, safety_ref) {
            return Verdict::Refused(e);
        }
    }
    Verdict::Go { branch }
}

pub fn delete_one(
    item: &Item,
    runner: &dyn CmdRunner,
    safety: &SafetyCtx,
    journal: &Path,
) -> CleanRow {
    let tree = SelectionTree::build(vec![item.candidate.clone()]);
    let opts = ExecOptions {
        dry_run: false,
        safety: safety.clone(),
        size_mode: SizeMode::Disk,
        journal: journal.to_path_buf(),
    };
    let outcome = executor::execute(&tree, &[ItemId(0)], runner, &opts, &|_| {})
        .into_iter()
        .next();
    match outcome {
        Some(o) if o.error.is_none() => CleanRow::new(&item.id, "deleted", o.bytes_freed),
        Some(o) => CleanRow::new(
            &item.id,
            format!("failed: {}", o.error.unwrap_or_default()),
            0,
        ),
        None => CleanRow::new(&item.id, "failed: nothing executed", 0),
    }
}

pub fn remove_worktree(
    item: &Item,
    branch: Option<&str>,
    runner: &dyn CmdRunner,
    journal: &Path,
) -> (String, u64) {
    if !matches!(item.candidate.target, Target::Action { .. }) {
        return ("failed: not a worktree".into(), 0);
    }
    let root = action_root(&item.candidate);
    let Some(wt) = classify::freed_paths(&item.candidate).into_iter().next() else {
        return ("failed: worktree path unknown".into(), 0);
    };
    let size = item.candidate.size.bytes();
    let admin = match worktree::verify_linked(runner, &root, &wt) {
        Ok(a) => a,
        Err(e) => return (format!("refused: {e}"), 0),
    };
    let r = root.to_string_lossy();
    if let Some(b) = branch {
        if !runner
            .run(
                "git",
                &["-C", &r, "show-ref", "--verify", "--quiet", b],
                None,
            )
            .is_success()
        {
            return (
                format!("refused: branch {b} not found in {}", root.display()),
                0,
            );
        }
    }
    if let Err(e) = crate::engine::trash::remove_dir(&wt, journal) {
        return (format!("failed: {e}"), 0);
    }
    if let Err(e) = remove_dir_raw(&admin) {
        return (
            format!("failed: removed, but cannot drop {}: {e}", admin.display()),
            size,
        );
    }
    if let Some(b) = branch {
        if !runner
            .run(
                "git",
                &["-C", &r, "show-ref", "--verify", "--quiet", b],
                None,
            )
            .is_success()
        {
            return (
                format!("failed: removed, but branch {b} is missing (see `git reflog`)"),
                size,
            );
        }
    }
    ("deleted".into(), size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::agent_service::{create_dir_all, write_text, TempSandbox, TestRunResult};
    use crate::engine::candidate::{Candidate, Freed, Size, Tier};
    use crate::engine::mothers::{
        activity_mother, candidate_mother, proc_mother, safety_ctx_mother,
    };
    use crate::engine::scan_types::test_support::FakeRunner;
    use crate::wrappers::test_support::prop::*;

    type Cand = Candidate;
    type Safe = SafetyCtx;
    type Act = Activity;

    fn item(c: Cand) -> Item {
        Item {
            id: classify::id_of(&c),
            status: Status::Safe,
            device: None,
            candidate: c,
        }
    }

    fn safety(home: &Path) -> Safe {
        safety_ctx_mother(home).build()
    }

    fn idle() -> Act {
        activity_mother().build()
    }

    const DAY: Duration = Duration::from_secs(86400);

    fn check(
        i: &Item,
        act: &Activity,
        level: Level,
        home: &Path,
        runner: &dyn CmdRunner,
    ) -> Verdict {
        let s = safety(home);
        recheck(
            i,
            act,
            level,
            &Ctx {
                projects: &[],
                safety: &s,
                runner,
                active: DAY,
                allow_global: false,
            },
        )
    }

    #[test]
    fn gone_is_noop() {
        let d = TempSandbox::new();
        let c = candidate_mother()
            .category(Category::Projects)
            .label("t")
            .target(Target::dir(d.path().join("p/target")))
            .size(Size::Bytes(1))
            .build();
        assert_eq!(
            check(
                &item(c),
                &idle(),
                Level::Ok,
                d.path(),
                &FakeRunner::new(&[])
            ),
            Verdict::NoOp("already gone".into())
        );
    }

    #[test]
    fn in_use_or_blind_at_clean_time_is_refused() {
        let d = TempSandbox::new();
        let t = d.path().join("p/target");
        create_dir_all(&t).unwrap();
        let c = candidate_mother()
            .category(Category::Projects)
            .label("t")
            .target(Target::dir(t.clone()))
            .size(Size::Bytes(1))
            .build();
        let mut act = idle();
        act.procs
            .push(proc_mother(9, "vim").files(vec![t.join("x")]).build());
        let v = check(
            &item(c.clone()),
            &act,
            Level::Ok,
            d.path(),
            &FakeRunner::new(&[]),
        );
        assert!(matches!(v, Verdict::Refused(r) if r.contains("vim")));
        let mut blind = idle();
        blind.blind = Some("cannot check running processes".into());
        let v = check(
            &item(c.clone()),
            &blind,
            Level::Ok,
            d.path(),
            &FakeRunner::new(&[]),
        );
        assert!(matches!(v, Verdict::Refused(r) if r.contains("cannot check")));
        assert_eq!(
            check(
                &item(c),
                &idle(),
                Level::Ok,
                d.path(),
                &FakeRunner::new(&[])
            ),
            Verdict::Go { branch: None }
        );
    }

    #[test]
    fn global_refused_below_critical() {
        let d = TempSandbox::new();
        let t = d.path().join(".npm");
        create_dir_all(&t).unwrap();
        let c = candidate_mother()
            .category(Category::PackageCaches)
            .label("npm")
            .target(Target::dir(t))
            .size(Size::Bytes(1))
            .tier(Tier::Global)
            .build();
        let v = check(
            &item(c.clone()),
            &idle(),
            Level::Warn,
            d.path(),
            &FakeRunner::new(&[]),
        );
        assert!(matches!(v, Verdict::Refused(r) if r.contains("critical")));
        assert!(matches!(
            check(
                &item(c.clone()),
                &idle(),
                Level::Critical,
                d.path(),
                &FakeRunner::new(&[])
            ),
            Verdict::Go { .. }
        ));
        let s = safety(d.path());
        let r = FakeRunner::new(&[]);
        assert!(matches!(
            recheck(
                &item(c.clone()),
                &idle(),
                Level::Ok,
                &Ctx {
                    projects: &[],
                    safety: &s,
                    runner: &r,
                    active: DAY,
                    allow_global: true,
                },
            ),
            Verdict::Go { .. }
        ));
        let held = item(c.with_hold("uninstalls IDE application"));
        assert!(matches!(
            recheck(
                &held,
                &idle(),
                Level::Critical,
                &Ctx {
                    projects: &[],
                    safety: &s,
                    runner: &r,
                    active: DAY,
                    allow_global: true,
                },
            ),
            Verdict::Refused(_)
        ));
    }

    #[test]
    fn unsafe_path_refused_even_if_classified_safe() {
        let d = TempSandbox::new();
        let outside = TempSandbox::new();
        let c = candidate_mother()
            .category(Category::Logs)
            .label("x")
            .target(Target::dir(outside.path().to_path_buf()))
            .size(Size::Bytes(1))
            .build();
        assert!(matches!(
            check(
                &item(c),
                &idle(),
                Level::Ok,
                &d.path().join("home"),
                &FakeRunner::new(&[])
            ),
            Verdict::Refused(_)
        ));
    }

    #[test]
    fn orphan_rechecked_for_new_files() {
        let d = TempSandbox::new();
        let o = d.path().join(".worktrees/orphan");
        create_dir_all(&o.join("target")).unwrap();
        write_text(&o.join(".git"), "gitdir: /gone").unwrap();
        let c = candidate_mother()
            .category(Category::Worktrees)
            .label("orphan")
            .target(Target::dir(o.clone()))
            .size(Size::Skipped)
            .build();
        assert!(matches!(
            check(
                &item(c.clone()),
                &idle(),
                Level::Ok,
                d.path(),
                &FakeRunner::new(&[])
            ),
            Verdict::Go { .. }
        ));
        write_text(&o.join("lib.rs"), "work").unwrap();
        assert!(
            matches!(check(&item(c), &idle(), Level::Ok, d.path(), &FakeRunner::new(&[])), Verdict::Refused(r) if r.contains("orphaned"))
        );
    }

    fn wt_cand(root: &Path, wt: &Path) -> Cand {
        candidate_mother()
            .category(Category::Worktrees)
            .label("feat")
            .target(Target::action(
                "git",
                &[
                    "-C",
                    root.to_str().unwrap(),
                    "worktree",
                    "remove",
                    wt.to_str().unwrap(),
                ],
                None,
                Freed::Paths(vec![wt.to_path_buf()]),
            ))
            .size(Size::Skipped)
            .build()
    }

    fn setup_linked_fixture(base: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let repo = base.join("repo");
        let admin = repo.join(".git/worktrees/wt");
        let wt = repo.join("wt");
        create_dir_all(&admin).unwrap();
        create_dir_all(&wt).unwrap();
        write_text(&wt.join(".git"), &format!("gitdir: {}\n", admin.display())).unwrap();
        (repo, wt, admin)
    }

    fn linked_runner(
        repo: &Path,
        wt: &Path,
        status_out: &str,
        branch: Option<&'static str>,
    ) -> FakeRunner {
        let common = format!("{}\n", repo.join(".git").display());
        let list = format!(
            "worktree {}\nHEAD aaaa\n\nworktree {}\nHEAD bbbb\n",
            repo.display(),
            wt.display()
        );
        let r = FakeRunner::new(&["git"])
            .respond_if("git", "rev-parse", TestRunResult::success(common))
            .respond_if("git", "worktree", TestRunResult::success(list))
            .respond_if("git", "status", TestRunResult::success(status_out.into()))
            .respond_if("git", "stash", TestRunResult::success(String::new()));
        match branch {
            Some(b) => r
                .respond_if(
                    "git",
                    "symbolic-ref",
                    TestRunResult::success(format!("{b}\n")),
                )
                .respond_if("git", b, TestRunResult::success(String::new()))
                .respond_if("git", "show-ref", TestRunResult::failure(1, String::new())),
            None => r
                .respond_if(
                    "git",
                    "symbolic-ref",
                    TestRunResult::failure(1, String::new()),
                )
                .respond_if("git", "rev-list", TestRunResult::success("0\n".into())),
        }
    }

    fn check_with_runner(i: &Item, home: &Path, runner: &dyn CmdRunner) -> Verdict {
        let s = safety(home);
        recheck(
            i,
            &idle(),
            Level::Ok,
            &Ctx {
                projects: &[],
                safety: &s,
                runner,
                active: Duration::ZERO,
                allow_global: false,
            },
        )
    }

    #[test]
    fn real_worktree_dirty_refused_clean_removed_branch_kept() {
        let d = TempSandbox::new();
        let (repo, wt, admin) = setup_linked_fixture(d.path());
        let i = item(wt_cand(&repo, &wt));
        let dirty_runner = linked_runner(&repo, &wt, " M a\n", Some("refs/heads/feat"));
        assert_eq!(
            check_with_runner(&i, d.path(), &dirty_runner),
            Verdict::Refused("uncommitted changes".into())
        );

        let clean_runner = linked_runner(&repo, &wt, "", Some("refs/heads/feat"));
        let Verdict::Go { branch } = check_with_runner(&i, d.path(), &clean_runner) else {
            panic!("should go")
        };
        assert_eq!(branch.as_deref(), Some("refs/heads/feat"));
        let (r, _) = remove_worktree(&i, branch.as_deref(), &clean_runner, &d.path().join("c"));
        assert_eq!(r, "deleted");
        assert!(!path_exists(&wt) && !path_exists(&admin));
    }

    #[test]
    fn linked_worktree_in_project_roots_is_allowed_while_main_repo_stays_protected() {
        let d = TempSandbox::new();
        let (repo, wt, _) = setup_linked_fixture(d.path());
        let i = item(wt_cand(&repo, &wt));
        let clean_runner = linked_runner(&repo, &wt, "", Some("refs/heads/feat"));
        let mut s = safety(d.path());
        s.project_roots = vec![repo.clone(), wt.clone()];
        let v = recheck(
            &i,
            &idle(),
            Level::Ok,
            &Ctx {
                projects: &[repo.clone(), wt.clone()],
                safety: &s,
                runner: &clean_runner,
                active: Duration::ZERO,
                allow_global: false,
            },
        );
        assert_eq!(
            v,
            Verdict::Go {
                branch: Some("refs/heads/feat".into())
            }
        );

        let main_item = item(
            candidate_mother()
                .category(Category::Temp)
                .label("repo")
                .target(Target::dir(repo.clone()))
                .size(Size::Bytes(10))
                .build(),
        );
        let refused_main = recheck(
            &main_item,
            &idle(),
            Level::Ok,
            &Ctx {
                projects: &[repo.clone(), wt],
                safety: &s,
                runner: &clean_runner,
                active: Duration::ZERO,
                allow_global: false,
            },
        );
        assert!(
            matches!(&refused_main, Verdict::Refused(r) if r.contains("is a project root")),
            "{refused_main:?}"
        );
    }

    #[test]
    fn clone_that_took_the_worktree_path_is_refused() {
        let d = TempSandbox::new();
        let repo = d.path().join("repo");
        let wt = repo.join("wt");
        create_dir_all(&wt.join(".git")).unwrap();
        let i = item(wt_cand(&repo, &wt));
        let runner = linked_runner(&repo, &wt, "", Some("refs/heads/feat"));
        let v = check_with_runner(&i, d.path(), &runner);
        assert!(
            matches!(&v, Verdict::Refused(r) if r.contains("no longer a linked worktree")),
            "{v:?}"
        );
        let (r, _) = remove_worktree(&i, Some("refs/heads/feat"), &runner, &d.path().join("c"));
        assert!(r.starts_with("refused"), "{r}");
        assert!(path_exists(&wt.join(".git")));
    }

    #[test]
    fn detached_worktree_and_missing_branch_checked() {
        let d = TempSandbox::new();
        let (repo, wt, _) = setup_linked_fixture(d.path());
        let i = item(wt_cand(&repo, &wt));
        let detached = linked_runner(&repo, &wt, "", None);
        assert_eq!(
            check_with_runner(&i, d.path(), &detached),
            Verdict::Go { branch: None }
        );

        let on_feat = linked_runner(&repo, &wt, "", Some("refs/heads/feat"));
        let (r, _) = remove_worktree(&i, Some("refs/heads/gone"), &on_feat, &d.path().join("c"));
        assert!(
            r.starts_with("refused: branch refs/heads/gone not found"),
            "{r}"
        );
        assert!(path_exists(&wt));
    }

    fn subject(id: &str, result: &str, bytes_freed: u64) -> CleanRow {
        CleanRow::new(id, result, bytes_freed)
    }

    #[test]
    fn log_entry_maps_results_and_skips_noops() {
        let it = item(
            candidate_mother()
                .category(Category::Projects)
                .label("node_modules")
                .target(Target::dir(PathBuf::from("/p/node_modules")))
                .size(Size::Bytes(9))
                .build(),
        );
        let e = log_clean_entry(&it, &subject(&it.id, "deleted", 9)).unwrap();
        assert_eq!(e.status, LogStatus::Deleted);
        assert_eq!(e.target, "/p/node_modules");
        assert_eq!(e.bytes_freed, 9);
        assert!(e.error.is_none());
        assert!(e.label.starts_with(&it.id));
        let e = log_clean_entry(&it, &subject(&it.id, "refused: in use", 0)).unwrap();
        assert_eq!(e.status, LogStatus::Refused);
        assert_eq!(e.error.as_deref(), Some("refused: in use"));
        let e = log_clean_entry(&it, &subject(&it.id, "failed: EACCES", 0)).unwrap();
        assert_eq!(e.status, LogStatus::Failed);
        assert!(log_clean_entry(&it, &subject(&it.id, "no-op: gone", 0)).is_none());
        assert!(log_clean_entry(&it, &subject(&it.id, "would delete", 9)).is_none());
    }

    proptest! {
        #[test]
        fn action_root_extracts_git_c_directory(slug in "[a-z]{1,12}") {
            let root = PathBuf::from(format!("/repos/{slug}"));
            let c = wt_cand(&root, &root.join("wt"));
            prop_assert_eq!(action_root(&c), root);
        }
    }
}
