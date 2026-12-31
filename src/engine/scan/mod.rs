use std::sync::atomic::{AtomicUsize, Ordering};

use crate::engine::fs_size::dir_size;
use crate::wrappers::parallel;
use crate::wrappers::process::Timed;

use super::candidate::{dedupe_covered, Candidate, Size};
use super::safety::assert_deletable;
#[cfg(test)]
pub(crate) use super::scan_types::test_support;
pub use super::scan_types::{
    child_dirs, default_app_roots, existing, is_heavy_or_owned_dir, process_running, silent,
    tier_unless_busy, tmp_roots, ProgressSink, ScanContext, ScanEvent, Scanner, SCAN_TIMEOUT,
};

pub mod agents;
pub mod agents_sources;
pub mod android_sdk;
pub mod apps;
pub mod code_indexes;
pub mod docker;
pub mod emulators;
pub mod extras;
pub mod jetbrains;
pub mod logs;
pub mod package_caches;
pub mod package_runtimes;
pub mod plist;
pub mod projects;
pub mod snapshots;
pub mod temp;
pub mod worktrees;
pub mod xcode;

pub fn all_scanners() -> Vec<Box<dyn Scanner>> {
    vec![
        Box::new(projects::ProjectsScanner),
        Box::new(extras::ExtrasScanner),
        Box::new(worktrees::WorktreesScanner),
        Box::new(temp::TempScanner),
        Box::new(logs::LogsScanner),
        Box::new(agents::AgentsScanner),
        Box::new(apps::AppsScanner),
        Box::new(xcode::XcodeScanner),
        Box::new(android_sdk::AndroidSdkScanner),
        Box::new(emulators::EmulatorsScanner),
        Box::new(package_caches::PackageCachesScanner),
        Box::new(docker::DockerScanner),
        Box::new(snapshots::SnapshotsScanner),
    ]
}

pub fn run_all(
    scanners: &[Box<dyn Scanner>],
    ctx: &ScanContext,
    on_event: &(dyn Fn(ScanEvent) + Sync),
) -> Vec<Candidate> {
    let timed = Timed::new(ctx.runner, SCAN_TIMEOUT);
    let safety = ctx.safety();
    let per_scanner: Vec<Vec<Candidate>> = parallel::map(scanners.iter().collect(), |s| {
        let cat = s.category();
        let sink = move |msg: &str| on_event(ScanEvent::Note(cat, msg.to_string()));
        let warn = move |msg: &str| on_event(ScanEvent::Warn(cat, msg.to_string()));
        let local = ScanContext {
            runner: &timed,
            progress: &sink,
            warnings: &warn,
            ..ctx.clone()
        };
        let found: Vec<Candidate> = s
            .scan(&local)
            .into_iter()
            .filter(|c| {
                c.target
                    .removed_paths()
                    .iter()
                    .all(|p| assert_deletable(p, &safety).is_ok())
            })
            .collect();
        on_event(ScanEvent::Done(cat, found.len()));
        found
    });
    let flat: Vec<Candidate> = per_scanner.into_iter().flatten().collect();
    let deduped = dedupe_covered(flat);

    let total = deduped.iter().filter(|c| needs_sizing(c)).count();
    on_event(ScanEvent::Sized { done: 0, total });
    let done = AtomicUsize::new(0);
    parallel::map(deduped, |mut c| {
        if needs_sizing(&c) {
            let bytes = existing(
                c.target
                    .sized_paths()
                    .iter()
                    .map(|p| p.to_path_buf())
                    .collect(),
            )
            .iter()
            .map(|p| dir_size(p, ctx.size_mode))
            .sum();
            c.size = Size::Bytes(bytes);
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            on_event(ScanEvent::Sized { done: n, total });
        }
        c
    })
}

fn needs_sizing(c: &Candidate) -> bool {
    c.size == Size::Unknown && !c.target.sized_paths().is_empty()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use super::*;
    use crate::engine::candidate::{Category, Freed, Target, Tier};
    use crate::engine::fs_size::SizeMode;
    use crate::engine::mothers::candidate_mother;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::fs;
    use crate::wrappers::test_support::TempSandbox;

    type Cand = Candidate;

    struct Probe;

    impl Scanner for Probe {
        fn category(&self) -> Category {
            Category::Docker
        }
        fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
            ctx.runner.run("docker", &["info"], None);
            Vec::new()
        }
    }

    #[test]
    fn every_category_has_one_scanner() {
        let mut scanned: Vec<Category> = all_scanners().iter().map(|s| s.category()).collect();
        scanned.sort_unstable();
        assert_eq!(scanned, Category::ALL);
    }

    #[test]
    fn scanner_commands_run_with_a_timeout() {
        let runner = FakeRunner::new(&[]);
        let roots: Vec<PathBuf> = vec![];
        let tmp = TempSandbox::new();
        let c = ctx(&roots, &[], tmp.path(), vec![], &runner);
        run_all(&[Box::new(Probe) as Box<dyn Scanner>], &c, &|_| {});
        assert_eq!(*runner.timeouts.lock().unwrap(), vec![SCAN_TIMEOUT]);
    }

    struct Fixed(Vec<Candidate>);

    impl Scanner for Fixed {
        fn category(&self) -> Category {
            Category::Logs
        }
        fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
            ctx.note("looking");
            self.0.clone()
        }
    }

    #[test]
    fn run_all_reports_notes_done_and_sizing() {
        let tmp = TempSandbox::new();
        let dir = tmp.path().join("a");
        fs::create_dir_all(&dir).unwrap();
        fs::write_string(&dir.join("f"), b"12345").unwrap();
        let cand = candidate_mother()
            .category(Category::Logs)
            .label("a")
            .target(Target::dir(dir))
            .size(Size::Unknown)
            .build();
        let scanners: Vec<Box<dyn Scanner>> = vec![Box::new(Fixed(vec![cand]))];
        let runner = FakeRunner::new(&[]);
        let roots: Vec<PathBuf> = vec![];
        let c = ctx(&roots, &[], tmp.path(), vec![], &runner);
        let events: Mutex<Vec<ScanEvent>> = Mutex::new(Vec::new());
        let out = run_all(&scanners, &c, &|e| events.lock().unwrap().push(e));

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].size, Size::Bytes(5));
        assert_eq!(c.size_mode, SizeMode::Apparent);
        let ev = events.into_inner().unwrap();
        assert_eq!(ev[0], ScanEvent::Note(Category::Logs, "looking".into()));
        assert_eq!(ev[1], ScanEvent::Done(Category::Logs, 1));
        assert_eq!(ev[2], ScanEvent::Sized { done: 0, total: 1 });
        assert_eq!(ev[3], ScanEvent::Sized { done: 1, total: 1 });
    }

    #[test]
    fn run_all_drops_path_candidates_that_would_be_refused() {
        let home = TempSandbox::new();
        let elsewhere = TempSandbox::new();
        let inside = home.path().join("cache");
        let outside = elsewhere.path().join("sdk");
        fs::create_dir_all(&inside).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let cand = |p: &Path| {
            candidate_mother()
                .category(Category::Logs)
                .label(p.display().to_string())
                .target(Target::dir(p.to_path_buf()))
                .size(Size::Bytes(1))
                .build()
        };
        let action = candidate_mother()
            .category(Category::Logs)
            .label("act")
            .target(Target::action("x", &[], None, Freed::Reported))
            .size(Size::Bytes(1))
            .build();
        let scanners: Vec<Box<dyn Scanner>> = vec![Box::new(Fixed(vec![
            cand(&inside),
            cand(&outside),
            cand(home.path()),
            action,
        ]))];
        let runner = FakeRunner::new(&[]);
        let roots: Vec<PathBuf> = vec![];
        let c = ctx(&roots, &[], home.path(), vec![], &runner);
        let labels: Vec<String> = run_all(&scanners, &c, &|_| {})
            .into_iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(labels, vec![inside.display().to_string(), "act".into()]);
    }

    fn emulator(target: Target) -> Cand {
        candidate_mother()
            .category(Category::Emulators)
            .label("emu")
            .target(target)
            .size(Size::Unknown)
            .tier(Tier::Global)
            .build()
    }

    #[test]
    fn run_all_sizes_measured_paths_and_freed_actions_and_keeps_nested_locks() {
        let tmp = TempSandbox::new();
        let avd = tmp.path().join("a.avd");
        fs::create_dir_all(&avd).unwrap();
        fs::write_string(&avd.join("img"), b"1234").unwrap();
        fs::write_string(&avd.join("x.lock"), b"").unwrap();
        let ini = tmp.path().join("a.ini");
        fs::write_string(&ini, b"12").unwrap();
        let sim = tmp.path().join("SIM");
        fs::create_dir_all(&sim).unwrap();
        fs::write_string(&sim.join("f"), b"123").unwrap();
        let lock = candidate_mother()
            .category(Category::Android)
            .label("lock")
            .target(Target::file(avd.join("x.lock")))
            .size(Size::Unknown)
            .build();
        let scanners: Vec<Box<dyn Scanner>> = vec![Box::new(Fixed(vec![
            emulator(Target::Paths(vec![avd.clone(), ini.clone()])),
            emulator(Target::action(
                "xcrun",
                &["simctl", "delete", "SIM"],
                None,
                Freed::Paths(vec![sim]),
            )),
            lock,
        ]))];
        let runner = FakeRunner::new(&[]);
        let roots: Vec<PathBuf> = vec![];
        let c = ctx(&roots, &[], tmp.path(), vec![], &runner);
        let out = run_all(&scanners, &c, &|_| {});

        assert_eq!(out.len(), 3, "lock inside the AVD survives: {out:?}");
        assert_eq!(out[0].size, Size::Bytes(6));
        assert_eq!(out[1].size, Size::Bytes(3));
    }

    #[test]
    fn run_all_drops_paths_candidates_with_any_refused_path() {
        let home = TempSandbox::new();
        let elsewhere = TempSandbox::new();
        let inside = home.path().join("a.ini");
        let outside = elsewhere.path().join("a.avd");
        fs::write_string(&inside, b"").unwrap();
        fs::create_dir_all(&outside).unwrap();
        let scanners: Vec<Box<dyn Scanner>> =
            vec![Box::new(Fixed(vec![emulator(Target::Paths(vec![
                outside, inside,
            ]))]))];
        let runner = FakeRunner::new(&[]);
        let roots: Vec<PathBuf> = vec![];
        let c = ctx(&roots, &[], home.path(), vec![], &runner);
        assert!(run_all(&scanners, &c, &|_| {}).is_empty());
    }
}
