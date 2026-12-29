//! Global package-manager, SDK, toolchain and model caches. `Tier::Global`
//! (safe to delete, expensive to re-download) unless noted — obsolete
//! Gradle versions/transforms, Homebrew download tarballs, rustup download
//! scratch and Shorebird logs are `Tier::Local` when idle.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use super::super::candidate::{display_path, Candidate, Category, Freed, Size, Target, Tier};
use super::apps;
use super::temp::is_protected_name;
use super::xcode::newest_versions;
use crate::engine::scan_types::{
    child_dirs, existing, process_running, tier_unless_busy, ScanContext, Scanner,
};

pub struct PackageCachesScanner;

/// The Dart analysis server (IDEs, `dart language-server`) owns `.dartServer`.
const DART_ANALYZER_PROCESS: &str = "[a]nalysis_server|[l]anguage-server";
const GRADLE_PROCESS: &str = "[G]radleDaemon|(^|/)[g]radle(w)?( |$)";
const BREW_PROCESS: &str = "(^|/)[b]rew( |$)";
const KEEP_GRADLE_VERSIONS: usize = 2;

/// `~/Library/Caches/<name>` on macOS, `~/.cache/<name>` elsewhere.
fn user_cache(home: &Path, name: &str) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library").join("Caches").join(name)
    } else {
        home.join(".cache").join(name)
    }
}

/// `$var` when set, non-empty, and inside `home` (keeps scans within the
/// deletable home boundary and keeps temp-dir tests hermetic).
fn env_path(home: &Path, var: &str) -> Option<PathBuf> {
    std::env::var(var)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .filter(|p| p.starts_with(home))
}

fn push_tiered(
    out: &mut Vec<Candidate>,
    home: &Path,
    group: &str,
    paths: Vec<PathBuf>,
    tier: Tier,
) {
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
}

impl Scanner for PackageCachesScanner {
    fn category(&self) -> Category {
        Category::PackageCaches
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let home = &ctx.home;
        let mut out = Vec::new();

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
        push_tiered(
            &mut out,
            home,
            "Node (npm, pnpm, yarn, bun)",
            node,
            Tier::Global,
        );

        // Flutter / Dart: pub-cache, full FVM/asdf/mise SDK versions,
        // standalone active SDK bin/cache, Shorebird caches/logs, .dartServer.
        push_tiered(
            &mut out,
            home,
            "Flutter / Dart",
            vec![home.join(".pub-cache")],
            Tier::Global,
        );
        out.extend(flutter_sdk_candidates(ctx));
        let shorebird = env_path(home, "SHOREBIRD_HOME").unwrap_or_else(|| home.join(".shorebird"));
        push_tiered(
            &mut out,
            home,
            "Flutter / Dart",
            vec![shorebird.join("bin").join("cache")],
            Tier::Global,
        );
        push_tiered(
            &mut out,
            home,
            "Flutter / Dart",
            vec![shorebird.join("logs")],
            Tier::Local,
        );
        let dart_server = home.join(".dartServer");
        if dart_server.exists() {
            let tier = tier_unless_busy(process_running(ctx, DART_ANALYZER_PROCESS));
            push_tiered(&mut out, home, "Flutter / Dart", vec![dart_server], tier);
        }

        // Rust: cargo caches + rustup downloads/tmp + installed toolchains.
        push_tiered(
            &mut out,
            home,
            "Rust (cargo)",
            vec![
                home.join(".cargo").join("registry").join("cache"),
                home.join(".cargo").join("registry").join("src"),
                home.join(".cargo").join("git").join("db"),
            ],
            Tier::Global,
        );
        out.extend(rustup_candidates(ctx));

        // Gradle / Kotlin: split obsolete Gradle versions & transforms to Local.
        out.extend(gradle_candidates(ctx));
        push_tiered(
            &mut out,
            home,
            "Maven",
            vec![home.join(".m2").join("repository")],
            Tier::Global,
        );

        // Python: package caches + uv managed Pythons & tools.
        let mut py = vec![
            user_cache(home, "pip"),
            home.join(".cache").join("pip"),
            user_cache(home, "pypoetry"),
            home.join(".cache").join("pypoetry"),
            home.join(".cache").join("uv"),
            home.join(".local").join("share").join("virtualenvs"),
        ];
        dedup_paths(&mut py);
        push_tiered(
            &mut out,
            home,
            "Python (pip, poetry, uv, pipenv)",
            py,
            Tier::Global,
        );
        let uv_py = env_path(home, "UV_PYTHON_INSTALL_DIR")
            .unwrap_or_else(|| home.join(".local/share/uv/python"));
        for d in child_dirs(&uv_py) {
            out.push(Candidate::new(
                Category::PackageCaches,
                "Python (pip, poetry, uv, pipenv)",
                format!("{} (uv managed Python)", display_path(&d, home)),
                Target::dir(d),
                Size::Unknown,
                Tier::Global,
            ));
        }
        let uv_tools =
            env_path(home, "UV_TOOL_DIR").unwrap_or_else(|| home.join(".local/share/uv/tools"));
        for d in child_dirs(&uv_tools) {
            out.push(Candidate::new(
                Category::PackageCaches,
                "Python (pip, poetry, uv, pipenv)",
                format!("{} (uv tool env)", display_path(&d, home)),
                Target::dir(d),
                Size::Unknown,
                Tier::Global,
            ));
        }

        push_tiered(
            &mut out,
            home,
            "Ruby (bundler, gem)",
            vec![
                home.join(".bundle").join("cache"),
                home.join(".gem").join("cache"),
            ],
            Tier::Global,
        );

        push_tiered(
            &mut out,
            home,
            "Swift (SwiftPM)",
            vec![user_cache(home, "org.swift.swiftpm")],
            Tier::Global,
        );
        if cfg!(target_os = "macos") {
            push_tiered(
                &mut out,
                home,
                "CocoaPods",
                vec![home.join("Library").join("Caches").join("CocoaPods")],
                Tier::Global,
            );
            let brew_cache = home.join("Library").join("Caches").join("Homebrew");
            if brew_cache.exists() {
                let tier = tier_unless_busy(process_running(ctx, BREW_PROCESS));
                push_tiered(&mut out, home, "Homebrew", vec![brew_cache], tier);
            }
        }

        let mut browsers = vec![
            env_path(home, "PLAYWRIGHT_BROWSERS_PATH")
                .unwrap_or_else(|| user_cache(home, "ms-playwright")),
            home.join(".cache").join("ms-playwright"),
            env_path(home, "PUPPETEER_CACHE_DIR")
                .unwrap_or_else(|| home.join(".cache").join("puppeteer")),
            user_cache(home, "puppeteer"),
            user_cache(home, "Cypress"),
        ];
        dedup_paths(&mut browsers);
        push_tiered(
            &mut out,
            home,
            "Test browsers (Playwright, Puppeteer, Cypress)",
            browsers,
            Tier::Global,
        );

        let hf_home =
            env_path(home, "HF_HOME").unwrap_or_else(|| home.join(".cache").join("huggingface"));
        push_tiered(
            &mut out,
            home,
            "Hugging Face models",
            vec![
                env_path(home, "HF_HUB_CACHE").unwrap_or_else(|| hf_home.join("hub")),
                hf_home.join("xet"),
            ],
            Tier::Global,
        );
        let rembg = env_path(home, "U2NET_HOME").unwrap_or_else(|| home.join(".rembg"));
        push_tiered(&mut out, home, "AI / ML models", vec![rembg], Tier::Global);
        push_tiered(
            &mut out,
            home,
            "Firebase",
            vec![home.join(".cache").join("firebase")],
            Tier::Global,
        );

        let mut go_caches = vec![user_cache(home, "go-build"), home.join(".cache/go-build")];
        dedup_paths(&mut go_caches);
        push_tiered(&mut out, home, "Go", go_caches, Tier::Global);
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

        // Catch-all for any unclaimed ~/.cache/<tool> directory (e.g.
        // ~/.cache/hottest, ~/.cache/build-landing-scrolable), skipping
        // dev's own cache and directories owned by other scanners.
        out.extend(unclaimed_xdg_caches(home, &out));

        out
    }
}

fn dedup_paths(paths: &mut Vec<PathBuf>) {
    let mut seen = HashSet::new();
    paths.retain(|p| seen.insert(p.clone()));
}

/// Unclaimed direct child directories of `~/.cache`.
fn unclaimed_xdg_caches(home: &Path, existing_cands: &[Candidate]) -> Vec<Candidate> {
    let cache_root = home.join(".cache");
    let claimed: Vec<PathBuf> = existing_cands
        .iter()
        .flat_map(|c| c.target.sized_paths().into_iter().map(Path::to_path_buf))
        .collect();
    let mut out = Vec::new();
    for dir in child_dirs(&cache_root) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == "dev"
            || name.starts_with('.')
            || is_protected_name(name)
            || matches!(name, "codex-runtimes" | "JetBrains")
            || apps::owns_xdg_cache_name(name)
        {
            continue;
        }
        if claimed
            .iter()
            .any(|c| c.starts_with(&dir) || dir.starts_with(c))
        {
            continue;
        }
        out.push(Candidate::new(
            Category::PackageCaches,
            "Other caches (~/.cache)",
            display_path(&dir, home),
            Target::dir(dir),
            Size::Unknown,
            Tier::Global,
        ));
    }
    out
}

/// Gradle caches & wrapper distributions: obsolete Gradle versions, superseded
/// `transforms-<N>` dirs and `build-cache-*` are `Tier::Local` (unless Gradle
/// is busy); active `modules-2`, `jars-*`, current versions and `jdks` stay `Global`.
fn gradle_candidates(ctx: &ScanContext) -> Vec<Candidate> {
    let home = &ctx.home;
    let gradle_home = env_path(home, "GRADLE_USER_HOME").unwrap_or_else(|| home.join(".gradle"));
    let busy_checked = std::cell::Cell::new(None);
    let local_or_busy = || -> Tier {
        let b = busy_checked.get().unwrap_or_else(|| {
            let r = process_running(ctx, GRADLE_PROCESS);
            busy_checked.set(Some(r));
            r
        });
        tier_unless_busy(b)
    };
    let mut out = Vec::new();
    let group = "Gradle / Kotlin";

    let caches = gradle_home.join("caches");
    if caches.is_dir() {
        let subs = child_dirs(&caches);
        if subs.is_empty() {
            out.push(Candidate::new(
                Category::PackageCaches,
                group,
                display_path(&caches, home),
                Target::dir(caches),
                Size::Unknown,
                Tier::Global,
            ));
        } else {
            let ver_names: Vec<String> = subs
                .iter()
                .filter_map(|p| dir_name(p))
                .filter(|n| is_pure_version(n))
                .collect();
            let keep_vers = newest_versions(&ver_names, KEEP_GRADLE_VERSIONS);
            let max_transforms = subs
                .iter()
                .filter_map(|p| dir_name(p))
                .filter_map(|n| n.strip_prefix("transforms-")?.parse::<u32>().ok())
                .max();
            for sub in subs {
                let Some(name) = dir_name(&sub) else {
                    continue;
                };
                if name == "journal-1" || is_protected_name(&name) {
                    continue;
                }
                let shown = display_path(&sub, home);
                let (label, tier) = if is_pure_version(&name) && !keep_vers.contains(&name) {
                    (format!("{shown} (old Gradle cache)"), local_or_busy())
                } else if let Some(n) = name
                    .strip_prefix("transforms-")
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    if max_transforms.is_some_and(|m| n < m) {
                        (format!("{shown} (superseded transforms)"), local_or_busy())
                    } else {
                        (shown, Tier::Global)
                    }
                } else if name.starts_with("build-cache-") {
                    (shown, local_or_busy())
                } else {
                    (shown, Tier::Global)
                };
                out.push(Candidate::new(
                    Category::PackageCaches,
                    group,
                    label,
                    Target::dir(sub),
                    Size::Unknown,
                    tier,
                ));
            }
        }
    }

    let dists = gradle_home.join("wrapper").join("dists");
    if dists.is_dir() {
        let subs = child_dirs(&dists);
        if subs.is_empty() {
            out.push(Candidate::new(
                Category::PackageCaches,
                group,
                display_path(&dists, home),
                Target::dir(dists),
                Size::Unknown,
                Tier::Global,
            ));
        } else {
            let ver_keys: Vec<String> = subs
                .iter()
                .filter_map(|p| dir_name(p))
                .filter_map(|n| gradle_dist_version(&n).map(str::to_string))
                .collect();
            let keep_vers = newest_versions(&ver_keys, KEEP_GRADLE_VERSIONS);
            for sub in subs {
                let Some(name) = dir_name(&sub) else {
                    continue;
                };
                let shown = display_path(&sub, home);
                let is_old =
                    gradle_dist_version(&name).is_some_and(|v| !keep_vers.iter().any(|k| k == v));
                let (label, tier) = if is_old {
                    (format!("{shown} (old Gradle wrapper)"), local_or_busy())
                } else {
                    (shown, Tier::Global)
                };
                out.push(Candidate::new(
                    Category::PackageCaches,
                    group,
                    label,
                    Target::dir(sub),
                    Size::Unknown,
                    tier,
                ));
            }
        }
    }

    for p in existing(vec![gradle_home.join("jdks"), home.join(".kotlin")]) {
        out.push(Candidate::new(
            Category::PackageCaches,
            group,
            display_path(&p, home),
            Target::dir(p),
            Size::Unknown,
            Tier::Global,
        ));
    }
    out
}

fn dir_name(p: &Path) -> Option<String> {
    p.file_name().and_then(|n| n.to_str()).map(str::to_string)
}

fn is_pure_version(name: &str) -> bool {
    let mut parts = name.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    !first.is_empty()
        && first.chars().all(|c| c.is_ascii_digit())
        && name.contains('.')
        && parts.all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// `"gradle-8.10.2-all"` -> `Some("8.10.2")`.
fn gradle_dist_version(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("gradle-")?;
    let ver = rest.split('-').next()?;
    is_pure_version(ver).then_some(ver)
}

/// `~/.rustup/downloads`, `~/.rustup/tmp` (`Local`), and `~/.rustup/toolchains/*`
/// (`Global`, with the active default toolchain held).
fn rustup_candidates(ctx: &ScanContext) -> Vec<Candidate> {
    let home = &ctx.home;
    let rustup_home = env_path(home, "RUSTUP_HOME").unwrap_or_else(|| home.join(".rustup"));
    if !rustup_home.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for scratch in ["downloads", "tmp"] {
        let p = rustup_home.join(scratch);
        if p.is_dir() {
            out.push(Candidate::new(
                Category::PackageCaches,
                "Rust (cargo)",
                display_path(&p, home),
                Target::dir(p),
                Size::Unknown,
                Tier::Local,
            ));
        }
    }
    let default_tc = parse_rustup_default(&rustup_home.join("settings.toml"));
    let has_rustup = ctx.runner.which("rustup").is_some();
    for dir in child_dirs(&rustup_home.join("toolchains")) {
        let Some(name) = dir_name(&dir) else {
            continue;
        };
        let is_default = default_tc.as_deref().is_some_and(|d| d == name);
        let label = if is_default {
            format!("{} (default toolchain)", display_path(&dir, home))
        } else {
            format!("{} (toolchain)", display_path(&dir, home))
        };
        let target = if has_rustup {
            Target::action(
                "rustup",
                &["toolchain", "uninstall", &name],
                None,
                Freed::Paths(vec![dir]),
            )
        } else {
            Target::dir(dir)
        };
        let cand = Candidate::new(
            Category::PackageCaches,
            "Rust (cargo)",
            label,
            target,
            Size::Unknown,
            Tier::Global,
        );
        out.push(if is_default {
            cand.with_hold("active default Rust toolchain")
        } else {
            cand
        });
    }
    out
}

fn parse_rustup_default(settings: &Path) -> Option<String> {
    let text = std::fs::read_to_string(settings).ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rhs) = trimmed.strip_prefix("default_toolchain") {
            let val = rhs.split_once('=')?.1.trim().trim_matches('"').trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

/// Active pnpm stores with the directory that resolved each.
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

/// Full FVM / asdf / mise Flutter SDK version directories (with active default
/// and project `.fvmrc` annotations), plus `bin/cache` for any standalone
/// Flutter SDK outside those version managers.
fn flutter_sdk_candidates(ctx: &ScanContext) -> Vec<Candidate> {
    let home = &ctx.home;
    let mut version_roots: Vec<PathBuf> = Vec::new();
    if let Some(custom) = env_path(home, "FVM_CACHE_PATH") {
        version_roots.push(custom.join("versions"));
    }
    version_roots.push(home.join("fvm").join("versions"));
    version_roots.push(home.join(".fvm").join("versions"));
    version_roots.push(home.join(".asdf").join("installs").join("flutter"));
    version_roots.push(home.join(".local/share/mise/installs/flutter"));

    let active_root = active_flutter_sdk_root(ctx);
    let default_links: Vec<PathBuf> = [
        home.join("fvm/default"),
        home.join(".fvm/default"),
        env_path(home, "FVM_CACHE_PATH")
            .map(|p| p.join("default"))
            .unwrap_or_default(),
    ]
    .into_iter()
    .filter(|p| !p.as_os_str().is_empty())
    .filter_map(|p| std::fs::canonicalize(p).ok())
    .collect();
    let pinned = fvm_pins_by_version(ctx.projects);

    let mut out = Vec::new();
    let mut seen_versions: HashSet<PathBuf> = HashSet::new();
    for root in &version_roots {
        for sdk_dir in child_dirs(root) {
            let canon = std::fs::canonicalize(&sdk_dir).unwrap_or_else(|_| sdk_dir.clone());
            if !seen_versions.insert(canon.clone()) {
                continue;
            }
            let ver = dir_name(&sdk_dir).unwrap_or_default();
            let is_default =
                default_links.contains(&canon) || active_root.as_ref().is_some_and(|a| *a == canon);
            let users = pinned.get(&ver);
            let shown = display_path(&sdk_dir, home);
            let label = match (is_default, users) {
                (true, Some(ps)) => format!("{shown} (default · used by {})", ps.join(", ")),
                (true, None) => format!("{shown} (default Flutter SDK)"),
                (false, Some(ps)) => format!("{shown} (used by {})", ps.join(", ")),
                (false, None) => format!("{shown} (Flutter SDK)"),
            };
            let cand = Candidate::new(
                Category::PackageCaches,
                "Flutter / Dart",
                label,
                Target::dir(sdk_dir),
                Size::Unknown,
                Tier::Global,
            );
            out.push(if is_default {
                cand.with_hold("active default Flutter SDK")
            } else {
                cand
            });
        }
    }

    // Standalone Flutter SDK outside version managers: only wipe bin/cache.
    if let Some(active_cache) = active_flutter_sdk_cache(ctx) {
        let canon_cache =
            std::fs::canonicalize(&active_cache).unwrap_or_else(|_| active_cache.clone());
        let covered = seen_versions.iter().any(|v| canon_cache.starts_with(v));
        if !covered {
            out.push(Candidate::new(
                Category::PackageCaches,
                "Flutter / Dart",
                display_path(&active_cache, home),
                Target::dir(active_cache),
                Size::Unknown,
                Tier::Global,
            ));
        }
    }
    out
}

/// FVM version name → project names that pin it (`.fvmrc` or `.fvm/flutter_sdk`).
fn fvm_pins_by_version(
    projects: &[(crate::engine::models::ProjectType, PathBuf)],
) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (_, root) in projects {
        let proj_name = dir_name(root).unwrap_or_else(|| root.display().to_string());
        if let Ok(text) = std::fs::read_to_string(root.join(".fvmrc")) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(ver) = v.get("flutter").and_then(|f| f.as_str()) {
                    map.entry(ver.to_string())
                        .or_default()
                        .insert(proj_name.clone());
                }
            }
        }
        if let Ok(target) = std::fs::canonicalize(root.join(".fvm/flutter_sdk")) {
            if let Some(ver) = dir_name(&target) {
                map.entry(ver).or_default().insert(proj_name);
            }
        }
    }
    map.into_iter()
        .map(|(k, s)| (k, s.into_iter().collect()))
        .collect()
}

/// Combine an optional active SDK cache with every
/// `<version_root>/<version>/bin/cache` that exists, deduped by canonical path.
#[cfg(test)]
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
    let mut seen: HashSet<PathBuf> = HashSet::new();
    out.retain(|p| {
        let key = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        seen.insert(key)
    });
    out.sort();
    out
}

fn active_flutter_sdk_root(ctx: &ScanContext) -> Option<PathBuf> {
    if let Some(root) = env_path(&ctx.home, "FLUTTER_ROOT") {
        if root.exists() {
            return std::fs::canonicalize(&root).ok().or(Some(root));
        }
    }
    let flutter_bin = ctx.runner.which("flutter")?;
    let resolved = std::fs::canonicalize(flutter_bin).ok()?;
    Some(resolved.parent()?.parent()?.to_path_buf())
}

fn active_flutter_sdk_cache(ctx: &ScanContext) -> Option<PathBuf> {
    let cache = active_flutter_sdk_root(ctx)?.join("bin").join("cache");
    cache.exists().then_some(cache)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::models::ProjectType;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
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

    struct PerCwd {
        inner: FakeRunner,
        answers: Vec<(String, String)>,
    }

    impl crate::wrappers::process::Runner for PerCwd {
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
        let home_str = home.display().to_string();
        assert_eq!(*runner.cwds.lock().unwrap(), vec![Some(home_str)]);
        let Target::Action { cwd, .. } = &go.target else {
            unreachable!()
        };
        assert_eq!(cwd.as_deref(), Some(home));
    }

    #[test]
    fn scans_fvm_sdks_shorebird_rustup_uv_puppeteer_rembg_firebase_gradle_and_xdg_cache() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        // FVM versions + default symlink + pinned project
        for v in ["3.44.2", "3.50.3", "3.50.4"] {
            std::fs::create_dir_all(home.join("fvm/versions").join(v).join("bin/cache")).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(home.join("fvm/versions/3.50.4"), home.join("fvm/default"))
            .unwrap();
        let proj = home.join("projects/med");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(proj.join(".fvmrc"), r#"{"flutter":"3.50.3"}"#).unwrap();

        // Shorebird, rustup, uv Pythons, puppeteer, rembg, firebase, other ~/.cache
        std::fs::create_dir_all(home.join(".shorebird/bin/cache/flutter")).unwrap();
        std::fs::create_dir_all(home.join(".shorebird/logs")).unwrap();
        std::fs::create_dir_all(home.join(".rustup/downloads")).unwrap();
        std::fs::create_dir_all(home.join(".rustup/toolchains/stable-aarch64-apple-darwin"))
            .unwrap();
        std::fs::create_dir_all(home.join(".rustup/toolchains/nightly-2025-10-01")).unwrap();
        std::fs::write(
            home.join(".rustup/settings.toml"),
            "default_toolchain = \"stable-aarch64-apple-darwin\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(home.join(".local/share/uv/python/cpython-3.13.1")).unwrap();
        std::fs::create_dir_all(home.join(".cache/puppeteer")).unwrap();
        std::fs::create_dir_all(home.join(".cache/firebase")).unwrap();
        std::fs::create_dir_all(home.join(".cache/hottest")).unwrap();
        std::fs::create_dir_all(home.join(".cache/build-landing-scrolable")).unwrap();
        std::fs::create_dir_all(home.join(".cache/dev")).unwrap();
        std::fs::create_dir_all(home.join(".rembg")).unwrap();

        // Gradle old vs new versions & transforms
        for d in [
            ".gradle/caches/8.4",
            ".gradle/caches/8.9",
            ".gradle/caches/8.10.2",
            ".gradle/caches/transforms-3",
            ".gradle/caches/transforms-4",
            ".gradle/caches/modules-2",
            ".gradle/wrapper/dists/gradle-8.4-all",
            ".gradle/wrapper/dists/gradle-8.9-all",
            ".gradle/wrapper/dists/gradle-8.10.2-all",
        ] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }

        let idle = FakeRunner::new(&["pgrep", "rustup"])
            .respond("pgrep", RunResult::failure(1, String::new()));
        let projects = vec![(ProjectType::Flutter, proj.clone())];
        let roots = vec![proj];
        let found = PackageCachesScanner.scan(&ctx(&roots, &projects, home, vec![], &idle));

        let by = |needle: &str| {
            found
                .iter()
                .find(|c| c.label.contains(needle))
                .unwrap_or_else(|| panic!("missing {needle} in {found:?}"))
        };

        assert!(by("fvm/versions/3.50.3").label.contains("used by med"));
        #[cfg(unix)]
        assert!(by("fvm/versions/3.50.4").hold.is_some());
        assert_eq!(by(".shorebird/bin/cache").tier, Tier::Global);
        assert_eq!(by(".shorebird/logs").tier, Tier::Local);
        assert_eq!(by(".rustup/downloads").tier, Tier::Local);
        assert!(by("stable-aarch64-apple-darwin").hold.is_some());
        assert!(by("nightly-2025-10-01").hold.is_none());
        assert_eq!(by("cpython-3.13.1").tier, Tier::Global);
        assert_eq!(by(".cache/puppeteer").tier, Tier::Global);
        assert_eq!(by(".cache/firebase").tier, Tier::Global);
        assert_eq!(by(".rembg").tier, Tier::Global);
        assert_eq!(by(".cache/hottest").group, "Other caches (~/.cache)");
        assert_eq!(
            by(".cache/build-landing-scrolable").group,
            "Other caches (~/.cache)"
        );
        assert!(!found.iter().any(|c| c.label == "~/.cache/dev"));

        assert_eq!(by(".gradle/caches/8.4").tier, Tier::Local);
        assert_eq!(by(".gradle/caches/8.10.2").tier, Tier::Global);
        assert_eq!(by("transforms-3").tier, Tier::Local);
        assert_eq!(by("transforms-4").tier, Tier::Global);
        assert_eq!(by("modules-2").tier, Tier::Global);
        assert_eq!(by("gradle-8.4-all").tier, Tier::Local);
        assert_eq!(by("gradle-8.10.2-all").tier, Tier::Global);
    }
}
