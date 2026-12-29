use std::path::{Path, PathBuf};

use crate::engine::fs_size::{dir_size, SizeMode};
use crate::wrappers::fs;
use crate::wrappers::parallel;
use crate::wrappers::process::Runner;

pub use super::candidate::Outcome;
use super::candidate::{EntryKind, Freed, ItemId, Size, Target};
use super::safety::{assert_deletable, is_within_allowed_roots, SafetyCtx};
use super::scan::docker::reclaimed;
use super::scan_types::existing;
pub use super::tree::covered_by_parent;
use super::tree::SelectionTree;

pub struct ExecOptions {
    pub dry_run: bool,
    pub safety: SafetyCtx,
    pub size_mode: SizeMode,
    pub journal: PathBuf,
}

pub fn execute(
    tree: &SelectionTree,
    items: &[ItemId],
    runner: &dyn Runner,
    opts: &ExecOptions,
    on_done: &(dyn Fn(&Outcome) + Sync),
) -> Vec<Outcome> {
    let covered = covered_by_parent(tree, items);
    let mut outcomes: Vec<Outcome> = Vec::new();
    let mut paths: Vec<(ItemId, &Path, EntryKind)> = Vec::new();
    let mut actions: Vec<ItemId> = Vec::new();

    for id in items {
        let cand = tree.candidate(*id);
        match &cand.target {
            Target::Path { path, kind } => {
                if covered.contains(id) {
                    outcomes.push(done(*id, 0, None, on_done));
                    continue;
                }
                if !opts.dry_run
                    && fs::symlink_metadata(path)
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                {
                    match is_within_allowed_roots(path, &opts.safety) {
                        Ok(()) => outcomes.push(done(*id, 0, None, on_done)),
                        Err(e) => {
                            outcomes.push(done(*id, 0, Some(format!("refused: {e}")), on_done))
                        }
                    }
                    continue;
                }
                if let Err(e) = assert_deletable(path, &opts.safety) {
                    outcomes.push(done(*id, 0, Some(format!("refused: {e}")), on_done));
                    continue;
                }
                paths.push((*id, path.as_path(), *kind));
            }
            Target::Paths(_) | Target::Action { .. } => actions.push(*id),
        }
    }

    let path_outcomes = parallel::map(paths, |(id, path, kind)| {
        let size = tree.candidate(id).size.bytes();
        if opts.dry_run {
            return done(id, size, None, on_done);
        }
        match remove(path, kind, &opts.journal) {
            Ok(()) => done(id, size, None, on_done),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => done(id, 0, None, on_done),
            Err(e) => done(id, 0, Some(e.to_string()), on_done),
        }
    });
    outcomes.extend(path_outcomes);
    execute_actions(tree, &actions, runner, opts, on_done, &mut outcomes);
    outcomes.sort_by_key(|o| o.item);
    outcomes
}

fn execute_actions(
    tree: &SelectionTree,
    actions: &[ItemId],
    runner: &dyn Runner,
    opts: &ExecOptions,
    on_done: &(dyn Fn(&Outcome) + Sync),
    outcomes: &mut Vec<Outcome>,
) {
    for &id in actions {
        if let Target::Paths(paths) = &tree.candidate(id).target {
            let size = tree.candidate(id).size.bytes();
            let result = if opts.dry_run {
                Ok(())
            } else {
                remove_all(paths, &opts.safety, &opts.journal)
            };
            outcomes.push(match result {
                Ok(()) => done(id, size, None, on_done),
                Err(e) => done(id, 0, Some(e), on_done),
            });
            continue;
        }
        if let Target::Action {
            exe,
            args,
            cwd,
            freed,
        } = &tree.candidate(id).target
        {
            let size = tree.candidate(id).size.bytes();
            if opts.dry_run {
                outcomes.push(done(id, size, None, on_done));
                continue;
            }
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let cwd_str = cwd.as_ref().map(|p| p.to_string_lossy().into_owned());
            let result = run_action_command(runner, exe, &arg_refs, cwd_str.as_deref());
            if result.is_success() {
                let bytes = match freed {
                    Freed::Paths(affects) => {
                        freed_by_action(affects, tree.candidate(id).size, opts.size_mode)
                    }
                    Freed::Reported => reclaimed(&result.stdout).unwrap_or(size),
                    Freed::ScanSize => size,
                };
                outcomes.push(done(id, bytes, None, on_done));
            } else {
                let msg = if result.stderr.is_empty() {
                    format!("exit {}", result.exit_code)
                } else {
                    result.stderr.lines().last().unwrap_or("").to_string()
                };
                outcomes.push(done(id, 0, Some(msg), on_done));
            }
        }
    }
}

fn run_action_command(
    runner: &dyn Runner,
    exe: &str,
    args: &[&str],
    cwd: Option<&str>,
) -> crate::wrappers::process::RunResult {
    const ACTION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
    let mut result = runner.run_timeout(exe, args, cwd, ACTION_TIMEOUT);
    if !result.is_success() && exe == "docker" && is_transient_docker_timeout(&result.stderr) {
        for _ in 0..2 {
            result = runner.run_timeout(exe, args, cwd, ACTION_TIMEOUT);
            if result.is_success() || !is_transient_docker_timeout(&result.stderr) {
                break;
            }
        }
    }
    result
}

fn is_transient_docker_timeout(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("_ping") && lower.contains("context deadline exceeded")
}

fn done(
    item: ItemId,
    bytes_freed: u64,
    error: Option<String>,
    on_done: &(dyn Fn(&Outcome) + Sync),
) -> Outcome {
    let o = Outcome {
        item,
        bytes_freed,
        error,
    };
    on_done(&o);
    o
}

fn remove_all(paths: &[PathBuf], safety: &SafetyCtx, journal: &Path) -> Result<(), String> {
    for p in paths {
        if fs::symlink_metadata(p).is_err() {
            continue;
        }
        assert_deletable(p, safety).map_err(|e| format!("refused: {e}"))?;
    }
    for p in paths {
        match remove(p, EntryKind::Dir, journal) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", p.display())),
        }
    }
    Ok(())
}

pub fn remove(path: &Path, kind: EntryKind, journal: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || kind == EntryKind::File || !meta.is_dir() {
        fs::remove_file(path)
    } else {
        crate::engine::trash::remove_dir(path, journal)
    }
}

fn freed_by_action(affects: &[PathBuf], size: Size, mode: SizeMode) -> u64 {
    match size {
        Size::Bytes(b) => b.saturating_sub(
            existing(affects.to_vec())
                .iter()
                .map(|p| dir_size(p, mode))
                .sum(),
        ),
        Size::Unknown | Size::Skipped => 0,
    }
}

#[cfg(test)]
#[derive(Default)]
pub struct OutcomeLog(std::sync::Mutex<Vec<Outcome>>);

#[cfg(test)]
impl OutcomeLog {
    pub fn push(&self, o: &Outcome) {
        self.0.lock().unwrap().push(o.clone());
    }

    pub fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::candidate::{Candidate, Category, Size, Tier};
    use crate::engine::mothers::candidate_mother;
    use crate::engine::scan_types::test_support::FakeRunner;
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;

    fn opts(home: &Path) -> ExecOptions {
        ExecOptions {
            dry_run: false,
            safety: SafetyCtx {
                home: home.to_path_buf(),
                ..Default::default()
            },
            size_mode: SizeMode::Apparent,
            journal: home.join(".cache/dev"),
        }
    }

    fn dir_cand(p: &Path, size: u64) -> Candidate {
        candidate_mother()
            .category(Category::Projects)
            .label(p.display().to_string())
            .target(Target::dir(p.to_path_buf()))
            .size(Size::Bytes(size))
            .tier(Tier::Local)
            .build()
    }

    #[test]
    fn deletes_many_dirs_in_parallel_and_reports_sizes() {
        let home = TempSandbox::new();
        let mut cands = Vec::new();
        for i in 0..50 {
            let d = home.path().join(format!("d{i}"));
            fs::create_dir_all(&d.join("sub")).unwrap();
            fs::write_string(&d.join("sub/f"), vec![0u8; 10]).unwrap();
            cands.push(dir_cand(&d, 10));
        }
        let tree = SelectionTree::build(cands);
        let items = tree.selected_items();
        let log = OutcomeLog::default();
        let runner = FakeRunner::new(&[]);

        let out = execute(&tree, &items, &runner, &opts(home.path()), &|o| log.push(o));

        assert_eq!(out.len(), 50);
        assert_eq!(log.len(), 50);
        assert!(out.iter().all(|o| o.error.is_none() && o.bytes_freed == 10));
        for i in 0..50 {
            assert!(fs::symlink_metadata(&home.path().join(format!("d{i}"))).is_err());
        }
    }

    #[test]
    fn dry_run_deletes_nothing_but_reports_sizes() {
        let home = TempSandbox::new();
        let d = home.path().join("x");
        fs::create_dir_all(&d).unwrap();
        let tree = SelectionTree::build(vec![dir_cand(&d, 7)]);
        let mut o = opts(home.path());
        o.dry_run = true;
        let out = execute(
            &tree,
            &tree.selected_items(),
            &FakeRunner::new(&[]),
            &o,
            &|_| {},
        );
        assert_eq!(out[0].bytes_freed, 7);
        assert!(fs::symlink_metadata(&d).is_ok());
    }

    #[test]
    fn refuses_unsafe_paths_and_skips_covered_children() {
        let home = TempSandbox::new();
        let elsewhere = TempSandbox::new();
        let parent = home.path().join("p");
        fs::create_dir_all(&parent.join("child")).unwrap();
        let tree = SelectionTree::build(vec![
            dir_cand(&parent, 1),
            dir_cand(&parent.join("child"), 1),
            dir_cand(elsewhere.path(), 1),
        ]);
        let out = execute(
            &tree,
            &tree.selected_items(),
            &FakeRunner::new(&[]),
            &opts(home.path()),
            &|_| {},
        );
        let by_label = |needle: &str| {
            out.iter()
                .find(|o| tree.candidate(o.item).label.contains(needle))
                .unwrap()
        };
        assert!(by_label("/p").error.is_none());
        assert_eq!(by_label("child").bytes_freed, 0);
        assert!(by_label("child").error.is_none());
        assert!(by_label(&elsewhere.path().display().to_string())
            .error
            .as_deref()
            .unwrap()
            .starts_with("refused"));
        assert!(fs::symlink_metadata(elsewhere.path()).is_ok());
        assert!(fs::symlink_metadata(&parent).is_err());
    }

    #[test]
    fn file_kind_and_symlink_roots_use_remove_file() {
        let home = TempSandbox::new();
        let f = home.path().join("f.log");
        fs::write_string(&f, b"x").unwrap();
        let real = home.path().join("real");
        fs::create_dir_all(&real.join("keep")).unwrap();
        #[cfg(unix)]
        fs::unix_symlink(&real, &home.path().join("link")).unwrap();
        let mut cands = vec![candidate_mother()
            .category(Category::Extras)
            .label("f.log")
            .target(Target::file(f.clone()))
            .size(Size::Bytes(1))
            .build()];
        #[cfg(unix)]
        cands.push(dir_cand(&home.path().join("link"), 1));
        let tree = SelectionTree::build(cands);
        let out = execute(
            &tree,
            &tree.selected_items(),
            &FakeRunner::new(&[]),
            &opts(home.path()),
            &|_| {},
        );
        assert!(out.iter().all(|o| o.error.is_none()), "{out:?}");
        assert!(fs::symlink_metadata(&f).is_err());
        assert!(fs::symlink_metadata(&real.join("keep")).is_ok());
    }

    #[test]
    fn actions_run_through_runner_and_measure_freed_bytes() {
        let home = TempSandbox::new();
        let cache = home.path().join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write_string(&cache.join("blob"), vec![0u8; 500]).unwrap();
        let ok = candidate_mother()
            .category(Category::PackageCaches)
            .group("go")
            .label("mod cache")
            .target(Target::action(
                "go",
                &["clean", "-modcache"],
                None,
                Freed::Paths(vec![cache.clone()]),
            ))
            .size(Size::Bytes(500))
            .build();
        let failing = candidate_mother()
            .category(Category::Docker)
            .group("docker")
            .label("prune")
            .target(Target::action(
                "docker",
                &["system", "prune", "-f"],
                None,
                Freed::Reported,
            ))
            .size(Size::Bytes(99))
            .build();
        let tree = SelectionTree::build(vec![ok, failing]);
        struct GoRunner(PathBuf);
        impl Runner for GoRunner {
            fn run(&self, exe: &str, _args: &[&str], _cwd: Option<&str>) -> RunResult {
                if exe == "go" {
                    fs::remove_file(&self.0.join("blob")).unwrap();
                    RunResult::success(String::new())
                } else {
                    RunResult::failure(1, "daemon not running".into())
                }
            }
            fn which(&self, _exe: &str) -> Option<String> {
                None
            }
        }
        let out = execute(
            &tree,
            &[ItemId(0), ItemId(1)],
            &GoRunner(cache),
            &opts(home.path()),
            &|_| {},
        );
        assert_eq!(out[0].bytes_freed, 500);
        assert!(out[0].error.is_none());
        assert_eq!(out[1].error.as_deref(), Some("daemon not running"));
    }

    struct RmRunner(Vec<PathBuf>);
    impl Runner for RmRunner {
        fn run(&self, _exe: &str, _args: &[&str], _cwd: Option<&str>) -> RunResult {
            self.0.iter().for_each(|p| fs::remove_dir_all(p).unwrap());
            RunResult::success(String::new())
        }
        fn which(&self, _exe: &str) -> Option<String> {
            None
        }
    }

    fn action_cand(affects: Vec<PathBuf>, size: u64) -> Candidate {
        candidate_mother()
            .category(Category::Docker)
            .label("a")
            .target(Target::action("x", &[], None, Freed::Paths(affects)))
            .size(Size::Bytes(size))
            .build()
    }

    #[test]
    fn action_freeing_everything_and_partial_and_reported_and_skipped() {
        let home = TempSandbox::new();
        let a = home.path().join("a");
        fs::create_dir_all(&a).unwrap();
        fs::write_string(&a.join("blob"), vec![0u8; 500]).unwrap();
        let tree = SelectionTree::build(vec![action_cand(vec![a.clone()], 300)]);
        let out = execute(
            &tree,
            &[ItemId(0)],
            &RmRunner(vec![a]),
            &opts(home.path()),
            &|_| {},
        );
        assert_eq!(out[0].bytes_freed, 300);

        let (p1, p2) = (home.path().join("p1"), home.path().join("p2"));
        fs::create_dir_all(&p1).unwrap();
        fs::create_dir_all(&p2).unwrap();
        fs::write_string(&p1.join("blob"), vec![0u8; 500]).unwrap();
        fs::write_string(&p2.join("blob"), vec![0u8; 200]).unwrap();
        let tree = SelectionTree::build(vec![action_cand(vec![p1.clone(), p2], 1000)]);
        let out = execute(
            &tree,
            &[ItemId(0)],
            &RmRunner(vec![p1]),
            &opts(home.path()),
            &|_| {},
        );
        assert_eq!(out[0].bytes_freed, 800);

        let prune = |size| {
            candidate_mother()
                .category(Category::Docker)
                .group("docker")
                .label("build cache")
                .target(Target::action(
                    "docker",
                    &["builder", "prune", "-f"],
                    None,
                    Freed::Reported,
                ))
                .size(Size::Bytes(size))
                .build()
        };
        let tree = SelectionTree::build(vec![prune(999), prune(7)]);
        let printed = FakeRunner::new(&[]).respond(
            "docker",
            RunResult::success("Total reclaimed space: 2.5kB".into()),
        );
        let out = execute(&tree, &[ItemId(0)], &printed, &opts(home.path()), &|_| {});
        assert_eq!(out[0].bytes_freed, 2_500);
        let silent = FakeRunner::new(&[]).respond("docker", RunResult::success(String::new()));
        let out = execute(&tree, &[ItemId(1)], &silent, &opts(home.path()), &|_| {});
        assert_eq!(out[0].bytes_freed, 7);

        let wt = home.path().join("wt");
        fs::create_dir_all(&wt).unwrap();
        fs::write_string(&wt.join("blob"), vec![0u8; 500]).unwrap();
        let sk = candidate_mother()
            .category(Category::Worktrees)
            .label("wt")
            .target(Target::action(
                "git",
                &["worktree", "remove"],
                None,
                Freed::Paths(vec![wt.clone()]),
            ))
            .size(Size::Skipped)
            .build();
        let tree = SelectionTree::build(vec![sk]);
        let out = execute(
            &tree,
            &[ItemId(0)],
            &RmRunner(vec![wt]),
            &opts(home.path()),
            &|_| {},
        );
        assert_eq!(out[0].bytes_freed, 0);
    }

    #[test]
    fn covered_by_parent_is_component_wise_and_fast() {
        let cands: Vec<Candidate> = (0..40_000)
            .map(|i| dir_cand(Path::new(&format!("/r/p{i}")), 1))
            .collect();
        let tree = SelectionTree::build(cands);
        let started = std::time::Instant::now();
        assert!(covered_by_parent(&tree, &tree.selected_items()).is_empty());
        assert!(started.elapsed().as_secs() < 3);

        let tree = SelectionTree::build(vec![
            dir_cand(Path::new("/r/a"), 1),
            dir_cand(Path::new("/r/ab"), 1),
            dir_cand(Path::new("/r/a/x"), 1),
        ]);
        let covered = covered_by_parent(&tree, &tree.selected_items());
        let labels: Vec<&str> = covered
            .iter()
            .map(|id| tree.candidate(*id).label.as_str())
            .collect();
        assert_eq!(labels, vec!["/r/a/x"]);
    }

    #[test]
    fn delete_failure_is_reported_not_panicked() {
        let home = TempSandbox::new();
        let outside = TempSandbox::new();
        let tree = SelectionTree::build(vec![dir_cand(&outside.path().join("gone"), 1)]);
        let out = execute(
            &tree,
            &tree.selected_items(),
            &FakeRunner::new(&[]),
            &opts(home.path()),
            &|_| {},
        );
        assert!(out[0].error.is_some());
    }

    #[test]
    fn vanished_safe_path_and_worktree_covered_child_do_not_fail_and_docker_ping_retries() {
        let home = TempSandbox::new();
        let vanished = home
            .path()
            .join("circulo/.worktrees/master-route/node_modules");
        let wt = home.path().join("padel/.claude/worktrees/phantom-short");
        let wt_nm = wt.join("node_modules");
        fs::create_dir_all(&wt_nm).unwrap();
        let wt_action = candidate_mother()
            .category(Category::Worktrees)
            .group("padel")
            .label("phantom-short")
            .target(Target::action(
                "git",
                &["worktree", "remove", wt.to_str().unwrap()],
                None,
                Freed::Paths(vec![wt.clone()]),
            ))
            .size(Size::Bytes(100))
            .build();
        let docker_prune = candidate_mother()
            .category(Category::Docker)
            .group("docker")
            .label("build cache")
            .target(Target::action(
                "docker",
                &["builder", "prune", "-f"],
                None,
                Freed::Reported,
            ))
            .size(Size::Bytes(500))
            .build();
        let tree = SelectionTree::build(vec![
            dir_cand(&vanished, 50),
            dir_cand(&wt_nm, 40),
            wt_action,
            docker_prune,
        ]);

        struct FlakyDockerRunner {
            docker_calls: std::sync::atomic::AtomicUsize,
            wt: PathBuf,
        }
        impl Runner for FlakyDockerRunner {
            fn run(&self, exe: &str, _args: &[&str], _cwd: Option<&str>) -> RunResult {
                if exe == "git" {
                    let _ = fs::remove_dir_all(&self.wt);
                    return RunResult::success(String::new());
                }
                let n = self
                    .docker_calls
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if n == 0 {
                    RunResult::failure(
                        1,
                        "ERROR: Get \"http://%2FUsers%2Fme%2F.docker%2Frun%2Fdocker.sock/_ping\": context deadline exceeded".into(),
                    )
                } else {
                    RunResult::success("Total reclaimed space: 500B".into())
                }
            }
            fn which(&self, _exe: &str) -> Option<String> {
                None
            }
        }

        let runner = FlakyDockerRunner {
            docker_calls: std::sync::atomic::AtomicUsize::new(0),
            wt,
        };
        let items = tree.selected_items();
        let covered = covered_by_parent(&tree, &items);
        assert!(covered.contains(&ItemId(1)));
        let out = execute(&tree, &items, &runner, &opts(home.path()), &|_| {});
        assert!(out.iter().all(|o| o.error.is_none()), "{out:?}");
        assert_eq!(out[0].bytes_freed, 0);
        assert_eq!(out[1].bytes_freed, 0);
        assert_eq!(out[3].bytes_freed, 500);
    }

    #[test]
    fn paths_item_removes_every_path_after_nested_lock_items_and_refuses_unsafe() {
        let home = TempSandbox::new();
        let avd = home.path().join("a.avd");
        fs::create_dir_all(&avd).unwrap();
        fs::write_string(&avd.join("x.lock"), b"").unwrap();
        let ini = home.path().join("a.ini");
        fs::write_string(&ini, b"").unwrap();
        let lock = candidate_mother()
            .category(Category::Android)
            .label("lock")
            .target(Target::file(avd.join("x.lock")))
            .size(Size::Bytes(0))
            .build();
        let emu = candidate_mother()
            .category(Category::Emulators)
            .label("a")
            .target(Target::Paths(vec![avd.clone(), ini.clone()]))
            .size(Size::Bytes(9))
            .tier(Tier::Global)
            .build();
        let mut tree = SelectionTree::build(vec![lock, emu]);
        tree.select_tier(Tier::Global, true);
        let out = execute(
            &tree,
            &tree.selected_items(),
            &FakeRunner::new(&[]),
            &opts(home.path()),
            &|_| {},
        );
        assert!(out.iter().all(|o| o.error.is_none()), "{out:?}");
        assert_eq!(out.iter().map(|o| o.bytes_freed).sum::<u64>(), 9);
        assert!(fs::symlink_metadata(&avd).is_err() && fs::symlink_metadata(&ini).is_err());

        let elsewhere = TempSandbox::new();
        let inside = home.path().join("b.ini");
        fs::write_string(&inside, b"").unwrap();
        let unsafe_emu = candidate_mother()
            .category(Category::Emulators)
            .label("b")
            .target(Target::Paths(vec![
                inside.clone(),
                elsewhere.path().to_path_buf(),
            ]))
            .size(Size::Bytes(1))
            .build();
        let tree = SelectionTree::build(vec![unsafe_emu]);
        let out = execute(
            &tree,
            &tree.selected_items(),
            &FakeRunner::new(&[]),
            &opts(home.path()),
            &|_| {},
        );
        assert!(out[0]
            .error
            .as_deref()
            .is_some_and(|e| e.starts_with("refused")));
        assert!(fs::symlink_metadata(&inside).is_ok());
    }

    mod props {
        use super::*;
        use crate::engine::deletion_log::{self, log_entry, DeletionLog};
        use crate::wrappers::test_support::prop::*;
        use std::collections::{BTreeSet, HashSet};

        fn layout() -> impl Strategy<Value = Vec<(PathBuf, u64, bool)>> {
            collection::btree_set(collection::vec(0u8..3, 1..4), 1..24).prop_flat_map(
                |set: BTreeSet<Vec<u8>>| {
                    let rels: Vec<PathBuf> = set
                        .into_iter()
                        .map(|v| v.iter().map(|c| ["a", "b", "c"][*c as usize]).collect())
                        .collect();
                    let n = rels.len();
                    (
                        Just(rels),
                        collection::vec(0u64..300, n),
                        collection::vec(any::<bool>(), n),
                    )
                        .prop_map(|(r, s, p)| {
                            r.into_iter()
                                .zip(s)
                                .zip(p)
                                .map(|((r, s), p)| (r, s, p))
                                .collect()
                        })
                },
            )
        }

        fn materialise(home: &Path, spec: &[(PathBuf, u64, bool)]) -> (SelectionTree, Vec<ItemId>) {
            let mut cands = Vec::new();
            for (rel, size, _) in spec {
                let d = home.join(rel);
                fs::create_dir_all(&d).unwrap();
                fs::write_string(&d.join("f"), vec![0u8; *size as usize]).unwrap();
                cands.push(dir_cand(&d, *size));
            }
            let tree = SelectionTree::build(cands);
            let items = spec
                .iter()
                .enumerate()
                .filter(|(_, s)| s.2)
                .map(|(i, _)| ItemId(i))
                .collect();
            (tree, items)
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(48))]

            #[test]
            fn deletes_exactly_the_selection(spec in layout()) {
                let home = TempSandbox::new();
                let (tree, items) = materialise(home.path(), &spec);
                let covered: HashSet<ItemId> = covered_by_parent(&tree, &items).into_iter().collect();
                let logdir = TempSandbox::new();
                let log = DeletionLog::open(logdir.path(), "purge");
                let out = execute(&tree, &items, &FakeRunner::new(&[]), &opts(home.path()), &|o| {
                    log.record(&log_entry(&tree, o, &covered));
                });
                prop_assert!(log.finish().is_none());
                prop_assert_eq!(out.len(), items.len());
                prop_assert!(out.iter().all(|o| o.error.is_none()), "{:?}", out);
                let selected: Vec<PathBuf> = items.iter().map(|i| home.path().join(&spec[i.0].0)).collect();
                for (rel, _, _) in &spec {
                    let p = home.path().join(rel);
                    let under_selected = selected.iter().any(|s| p.starts_with(s));
                    prop_assert_eq!(fs::symlink_metadata(&p).is_ok(), !under_selected, "{}", p.display());
                }
                let freed: u64 = out.iter().map(|o| o.bytes_freed).sum();
                let scanned: u64 = items.iter().map(|i| spec[i.0].1).sum();
                prop_assert!(freed <= scanned);
                for o in &out {
                    if covered.contains(&o.item) {
                        prop_assert_eq!(o.bytes_freed, 0);
                    }
                }
                let run = deletion_log::last_run(logdir.path()).unwrap();
                prop_assert_eq!(run.len(), out.len() + 2);
                let covered_logged = run.iter().filter(|v| v["status"] == "covered").count();
                prop_assert_eq!(covered_logged, covered.len());
            }

            #[test]
            fn dry_run_touches_nothing(spec in layout()) {
                let home = TempSandbox::new();
                let (tree, items) = materialise(home.path(), &spec);
                let mut o = opts(home.path());
                o.dry_run = true;
                let out = execute(&tree, &items, &FakeRunner::new(&[]), &o, &|_| {});
                prop_assert_eq!(out.len(), items.len());
                for (rel, _, _) in &spec {
                    prop_assert!(fs::symlink_metadata(&home.path().join(rel)).is_ok());
                }
                let covered: HashSet<ItemId> = covered_by_parent(&tree, &items).into_iter().collect();
                for o in &out {
                    let want = if covered.contains(&o.item) { 0 } else { spec[o.item.0].1 };
                    prop_assert_eq!(o.bytes_freed, want);
                }
            }
        }
    }
}
