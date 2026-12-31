use std::path::{Path, PathBuf};

pub use crate::engine::app_classify::classify_dir;
use crate::engine::models::ProjectType;
use crate::wrappers::fs;

pub const MAX_DISCOVERY_DEPTH: usize = 6;

pub struct AppDetector;

impl AppDetector {
    pub fn new() -> Self {
        Self
    }

    pub fn discover_projects_with(
        &self,
        start_dir: &Path,
        on_visit: &mut dyn FnMut(&Path),
    ) -> Vec<(ProjectType, PathBuf)> {
        let mut found: Vec<(ProjectType, PathBuf)> = Vec::new();
        discover_recursive(start_dir, 0, &mut found, true, on_visit);
        found.sort_by(|a, b| a.1.cmp(&b.1));
        found
    }
}

pub fn is_discovery_skip_dir(name: &str) -> bool {
    matches!(
        name,
        "node_modules"
            | "target"
            | "build"
            | "dist"
            | "coverage"
            | "Pods"
            | ".dart_tool"
            | "DerivedData"
            | "vendor"
            | "__pycache__"
            | ".venv"
            | "venv"
            | "env"
            | ".tox"
            | ".next"
            | ".nuxt"
            | ".turbo"
            | "Library"
            | "Applications"
            | "Movies"
            | "Music"
            | "Pictures"
            | "Public"
            | "Parallels"
            | "Caches"
            | "store"
            | "fvm"
            | "go"
            | "pkg"
            | "mod"
    )
}

fn is_flutter_platform_subdir(parent_pt: &ProjectType, child_name: &str) -> bool {
    matches!(parent_pt, ProjectType::Flutter)
        && matches!(
            child_name,
            "android" | "ios" | "web" | "linux" | "macos" | "windows"
        )
}

fn discover_recursive(
    dir: &Path,
    depth: usize,
    out: &mut Vec<(ProjectType, PathBuf)>,
    is_scan_root: bool,
    on_visit: &mut dyn FnMut(&Path),
) {
    on_visit(dir);
    let pt = classify_dir(dir);
    let is_project = pt != ProjectType::Unknown;

    if is_scan_root {
        discover_children(dir, depth, out, &pt, true, on_visit);
        return;
    }

    if is_project {
        out.push((pt.clone(), dir.to_path_buf()));
    }
    discover_children(dir, depth, out, &pt, false, on_visit);
}

fn discover_children(
    dir: &Path,
    depth: usize,
    out: &mut Vec<(ProjectType, PathBuf)>,
    parent_pt: &ProjectType,
    is_scan_root: bool,
    on_visit: &mut dyn FnMut(&Path),
) {
    if depth >= MAX_DISCOVERY_DEPTH {
        if is_scan_root && *parent_pt != ProjectType::Unknown {
            out.push((parent_pt.clone(), dir.to_path_buf()));
        }
        return;
    }

    let Ok(entries) = fs::read_dir(dir) else {
        if is_scan_root && *parent_pt != ProjectType::Unknown {
            out.push((parent_pt.clone(), dir.to_path_buf()));
        }
        return;
    };

    let mut child_found = false;
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with('.') {
            discover_dot_worktrees(&path, name, depth, out, on_visit);
            continue;
        }
        if is_discovery_skip_dir(name) || is_flutter_platform_subdir(parent_pt, name) {
            continue;
        }
        let before = out.len();
        discover_recursive(&path, depth + 1, out, false, on_visit);
        if out.len() > before {
            child_found = true;
        }
    }

    let repo_root = dir.join(".git").exists();
    if is_scan_root && (!child_found || repo_root) && *parent_pt != ProjectType::Unknown {
        out.push((parent_pt.clone(), dir.to_path_buf()));
    }
}

fn discover_dot_worktrees(
    dot_dir: &Path,
    name: &str,
    depth: usize,
    out: &mut Vec<(ProjectType, PathBuf)>,
    on_visit: &mut dyn FnMut(&Path),
) {
    let containers: Vec<(PathBuf, usize)> = match name {
        ".worktrees" | ".worktree" => vec![(dot_dir.to_path_buf(), depth + 1)],
        ".claude" => vec![
            (dot_dir.join("worktrees"), depth + 2),
            (dot_dir.join("worktree"), depth + 2),
        ],
        ".agents" => vec![(dot_dir.join("wt"), depth + 2)],
        _ => return,
    };
    for (container, wt_depth) in containers {
        if wt_depth >= MAX_DISCOVERY_DEPTH {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&container) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&container) else {
            continue;
        };
        for e in entries.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()) {
                discover_recursive(&e.path(), wt_depth, out, false, on_visit);
            }
        }
    }
}

pub fn discover_projects_in(
    start_dir: &Path,
    on_visit: &mut dyn FnMut(&Path),
) -> Vec<(ProjectType, PathBuf)> {
    AppDetector.discover_projects_with(start_dir, on_visit)
}

impl Default for AppDetector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::{prop::*, TempSandbox};

    fn subject() -> AppDetector {
        AppDetector::new()
    }

    fn seed(tmp: &TempSandbox, files: &[&str]) {
        for rel in files {
            let p = tmp.path().join(rel);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write_string(&p, "").unwrap();
        }
    }

    fn roots(projects: &[(ProjectType, PathBuf)], base: &Path) -> Vec<String> {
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

    #[test]
    fn discover_finds_deeply_nested_projects_and_skips_symlinks_and_flutter_platforms() {
        let tmp = TempSandbox::new();
        seed(
            &tmp,
            &[
                "group-a/repo1/Cargo.toml",
                "group-a/repo2/go.mod",
                "group-b/nested/repo3/pubspec.yaml",
            ],
        );
        let got = subject().discover_projects_with(tmp.path(), &mut |_| {});
        assert_eq!(
            roots(&got, tmp.path()),
            vec!["group-a/repo1", "group-a/repo2", "group-b/nested/repo3"]
        );

        #[cfg(unix)]
        {
            let (base, outside) = (TempSandbox::new(), TempSandbox::new());
            seed(&outside, &["ext/Cargo.toml"]);
            seed(&base, &["real/go.mod"]);
            fs::unix_symlink(&outside.path().join("ext"), &base.path().join("link")).unwrap();
            let got = subject().discover_projects_with(base.path(), &mut |_| {});
            assert_eq!(roots(&got, base.path()), vec!["real"]);
        }

        let fl = TempSandbox::new();
        seed(
            &fl,
            &[
                "app/pubspec.yaml",
                "app/android/app/build.gradle.kts",
                "app/test_common/pubspec.yaml",
                "mono/app/build.gradle.kts",
                "mono/frontend/package.json",
            ],
        );
        let got = subject().discover_projects_with(fl.path(), &mut |_| {});
        assert_eq!(
            roots(&got, fl.path()),
            vec!["app", "app/test_common", "mono", "mono/frontend"]
        );
        assert_eq!(got[0].0, ProjectType::Flutter);
    }

    #[test]
    fn container_scan_root_defers_to_children_while_repo_root_and_lone_root_stay() {
        for marker in ["package.json", "Gemfile"] {
            let tmp = TempSandbox::new();
            seed(
                &tmp,
                &[
                    marker,
                    "projects/open-source/cli-apps-helper/Cargo.toml",
                    "projects/other-app/go.mod",
                ],
            );
            let got = subject().discover_projects_with(tmp.path(), &mut |_| {});
            assert_eq!(
                roots(&got, tmp.path()),
                vec!["projects/open-source/cli-apps-helper", "projects/other-app"]
            );
        }

        let ws = TempSandbox::new();
        seed(&ws, &[".git/HEAD", "Cargo.toml", "crates/core/Cargo.toml"]);
        assert_eq!(
            roots(
                &subject().discover_projects_with(ws.path(), &mut |_| {}),
                ws.path()
            ),
            vec!["", "crates/core"]
        );

        let lone = TempSandbox::new();
        seed(&lone, &["Gemfile"]);
        let got = subject().discover_projects_with(lone.path(), &mut |_| {});
        assert_eq!(roots(&got, lone.path()), vec![""]);
        assert_eq!(got[0].0, ProjectType::Ruby { rails: false });

        let fl = TempSandbox::new();
        seed(&fl, &["pubspec.yaml", "android/app/build.gradle.kts"]);
        let got = subject().discover_projects_with(fl.path(), &mut |_| {});
        assert_eq!(roots(&got, fl.path()), vec![""]);
        assert_eq!(got[0].0, ProjectType::Flutter);
    }

    #[test]
    fn discover_skips_macos_containers_deps_and_enters_only_dot_worktrees() {
        let tmp = TempSandbox::new();
        seed(
            &tmp,
            &[
                "package.json",
                "Library/Zed/pkg/package.json",
                "projects/real/Cargo.toml",
            ],
        );
        assert_eq!(
            roots(
                &subject().discover_projects_with(tmp.path(), &mut |_| {}),
                tmp.path()
            ),
            vec!["projects/real"]
        );

        let dep = TempSandbox::new();
        seed(
            &dep,
            &[
                "node_modules/pkg/Cargo.toml",
                ".git/sub/go.mod",
                "real/Cargo.toml",
            ],
        );
        assert_eq!(
            roots(
                &subject().discover_projects_with(dep.path(), &mut |_| {}),
                dep.path()
            ),
            vec!["real"]
        );

        let wt = TempSandbox::new();
        seed(
            &wt,
            &[
                ".git/HEAD",
                "pubspec.yaml",
                ".claude/worktrees/agent-1/pubspec.yaml",
                ".claude/skills/helper/package.json",
                ".worktrees/feat-a/pubspec.yaml",
                ".agents/wt/feat-b/Cargo.toml",
            ],
        );
        assert_eq!(
            roots(
                &subject().discover_projects_with(wt.path(), &mut |_| {}),
                wt.path()
            ),
            vec![
                "",
                ".agents/wt/feat-b",
                ".claude/worktrees/agent-1",
                ".worktrees/feat-a",
            ]
        );
    }

    proptest! {
        #[test]
        fn skip_dirs_never_include_normal_project_names(slug in "[a-z]{4,10}") {
            let blocked = [
                "node_modules", "target", "build", "dist", "coverage", "vendor",
                "venv", "store", "Caches", "Library", "Movies", "Music", "Public",
            ];
            if !blocked.contains(&slug.as_str()) {
                prop_assert!(!is_discovery_skip_dir(&slug));
            }
        }
    }
}
