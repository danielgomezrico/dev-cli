use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::engine::fs_size::{dir_size, SizeMode};
use crate::engine::mothers::candidate_mother;
use crate::wrappers::test_support::{prop::*, thread_cpu_time, TempSandbox};
use crate::wrappers::{fs, parallel};

use super::candidate::{Candidate, Category, Size, Target, Tier};
use super::scan::{self, ScanContext, Scanner};
use super::tree::SelectionTree;
use super::{preview, text_ui};

fn make_dirs(root: &Path, n: usize, files: usize, bytes: usize) -> Vec<PathBuf> {
    (0..n)
        .map(|i| {
            let d = root.join(format!("d{i:03}"));
            fs::create_dir_all(&d.join("sub")).unwrap();
            for f in 0..files {
                let at = if f % 2 == 0 {
                    d.join(format!("f{f}"))
                } else {
                    d.join(format!("sub/f{f}"))
                };
                fs::write_string(&at, vec![0u8; bytes]).unwrap();
            }
            d
        })
        .collect()
}

fn candidates(n: usize) -> Vec<Candidate> {
    (0..n)
        .map(|i| {
            candidate_mother()
                .category(Category::ALL[i % Category::ALL.len()])
                .group(format!("~/projects/repo{}", i / 10))
                .label(format!("node_modules{i}"))
                .target(Target::dir(PathBuf::from(format!(
                    "/h/projects/repo{}/m{i}",
                    i / 10
                ))))
                .size(if i % 17 == 0 {
                    Size::Unknown
                } else {
                    Size::Bytes((i as u64 * 7919) % (1 << 30))
                })
                .tier(if i % 5 == 0 {
                    Tier::Global
                } else {
                    Tier::Local
                })
                .build()
        })
        .collect()
}

fn best_of<T>(runs: usize, mut f: impl FnMut() -> T) -> Duration {
    (0..runs)
        .map(|_| {
            let t = Instant::now();
            std::hint::black_box(f());
            t.elapsed()
        })
        .min()
        .unwrap()
}

fn best_cpu_of<T>(runs: usize, mut f: impl FnMut() -> T) -> Duration {
    (0..runs)
        .map(|_| {
            let t = thread_cpu_time();
            std::hint::black_box(f());
            thread_cpu_time() - t
        })
        .min()
        .unwrap()
}

fn select_pipeline(n: usize) -> usize {
    let mut tree = SelectionTree::build(candidates(n));
    tree.set_all(true);
    let totals = tree.node_totals();
    let text = text_ui::render(&tree, 120);
    let p = preview::build(&tree);
    totals.len()
        + text.len()
        + p.lines.len()
        + crate::engine::tree_ui::render_to_string(&mut tree, 140, 50).len()
}

struct Fixed(Vec<PathBuf>);

impl Scanner for Fixed {
    fn category(&self) -> Category {
        Category::Temp
    }
    fn scan(&self, _: &ScanContext) -> Vec<Candidate> {
        self.0
            .iter()
            .map(|d| {
                candidate_mother()
                    .category(Category::Temp)
                    .label(d.display().to_string())
                    .target(Target::dir(d.clone()))
                    .size(Size::Unknown)
                    .build()
            })
            .collect()
    }
}

fn run_scan(home: &Path, dirs: Vec<PathBuf>) -> Vec<Candidate> {
    let runner = scan::test_support::empty_fake_runner();
    let roots = vec![home.to_path_buf()];
    let ctx = ScanContext {
        roots: &roots,
        projects: &[],
        home: home.to_path_buf(),
        cache_dir: home.join(".cache/dev"),
        tmp_roots: Vec::new(),
        app_roots: Vec::new(),
        tmp_age: Duration::ZERO,
        worktree_active: Duration::ZERO,
        now: SystemTime::now(),
        runner: &runner,
        size_mode: SizeMode::Apparent,
        progress: scan::silent(),
        warnings: scan::silent(),
    };
    let scanners: Vec<Box<dyn Scanner>> = vec![Box::new(Fixed(dirs))];
    scan::run_all(&scanners, &ctx, &|_| {})
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn parallel_sizing_matches_sequential(layout in collection::vec((0usize..8, 0usize..200), 1..10)) {
        let tmp = TempSandbox::new();
        let home = fs::canonicalize(tmp.path()).unwrap();
        let mut dirs = Vec::new();
        let mut written = Vec::new();
        for (i, (files, bytes)) in layout.iter().enumerate() {
            let d = home.join(format!("d{i}"));
            make_dirs(&d, 1, *files, *bytes);
            dirs.push(d.join("d000"));
            written.push((*files * *bytes) as u64);
        }
        let sequential: Vec<u64> = dirs.iter().map(|d| dir_size(d, SizeMode::Apparent)).collect();
        let par: Vec<u64> = parallel::map(dirs.clone(), |d| dir_size(&d, SizeMode::Apparent));
        prop_assert_eq!(&par, &sequential);
        prop_assert_eq!(&sequential, &written);

        let mut sized: Vec<(PathBuf, u64)> = run_scan(&home, dirs.clone())
            .into_iter()
            .map(|c| (c.target.path().unwrap().to_path_buf(), c.size.bytes()))
            .collect();
        sized.sort();
        let mut want: Vec<(PathBuf, u64)> = dirs.into_iter().zip(written).collect();
        want.sort();
        prop_assert_eq!(sized, want);
    }
}

#[test]
fn parallel_scan_sizing_is_not_slower_than_sequential() {
    let tmp = TempSandbox::new();
    let home = fs::canonicalize(tmp.path()).unwrap();
    let dirs = make_dirs(&home, 36, 36, 64);
    let seq = best_of(2, || {
        dirs.iter()
            .map(|d| dir_size(d, SizeMode::Apparent))
            .sum::<u64>()
    });
    let par = best_of(2, || run_scan(&home, dirs.clone()).len());
    assert!(
        par <= seq * 2 + Duration::from_millis(60),
        "parallel scan sizing {par:?} vs sequential {seq:?}"
    );
}

#[test]
fn select_pipeline_scales_linearly() {
    select_pipeline(200);
    let small = best_cpu_of(2, || select_pipeline(500));
    let big = best_cpu_of(2, || select_pipeline(4_000));
    crate::logger::d(|| format!("scaling: 500 {small:?} · 4k {big:?}"));
    assert!(
        big <= small * 14 + Duration::from_millis(30),
        "4k took {big:?}, 500 took {small:?}: worse than linear"
    );
}

#[test]
fn ten_thousand_candidates_fit_an_interactive_budget() {
    let took = best_cpu_of(1, || select_pipeline(10_000));
    let budget = if cfg!(debug_assertions) {
        Duration::from_secs(4)
    } else {
        Duration::from_millis(400)
    };
    assert!(
        took < budget,
        "10k candidates took {took:?} (budget {budget:?})"
    );
}

#[test]
fn perf_report_timings_stay_positive() {
    let tree = SelectionTree::build(candidates(1_000));
    let totals = tree.node_totals();
    let text = text_ui::render(&tree, 120);
    let mut t2 = tree.clone();
    let frame = crate::engine::tree_ui::render_to_string(&mut t2, 140, 50);
    assert!(!totals.is_empty());
    assert!(!text.is_empty());
    assert!(!frame.is_empty());
}
