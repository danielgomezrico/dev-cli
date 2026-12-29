use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use super::super::candidate::{display_path, Candidate, Category, Freed, Size, Target, Tier};
use crate::engine::scan_types::{is_heavy_or_owned_dir, ScanContext, Scanner};
use crate::engine::worktree_inspect::{inspect, only_artifacts, WtState};
use crate::wrappers::{fs, parallel};

const MAX_DEPTH: usize = 4;
const TMP_MAX_DEPTH: usize = 3;

pub struct WorktreesScanner;

impl Scanner for WorktreesScanner {
    fn category(&self) -> Category {
        Category::Worktrees
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let has_git = ctx.runner.which("git").is_some();
        let mut listed: Vec<Listed> = Vec::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut orphans: Vec<(String, PathBuf, PathBuf)> = Vec::new();
        for root in repo_roots(ctx) {
            let group = display_path(&root, &ctx.home);
            if has_git {
                collect_listed_worktrees(ctx, &root, &group, &mut seen, &mut listed);
            }
            let zombies: Vec<PathBuf> = discover_worktree_folders(&root)
                .into_iter()
                .filter(|p| is_zombie(p))
                .collect();
            orphans.extend(
                prune_covered_descendants(&zombies)
                    .into_iter()
                    .map(|p| (group.clone(), root.clone(), p)),
            );
        }

        let states = parallel::map(listed.iter().collect(), |l: &Listed| {
            ctx.note(format!("git status {}", display_path(&l.path, &ctx.home)));
            inspect(ctx.runner, &l.path, l.locked, ctx.worktree_active, ctx.now)
        });
        let mut out: Vec<Candidate> = listed
            .into_iter()
            .zip(states)
            .map(|(l, st)| l.candidate(st, &ctx.home))
            .collect();
        out.extend(
            orphans
                .into_iter()
                .filter(|(_, _, p)| !seen.iter().any(|g| g.starts_with(p)))
                .map(|(group, root, p)| {
                    let clean = only_artifacts(&p);
                    let c = Candidate::new(
                        Category::Worktrees,
                        group,
                        relative_label(&p, &root, &ctx.home),
                        Target::dir(p),
                        Size::Skipped,
                        if clean { Tier::Local } else { Tier::Global },
                    );
                    if clean {
                        c
                    } else {
                        c.with_hold("orphaned checkout with files besides build output")
                    }
                }),
        );
        out
    }
}

fn collect_listed_worktrees(
    ctx: &ScanContext,
    root: &Path,
    group: &str,
    seen: &mut HashSet<PathBuf>,
    listed: &mut Vec<Listed>,
) {
    let root_str = root.to_string_lossy().into_owned();
    ctx.note(format!("git worktree list {group}"));
    let out = ctx.runner.run(
        "git",
        &["-C", &root_str, "worktree", "list", "--porcelain"],
        None,
    );
    if !out.is_success() {
        return;
    }
    let parsed = parse_worktrees(&out.stdout);
    let main_root = parsed
        .first()
        .map(|w| w.path.clone())
        .unwrap_or_else(|| root.to_path_buf());
    let main_group = display_path(&main_root, &ctx.home);
    let main_root_str = main_root.to_string_lossy().into_owned();
    for wt in linked(&parsed) {
        if fs::symlink_metadata(&wt.path).is_ok() && seen.insert(wt.path.clone()) {
            listed.push(Listed {
                group: main_group.clone(),
                root: main_root_str.clone(),
                path: wt.path.clone(),
                locked: wt.locked,
            });
        }
    }
}

struct Listed {
    group: String,
    root: String,
    path: PathBuf,
    locked: bool,
}

impl Listed {
    fn candidate(self, st: WtState, home: &Path) -> Candidate {
        let shown = display_path(&self.path, home);
        let label = if st.reasons.is_empty() {
            shown
        } else {
            format!("{shown} ({})", st.reasons.join(", "))
        };
        let wt_str = self.path.to_string_lossy().into_owned();
        let mut args = vec!["-C", self.root.as_str(), "worktree", "remove"];
        if st.dirty || self.locked {
            args.push("--force");
        }
        if self.locked {
            args.push("--force");
        }
        args.push(wt_str.as_str());
        let tier = if st.safe() { Tier::Local } else { Tier::Global };
        let c = Candidate::new(
            Category::Worktrees,
            self.group,
            label,
            Target::action("git", &args, None, Freed::Paths(vec![self.path.clone()])),
            Size::Skipped,
            tier,
        );
        if st.safe() {
            c
        } else {
            c.with_hold(st.reasons.join(", "))
        }
    }
}

fn relative_label(path: &Path, root: &Path, home: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
        _ => display_path(path, home),
    }
}

fn repo_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out = Vec::new();
    for r in ctx.roots.iter().chain(ctx.projects.iter().map(|(_, r)| r)) {
        let key = fs::canonicalize_or_self(r);
        if seen.insert(key) {
            out.push(r.clone());
        }
    }
    out
}

#[derive(Debug, PartialEq)]
pub struct Worktree {
    pub path: PathBuf,
    pub is_main: bool,
    pub locked: bool,
    pub bare: bool,
}

pub fn parse_worktrees(porcelain: &str) -> Vec<Worktree> {
    let mut out: Vec<Worktree> = Vec::new();
    for line in porcelain.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            out.push(Worktree {
                path: PathBuf::from(path.trim()),
                is_main: out.is_empty(),
                locked: false,
                bare: false,
            });
        } else if line == "locked" || line.starts_with("locked ") {
            if let Some(w) = out.last_mut() {
                w.locked = true;
            }
        } else if line == "bare" {
            if let Some(w) = out.last_mut() {
                w.bare = true;
            }
        }
    }
    out
}

pub fn linked(worktrees: &[Worktree]) -> Vec<&Worktree> {
    worktrees.iter().filter(|w| !w.is_main && !w.bare).collect()
}

#[cfg(test)]
pub fn removable(worktrees: &[Worktree]) -> Vec<&Worktree> {
    linked(worktrees)
        .into_iter()
        .filter(|w| !w.locked)
        .collect()
}

fn is_worktree_basename(name: &str) -> bool {
    matches!(name, "worktree" | "worktrees" | ".worktree" | ".worktrees")
        || name.ends_with("-worktree")
        || (name.ends_with(".worktree") && name != ".worktree")
}

fn is_multi_worktree_parent(name: &str, rel: &Path) -> bool {
    matches!(name, "worktree" | "worktrees" | ".worktree" | ".worktrees")
        || rel == Path::new(".agents/wt")
        || rel.ends_with(Path::new(".agents/wt"))
}

pub fn discover_worktree_folders(root: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut queue: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];

    while let Some((dir, depth)) = queue.pop() {
        if depth >= MAX_DEPTH {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_dir() || is_heavy_or_owned_dir(name) {
                continue;
            }
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            if is_worktree_basename(name) {
                push_unique(&mut found, &mut seen, path.clone());
            }
            if is_multi_worktree_parent(name, rel) {
                push_multi_parent_children(&path, root, &mut found, &mut seen);
            }
            queue.push((path, depth + 1));
        }
    }

    found.sort();
    found
}

fn push_multi_parent_children(
    parent: &Path,
    root: &Path,
    found: &mut Vec<PathBuf>,
    seen: &mut HashSet<PathBuf>,
) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() || !ft.is_dir() || is_heavy_or_owned_dir(name) {
            continue;
        }
        if path.strip_prefix(root).is_ok() {
            push_unique(found, seen, path);
        }
    }
}

fn push_unique(found: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, path: PathBuf) {
    if seen.insert(path.clone()) {
        found.push(path);
    }
}

pub fn prune_covered_descendants(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut sorted: Vec<PathBuf> = paths.to_vec();
    sorted.sort();
    let mut out: Vec<PathBuf> = Vec::new();
    for p in sorted {
        if !out.iter().any(|parent| p.starts_with(parent)) {
            out.push(p);
        }
    }
    out
}

pub fn worktree_gitdir(dir: &Path) -> Option<PathBuf> {
    let git = dir.join(".git");
    if !git.is_file() {
        return None;
    }
    let content = fs::read_to_string(&git).ok()?;
    let target = content.lines().find_map(|l| l.strip_prefix("gitdir:"))?;
    let target = PathBuf::from(target.trim());
    Some(if target.is_relative() {
        dir.join(target)
    } else {
        target
    })
}

fn is_zombie(dir: &Path) -> bool {
    worktree_gitdir(dir).is_some_and(|g| !g.exists() && volume_mounted(&g))
}

fn volume_mounted(path: &Path) -> bool {
    let mut comps = path.components();
    match (comps.next(), comps.next(), comps.next()) {
        (Some(Component::RootDir), Some(v), Some(name)) if v.as_os_str() == "Volumes" => {
            Path::new("/Volumes").join(name).exists()
        }
        _ => true,
    }
}

pub fn discover_tmp_zombies(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut queue: Vec<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();

    while let Some((dir, depth)) = queue.pop() {
        if depth >= TMP_MAX_DEPTH {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_dir() {
                continue;
            }
            let path = entry.path();
            if worktree_gitdir(&path).is_none() {
                queue.push((path, depth + 1));
            } else if is_zombie(&path) {
                found.push(path);
            }
        }
    }

    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;

    const SAMPLE: &str = "\
worktree /repo
HEAD aaaa
branch refs/heads/main

worktree /repo/.agents/wt/feature
HEAD bbbb
branch refs/heads/feature

worktree /repo/.claude/worktrees/agent-1
HEAD cccc
detached
locked harness-managed

worktree /repo/.agents/wt/dirty
HEAD dddd
branch refs/heads/dirty
";

    fn mkdir(root: &Path, rel: &str) {
        fs::create_dir_all(&root.join(rel)).unwrap();
    }

    fn write_git_file(dir: &Path, gitdir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write_string(&dir.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
    }

    fn rels(root: &Path, paths: &[PathBuf]) -> Vec<String> {
        let mut v: Vec<String> = paths
            .iter()
            .map(|p| {
                p.strip_prefix(root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        v.sort();
        v
    }

    #[test]
    fn parses_porcelain_and_matches_basename_and_prunes_descendants() {
        let parsed = parse_worktrees(SAMPLE);
        assert_eq!(parsed.len(), 4);
        assert!(parsed[0].is_main && parsed[2].locked);
        assert_eq!(linked(&parsed).len(), 3);
        assert_eq!(removable(&parsed).len(), 2);
        assert!(parse_worktrees("").is_empty());
        assert!(removable(&parse_worktrees("worktree /repo\nHEAD a\n")).is_empty());
        let bare = parse_worktrees("worktree /r.git\nbare\n\nworktree /r/wt\nHEAD b\n");
        assert_eq!(removable(&bare)[0].path, PathBuf::from("/r/wt"));

        for (name, want) in [
            ("worktree", true),
            ("worktrees", true),
            (".worktree", true),
            (".worktrees", true),
            ("feature-worktree", true),
            ("agent.worktree", true),
            ("src", false),
            ("worktreex", false),
            ("wt", false),
        ] {
            assert_eq!(is_worktree_basename(name), want, "{name}");
        }
        assert!(is_multi_worktree_parent("wt", Path::new(".agents/wt")));
        assert!(!is_multi_worktree_parent("wt", Path::new("other/wt")));

        assert_eq!(
            prune_covered_descendants(&[
                PathBuf::from("/repo/worktree"),
                PathBuf::from("/repo/worktrees"),
                PathBuf::from("/repo/worktrees/feature"),
            ]),
            vec![
                PathBuf::from("/repo/worktree"),
                PathBuf::from("/repo/worktrees")
            ]
        );
    }

    #[test]
    fn discovers_worktree_layouts_depth_bounds_symlinks_and_tmp_zombies() {
        let tmp = TempSandbox::new();
        let root = tmp.path();
        for d in [
            "worktree",
            "worktrees/feature-a",
            "feature-worktree",
            ".worktree",
            ".claude/worktree/agent-x",
            ".claude/worktrees/agent-1",
            ".agents/wt/feature",
            "a/b/c/d/worktree",
            "src/lib",
            "node_modules/pkg",
        ] {
            mkdir(root, d);
        }
        #[cfg(unix)]
        {
            let outside = TempSandbox::new();
            mkdir(outside.path(), "secret-worktree");
            fs::unix_symlink(outside.path(), &root.join("escape-link")).unwrap();
        }
        let got = rels(root, &discover_worktree_folders(root));
        assert!(got.contains(&".claude/worktrees/agent-1".to_string()));
        assert!(!got
            .iter()
            .any(|g| g.contains("a/b/c/d") || g.contains("secret")));

        let ztmp = TempSandbox::new();
        let zroot = ztmp.path();
        let live_gitdir = zroot.join("repo/.git/worktrees/live");
        fs::create_dir_all(&live_gitdir).unwrap();
        write_git_file(&zroot.join("live"), &live_gitdir);
        write_git_file(&zroot.join("zombie"), &zroot.join("gone/.git/worktrees/z"));
        mkdir(zroot, "rel");
        fs::write_string(&zroot.join("rel/.git"), "gitdir: ../missing\n").unwrap();
        write_git_file(
            &zroot.join("offline"),
            Path::new("/Volumes/dev-test-not-mounted-7f3a/repo/.git/worktrees/x"),
        );
        assert_eq!(
            rels(zroot, &discover_tmp_zombies(&[zroot.to_path_buf()])),
            vec!["rel", "zombie"]
        );
    }

    #[test]
    fn scanner_handles_locked_dedup_no_git_and_main_repo_anchoring() {
        let tmp = TempSandbox::new();
        let root = tmp.path().to_path_buf();
        mkdir(&root, "wt/clean");
        mkdir(&root, "wt/locked");
        mkdir(&root, "app");
        write_git_file(
            &root.join("zombie-worktree"),
            &root.join("gone/.git/worktrees/z"),
        );
        let porcelain = format!(
            "worktree {r}\nHEAD a\n\nworktree {r}/wt/clean\nHEAD b\n\nworktree {r}/wt/locked\nHEAD d\nlocked\n",
            r = root.display()
        );
        let runner = FakeRunner::new(&["git"]).respond("git", RunResult::success(porcelain));
        let roots = vec![root.clone(), root.join("app")];
        let found = WorktreesScanner.scan(&ctx(&roots, &[], tmp.path(), vec![], &runner));
        let by_label = |n: &str| found.iter().find(|c| c.label.contains(n)).unwrap();
        assert!(matches!(by_label("wt/clean").target, Target::Action { .. }));
        assert_eq!(by_label("wt/locked").tier, Tier::Global);
        assert!(matches!(
            by_label("zombie-worktree").target,
            Target::Path { .. }
        ));
        assert!(found.iter().all(|c| c.size == Size::Skipped));

        let no_git = WorktreesScanner.scan(&ctx(
            &[root],
            &[],
            tmp.path(),
            vec![],
            &FakeRunner::new(&[]),
        ));
        assert_eq!(no_git.len(), 1);

        let sub_tmp = TempSandbox::new();
        let main_repo = sub_tmp.path().join("banjen");
        let wt_a = main_repo.join(".claude/worktree/ci-1password");
        let wt_b = main_repo.join(".claude/worktrees/landing");
        mkdir(
            sub_tmp.path(),
            "banjen/.claude/worktree/ci-1password/android",
        );
        mkdir(sub_tmp.path(), "banjen/.claude/worktrees/landing");
        let sub_porcelain = format!(
            "worktree {m}\nHEAD a\n\nworktree {a}\nHEAD b\n\nworktree {b}\nHEAD c\n",
            m = main_repo.display(),
            a = wt_a.display(),
            b = wt_b.display()
        );
        let sub_runner = FakeRunner::new(&["git"])
            .respond_if("git", "worktree", RunResult::success(sub_porcelain))
            .respond_if("git", "status", RunResult::success(String::new()))
            .respond_if(
                "git",
                "symbolic-ref",
                RunResult::success("refs/heads/feat\n".into()),
            )
            .respond_if("git", "stash", RunResult::success(String::new()));
        let projects = vec![(
            crate::engine::models::ProjectType::Android,
            wt_a.join("android"),
        )];
        let empty_roots: Vec<PathBuf> = vec![];
        let sub_found = WorktreesScanner.scan(&ctx(
            &empty_roots,
            &projects,
            sub_tmp.path(),
            vec![],
            &sub_runner,
        ));
        assert_eq!(sub_found.len(), 2);
        for cand in &sub_found {
            let Target::Action { args, .. } = &cand.target else {
                panic!("{cand:?}");
            };
            assert_eq!(args[1], main_repo.to_string_lossy());
        }
    }
}
