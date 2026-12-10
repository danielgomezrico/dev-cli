//! Global package-manager, SDK, toolchain and model caches. `Tier::Global`
//! (safe to delete, expensive to re-download) unless noted.

use std::path::{Path, PathBuf};

use super::super::candidate::{display_path, Candidate, Category, Freed, Size, Target, Tier};
use super::{existing, process_running, tier_unless_busy, ScanContext, Scanner};

pub struct PackageCachesScanner;

/// The Dart analysis server (IDEs, `dart language-server`) owns `.dartServer`.
const DART_ANALYZER_PROCESS: &str = "[a]nalysis_server|[l]anguage-server";

/// `~/Library/Caches/<name>` on macOS, `~/.cache/<name>` elsewhere.
fn user_cache(home: &Path, name: &str) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library").join("Caches").join(name)
    } else {
        home.join(".cache").join(name)
    }
}

/// `$var` when set and non-empty.
fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var(var)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
}

impl Scanner for PackageCachesScanner {
    fn category(&self) -> Category {
        Category::PackageCaches
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let home = &ctx.home;
        let mut out = Vec::new();
        let mut push_tiered = |group: &str, paths: Vec<PathBuf>, tier: Tier| {
            for p in existing(paths) {
                out.push(Candidate::new(
                    Category::PackageCaches,
                    group,
                    display_path(&p, home),
                    Target::dir(p),
                    Size::Unknown,
                    tier,
                ));
            }
        };

        let pnpm_stores = active_pnpm_stores(ctx);
        let mut node = vec![
            home.join(".npm"),
            home.join(".pnpm-store"),
            if cfg!(target_os = "macos") {
                home.join("Library").join("pnpm").join("store")
            } else {
                home.join(".local").join("share").join("pnpm").join("store")
            },
            home.join(".bun").join("install").join("cache"),
            user_cache(home, "Yarn"),
            home.join(".cache").join("yarn"),
        ];
        // Active stores are pruned below, never wiped whole.
        node.retain(|p| !pnpm_stores.iter().any(|(_, s)| s.starts_with(p)));
        push_tiered("Node (npm, pnpm, yarn, bun)", node, Tier::Global);

        let mut flutter = vec![home.join(".pub-cache")];
        flutter.extend(flutter_sdk_caches(ctx));
        push_tiered("Flutter / Dart", flutter, Tier::Global);
        let dart_server = home.join(".dartServer");
        if dart_server.exists() {
            let tier = tier_unless_busy(process_running(ctx, DART_ANALYZER_PROCESS));
            push_tiered("Flutter / Dart", vec![dart_server], tier);
        }

        push_tiered(
            "Rust (cargo)",
            vec![
                home.join(".cargo").join("registry").join("cache"),
                home.join(".cargo").join("registry").join("src"),
                home.join(".cargo").join("git").join("db"),
            ],
            Tier::Global,
        );

        let gradle_home = env_path("GRADLE_USER_HOME").unwrap_or_else(|| home.join(".gradle"));
        push_tiered(
            "Gradle / Kotlin",
            vec![
                gradle_home.join("caches"),
                gradle_home.join("wrapper").join("dists"),
                gradle_home.join("jdks"),
                home.join(".kotlin"),
            ],
            Tier::Global,
        );
        push_tiered(
            "Maven",
            vec![home.join(".m2").join("repository")],
            Tier::Global,
        );

        push_tiered(
            "Python (pip, poetry, uv, pipenv)",
            vec![
                user_cache(home, "pip"),
                user_cache(home, "pypoetry"),
                home.join(".cache").join("uv"),
                home.join(".local").join("share").join("virtualenvs"),
            ],
            Tier::Global,
        );

        push_tiered(
            "Ruby (bundler, gem)",
            vec![
                home.join(".bundle").join("cache"),
                home.join(".gem").join("cache"),
            ],
            Tier::Global,
        );

        push_tiered(
            "Swift (SwiftPM)",
            vec![user_cache(home, "org.swift.swiftpm")],
            Tier::Global,
        );
        if cfg!(target_os = "macos") {
            push_tiered(
                "CocoaPods",
                vec![home.join("Library").join("Caches").join("CocoaPods")],
                Tier::Global,
            );
            push_tiered(
                "Homebrew",
                vec![home.join("Library").join("Caches").join("Homebrew")],
                Tier::Global,
            );
        }

        push_tiered(
            "Test browsers (Playwright, Cypress)",
            vec![
                env_path("PLAYWRIGHT_BROWSERS_PATH")
                    .unwrap_or_else(|| user_cache(home, "ms-playwright")),
                user_cache(home, "Cypress"),
            ],
            Tier::Global,
        );

        let hf_home =
            env_path("HF_HOME").unwrap_or_else(|| home.join(".cache").join("huggingface"));
        push_tiered(
            "Hugging Face models",
            vec![
                env_path("HF_HUB_CACHE").unwrap_or_else(|| hf_home.join("hub")),
                hf_home.join("xet"),
            ],
            Tier::Global,
        );

        push_tiered("Go", vec![user_cache(home, "go-build")], Tier::Global);
        if ctx.runner.which("go").is_some() {
            // From home: a go.mod in the process cwd could trigger a
            // GOTOOLCHAIN download.
            let home_str = home.to_string_lossy();
            let modcache = ctx
                .runner
                .run("go", &["env", "GOMODCACHE"], Some(home_str.as_ref()));
            if modcache.is_success() && !modcache.stdout.trim().is_empty() {
                let p = PathBuf::from(modcache.stdout.trim());
                if p.exists() {
                    out.push(Candidate::new(
                        Category::PackageCaches,
                        "Go",
                        format!("{} (go clean -modcache)", display_path(&p, home)),
                        Target::action(
                            "go",
                            &["clean", "-modcache"],
                            Some(home.clone()),
                            Freed::Paths(vec![p]),
                        ),
                        Size::Unknown,
                        Tier::Global,
                    ));
                }
            }
        }

        for (dir, store) in pnpm_stores {
            // Prune drops packages no project links to. Global: it runs after
            // node_modules are deleted, so it can empty the store. Its size
            // is the whole store; freed is measured afterwards.
            out.push(Candidate::new(
                Category::PackageCaches,
                "Node (npm, pnpm, yarn, bun)",
                format!("{} (prune unreferenced)", display_path(&store, home)),
                Target::action(
                    "pnpm",
                    &["store", "prune"],
                    Some(dir),
                    Freed::Paths(vec![store]),
                ),
                Size::Unknown,
                Tier::Global,
            ));
        }

        out
    }
}

/// Existing pnpm stores with the directory that resolved each, by `pnpm
/// store path` run from home and from each scan root: pnpm keeps one store
/// per volume, and `prune` acts on the store of its working directory.
fn active_pnpm_stores(ctx: &ScanContext) -> Vec<(PathBuf, PathBuf)> {
    if ctx.runner.which("pnpm").is_none() {
        return Vec::new();
    }
    ctx.note("pnpm store path");
    let mut stores: Vec<(PathBuf, PathBuf)> = Vec::new();
    for dir in std::iter::once(&ctx.home).chain(ctx.roots.iter()) {
        let dir_str = dir.to_string_lossy();
        let res = ctx
            .runner
            .run("pnpm", &["store", "path"], Some(dir_str.as_ref()));
        let Some(line) = res.stdout.lines().last() else {
            continue;
        };
        let path = PathBuf::from(line.trim());
        if res.is_success()
            && path.is_absolute()
            && path.exists()
            && !stores.iter().any(|(_, s)| *s == path)
        {
            stores.push((dir.clone(), path));
        }
    }
    stores
}

/// Every Flutter SDK `bin/cache` worth cleaning: the active SDK (via
/// `$FLUTTER_ROOT` or `which flutter`), FVM versions, asdf/mise installs.
fn flutter_sdk_caches(ctx: &ScanContext) -> Vec<PathBuf> {
    let home = &ctx.home;
    let mut version_roots: Vec<PathBuf> = Vec::new();
    if let Ok(custom) = std::env::var("FVM_CACHE_PATH") {
        version_roots.push(PathBuf::from(custom).join("versions"));
    }
    version_roots.push(home.join("fvm").join("versions"));
    version_roots.push(home.join(".fvm").join("versions"));
    version_roots.push(home.join(".asdf").join("installs").join("flutter"));
    collect_flutter_sdk_caches(active_flutter_sdk_cache(ctx), &version_roots)
}

/// Combine an optional active SDK cache with every
/// `<version_root>/<version>/bin/cache` that exists, deduped by canonical path.
pub fn collect_flutter_sdk_caches(
    active: Option<PathBuf>,
    version_roots: &[PathBuf],
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(p) = active {
        out.push(p);
    }
    for root in version_roots {
        let entries = match std::fs::read_dir(root) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let cache = entry.path().join("bin").join("cache");
            if cache.exists() {
                out.push(cache);
            }
        }
    }
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    out.retain(|p| {
        let key = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        seen.insert(key)
    });
    out.sort();
    out
}

fn active_flutter_sdk_cache(ctx: &ScanContext) -> Option<PathBuf> {
    if let Ok(root) = std::env::var("FLUTTER_ROOT") {
        let p = PathBuf::from(root).join("bin").join("cache");
        if p.exists() {
            return Some(p);
        }
    }
    let flutter_bin = ctx.runner.which("flutter")?;
    let resolved = std::fs::canonicalize(flutter_bin).ok()?;
    let cache = resolved.parent()?.join("cache");
    cache.exists().then_some(cache)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{ctx, FakeRunner};
    use super::*;
    use crate::runner::RunResult;
    use tempfile::TempDir;

    #[test]
    fn collects_every_fvm_version_and_dedupes_active() {
        let tmp = TempDir::new().unwrap();
        let versions_root = tmp.path().join("versions");
        for v in &["3.41.5", "3.41.6", "3.44.0"] {
            std::fs::create_dir_all(versions_root.join(v).join("bin").join("cache")).unwrap();
        }
        let active = Some(versions_root.join("3.44.0").join("bin").join("cache"));
        let caches = collect_flutter_sdk_caches(active, std::slice::from_ref(&versions_root));
        assert_eq!(caches.len(), 3);
    }

    #[test]
    fn missing_version_root_is_ignored() {
        assert!(collect_flutter_sdk_caches(None, &[PathBuf::from("/nonexistent/path")]).is_empty());
    }

    #[test]
    fn active_pnpm_store_is_pruned_not_wiped_and_stale_store_is_listed() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        let active = home.join(".pnpm-store/v11");
        std::fs::create_dir_all(&active).unwrap();
        let stale = if cfg!(target_os = "macos") {
            home.join("Library/pnpm/store")
        } else {
            home.join(".local/share/pnpm/store")
        };
        std::fs::create_dir_all(&stale).unwrap();
        let runner = FakeRunner::new(&["pnpm"])
            .respond("pnpm", RunResult::success(active.display().to_string()));
        let roots: Vec<PathBuf> = vec![];
        let found = PackageCachesScanner.scan(&ctx(&roots, &[], home, vec![], &runner));
        assert!(
            !found.iter().any(|c| c.label == "~/.pnpm-store"),
            "{found:?}"
        );
        let stale_label = display_path(&stale, home);
        assert!(found
            .iter()
            .any(|c| c.label == stale_label && c.tier == Tier::Global));
        let prune = found
            .iter()
            .find(|c| c.target.command_line().as_deref() == Some("$ pnpm store prune"))
            .unwrap_or_else(|| panic!("{found:?}"));
        assert_eq!(prune.tier, Tier::Global);
        assert_eq!(prune.target.sized_paths(), vec![active.as_path()]);
    }

    #[test]
    fn each_volume_store_is_pruned_from_the_dir_that_resolved_it() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("home");
        let vol = tmp.path().join("vol");
        let (home_store, vol_store) = (home.join(".pnpm-store"), vol.join(".pnpm-store"));
        std::fs::create_dir_all(&home_store).unwrap();
        std::fs::create_dir_all(&vol_store).unwrap();
        let runner = FakeRunner::new(&["pnpm"])
            .respond_if("pnpm", "prune", RunResult::success(String::new()))
            .respond("pnpm", RunResult::success(home_store.display().to_string()));
        // FakeRunner answers by exe, so script per-cwd answers by order.
        let runner = PerCwd {
            inner: runner,
            answers: vec![
                (home.display().to_string(), home_store.display().to_string()),
                (vol.display().to_string(), vol_store.display().to_string()),
            ],
        };
        let roots = vec![vol.clone()];
        let found = PackageCachesScanner.scan(&ctx(&roots, &[], &home, vec![], &runner));
        let prunes: Vec<(Option<PathBuf>, Vec<PathBuf>)> = found
            .iter()
            .filter_map(|c| match &c.target {
                Target::Action {
                    exe,
                    cwd,
                    freed: Freed::Paths(p),
                    ..
                } if exe == "pnpm" => Some((cwd.clone(), p.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            prunes,
            vec![
                (Some(home.clone()), vec![home_store]),
                (Some(vol.clone()), vec![vol_store]),
            ]
        );
    }

    /// Answers `pnpm store path` by working directory.
    struct PerCwd {
        inner: FakeRunner,
        answers: Vec<(String, String)>,
    }

    impl crate::runner::Runner for PerCwd {
        fn run(&self, exe: &str, args: &[&str], cwd: Option<&str>) -> RunResult {
            if exe == "pnpm" && args == ["store", "path"] {
                if let Some((_, out)) = self.answers.iter().find(|(d, _)| Some(d.as_str()) == cwd) {
                    return RunResult::success(out.clone());
                }
            }
            self.inner.run(exe, args, cwd)
        }
        fn which(&self, exe: &str) -> Option<String> {
            self.inner.which(exe)
        }
    }

    #[test]
    fn dart_server_is_local_unless_the_analyzer_runs() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        std::fs::create_dir_all(home.join(".dartServer")).unwrap();
        std::fs::create_dir_all(home.join(".m2/repository")).unwrap();
        let roots: Vec<PathBuf> = vec![];
        let tier_of = |runner: &FakeRunner, label: &str| {
            PackageCachesScanner
                .scan(&ctx(&roots, &[], home, vec![], runner))
                .into_iter()
                .find(|c| c.label == label)
                .unwrap_or_else(|| panic!("{label}"))
                .tier
        };
        let idle =
            FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::failure(1, String::new()));
        let busy = FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::success("1".into()));
        assert_eq!(tier_of(&idle, "~/.dartServer"), Tier::Local);
        assert_eq!(tier_of(&busy, "~/.dartServer"), Tier::Global);
        assert_eq!(tier_of(&idle, "~/.m2/repository"), Tier::Global);
    }

    #[test]
    fn lists_existing_caches_as_global_and_go_modcache_as_action() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        std::fs::create_dir_all(home.join(".npm/_cacache")).unwrap();
        std::fs::create_dir_all(home.join(".cargo/registry/cache")).unwrap();
        std::fs::create_dir_all(home.join("go/pkg/mod")).unwrap();
        let runner = FakeRunner::new(&["go"]).respond(
            "go",
            RunResult::success(home.join("go/pkg/mod").display().to_string()),
        );
        let roots: Vec<PathBuf> = vec![];
        let c = ctx(&roots, &[], home, vec![], &runner);

        let found = PackageCachesScanner.scan(&c);

        assert!(found.iter().all(|c| c.tier == Tier::Global));
        assert!(found.iter().any(|c| c.label == "~/.npm"));
        assert!(found.iter().any(|c| c.label == "~/.cargo/registry/cache"));
        assert!(!found.iter().any(|c| c.label.contains(".pub-cache")));
        let go = found.iter().find(|c| c.group == "Go").unwrap();
        assert!(matches!(go.target, Target::Action { .. }));
        assert!(go.label.contains("go clean -modcache"));
        // Run from home, never the process cwd: a go.mod there could make
        // GOTOOLCHAIN download a toolchain.
        let home_str = home.display().to_string();
        assert_eq!(*runner.cwds.lock().unwrap(), vec![Some(home_str)]);
        let Target::Action { cwd, .. } = &go.target else {
            unreachable!()
        };
        assert_eq!(cwd.as_deref(), Some(home));
    }
}
