//! Performance properties of the scan → select → render pipeline:
//!
//! - parallel sizing gives the same answer as a sequential walk, and is not
//!   slower than one;
//! - building, totalling and drawing the selection stays linear in the
//!   number of candidates (no per-row subtree walks);
//! - a 10k-candidate scan result is handled within an interactive budget.
//!
//! Wall-time checks compare runs against each other (ratios, best of N)
//! rather than fixed numbers, so they hold on slow CI machines too.
//! `cargo test perf_report -- --ignored --nocapture` prints the timings.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use proptest::prelude::*;
use tempfile::TempDir;

use crate::engine::fs_size::{dir_size, SizeMode};
use crate::wrappers::parallel;

use super::candidate::{Candidate, Category, Size, Target, Tier};
use super::scan::{self, ScanContext, Scanner};
use super::tree::SelectionTree;
use super::{preview, text_ui};

/// `n` dirs × `files` files of `bytes` each under `root`.
fn make_dirs(root: &Path, n: usize, files: usize, bytes: usize) -> Vec<PathBuf> {
    (0..n)
        .map(|i| {
            let d = root.join(format!("d{i:03}"));
            std::fs::create_dir_all(d.join("sub")).unwrap();
            for f in 0..files {
                let at = if f % 2 == 0 {
                    d.join(format!("f{f}"))
                } else {
                    d.join(format!("sub/f{f}"))
                };
                std::fs::write(at, vec![0u8; bytes]).unwrap();
            }
            d
        })
        .collect()
}

/// Many candidates spread over categories and groups, like a big home dir.
fn candidates(n: usize) -> Vec<Candidate> {
    (0..n)
        .map(|i| {
            Candidate::new(
                Category::ALL[i % Category::ALL.len()],
                format!("~/projects/repo{}", i / 10),
                format!("node_modules{i}"),
                Target::dir(PathBuf::from(format!("/h/projects/repo{}/m{i}", i / 10))),
                if i % 17 == 0 {
                    Size::Unknown
                } else {
                    Size::Bytes((i as u64 * 7919) % (1 << 30))
                },
                if i % 5 == 0 {
                    Tier::Global
                } else {
                    Tier::Local
                },
            )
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

/// Everything a user waits on between scan results and a drawn screen.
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

/// Scanner that hands back pre-made, unsized dir candidates.
struct Fixed(Vec<PathBuf>);

impl Scanner for Fixed {
    fn category(&self) -> Category {
        Category::Temp
    }
    fn scan(&self, _: &ScanContext) -> Vec<Candidate> {
        self.0
            .iter()
            .map(|d| {
                Candidate::new(
                    Category::Temp,
                    "g",
                    d.display().to_string(),
                    Target::dir(d.clone()),
                    Size::Unknown,
                    Tier::Local,
                )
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
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Parallel sizing (the scan post-pass) equals a sequential walk and
    /// the bytes actually written, for any layout.
    #[test]
    fn parallel_sizing_matches_sequential(layout in prop::collection::vec((0usize..12, 0usize..400), 1..16)) {
        let tmp = TempDir::new().unwrap();
        let home = std::fs::canonicalize(tmp.path()).unwrap();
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
    let tmp = TempDir::new().unwrap();
    let home = std::fs::canonicalize(tmp.path()).unwrap();
    let dirs = make_dirs(&home, 48, 120, 64);
    let seq = best_of(3, || {
        dirs.iter()
            .map(|d| dir_size(d, SizeMode::Apparent))
            .sum::<u64>()
    });
    let par = best_of(3, || run_scan(&home, dirs.clone()).len());
    assert!(
        par <= seq * 3 / 2 + Duration::from_millis(50),
        "parallel scan sizing {par:?} vs sequential {seq:?}"
    );
}

/// Doubling the candidates must not quadruple the work: catches per-row
/// subtree walks creeping back into building, totals or rendering.
#[test]
fn select_pipeline_scales_linearly() {
    select_pipeline(500); // warm up
    let small = best_of(3, || select_pipeline(2_000));
    let big = best_of(3, || select_pipeline(16_000));
    crate::logger::d(|| format!("scaling: 2k {small:?} · 16k {big:?}"));
    // 8× the input: linear ≈ 8×, quadratic ≈ 64×.
    assert!(
        big <= small * 14 + Duration::from_millis(30),
        "16k took {big:?}, 2k took {small:?}: worse than linear"
    );
}

#[test]
fn ten_thousand_candidates_fit_an_interactive_budget() {
    let took = best_of(2, || select_pipeline(10_000));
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
#[ignore = "timing report; run with --ignored --nocapture"]
fn perf_report() {
    for n in [1_000, 10_000, 50_000] {
        let build = best_of(3, || SelectionTree::build(candidates(n)));
        let tree = SelectionTree::build(candidates(n));
        let totals = best_of(3, || tree.node_totals());
        let text = best_of(3, || text_ui::render(&tree, 120));
        let mut t2 = tree.clone();
        let frame = best_of(3, || {
            crate::engine::tree_ui::render_to_string(&mut t2, 140, 50)
        });
        crate::wrappers::stdio::println_out(&format!(
            "{n:>6} candidates: build {build:?} · node_totals {totals:?} · text {text:?} · tui frame {frame:?}"
        ));
    }
    let tmp = TempDir::new().unwrap();
    let home = std::fs::canonicalize(tmp.path()).unwrap();
    let dirs = make_dirs(&home, 64, 200, 64);
    let seq = best_of(3, || {
        dirs.iter()
            .map(|d| dir_size(d, SizeMode::Apparent))
            .sum::<u64>()
    });
    let par = best_of(3, || run_scan(&home, dirs.clone()).len());
    crate::wrappers::stdio::println_out(&format!(
        "sizing 64 dirs × 200 files: sequential {seq:?} · parallel scan {par:?}"
    ));
}
