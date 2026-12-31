use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use super::super::candidate::{display_path, Candidate, Category, Size, Target, Tier};
use super::code_indexes::{
    find_outside_projects, holds_no_tracked_file, index_target, rebuildable_paths,
};
use crate::engine::scan_types::{is_heavy_or_owned_dir, ScanContext, Scanner};
use crate::wrappers::fs;

pub struct ExtrasScanner;

impl Scanner for ExtrasScanner {
    fn category(&self) -> Category {
        Category::Extras
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let roots: Vec<&PathBuf> = if ctx.projects.is_empty() {
            ctx.roots.iter().collect()
        } else {
            ctx.projects.iter().map(|(_, r)| r).collect()
        };
        let mut out = Vec::new();
        let mut indexes = BTreeSet::new();
        for root in roots {
            let group = display_path(root, &ctx.home);
            ctx.note(format!("walking {group}"));
            let found = find_extras(root);
            for (path, is_dir) in found.junk {
                let label = label_under(root, &path);
                let target = if is_dir {
                    Target::dir(path)
                } else {
                    Target::file(path)
                };
                out.push(Candidate::new(
                    Category::Extras,
                    group.clone(),
                    label,
                    target,
                    Size::Unknown,
                    Tier::Local,
                ));
            }
            indexes.extend(found.indexes);
        }
        if !ctx.projects.is_empty() {
            let projects: HashSet<&Path> = ctx.projects.iter().map(|(_, r)| r.as_path()).collect();
            for root in ctx.roots {
                indexes.extend(find_outside_projects(root, &projects));
            }
        }
        out.extend(indexes.iter().filter_map(|dir| index_candidate(ctx, dir)));
        out
    }
}

fn index_candidate(ctx: &ScanContext, dir: &Path) -> Option<Candidate> {
    let owner = dir.parent().filter(|p| *p != ctx.home.as_path())?;
    let paths = rebuildable_paths(dir);
    if !holds_no_tracked_file(ctx.runner, dir, &paths) {
        return None;
    }
    Some(Candidate::new(
        Category::Extras,
        display_path(owner, &ctx.home),
        format!("{} (code index)", label_under(owner, dir)),
        index_target(paths)?,
        Size::Unknown,
        Tier::Global,
    ))
}

fn label_under(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

pub fn is_extra_file(name: &str) -> bool {
    matches!(
        name,
        ".DS_Store" | "Thumbs.db" | ".eslintcache" | ".stylelintcache" | "core" | "nohup.out"
    ) || matches_pid_pattern(name, "java_pid", ".hprof")
        || matches_pid_pattern(name, "hs_err_pid", ".log")
        || name.ends_with(".dmp")
        || (name.starts_with("core.")
            && name[5..].chars().all(|c| c.is_ascii_digit())
            && name.len() > 5)
        || name.starts_with("npm-debug.log")
        || name.starts_with("yarn-debug.log")
        || name.starts_with("yarn-error.log")
        || name.starts_with("lerna-debug.log")
        || (name.ends_with('~') && name.len() > 1)
        || (name.starts_with('.')
            && (name.ends_with(".swp") || name.ends_with(".swo") || name.ends_with(".swn")))
}

fn matches_pid_pattern(name: &str, prefix: &str, suffix: &str) -> bool {
    if !name.starts_with(prefix) || !name.ends_with(suffix) {
        return false;
    }
    let mid = &name[prefix.len()..name.len() - suffix.len()];
    !mid.is_empty() && mid.chars().all(|c| c.is_ascii_digit())
}

pub fn is_extra_dir(name: &str) -> bool {
    matches!(name, ".nyc_output" | ".playwright-mcp") || name.starts_with(".aider.tags.cache.v")
}

fn is_skip_dir(name: &str) -> bool {
    is_heavy_or_owned_dir(name)
        || matches!(
            name,
            "Library"
                | ".claude"
                | ".worktrees"
                | ".worktree"
                | ".agents"
                | ".next"
                | ".nuxt"
                | ".turbo"
                | ".vite"
                | ".parcel-cache"
                | "env"
                | ".tox"
                | ".pytest_cache"
                | ".mypy_cache"
                | ".ruff_cache"
                | ".bundle"
                | ".svelte-kit"
                | ".astro"
                | "coverage"
                | "htmlcov"
                | "staticfiles"
        )
}

const MAX_DEPTH: usize = 6;

#[derive(Debug, Default)]
pub struct Extras {
    pub junk: Vec<(PathBuf, bool)>,
    pub indexes: Vec<PathBuf>,
}

pub fn find_extras(root: &Path) -> Extras {
    let mut found = Extras::default();
    walk(root, 0, &mut found);
    for sub in [".claude/tmp", ".claude/cache"] {
        let p = root.join(sub);
        if fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
            found.junk.push((p, true));
        }
    }
    found.junk.sort();
    found.indexes.sort();
    found
}

fn walk(dir: &Path, depth: usize, out: &mut Extras) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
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
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if is_extra_dir(name) {
                out.junk.push((path, true));
                continue;
            }
            if !rebuildable_paths(&path).is_empty() {
                out.indexes.push(path);
                continue;
            }
            if is_skip_dir(name) {
                continue;
            }
            walk(&path, depth + 1, out);
        } else if ft.is_file() && is_extra_file(name) {
            out.junk.push((path, false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::models::{NodePm, ProjectType};
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;

    #[test]
    fn matches_heap_crash_core_logs_editor_and_agent_junk() {
        assert!(is_extra_file("java_pid31278.hprof"));
        assert!(is_extra_file("java_pid1.hprof"));
        assert!(!is_extra_file("java_pid.hprof"));
        assert!(!is_extra_file("heap.hprof"));
        assert!(is_extra_file("hs_err_pid9999.log"));
        assert!(!is_extra_file("error.log"));
        assert!(is_extra_file("core"));
        assert!(is_extra_file("core.123"));
        assert!(!is_extra_file("core.txt"));
        assert!(!is_extra_file("scorecard.md"));
        assert!(is_extra_file("npm-debug.log"));
        assert!(is_extra_file("npm-debug.log.0"));
        assert!(is_extra_file("yarn-error.log"));
        assert!(is_extra_file("lerna-debug.log"));
        assert!(is_extra_file(".DS_Store"));
        assert!(is_extra_file("Thumbs.db"));
        assert!(is_extra_file(".eslintcache"));
        assert!(is_extra_file("main.rs~"));
        assert!(is_extra_file(".main.rs.swp"));
        assert!(!is_extra_file("~"));
        assert!(is_extra_dir(".playwright-mcp"));
        assert!(is_extra_dir(".aider.tags.cache.v4"));
        assert!(!is_extra_dir(".aider"));
        assert!(!is_extra_file(".aider.chat.history.md"));

        let tmp = TempSandbox::new();
        fs::create_dir_all(&tmp.path().join("app/.playwright-mcp/shots")).unwrap();
        assert_eq!(
            find_extras(tmp.path()).junk,
            vec![(tmp.path().join("app/.playwright-mcp"), true)]
        );
    }

    #[test]
    fn skips_owned_subdirs_library_and_uses_scan_roots_fallback() {
        let tmp = TempSandbox::new();
        let root = tmp.path();
        fs::create_dir_all(&root.join("node_modules")).unwrap();
        fs::write_string(&root.join("node_modules/.DS_Store"), b"x").unwrap();
        fs::create_dir_all(&root.join("Library/Caches")).unwrap();
        fs::write_string(&root.join("Library/Caches/.DS_Store"), b"x").unwrap();
        fs::create_dir_all(&root.join("a")).unwrap();
        fs::write_string(&root.join("a/.DS_Store"), b"y").unwrap();
        assert_eq!(
            find_extras(root).junk,
            vec![(root.join("a/.DS_Store"), false)]
        );

        let scan_tmp = TempSandbox::new();
        let scan_root = scan_tmp.path().to_path_buf();
        fs::create_dir_all(&scan_root.join("sub/.nyc_output")).unwrap();
        fs::write_string(&scan_root.join("java_pid42.hprof"), vec![b'x'; 1024]).unwrap();
        let roots = vec![scan_root.clone()];
        let runner = FakeRunner::new(&[]);
        let c = ctx(&roots, &[], scan_tmp.path(), vec![], &runner);
        let found = ExtrasScanner.scan(&c);
        let mut labels: Vec<&str> = found.iter().map(|c| c.label.as_str()).collect();
        labels.sort();
        assert_eq!(labels, vec!["java_pid42.hprof", "sub/.nyc_output"]);
        assert!(scan_root.join("java_pid42.hprof").exists());
    }

    #[test]
    fn code_indexes_are_listed_once_unchecked_and_never_from_the_tool_home() {
        let tmp = TempSandbox::new();
        let home = tmp.path();
        let app = home.join("app");
        let nested = app.join("packages/web");
        let unmarked = home.join("notes/scripts");
        for dir in [home, &app, &nested, &unmarked] {
            fs::create_dir_all(&dir.join(".gitnexus/parse-cache")).unwrap();
            fs::write_string(&dir.join(".gitnexus/lbug"), b"x").unwrap();
        }
        let node = || ProjectType::Node {
            manager: NodePm::Npm,
        };
        let projects = vec![(node(), app.clone()), (node(), nested.clone())];
        let roots = vec![home.to_path_buf()];
        let runner = FakeRunner::new(&["git"]).respond("git", RunResult::success(String::new()));
        let found = ExtrasScanner.scan(&ctx(&roots, &projects, home, vec![], &runner));
        let mut paths: Vec<_> = found.iter().filter_map(|c| c.target.path()).collect();
        paths.sort();
        assert_eq!(
            paths,
            vec![
                app.join(".gitnexus"),
                nested.join(".gitnexus"),
                unmarked.join(".gitnexus")
            ]
        );
        assert!(found.iter().all(|c| c.tier == Tier::Global));

        let tracked = FakeRunner::new(&["git"]).respond("git", RunResult::success("lbug\n".into()));
        let hidden = ExtrasScanner.scan(&ctx(&roots, &projects, home, vec![], &tracked));
        assert!(hidden.is_empty());
    }
}
