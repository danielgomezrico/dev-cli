//! `dev agent clean` — delete by id (from the saved plan) or `--safe`.
//! Under the global clean lock every item is re-checked against the
//! present, with the process list re-read right before its own delete.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use clap::Args;
use serde_json::json;

use super::cache::{self, Loaded};
use super::classify::{self, Item, Status};
use crate::activity::{worktree, Activity};
use crate::commands::purge::candidate::{Category, ItemId, Size, Target};
use crate::commands::purge::deletion_log::{DeletionLog, Entry, Status as LogStatus};
use crate::commands::purge::executor::{self, ExecOptions};
use crate::commands::purge::preview;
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
    /// With --safe: only these categories (comma separated)
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        requires = "safe",
        conflicts_with = "skip"
    )]
    pub only: Vec<Category>,
    /// With --safe: skip these categories (comma separated)
    #[arg(long, value_enum, value_delimiter = ',', requires = "safe")]
    pub skip: Vec<Category>,
    /// Also allow cleaning global shared caches below critical disk level
    /// (still requires no build running; never cleans blocked/held items)
    #[arg(long)]
    pub global: bool,
    /// Re-check and report, delete nothing
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Go { branch: Option<String> },
    NoOp(String),
    Refused(String),
}

struct Row {
    id: String,
    result: String,
    freed: u64,
}

impl Row {
    fn new(id: &str, result: impl Into<String>, freed: u64) -> Self {
        Self {
            id: id.to_string(),
            result: result.into(),
            freed,
        }
    }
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
    if let Some(missing) = a.path.iter().find(|p| !p.exists()) {
        return output::error(
            &format!("path does not exist: {}", missing.display()),
            vec!["dev agent clean --safe --path <existing dir>".into()],
            output::EXIT_USAGE,
        );
    }
    let cfg = match super::load_config(None, None) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let cache_dir = crate::trash::cache_dir();
    let _lock = match crate::trash::lock(&cache_dir) {
        Ok(Some(l)) => l,
        Ok(None) => {
            return output::error(
                "another dev purge / dev agent clean is deleting right now",
                vec![format!("Re-run `{}` when it finishes", rerun(a))],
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
    let log = (!a.dry_run).then(|| DeletionLog::open(&cache_dir, "agent-clean"));

    let mut rows: Vec<Row> = Vec::new();
    let (roots, projects, chosen) = if a.safe {
        match super::plan::build(&a.path, &a.only, &a.skip, 3, runner) {
            Ok((p, _)) => {
                let selected = p
                    .items
                    .into_iter()
                    .filter(|i| {
                        i.status == Status::Safe || (a.global && i.status == Status::Global)
                    })
                    .collect();
                (p.roots, p.projects, selected)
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
                let mut chosen: Vec<Item> = Vec::new();
                for id in &a.ids {
                    let id = id.trim();
                    match by_id.remove(id) {
                        Some(i) => chosen.push(i),
                        None if chosen.iter().any(|c| c.id == id) => {}
                        None => rows.push(Row::new(id, "unknown id", 0)),
                    }
                }
                (p.roots, p.projects, chosen)
            }
        }
    };

    let home = dirs::home_dir().unwrap_or_default();
    let self_pid = std::process::id() as i32;
    let mut act = Activity::capture(runner, &home, self_pid);
    let vols = super::watched_volumes(&cfg, &roots);
    let levels = classify::levels(&vols);
    let safety = SafetyCtx {
        home: home.clone(),
        scan_roots: roots.clone(),
        project_roots: projects.clone(),
        tmp_roots: scan::tmp_roots(),
        app_roots: scan::default_app_roots(),
    };
    let active = Duration::from_secs(cfg.get("worktree.active_hours") * 3600);
    let ctx = Ctx {
        projects: &projects,
        safety: &safety,
        runner,
        active,
        allow_global: a.global,
    };

    for (n, mut item) in chosen.into_iter().enumerate() {
        let level = item
            .device
            .and_then(|d| levels.get(&d).copied())
            .unwrap_or(Level::Ok);
        if n > 0 && !a.dry_run {
            // Whatever started while earlier items were deleted counts.
            act.refresh_procs(runner, self_pid);
        }
        let verdict = recheck(&item, &act, level, &ctx);
        if let Verdict::Go { .. } = verdict {
            if item.candidate.size == Size::Skipped {
                let bytes = classify::freed_paths(&item.candidate)
                    .iter()
                    .map(|p| dir_size(p, SizeMode::Disk))
                    .sum();
                item.candidate.size = Size::Bytes(bytes);
            }
        }
        let row = match verdict {
            Verdict::NoOp(why) => Row::new(&item.id, format!("no-op: {why}"), 0),
            Verdict::Refused(why) => Row::new(&item.id, format!("refused: {why}"), 0),
            Verdict::Go { .. } if a.dry_run => {
                Row::new(&item.id, "would delete", item.candidate.size.bytes())
            }
            Verdict::Go { branch } if classify::is_worktree_removal(&item.candidate) => {
                let (r, f) = remove_worktree(&item, branch.as_deref(), runner, &cache_dir);
                Row::new(&item.id, r, f)
            }
            Verdict::Go { .. } => delete_one(&item, runner, &safety, &cache_dir),
        };
        if let (Some(l), Some(entry)) = (&log, log_entry(&item, &row)) {
            l.record(&entry);
        }
        rows.push(row);
    }
    let log_path = log.as_ref().map(|l| l.path().to_path_buf());
    let log_error = log.and_then(DeletionLog::finish);

    let order: HashMap<&str, usize> = a
        .ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.trim(), i))
        .collect();
    rows.sort_by_key(|r| order.get(r.id.as_str()).copied().unwrap_or(usize::MAX));
    let freed: u64 = rows.iter().map(|r| r.freed).sum();
    let done = rows
        .iter()
        .filter(|r| r.result == "deleted" || r.result == "would delete")
        .count();
    let noops = rows
        .iter()
        .filter(|r| r.result.starts_with("no-op"))
        .count();
    let refused = rows
        .iter()
        .filter(|r| r.result.starts_with("refused"))
        .count();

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
                    .map(|r| {
                        vec![
                            ("id", json!(r.id)),
                            ("result", json!(r.result)),
                            ("freed", json!(compact_size(r.freed))),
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
    if let Some(p) = &log_path {
        doc.put("log", json!(p.display().to_string()));
    }
    let mut help = Vec::new();
    if let Some(e) = log_error {
        help.push(format!("The deletion log could not be written: {e}"));
    }
    if refused > 0 {
        help.push("Refused items stay untouched; run `dev agent plan --status blocked` to see what is kept".to_string());
    }
    if rows.iter().any(|r| r.result == "unknown id") {
        help.push("Run `dev agent plan` to get current ids".to_string());
    }
    if a.dry_run && done > 0 {
        help.push(format!(
            "Run `{}` to delete",
            rerun(a).replace(" --dry-run", "")
        ));
    }
    doc.help(help).print();
    if done > 0 || rows.is_empty() || noops == rows.len() {
        output::EXIT_OK
    } else {
        output::EXIT_ERROR
    }
}

/// Deletion-log record for a row that touched (or refused to touch) disk.
/// No-ops and unknown ids attempted nothing and are not logged.
fn log_entry(item: &Item, row: &Row) -> Option<Entry> {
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

fn rerun(a: &CleanArgs) -> String {
    let mut s = "dev agent clean".to_string();
    if a.safe {
        s.push_str(" --safe");
        for p in &a.path {
            s.push_str(&format!(" --path {}", p.display()));
        }
        if !a.only.is_empty() {
            s.push_str(&format!(
                " --only {}",
                a.only
                    .iter()
                    .map(|c| c.slug())
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        if !a.skip.is_empty() {
            s.push_str(&format!(
                " --skip {}",
                a.skip
                    .iter()
                    .map(|c| c.slug())
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
    } else {
        s.push(' ');
        s.push_str(&a.ids.join(" "));
    }
    if a.global {
        s.push_str(" --global");
    }
    if a.dry_run {
        s.push_str(" --dry-run");
    }
    s
}

/// Repo root of a `git -C <root> worktree remove …` action.
fn action_root(c: &crate::commands::purge::candidate::Candidate) -> PathBuf {
    match &c.target {
        Target::Action { args, .. } => args
            .windows(2)
            .find(|w| w[0] == "-C")
            .map(|w| PathBuf::from(&w[1]))
            .unwrap_or_default(),
        _ => PathBuf::new(),
    }
}

pub struct Ctx<'a> {
    pub projects: &'a [PathBuf],
    pub safety: &'a SafetyCtx,
    pub runner: &'a dyn Runner,
    pub active: Duration,
    pub allow_global: bool,
}

/// Re-check one saved item against the present: gone → no-op; in use,
/// held, unsafe or a shared cache below critical → refused.
pub fn recheck(item: &Item, act: &Activity, level: Level, ctx: &Ctx) -> Verdict {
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
        if let Err(e) = worktree::verify_linked(ctx.runner, &action_root(c), wt) {
            return Verdict::Refused(e);
        }
        let st = worktree::inspect(ctx.runner, wt, false, ctx.active, SystemTime::now());
        if !st.safe() {
            return Verdict::Refused(st.reasons.join(", "));
        }
        // Detached with no commits off a branch (inspect checked) is safe too.
        branch = st.branch;
    } else if c.category == Category::Worktrees {
        // Orphaned checkout: plan-time content check is not trusted.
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
    for p in check
        .iter()
        .filter(|p| std::fs::symlink_metadata(p).is_ok())
    {
        if let Err(e) = assert_deletable(p, ctx.safety) {
            return Verdict::Refused(e);
        }
    }
    Verdict::Go { branch }
}

fn delete_one(item: &Item, runner: &dyn Runner, safety: &SafetyCtx, journal: &Path) -> Row {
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
        Some(o) if o.error.is_none() => Row::new(&item.id, "deleted", o.bytes_freed),
        Some(o) => Row::new(
            &item.id,
            format!("failed: {}", o.error.unwrap_or_default()),
            0,
        ),
        None => Row::new(&item.id, "failed: nothing executed", 0),
    }
}

/// Worktree: rename to trash → delete → drop only this worktree's admin dir
/// (never a repo-wide prune) → confirm the branch survived.
fn remove_worktree(
    item: &Item,
    branch: Option<&str>,
    runner: &dyn Runner,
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
    // The branch must exist before anything is deleted.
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
    if let Err(e) = crate::trash::remove_dir(&wt, journal) {
        return (format!("failed: {e}"), 0);
    }
    if let Err(e) = std::fs::remove_dir_all(&admin) {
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
    use crate::activity::Proc;
    use crate::commands::purge::candidate::{Candidate, Freed, Tier};
    use crate::commands::purge::scan::test_support::FakeRunner;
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

    fn check(i: &Item, act: &Activity, level: Level, home: &Path, runner: &dyn Runner) -> Verdict {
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
        let d = TempDir::new().unwrap();
        let c = Candidate::new(
            Category::Projects,
            "g",
            "t",
            Target::dir(d.path().join("p/target")),
            Size::Bytes(1),
            Tier::Local,
        );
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
        // Held items stay refused even when `allow_global` is true.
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
        let d = TempDir::new().unwrap();
        let o = d.path().join(".worktrees/orphan");
        std::fs::create_dir_all(o.join("target")).unwrap();
        std::fs::write(o.join(".git"), "gitdir: /gone").unwrap();
        let c = Candidate::new(
            Category::Worktrees,
            "g",
            "orphan",
            Target::dir(o.clone()),
            Size::Skipped,
            Tier::Local,
        );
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
        std::fs::write(o.join("lib.rs"), "work").unwrap();
        assert!(
            matches!(check(&item(c), &idle(), Level::Ok, d.path(), &FakeRunner::new(&[])), Verdict::Refused(r) if r.contains("orphaned"))
        );
    }

    fn wt_cand(root: &Path, wt: &Path) -> Candidate {
        Candidate::new(
            Category::Worktrees,
            "g",
            "feat",
            Target::action(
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
            ),
            Size::Skipped,
            Tier::Local,
        )
    }

    fn sh(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// Real repo with a committed file and one linked worktree `wt` on `feat`.
    fn repo_with_worktree(d: &Path) -> (PathBuf, PathBuf) {
        let repo = d.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        sh(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a"), "a").unwrap();
        sh(&repo, &["add", "a"]);
        sh(&repo, &["commit", "-qm", "a"]);
        sh(&repo, &["worktree", "add", "-q", "-b", "feat", "wt"]);
        (repo.clone(), repo.join("wt"))
    }

    /// No recency window: worktrees made a second ago count as idle.
    fn check_now(i: &Item, home: &Path) -> Verdict {
        let s = safety(home);
        let r = crate::runner::ProcessRunner;
        recheck(
            i,
            &idle(),
            Level::Ok,
            &Ctx {
                projects: &[],
                safety: &s,
                runner: &r,
                active: Duration::ZERO,
                allow_global: false,
            },
        )
    }

    #[test]
    fn real_worktree_dirty_refused_clean_removed_branch_kept() {
        let d = TempDir::new().unwrap();
        let (repo, wt) = repo_with_worktree(d.path());
        let i = item(wt_cand(&repo, &wt));
        std::fs::write(wt.join("a"), "changed").unwrap();
        assert_eq!(
            check_now(&i, d.path()),
            Verdict::Refused("uncommitted changes".into())
        );
        sh(&wt, &["checkout", "-q", "a"]);
        let Verdict::Go { branch } = check_now(&i, d.path()) else {
            panic!("should go")
        };
        assert_eq!(branch.as_deref(), Some("refs/heads/feat"));
        let (r, _) = remove_worktree(
            &i,
            branch.as_deref(),
            &crate::runner::ProcessRunner,
            &d.path().join("c"),
        );
        assert_eq!(r, "deleted");
        assert!(!wt.exists() && !repo.join(".git/worktrees/wt").exists());
        sh(
            &repo,
            &["show-ref", "--verify", "--quiet", "refs/heads/feat"],
        );
    }

    #[test]
    fn clone_that_took_the_worktree_path_is_refused() {
        let d = TempDir::new().unwrap();
        let (repo, wt) = repo_with_worktree(d.path());
        let i = item(wt_cand(&repo, &wt));
        sh(&repo, &["worktree", "remove", "wt"]);
        sh(d.path(), &["clone", "-q", "repo", wt.to_str().unwrap()]);
        let v = check_now(&i, d.path());
        assert!(
            matches!(&v, Verdict::Refused(r) if r.contains("no longer a linked worktree")),
            "{v:?}"
        );
        let (r, _) = remove_worktree(
            &i,
            Some("refs/heads/feat"),
            &crate::runner::ProcessRunner,
            &d.path().join("c"),
        );
        assert!(r.starts_with("refused"), "{r}");
        assert!(wt.join(".git").is_dir(), "clone untouched");
    }

    #[test]
    fn detached_worktree_on_a_branch_commit_is_removable() {
        let d = TempDir::new().unwrap();
        let (repo, wt) = repo_with_worktree(d.path());
        sh(&wt, &["checkout", "-q", "--detach"]);
        let i = item(wt_cand(&repo, &wt));
        assert_eq!(check_now(&i, d.path()), Verdict::Go { branch: None });
    }

    #[test]
    fn missing_branch_refuses_before_deleting() {
        let d = TempDir::new().unwrap();
        let (repo, wt) = repo_with_worktree(d.path());
        let i = item(wt_cand(&repo, &wt));
        let (r, _) = remove_worktree(
            &i,
            Some("refs/heads/gone"),
            &crate::runner::ProcessRunner,
            &d.path().join("c"),
        );
        assert!(
            r.starts_with("refused: branch refs/heads/gone not found"),
            "{r}"
        );
        assert!(wt.exists());
    }

    #[test]
    fn log_entry_maps_results_and_skips_noops() {
        let it = item(Candidate::new(
            Category::Projects,
            "g",
            "node_modules",
            Target::dir(PathBuf::from("/p/node_modules")),
            Size::Bytes(9),
            Tier::Local,
        ));
        let e = log_entry(&it, &Row::new(&it.id, "deleted", 9)).unwrap();
        assert_eq!(e.status, LogStatus::Deleted);
        assert_eq!(e.target, "/p/node_modules");
        assert_eq!(e.bytes_freed, 9);
        assert!(e.error.is_none());
        assert!(e.label.starts_with(&it.id));
        let e = log_entry(&it, &Row::new(&it.id, "refused: in use", 0)).unwrap();
        assert_eq!(e.status, LogStatus::Refused);
        assert_eq!(e.error.as_deref(), Some("refused: in use"));
        let e = log_entry(&it, &Row::new(&it.id, "failed: EACCES", 0)).unwrap();
        assert_eq!(e.status, LogStatus::Failed);
        assert!(log_entry(&it, &Row::new(&it.id, "no-op: gone", 0)).is_none());
        assert!(log_entry(&it, &Row::new(&it.id, "would delete", 9)).is_none());
    }
}
