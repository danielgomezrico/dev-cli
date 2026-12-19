//! `dev agent clean` — delete by id (from the saved plan) or `--safe`.
//! Under the global clean lock every item is re-checked against a fresh
//! activity snapshot right before it is deleted.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use clap::Args;
use serde_json::json;

use super::cache::{self, Loaded};
use super::classify::{self, Item, Status};
use crate::activity::{worktree, Activity};
use crate::commands::purge::candidate::Target;
use crate::commands::purge::executor::{self, ExecOptions};
use crate::commands::purge::safety::{assert_deletable, SafetyCtx};
use crate::commands::purge::scan;
use crate::commands::purge::tree::SelectionTree;
use crate::disk::Level;
use crate::fs_size::{compact_size, dir_size, SizeMode};
use crate::output::{self, Doc};
use crate::runner::Runner;

#[derive(Args, Debug)]
pub struct CleanArgs {
    /// Ids from the last `dev agent plan`
    pub ids: Vec<String>,
    /// Fresh scan, then delete every item whose status is safe
    #[arg(long, conflicts_with = "ids")]
    pub safe: bool,
    /// With --safe: where to look for project artifacts (default: current dir)
    #[arg(long, requires = "safe")]
    pub path: Vec<PathBuf>,
    /// Re-check and report, delete nothing
    #[arg(short = 'n', long)]
    pub dry_run: bool,
    /// One-off override of disk.warn_free (e.g. 50GB)
    #[arg(long, value_parser = super::parse_size_arg)]
    pub warn: Option<u64>,
    /// One-off override of disk.critical_free (e.g. 10GB)
    #[arg(long, value_parser = super::parse_size_arg)]
    pub critical: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Go { branch: Option<String> },
    NoOp(String),
    Refused(String),
}

pub fn run(a: &CleanArgs, runner: &(dyn Runner + Sync)) -> i32 {
    if a.ids.is_empty() && !a.safe {
        return output::error(
            "nothing to clean: give ids or --safe",
            vec![
                "Run `dev agent plan` to get ids".into(),
                "Run `dev agent clean --safe` to delete every safe item".into(),
            ],
            output::EXIT_USAGE,
        );
    }
    let cfg = match super::load_config(a.warn, a.critical) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let cache_dir = crate::trash::cache_dir();
    let _lock = match crate::trash::lock(&cache_dir) {
        Ok(Some(l)) => l,
        Ok(None) => {
            return output::error(
                "another dev purge / dev agent clean is deleting right now",
                vec!["Retry when it finishes".into()],
                output::EXIT_ERROR,
            )
        }
        Err(e) => {
            return output::error(
                &format!("cannot take the clean lock: {e}"),
                vec![],
                output::EXIT_ERROR,
            )
        }
    };
    crate::trash::sweep(&cache_dir);

    let (roots, projects, chosen, unknown): (Vec<PathBuf>, Vec<PathBuf>, Vec<Item>, Vec<String>) =
        if a.safe {
            match super::plan::build(&a.path, &[], &[], 3, runner) {
                Ok((p, _)) => {
                    let safe = p
                        .items
                        .into_iter()
                        .filter(|i| i.status == Status::Safe)
                        .collect();
                    (p.roots, p.projects, safe, vec![])
                }
                Err(e) => return output::error(&e, vec![], output::EXIT_ERROR),
            }
        } else {
            match cache::load(&cache_dir, super::plan::ttl(&cfg)) {
                Loaded::Missing => {
                    return output::error(
                        "no saved plan",
                        vec!["Run `dev agent plan` first".into()],
                        output::EXIT_ERROR,
                    )
                }
                Loaded::Expired(min) => {
                    return output::error(
                        &format!(
                            "the saved plan is {min} min old (plan.ttl_min = {})",
                            cfg.get("plan.ttl_min")
                        ),
                        vec!["Run `dev agent plan` again to get current ids".into()],
                        output::EXIT_ERROR,
                    )
                }
                Loaded::Ok(p) => {
                    let mut by_id: HashMap<String, Item> =
                        p.items.into_iter().map(|i| (i.id.clone(), i)).collect();
                    let mut chosen = Vec::new();
                    let mut unknown = Vec::new();
                    for id in &a.ids {
                        match by_id.remove(id.trim()) {
                            Some(i) => chosen.push(i),
                            None if chosen.iter().any(|c: &Item| &c.id == id) => {}
                            None => unknown.push(id.clone()),
                        }
                    }
                    (p.roots, p.projects, chosen, unknown)
                }
            }
        };

    let home = dirs::home_dir().unwrap_or_default();
    let act = Activity::capture(runner, &home, std::process::id() as i32);
    let vols = super::watched_volumes(&cfg, &roots);
    let levels = classify::levels(&vols);
    let safety = SafetyCtx {
        home: home.clone(),
        scan_roots: roots.clone(),
        project_roots: projects.clone(),
        tmp_roots: scan::tmp_roots(),
    };
    let active = Duration::from_secs(cfg.get("worktree.active_hours") * 3600);

    let mut rows: Vec<(String, String, u64)> = unknown
        .iter()
        .map(|id| (id.clone(), "unknown id".to_string(), 0))
        .collect();
    let mut go_paths: Vec<Item> = Vec::new();
    let mut go_worktrees: Vec<(Item, Option<String>)> = Vec::new();
    for item in chosen {
        let level = item
            .device
            .and_then(|d| levels.get(&d).copied())
            .unwrap_or(Level::Ok);
        match recheck(&item, &act, &projects, level, &safety, runner, active) {
            Verdict::NoOp(why) => rows.push((item.id.clone(), format!("no-op: {why}"), 0)),
            Verdict::Refused(why) => rows.push((item.id.clone(), format!("refused: {why}"), 0)),
            Verdict::Go { branch } if a.dry_run => {
                let _ = branch;
                rows.push((
                    item.id.clone(),
                    "would delete".into(),
                    item.candidate.size.bytes(),
                ))
            }
            Verdict::Go { branch } if classify::is_worktree_removal(&item.candidate) => {
                go_worktrees.push((item, branch))
            }
            Verdict::Go { .. } => go_paths.push(item),
        }
    }

    for (item, branch) in go_worktrees {
        let (result, freed) = remove_worktree(&item, branch.as_deref(), runner, &cache_dir);
        rows.push((item.id.clone(), result, freed));
    }
    if !go_paths.is_empty() {
        let ids: Vec<String> = go_paths.iter().map(|i| i.id.clone()).collect();
        let tree = SelectionTree::build(go_paths.into_iter().map(|i| i.candidate).collect());
        let items: Vec<_> = (0..ids.len())
            .map(crate::commands::purge::candidate::ItemId)
            .collect();
        let opts = ExecOptions {
            dry_run: false,
            safety: safety.clone(),
            size_mode: SizeMode::Disk,
            journal: cache_dir.clone(),
        };
        for o in executor::execute(&tree, &items, runner, &opts, &|_| {}) {
            let id = ids[o.item.0].clone();
            match o.error {
                None => rows.push((id, "deleted".into(), o.bytes_freed)),
                Some(e) => rows.push((id, format!("failed: {e}"), 0)),
            }
        }
    }

    let order: HashMap<&String, usize> = a.ids.iter().enumerate().map(|(i, id)| (id, i)).collect();
    rows.sort_by_key(|r| order.get(&r.0).copied().unwrap_or(usize::MAX));
    let freed: u64 = rows.iter().map(|r| r.2).sum();
    let deleted = rows.iter().filter(|r| r.1 == "deleted").count();
    let noops = rows
        .iter()
        .filter(|r| r.1.starts_with("no-op") || r.1 == "would delete")
        .count();
    let refused = rows.iter().filter(|r| r.1.starts_with("refused")).count();

    let vols_after = super::watched_volumes(&cfg, &roots);
    let mut doc = Doc::new();
    if rows.is_empty() {
        doc.put(
            "cleaned",
            json!("0 items: nothing safe to delete right now"),
        );
    } else {
        doc.put(
            "cleaned",
            output::table(
                rows.iter()
                    .map(|(id, r, f)| {
                        vec![
                            ("id", json!(id)),
                            ("result", json!(r)),
                            ("freed", json!(compact_size(*f))),
                        ]
                    })
                    .collect(),
            ),
        );
    }
    doc.put(
        if a.dry_run { "would_free" } else { "freed" },
        json!(compact_size(freed)),
    );
    doc.put("disk", super::disk_table(&vols_after, &home));
    let mut help = Vec::new();
    if refused > 0 {
        help.push("Refused items stay untouched; run `dev agent plan --status blocked` to see what is kept".to_string());
    }
    if !unknown.is_empty() {
        help.push("Run `dev agent plan` to get current ids".to_string());
    }
    if a.dry_run && rows.iter().any(|r| r.1 == "would delete") {
        help.push("Re-run without --dry-run to delete".to_string());
    }
    doc.help(help).print();
    if deleted > 0 || (noops > 0 && noops == rows.len()) || rows.is_empty() {
        output::EXIT_OK
    } else {
        output::EXIT_ERROR
    }
}

/// Re-check one saved item against the present: gone → no-op; in use,
/// held, unsafe or a shared cache below critical → refused.
pub fn recheck(
    item: &Item,
    act: &Activity,
    projects: &[PathBuf],
    level: Level,
    safety: &SafetyCtx,
    runner: &dyn Runner,
    active: Duration,
) -> Verdict {
    let c = &item.candidate;
    let paths = classify::freed_paths(c);
    if !paths.is_empty() && paths.iter().all(|p| std::fs::symlink_metadata(p).is_err()) {
        return Verdict::NoOp("already gone".into());
    }
    let mut branch = None;
    if classify::is_worktree_removal(c) {
        let Some(wt) = paths.first() else {
            return Verdict::Refused("worktree path unknown".into());
        };
        let st = worktree::inspect(runner, wt, false, active, SystemTime::now());
        if !st.safe() {
            return Verdict::Refused(st.reasons.join(", "));
        }
        match st.branch {
            Some(b) => branch = Some(b),
            None => return Verdict::Refused("detached HEAD: removal would leave no branch".into()),
        }
    }
    match classify::classify(c, act, projects) {
        Status::Blocked(r) => return Verdict::Refused(r),
        Status::Global => {
            if let Err(e) = classify::global_allowed(level, act) {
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
    for p in check
        .iter()
        .filter(|p| std::fs::symlink_metadata(p).is_ok())
    {
        if let Err(e) = assert_deletable(p, safety) {
            return Verdict::Refused(e);
        }
    }
    Verdict::Go { branch }
}

/// Worktree: measure → rename to trash → delete → `git worktree prune` →
/// confirm the branch survived.
fn remove_worktree(
    item: &Item,
    branch: Option<&str>,
    runner: &dyn Runner,
    journal: &Path,
) -> (String, u64) {
    let Target::Action { args, .. } = &item.candidate.target else {
        return ("failed: not a worktree".into(), 0);
    };
    let root = args
        .windows(2)
        .find(|w| w[0] == "-C")
        .map(|w| w[1].clone())
        .unwrap_or_default();
    let Some(wt) = classify::freed_paths(&item.candidate).into_iter().next() else {
        return ("failed: worktree path unknown".into(), 0);
    };
    let size = dir_size(&wt, SizeMode::Disk);
    if let Err(e) = crate::trash::remove_dir(&wt, journal) {
        return (format!("failed: {e}"), 0);
    }
    let prune = runner.run("git", &["-C", &root, "worktree", "prune"], None);
    if !prune.is_success() {
        return (
            format!("failed: removed, but `git worktree prune` failed in {root}"),
            size,
        );
    }
    if let Some(b) = branch {
        let r = format!("refs/heads/{b}");
        if !runner
            .run(
                "git",
                &["-C", &root, "show-ref", "--verify", "--quiet", &r],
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
    use crate::activity::Proc;
    use crate::commands::purge::candidate::{Candidate, Category, Freed, Size, Tier};
    use crate::commands::purge::scan::test_support::FakeRunner;
    use crate::runner::RunResult;
    use tempfile::TempDir;

    fn item(c: Candidate) -> Item {
        Item {
            id: classify::id_of(&c),
            status: Status::Safe,
            device: None,
            candidate: c,
        }
    }

    fn safety(home: &Path) -> SafetyCtx {
        SafetyCtx {
            home: home.to_path_buf(),
            ..Default::default()
        }
    }

    fn idle() -> Activity {
        Activity {
            now: SystemTime::now(),
            ..Activity::default()
        }
    }

    const DAY: Duration = Duration::from_secs(86400);

    #[test]
    fn gone_is_noop() {
        let d = TempDir::new().unwrap();
        let c = Candidate::new(
            Category::Projects,
            "g",
            "t",
            Target::dir(d.path().join("p/target")),
            Size::Bytes(1),
            Tier::Local,
        );
        let v = recheck(
            &item(c),
            &idle(),
            &[],
            Level::Ok,
            &safety(d.path()),
            &FakeRunner::new(&[]),
            DAY,
        );
        assert_eq!(v, Verdict::NoOp("already gone".into()));
    }

    #[test]
    fn in_use_at_clean_time_is_refused() {
        let d = TempDir::new().unwrap();
        let t = d.path().join("p/target");
        std::fs::create_dir_all(&t).unwrap();
        let c = Candidate::new(
            Category::Projects,
            "g",
            "t",
            Target::dir(t.clone()),
            Size::Bytes(1),
            Tier::Local,
        );
        let mut act = idle();
        act.procs.push(Proc {
            pid: 9,
            comm: "vim".into(),
            files: vec![t.join("x")],
            ..Proc::default()
        });
        let v = recheck(
            &item(c.clone()),
            &act,
            &[],
            Level::Ok,
            &safety(d.path()),
            &FakeRunner::new(&[]),
            DAY,
        );
        assert!(matches!(v, Verdict::Refused(r) if r.contains("vim")));
        let ok = recheck(
            &item(c),
            &idle(),
            &[],
            Level::Ok,
            &safety(d.path()),
            &FakeRunner::new(&[]),
            DAY,
        );
        assert_eq!(ok, Verdict::Go { branch: None });
    }

    #[test]
    fn global_refused_below_critical() {
        let d = TempDir::new().unwrap();
        let t = d.path().join(".npm");
        std::fs::create_dir_all(&t).unwrap();
        let c = Candidate::new(
            Category::PackageCaches,
            "g",
            "npm",
            Target::dir(t),
            Size::Bytes(1),
            Tier::Global,
        );
        let v = recheck(
            &item(c.clone()),
            &idle(),
            &[],
            Level::Warn,
            &safety(d.path()),
            &FakeRunner::new(&[]),
            DAY,
        );
        assert!(matches!(v, Verdict::Refused(r) if r.contains("critical")));
        let v = recheck(
            &item(c),
            &idle(),
            &[],
            Level::Critical,
            &safety(d.path()),
            &FakeRunner::new(&[]),
            DAY,
        );
        assert!(matches!(v, Verdict::Go { .. }));
    }

    #[test]
    fn unsafe_path_refused_even_if_classified_safe() {
        let d = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let c = Candidate::new(
            Category::Logs,
            "g",
            "x",
            Target::dir(outside.path().to_path_buf()),
            Size::Bytes(1),
            Tier::Local,
        );
        let v = recheck(
            &item(c),
            &idle(),
            &[],
            Level::Ok,
            &safety(&d.path().join("home")),
            &FakeRunner::new(&[]),
            DAY,
        );
        assert!(matches!(v, Verdict::Refused(_)), "{v:?}");
    }

    #[test]
    fn worktree_rechecked_with_git_and_dirty_refused() {
        let d = TempDir::new().unwrap();
        let wt = d.path().join("repo/.claude/worktrees/feat");
        std::fs::create_dir_all(&wt).unwrap();
        let c = Candidate::new(
            Category::Worktrees,
            "g",
            "feat",
            Target::action(
                "git",
                &["-C", "/repo", "worktree", "remove", wt.to_str().unwrap()],
                None,
                Freed::Paths(vec![wt.clone()]),
            ),
            Size::Skipped,
            Tier::Local,
        );
        let dirty = FakeRunner::new(&["git"])
            .respond_if("git", "status", RunResult::success(" M src/a.rs\n".into()))
            .respond_if("git", "symbolic-ref", RunResult::success("feat\n".into()))
            .respond_if("git", "stash", RunResult::success(String::new()));
        let v = recheck(
            &item(c.clone()),
            &idle(),
            &[],
            Level::Ok,
            &safety(d.path()),
            &dirty,
            DAY,
        );
        assert_eq!(v, Verdict::Refused("uncommitted changes".into()));
        let clean = FakeRunner::new(&["git"])
            .respond_if("git", "status", RunResult::success(String::new()))
            .respond_if("git", "symbolic-ref", RunResult::success("feat\n".into()))
            .respond_if("git", "stash", RunResult::success(String::new()));
        let v = recheck(
            &item(c),
            &idle(),
            &[],
            Level::Ok,
            &safety(d.path()),
            &clean,
            DAY,
        );
        assert_eq!(
            v,
            Verdict::Go {
                branch: Some("feat".into())
            }
        );
    }

    #[test]
    fn worktree_removal_prunes_and_verifies_branch() {
        let d = TempDir::new().unwrap();
        let wt = d.path().join("repo/wt/feat");
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(wt.join("a"), "x").unwrap();
        let c = Candidate::new(
            Category::Worktrees,
            "g",
            "feat",
            Target::action(
                "git",
                &["-C", "/repo", "worktree", "remove", wt.to_str().unwrap()],
                None,
                Freed::Paths(vec![wt.clone()]),
            ),
            Size::Skipped,
            Tier::Local,
        );
        let ok = FakeRunner::new(&["git"]).respond("git", RunResult::success(String::new()));
        let (r, _) = remove_worktree(&item(c.clone()), Some("feat"), &ok, &d.path().join("cache"));
        assert_eq!(r, "deleted");
        assert!(!wt.exists());
        let calls = ok.calls();
        assert!(calls.iter().any(|c| c.contains(&"prune".to_string())));
        assert!(calls
            .iter()
            .any(|c| c.contains(&"refs/heads/feat".to_string())));

        std::fs::create_dir_all(&wt).unwrap();
        let lost = FakeRunner::new(&["git"])
            .respond_if("git", "show-ref", RunResult::failure(1, String::new()))
            .respond("git", RunResult::success(String::new()));
        let (r, _) = remove_worktree(&item(c), Some("feat"), &lost, &d.path().join("cache"));
        assert!(r.contains("branch feat is missing"), "{r}");
    }
}
