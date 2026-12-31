use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::engine::app_detector::{is_discovery_skip_dir, MAX_DISCOVERY_DEPTH};
use crate::engine::candidate::Target;
use crate::engine::scan_types::existing;
use crate::wrappers::fs;
use crate::wrappers::process::Runner;

#[derive(Debug, Clone, Copy)]
enum Rebuildable {
    AllExcept(&'static [&'static str]),
    Only(&'static [&'static str]),
}

const INDEX_DIRS: &[(&str, Rebuildable)] = &[
    (".gitnexus", Rebuildable::AllExcept(&["wiki"])),
    (".codegraph", Rebuildable::AllExcept(&[])),
    (".ccls-cache", Rebuildable::AllExcept(&[])),
    (
        ".code-review-graph",
        Rebuildable::Only(&["graph.db", "graph.db-wal", "graph.db-shm"]),
    ),
    ("graphify-out", Rebuildable::Only(&["cache"])),
    (
        ".cocoindex_code",
        Rebuildable::Only(&[
            "cocoindex.db",
            "target_sqlite.db",
            "target_sqlite.db-wal",
            "target_sqlite.db-shm",
        ]),
    ),
    (".codanna", Rebuildable::Only(&["index"])),
    (
        ".grepai",
        Rebuildable::Only(&["index.gob", "symbols.gob", "rpg.gob"]),
    ),
    (".serena", Rebuildable::Only(&["cache"])),
    (
        ".tokensave",
        Rebuildable::Only(&["tokensave.db", "tokensave.db-wal", "tokensave.db-shm"]),
    ),
    (".cache", Rebuildable::Only(&["clangd/index"])),
    (".clangd", Rebuildable::Only(&["index"])),
];

pub fn home_index_dirs(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".zoekt"),
        home.join(".cache").join("codebase-memory-mcp"),
    ]
}

pub fn rebuildable_paths(dir: &Path) -> Vec<PathBuf> {
    let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    let Some((_, rule)) = INDEX_DIRS.iter().find(|(d, _)| *d == name) else {
        return Vec::new();
    };
    match rule {
        Rebuildable::Only(parts) => existing(parts.iter().map(|p| dir.join(p)).collect()),
        Rebuildable::AllExcept(kept) => {
            if existing(kept.iter().map(|k| dir.join(k)).collect()).is_empty() {
                return vec![dir.to_path_buf()];
            }
            let Ok(entries) = fs::read_dir(dir) else {
                return Vec::new();
            };
            let mut out: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| !kept.iter().any(|k| p.ends_with(k)))
                .collect();
            out.sort();
            out
        }
    }
}

pub fn find_outside_projects(root: &Path, projects: &HashSet<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_outside(root, 0, projects, &mut out);
    out.sort();
    out
}

fn walk_outside(dir: &Path, depth: usize, projects: &HashSet<&Path>, out: &mut Vec<PathBuf>) {
    if depth > MAX_DISCOVERY_DEPTH || projects.contains(dir) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !rebuildable_paths(&path).is_empty() {
            out.push(path);
        } else if !name.starts_with('.') && !is_discovery_skip_dir(name) {
            walk_outside(&path, depth + 1, projects, out);
        }
    }
}

pub fn index_target(mut paths: Vec<PathBuf>) -> Option<Target> {
    match paths.len() {
        0 => None,
        1 => paths.pop().map(|p| {
            if p.is_dir() {
                Target::dir(p)
            } else {
                Target::file(p)
            }
        }),
        _ => Some(Target::Paths(paths)),
    }
}

pub fn holds_no_tracked_file(runner: &dyn Runner, dir: &Path, paths: &[PathBuf]) -> bool {
    if runner.which("git").is_none() {
        return false;
    }
    let dir = dir.to_string_lossy();
    let paths: Vec<_> = paths.iter().map(|p| p.to_string_lossy()).collect();
    let mut args = vec!["-C", dir.as_ref(), "ls-files", "--"];
    args.extend(paths.iter().map(|p| p.as_ref()));
    let listed = runner.run("git", &args, None);
    if listed.is_success() {
        listed.stdout.trim().is_empty()
    } else {
        listed.stderr.contains("not a git repository")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::FakeRunner;
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;

    fn seed(root: &Path, files: &[&str]) {
        for f in files {
            let p = root.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write_string(&p, b"x").unwrap();
        }
    }

    #[test]
    fn lists_only_rebuildable_parts_and_keeps_settings_memories_and_wikis() {
        let tmp = TempSandbox::new();
        let root = tmp.path();
        seed(
            root,
            &[
                ".codegraph/codegraph.db",
                ".code-review-graph/graph.db",
                ".code-review-graph/languages.toml",
                ".code-review-graph/memory/a.md",
                "graphify-out/cache/ast/a.json",
                "graphify-out/history.json",
                ".cocoindex_code/target_sqlite.db",
                ".cocoindex_code/settings.yml",
                ".codanna/index/tantivy/a",
                ".codanna/settings.toml",
                ".grepai/index.gob",
                ".grepai/symbols.gob",
                ".grepai/config.yaml",
                ".serena/cache/rust/a.pkl",
                ".serena/memories/a.md",
                ".serena/project.yml",
                ".tokensave/tokensave.db",
                ".tokensave/config.json",
                ".cache/clangd/index/a.idx",
                ".cache/other/a",
            ],
        );
        for (dir, expected) in [
            (".codegraph", vec![".codegraph"]),
            (".code-review-graph", vec![".code-review-graph/graph.db"]),
            ("graphify-out", vec!["graphify-out/cache"]),
            (".cocoindex_code", vec![".cocoindex_code/target_sqlite.db"]),
            (".codanna", vec![".codanna/index"]),
            (".grepai", vec![".grepai/index.gob", ".grepai/symbols.gob"]),
            (".serena", vec![".serena/cache"]),
            (".tokensave", vec![".tokensave/tokensave.db"]),
            (".cache", vec![".cache/clangd/index"]),
            ("src", vec![]),
        ] {
            let expected: Vec<PathBuf> = expected.iter().map(|p| root.join(p)).collect();
            assert_eq!(rebuildable_paths(&root.join(dir)), expected, "{dir}");
        }
    }

    #[test]
    fn gitnexus_is_one_folder_until_it_holds_a_wiki() {
        let tmp = TempSandbox::new();
        let dir = tmp.path().join(".gitnexus");
        seed(&dir, &["lbug", "meta.json"]);
        assert_eq!(rebuildable_paths(&dir), vec![dir.clone()]);
        seed(&dir, &["wiki/overview.md"]);
        assert_eq!(
            rebuildable_paths(&dir),
            vec![dir.join("lbug"), dir.join("meta.json")]
        );
    }

    #[test]
    fn tracked_or_unreadable_git_state_hides_an_index() {
        let dir = Path::new("/p/.gitnexus");
        let paths = [dir.to_path_buf()];
        let check = |r: RunResult| {
            holds_no_tracked_file(&FakeRunner::new(&["git"]).respond("git", r), dir, &paths)
        };
        assert!(check(RunResult::success(String::new())));
        assert!(!check(RunResult::success("lbug\n".into())));
        assert!(check(RunResult::failure(
            128,
            "fatal: not a git repository".into()
        )));
        assert!(!check(RunResult::failure(124, "timed out".into())));
        assert!(!holds_no_tracked_file(&FakeRunner::new(&[]), dir, &paths));
    }
}
