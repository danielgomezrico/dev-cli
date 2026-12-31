use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::engine::app_detector::discover_projects_in;
use crate::engine::candidate::{
    display_path, outermost, Candidate, Category, ItemId, Outcome, Tier,
};
use crate::engine::config;
use crate::engine::deletion_log::{self, log_entry};
use crate::engine::executor::{self, ExecOptions};
use crate::engine::fs_size::{human_size, SizeMode};
use crate::engine::models::ProjectType;
use crate::engine::preview;
use crate::engine::report;
use crate::engine::safety::SafetyCtx;
use crate::engine::scan::{self, ScanEvent};
use crate::engine::text_ui;
use crate::engine::trash;
use crate::engine::tree::{covered_by_parent, SelectionTree};
use crate::engine::tree_ui;
use crate::logger::{d, e, w};
use crate::wrappers::env;
use crate::wrappers::fs;
use crate::wrappers::process::Runner;
use crate::wrappers::progress::{progress_bar, progress_group, spinner, Progress};
use crate::wrappers::stdio::{print_out, println_out, transcribe};
use crate::wrappers::style::{dimmed, green, red, yellow};
use crate::wrappers::tui::{stdout_is_tty, terminal_width, SelectOutcome};

#[derive(Debug, Clone, Default)]
pub struct FreeDiskSpaceOptions {
    pub paths: Vec<PathBuf>,
    pub dry_run: bool,
    pub yes: bool,
    pub all: bool,
    pub only: Vec<Category>,
    pub skip: Vec<Category>,
    pub tmp_age: u64,
    pub verbose: bool,
    pub log: bool,
}

pub struct FreeDiskSpaceRuntime<'a> {
    pub runner: &'a (dyn Runner + Sync),
}

impl<'a> FreeDiskSpaceRuntime<'a> {
    pub fn new(runner: &'a (dyn Runner + Sync)) -> Self {
        Self { runner }
    }
}

pub struct ScanRequest<'a> {
    pub paths: &'a [PathBuf],
    pub only: &'a [Category],
    pub skip: &'a [Category],
    pub tmp_age_days: u64,
}

pub struct Collected {
    pub roots: Vec<PathBuf>,
    pub projects: Vec<PathBuf>,
    pub candidates: Vec<Candidate>,
    pub warnings: Vec<String>,
    pub safety: SafetyCtx,
}

pub enum Live {
    Walked(usize),
    Scan(ScanEvent),
}

pub fn needs_project_discovery(scanners: &[Box<dyn scan::Scanner>]) -> bool {
    scanners.iter().any(|s| {
        matches!(
            s.category(),
            Category::Projects
                | Category::Extras
                | Category::Worktrees
                | Category::Apps
                | Category::PackageCaches
        )
    })
}

pub fn collect(req: &ScanRequest<'_>, runner: &(dyn Runner + Sync)) -> Collected {
    collect_live(req, runner, &|_| {})
}

pub fn collect_live(
    req: &ScanRequest<'_>,
    runner: &(dyn Runner + Sync),
    live: &(dyn Fn(Live) + Sync),
) -> Collected {
    let home = fs::home_dir();
    let roots = scan_roots(req.paths);
    let scanners: Vec<Box<dyn scan::Scanner>> = scan::all_scanners()
        .into_iter()
        .filter(|s| enabled(s.category(), req.only, req.skip))
        .collect();
    let projects: Vec<(ProjectType, PathBuf)> = if needs_project_discovery(&scanners) {
        let mut walked = 0;
        roots
            .iter()
            .flat_map(|r| {
                collect_projects(r, &mut |_| {
                    walked += 1;
                    live(Live::Walked(walked));
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let ctx = scan::ScanContext {
        roots: &roots,
        projects: &projects,
        home,
        cache_dir: trash::cache_dir(),
        tmp_roots: scan::tmp_roots(),
        app_roots: scan::default_app_roots(),
        tmp_age: Duration::from_secs(req.tmp_age_days * 24 * 3600),
        worktree_active: worktree_active(),
        now: SystemTime::now(),
        runner,
        size_mode: SizeMode::Disk,
        progress: scan::silent(),
        warnings: scan::silent(),
    };
    let warnings: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let candidates = scan::run_all(&scanners, &ctx, &|ev| {
        if let ScanEvent::Warn(cat, msg) = &ev {
            if let Ok(mut w_list) = warnings.lock() {
                w_list.push(format!("{}: {msg}", cat.slug()));
            }
        }
        live(Live::Scan(ev));
    });
    let safety = ctx.safety();
    Collected {
        safety,
        roots,
        projects: projects.into_iter().map(|(_, p)| p).collect(),
        candidates,
        warnings: warnings.into_inner().unwrap_or_default(),
    }
}

pub fn worktree_active() -> Duration {
    let hours = config::load_strict()
        .map(|c| c.get("worktree.active_hours"))
        .unwrap_or(24);
    Duration::from_secs(hours * 3600)
}

pub fn elapsed_text(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s < 1.0 {
        format!("{:.0} ms", s * 1000.0)
    } else if s < 60.0 {
        format!("{s:.1} s")
    } else {
        format!("{}m {:02}s", (s / 60.0) as u64, (s % 60.0) as u64)
    }
}

pub fn enabled(cat: Category, only: &[Category], skip: &[Category]) -> bool {
    if !only.is_empty() {
        return only.contains(&cat);
    }
    !skip.contains(&cat)
}

pub fn scan_roots(paths: &[PathBuf]) -> Vec<PathBuf> {
    let given: Vec<PathBuf> = if paths.is_empty() {
        vec![env::current_dir().unwrap_or_else(|| PathBuf::from("."))]
    } else {
        paths.to_vec()
    };
    outermost(
        given
            .into_iter()
            .map(|p| fs::canonicalize_or_self(&p))
            .collect(),
    )
}

pub fn collect_projects(
    start_dir: &Path,
    on_visit: &mut dyn FnMut(&Path),
) -> Vec<(ProjectType, PathBuf)> {
    let mut found = discover_projects_in(start_dir, on_visit);
    found.dedup_by(|a, b| a.1 == b.1);
    found
}

pub fn show_log(cache: &Path) -> i32 {
    let path = deletion_log::path_in(cache);
    let run = match deletion_log::last_run(cache) {
        Ok(r) if !r.is_empty() => r,
        Ok(_) => {
            println_out(&format!("No deletions logged yet ({}).", path.display()));
            return 0;
        }
        Err(err) => {
            d(|| format!("deletion log read skipped: {err}"));
            println_out(&format!("No deletions logged yet ({}).", path.display()));
            return 0;
        }
    };
    print_out(&report::render_log(&run));
    println_out(&dimmed(&format!("Full history: {}", path.display())));
    0
}

fn discover_interactive_projects(
    roots: &[PathBuf],
    home: &Path,
    started: Instant,
) -> Vec<(ProjectType, PathBuf)> {
    let sp = spinner("Discovering projects…");
    let mut visited: usize = 0;
    let found: Vec<(ProjectType, PathBuf)> = roots
        .iter()
        .flat_map(|r| {
            collect_projects(r, &mut |dir| {
                visited += 1;
                sp.set_message(format!(
                    "Discovering projects… {visited} dirs · {}",
                    display_path(dir, home)
                ));
            })
        })
        .collect();
    sp.finish_and_clear();
    println_out(&dimmed(&format!(
        "{} {} project(s) under {} root(s), {} dirs walked ({})",
        green("✓"),
        found.len(),
        roots.len(),
        visited,
        elapsed_text(started.elapsed())
    )));
    found
}

fn scan_with_live_progress(
    scanners: &[Box<dyn scan::Scanner>],
    ctx: &scan::ScanContext<'_>,
) -> SelectionTree {
    let scan_started = Instant::now();
    let group = progress_group();
    let lines: BTreeMap<Category, Progress> = scanners
        .iter()
        .map(|s| {
            (
                s.category(),
                group.spinner(s.category().label(), "waiting…"),
            )
        })
        .collect();
    let sizing = group.bar(0, "");
    let warnings: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let candidates = scan::run_all(scanners, ctx, &|ev| match ev {
        ScanEvent::Note(cat, msg) => {
            if let Some(p) = lines.get(&cat) {
                p.set_message(msg);
            }
        }
        ScanEvent::Done(cat, found) => {
            if let Some(p) = lines.get(&cat) {
                p.finish_with_message(format!("{found} found"));
            }
        }
        ScanEvent::Sized { done, total } => {
            sizing.set_length(total as u64);
            sizing.set_position(done as u64);
            sizing.set_message(format!("sizing {total} items in parallel…"));
        }
        ScanEvent::Warn(cat, msg) => {
            if let Ok(mut w_list) = warnings.lock() {
                w_list.push(format!("{}: {msg}", cat.label()));
            }
        }
    });
    sizing.finish_and_clear();
    group.clear();
    for warn_msg in warnings.into_inner().unwrap_or_default() {
        w(&warn_msg);
        println_out(&yellow(&warn_msg));
    }
    let tree = SelectionTree::build(candidates);
    let t = tree.totals();
    println_out(&dimmed(&format!(
        "{} {} item(s), {} scanned in {}",
        green("✓"),
        t.total,
        human_size(t.total_bytes),
        elapsed_text(scan_started.elapsed())
    )));
    tree
}

fn confirm_selection(tree: &mut SelectionTree, yes: bool, width: usize) -> Result<bool, i32> {
    if yes {
        transcribe(&text_ui::render(tree, width));
        return Ok(true);
    }
    if !stdout_is_tty() {
        print_out(&text_ui::render(tree, width));
        print_out(&text_ui::render_would_delete(&preview::build(tree), width));
        w("stdout is not a terminal; re-run with --yes to delete the selection above.");
        return Err(2);
    }
    let outcome = tree_ui::select_tree(tree, "dev free-disk-space");
    transcribe(&text_ui::render(tree, width));
    match outcome {
        Ok(SelectOutcome::Confirm) => Ok(true),
        Ok(SelectOutcome::Abort) => {
            println_out("Aborted, nothing deleted.");
            Ok(false)
        }
        Err(err) => {
            e(format!("terminal error: {err}"));
            Err(1)
        }
    }
}

pub struct Deleted {
    pub outcomes: Vec<Outcome>,
    pub log: PathBuf,
    pub log_error: Option<String>,
}

pub fn delete_selected(
    tree: &SelectionTree,
    items: &[ItemId],
    safety: SafetyCtx,
    runner: &(dyn Runner + Sync),
    on_done: &(dyn Fn(&Outcome, u64) + Sync),
) -> Result<Deleted, String> {
    let cache = trash::cache_dir();
    let _lock = match trash::lock(&cache) {
        Ok(Some(l)) => l,
        Ok(None) => {
            return Err(
                "another dev free-disk-space / dev agent clean is deleting right now; try again when it finishes."
                    .into(),
            );
        }
        Err(err) => {
            return Err(format!(
                "cannot take the clean lock in {}: {err}",
                cache.display()
            ));
        }
    };
    trash::sweep(&cache);
    let log = deletion_log::open_in(&cache, "free-disk-space");
    let covered: HashSet<ItemId> = covered_by_parent(tree, items).into_iter().collect();
    let opts = ExecOptions {
        dry_run: false,
        safety,
        size_mode: SizeMode::Disk,
        journal: cache,
    };
    let freed = AtomicU64::new(0);
    let outcomes = executor::execute(tree, items, runner, &opts, &|o| {
        log.record(&log_entry(tree, o, &covered));
        let so_far = freed.fetch_add(o.bytes_freed, Ordering::Relaxed) + o.bytes_freed;
        on_done(o, so_far);
    });
    Ok(Deleted {
        outcomes,
        log: log.path().to_path_buf(),
        log_error: log.finish(),
    })
}

fn execute_selected(
    tree: &SelectionTree,
    items: &[ItemId],
    ctx: &scan::ScanContext<'_>,
    runner: &(dyn Runner + Sync),
    verbose: bool,
    started: Instant,
) -> i32 {
    let planned = tree.totals().selected_bytes;
    let bar = progress_bar(items.len() as u64, "deleting…");
    let deleted = delete_selected(tree, items, ctx.safety(), runner, &|o, so_far| {
        bar.inc(1);
        let cand = tree.candidate(o.item);
        bar.set_message(format!(
            "freed {} of ~{} · {}",
            human_size(so_far),
            human_size(planned),
            cand.label
        ));
        if verbose {
            let line = match &o.error {
                None => format!("  {} {}", green("✓"), cand.label),
                Some(err) => format!("  {} {}: {}", red("✗"), cand.label, err),
            };
            bar.suspend(|| println_out(&line));
        }
    });
    bar.finish_and_clear();
    let deleted = match deleted {
        Ok(deleted) => deleted,
        Err(why) => {
            e(why);
            return 1;
        }
    };
    let summary = report::summarize(tree, &deleted.outcomes);
    print_out(&report::render(&summary, started.elapsed(), false));
    match deleted.log_error {
        None => println_out(&dimmed(&format!(
            "Deletion log: {}  (dev free-disk-space --log)",
            deleted.log.display()
        ))),
        Some(err) => w(format!(
            "could not write the deletion log {}: {err}",
            deleted.log.display()
        )),
    }
    i32::from(!summary.failures.is_empty())
}

pub fn run_free_disk_space(args: &FreeDiskSpaceOptions, rt: &FreeDiskSpaceRuntime<'_>) -> i32 {
    if args.log {
        return show_log(&trash::cache_dir());
    }
    let started = Instant::now();
    let home = fs::home_dir();
    let roots = scan_roots(&args.paths);
    let scanners: Vec<Box<dyn scan::Scanner>> = scan::all_scanners()
        .into_iter()
        .filter(|s| enabled(s.category(), &args.only, &args.skip))
        .collect();
    let projects = if needs_project_discovery(&scanners) {
        discover_interactive_projects(&roots, &home, started)
    } else {
        Vec::new()
    };
    let ctx = scan::ScanContext {
        roots: &roots,
        projects: &projects,
        home,
        cache_dir: trash::cache_dir(),
        tmp_roots: scan::tmp_roots(),
        app_roots: scan::default_app_roots(),
        tmp_age: Duration::from_secs(args.tmp_age * 24 * 3600),
        worktree_active: worktree_active(),
        now: SystemTime::now(),
        runner: rt.runner,
        size_mode: SizeMode::Disk,
        progress: scan::silent(),
        warnings: scan::silent(),
    };
    let mut tree = scan_with_live_progress(&scanners, &ctx);
    if args.all {
        tree.select_tier(Tier::Global, true);
    }
    if tree.is_empty() {
        println_out(&green("Nothing to delete."));
        return 0;
    }
    let width = terminal_width().unwrap_or(100);
    if args.dry_run {
        print_out(&text_ui::render(&tree, width));
        print_out(&text_ui::render_would_delete(&preview::build(&tree), width));
        let t = tree.totals();
        println_out(&format!(
            "\n{} selected of {} ({} of {}) — dry run, nothing deleted.",
            t.selected,
            t.total,
            human_size(t.selected_bytes),
            human_size(t.total_bytes)
        ));
        return 0;
    }
    match confirm_selection(&mut tree, args.yes, width) {
        Ok(true) => {}
        Ok(false) => return 0,
        Err(code) => return code,
    }
    let items = tree.selected_items();
    if items.is_empty() {
        println_out("Nothing selected.");
        return 0;
    }
    execute_selected(&tree, &items, &ctx, rt.runner, args.verbose, started)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::candidate::{Size, Target};
    use crate::engine::deletion_log::Status;
    use crate::engine::mothers::{candidate_mother, outcome_mother};
    use crate::wrappers::test_support::TempSandbox;

    fn rel_paths(projects: &[(ProjectType, PathBuf)], base: &Path) -> Vec<String> {
        projects
            .iter()
            .map(|(_, p)| {
                p.strip_prefix(base)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    fn touch(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write_string(path, contents).unwrap();
    }

    #[test]
    fn only_and_skip_filters_and_elapsed_text() {
        assert!(enabled(Category::Temp, &[], &[]));
        assert!(!enabled(Category::Temp, &[], &[Category::Temp]));
        assert!(enabled(Category::Temp, &[Category::Temp], &[]));
        assert!(!enabled(Category::Logs, &[Category::Temp], &[]));
        assert_eq!(elapsed_text(Duration::from_millis(250)), "250 ms");
        assert_eq!(elapsed_text(Duration::from_millis(13_600)), "13.6 s");
        assert_eq!(elapsed_text(Duration::from_secs(125)), "2m 05s");
    }

    #[test]
    fn collect_projects_and_scan_roots_preserve_nested_rules() {
        let tmp = TempSandbox::new();
        touch(
            &tmp.path().join("a/Cargo.toml"),
            "[package]\nname = \"a\"\n",
        );
        touch(&tmp.path().join("b/c/go.mod"), "module x\n");
        let mut seen: Vec<PathBuf> = Vec::new();
        let got = collect_projects(tmp.path(), &mut |d| seen.push(d.to_path_buf()));
        assert_eq!(got.len(), 2);
        assert!(seen.contains(&tmp.path().to_path_buf()));

        let base = fs::canonicalize(tmp.path()).unwrap();
        for d in ["x/sub", "xb"] {
            fs::create_dir_all(&base.join(d)).unwrap();
        }
        let roots = scan_roots(&[
            tmp.path().join("x/sub"),
            tmp.path().join("xb"),
            tmp.path().join("x"),
        ]);
        assert_eq!(roots, vec![base.join("x"), base.join("xb")]);
    }

    #[test]
    fn collect_projects_defers_home_container_and_keeps_workspace_root() {
        let tmp = TempSandbox::new();
        touch(&tmp.path().join("package.json"), "{}");
        touch(
            &tmp.path().join("projects/app/Cargo.toml"),
            "[package]\nname = \"dev\"\n",
        );
        touch(&tmp.path().join("Library/Zed/package.json"), "{}");
        let got = collect_projects(tmp.path(), &mut |_| {});
        assert_eq!(
            rel_paths(&got, tmp.path()),
            vec!["projects/app".to_string()]
        );

        let ws = TempSandbox::new();
        touch(&ws.path().join(".git/HEAD"), "");
        touch(&ws.path().join("pubspec.yaml"), "name: plugin\n");
        touch(&ws.path().join("example/pubspec.yaml"), "name: example\n");
        let got_ws = collect_projects(ws.path(), &mut |_| {});
        assert_eq!(rel_paths(&got_ws, ws.path()), vec!["", "example"]);
    }

    #[test]
    fn log_entry_and_show_log_handle_outcomes() {
        let tree = SelectionTree::build(vec![
            candidate_mother()
                .category(Category::Projects)
                .label("parent")
                .target(Target::dir(PathBuf::from("/a")))
                .size(Size::Bytes(10))
                .build(),
            candidate_mother()
                .category(Category::Projects)
                .label("child")
                .target(Target::dir(PathBuf::from("/a/b")))
                .size(Size::Bytes(4))
                .build(),
        ]);
        let items = tree.selected_items();
        let covered: HashSet<ItemId> = covered_by_parent(&tree, &items).into_iter().collect();
        let o = outcome_mother;
        assert_eq!(
            log_entry(&tree, &o(0, 10, None), &covered).status,
            Status::Deleted
        );
        assert_eq!(
            log_entry(&tree, &o(1, 0, None), &covered).status,
            Status::Covered
        );
        assert_eq!(
            log_entry(&tree, &o(0, 0, Some("refused: home")), &covered).status,
            Status::Refused
        );
        assert_eq!(
            log_entry(&tree, &o(1, 0, Some("EBUSY")), &covered).status,
            Status::Failed
        );

        let tmp = TempSandbox::new();
        assert_eq!(show_log(tmp.path()), 0);
        let log = deletion_log::open_in(tmp.path(), "free-disk-space");
        log.finish();
        assert_eq!(show_log(tmp.path()), 0);
    }
}
