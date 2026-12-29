use std::path::{Path, PathBuf};

use super::super::candidate::{display_path, Candidate, Category, Size, Target, Tier};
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
        for root in roots {
            let group = display_path(root, &ctx.home);
            ctx.note(format!("walking {group}"));
            for (path, is_dir) in find_extras(root) {
                let label = path
                    .strip_prefix(root)
                    .map(|r| r.display().to_string())
                    .unwrap_or_else(|_| path.display().to_string());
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
        }
        out
    }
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

pub fn find_extras(root: &Path) -> Vec<(PathBuf, bool)> {
    let mut found = Vec::new();
    walk(root, 0, &mut found);
    for sub in [".claude/tmp", ".claude/cache"] {
        let p = root.join(sub);
        if fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
            found.push((p, true));
        }
    }
    found.sort();
    found
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, bool)>) {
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
                out.push((path, true));
                continue;
            }
            if is_skip_dir(name) {
                continue;
            }
            walk(&path, depth + 1, out);
        } else if ft.is_file() && is_extra_file(name) {
            out.push((path, false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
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
            find_extras(tmp.path()),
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
        assert_eq!(find_extras(root), vec![(root.join("a/.DS_Store"), false)]);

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
}
