use std::path::{Path, PathBuf};

use crate::engine::models::ProjectType;
use crate::engine::scan_types::{is_heavy_or_owned_dir, ScanContext, Scanner};
use crate::wrappers::fs;
use crate::wrappers::process::Runner;

use super::super::candidate::{display_path, Candidate, Category, Size, Target, Tier};

pub struct ProjectsScanner;

impl Scanner for ProjectsScanner {
    fn category(&self) -> Category {
        Category::Projects
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let mut out = Vec::new();
        for (info, root) in ctx.projects {
            let group = display_path(root, &ctx.home);
            ctx.note(format!("checking {group}"));
            for (rel, tier) in project_targets(info, root, ctx.runner) {
                let path = root.join(&rel);
                if fs::symlink_metadata(&path).is_err() {
                    continue;
                }
                let target = if path.is_dir() {
                    Target::dir(path)
                } else {
                    Target::file(path)
                };
                out.push(Candidate::new(
                    Category::Projects,
                    group.clone(),
                    rel.display().to_string(),
                    target,
                    Size::Unknown,
                    tier,
                ));
            }
        }
        out
    }
}

const FLUTTER: &[&str] = &[
    "build",
    ".dart_tool",
    ".flutter-plugins",
    ".flutter-plugins-dependencies",
    "ios/Flutter/ephemeral",
    "macos/Flutter/ephemeral",
    "android/build",
    "android/app/build",
    "android/.gradle",
    "ios/Pods",
    "ios/.symlinks",
    "ios/build",
];
const ANDROID: &[&str] = &["build", "app/build", ".gradle", ".dart_tool"];
const IOS: &[&str] = &["Pods", ".symlinks", "build"];
const NODE: &[&str] = &[
    "node_modules",
    ".next",
    ".nuxt",
    ".turbo",
    ".vite",
    ".parcel-cache",
    "dist",
    "build",
    ".svelte-kit",
    ".astro",
    "coverage",
];
const RUST: &[&str] = &["target"];
const RUBY: &[&str] = &["vendor/bundle", ".bundle"];
const RAILS: &[&str] = &["tmp/cache"];
const PYTHON_ROOT: &[&str] = &[".coverage", "htmlcov"];
const DJANGO: &[&str] = &["staticfiles"];
const PY_VENVS: &[&str] = &[".venv", "venv", "env"];
const PY_CACHE_DIRS: &[&str] = &[
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
];
const PY_MAX_DEPTH: usize = 10;

pub fn project_targets(
    kind: &ProjectType,
    root: &Path,
    runner: &dyn Runner,
) -> Vec<(PathBuf, Tier)> {
    let local = |list: &[&str]| -> Vec<(PathBuf, Tier)> {
        list.iter()
            .map(|r| (PathBuf::from(r), Tier::Local))
            .collect()
    };
    match kind {
        ProjectType::Flutter => local(FLUTTER),
        ProjectType::Android => local(ANDROID),
        ProjectType::Ios => local(IOS),
        ProjectType::Node { .. } => local(NODE),
        ProjectType::Rust => local(RUST),
        ProjectType::Go => {
            if root.join("go.mod").exists()
                && root.join("bin").is_dir()
                && git_ignores(runner, root, "bin")
            {
                local(&["bin"])
            } else {
                Vec::new()
            }
        }
        ProjectType::Ruby { .. } => {
            let mut v = local(RUBY);
            if root.join("config").join("application.rb").exists() {
                v.extend(local(RAILS));
                v.extend(rails_logs(root));
            }
            v
        }
        ProjectType::Python { .. } => {
            let mut v = local(PYTHON_ROOT);
            if root.join("manage.py").exists() {
                v.extend(local(DJANGO));
            }
            v.extend(PY_VENVS.iter().map(|n| (PathBuf::from(n), Tier::Global)));
            v.extend(
                python_cache_dirs(root)
                    .into_iter()
                    .map(|p| (p, Tier::Local)),
            );
            v
        }
        ProjectType::Unknown => Vec::new(),
    }
}

fn git_ignores(runner: &dyn Runner, root: &Path, rel: &str) -> bool {
    let root = root.to_string_lossy();
    runner.which("git").is_some()
        && runner
            .run("git", &["-C", &root, "check-ignore", "-q", rel], None)
            .is_success()
}

fn rails_logs(root: &Path) -> Vec<(PathBuf, Tier)> {
    let log_dir = root.join("log");
    let Ok(entries) = fs::read_dir(&log_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("log") {
            out.push((PathBuf::from("log").join(entry.file_name()), Tier::Local));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn python_cache_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_py(root, root, 0, &mut out);
    out.sort();
    out
}

fn walk_py(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > PY_MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if PY_CACHE_DIRS.contains(&name) {
            if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_path_buf());
            }
            continue;
        }
        if is_heavy_or_owned_dir(name) || PY_VENVS.contains(&name) {
            continue;
        }
        walk_py(root, &path, depth + 1, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::models::NodePm;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;

    fn labels(cands: &[Candidate]) -> Vec<String> {
        let mut v: Vec<String> = cands.iter().map(|c| c.label.clone()).collect();
        v.sort();
        v
    }

    #[test]
    fn node_python_rust_and_rails_projects_list_expected_targets() {
        let tmp = TempSandbox::new();
        let root = tmp.path().to_path_buf();
        fs::create_dir_all(&root.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(&root.join("dist")).unwrap();
        fs::write_string(&root.join("node_modules/pkg/i.js"), b"xx").unwrap();
        let projects = vec![(
            ProjectType::Node {
                manager: NodePm::Npm,
            },
            root.clone(),
        )];
        let roots = vec![root.clone()];
        let runner = FakeRunner::new(&[]);
        let found = ProjectsScanner.scan(&ctx(&roots, &projects, tmp.path(), vec![], &runner));
        assert_eq!(labels(&found), vec!["dist", "node_modules"]);
        assert!(found
            .iter()
            .all(|c| c.tier == Tier::Local && c.size == Size::Unknown));
        assert!(root.join("node_modules/pkg/i.js").exists());

        let py = TempSandbox::new();
        let py_root = py.path().to_path_buf();
        fs::create_dir_all(&py_root.join("src/pkg/__pycache__")).unwrap();
        fs::create_dir_all(&py_root.join(".pytest_cache")).unwrap();
        fs::create_dir_all(&py_root.join(".venv/lib/__pycache__")).unwrap();
        fs::create_dir_all(&py_root.join("node_modules/x/__pycache__")).unwrap();
        fs::write_string(&py_root.join(".coverage"), b"1").unwrap();
        fs::write_string(&py_root.join("manage.py"), b"").unwrap();
        fs::create_dir_all(&py_root.join("staticfiles")).unwrap();
        let py_projects = vec![(ProjectType::Python { framework: None }, py_root.clone())];
        let py_roots = vec![py_root];
        let py_found =
            ProjectsScanner.scan(&ctx(&py_roots, &py_projects, py.path(), vec![], &runner));
        assert_eq!(
            labels(&py_found),
            vec![
                ".coverage",
                ".pytest_cache",
                ".venv",
                "src/pkg/__pycache__",
                "staticfiles"
            ]
        );
        assert_eq!(
            py_found.iter().find(|c| c.label == ".venv").unwrap().tier,
            Tier::Global
        );

        let home = TempSandbox::new();
        let rust_root = home.path().join("projects/app");
        fs::create_dir_all(&rust_root.join("target")).unwrap();
        let rust_projects = vec![(ProjectType::Rust, rust_root.clone())];
        let rust_roots = vec![rust_root];
        let rust_found = ProjectsScanner.scan(&ctx(
            &rust_roots,
            &rust_projects,
            home.path(),
            vec![],
            &runner,
        ));
        assert_eq!(rust_found[0].group, "~/projects/app");
    }

    #[test]
    fn go_lists_bin_only_when_git_ignores_it_and_rails_lists_logs() {
        let tmp = TempSandbox::new();
        let root = tmp.path();
        let ok_git = FakeRunner::new(&["git"]).respond("git", RunResult::success(String::new()));
        fs::create_dir_all(&root.join("bin")).unwrap();
        fs::create_dir_all(&root.join("pkg")).unwrap();
        assert!(project_targets(&ProjectType::Go, root, &ok_git).is_empty());

        fs::write_string(&root.join("go.mod"), b"module x").unwrap();
        let targets = |runner: &FakeRunner| -> Vec<PathBuf> {
            project_targets(&ProjectType::Go, root, runner)
                .into_iter()
                .map(|(p, _)| p)
                .collect()
        };
        assert_eq!(targets(&ok_git), vec![PathBuf::from("bin")]);
        let tracked =
            FakeRunner::new(&["git"]).respond("git", RunResult::failure(1, String::new()));
        assert!(targets(&tracked).is_empty());
        assert!(targets(&FakeRunner::new(&[])).is_empty());

        fs::create_dir_all(&root.join("config")).unwrap();
        fs::write_string(&root.join("config/application.rb"), b"").unwrap();
        fs::create_dir_all(&root.join("log")).unwrap();
        fs::write_string(&root.join("log/development.log"), b"").unwrap();
        fs::write_string(&root.join("log/.keep"), b"").unwrap();
        let rails: Vec<PathBuf> =
            project_targets(&ProjectType::Ruby { rails: true }, root, &ok_git)
                .into_iter()
                .map(|(p, _)| p)
                .collect();
        assert!(rails.contains(&PathBuf::from("tmp/cache")));
        assert!(rails.contains(&PathBuf::from("log/development.log")));
        assert!(!rails.contains(&PathBuf::from("log/.keep")));
    }
}
