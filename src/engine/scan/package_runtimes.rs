use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use crate::engine::candidate::{display_path, Candidate, Category, Freed, Size, Target, Tier};
use crate::engine::models::ProjectType;
use crate::engine::scan_types::{
    child_dirs, existing, process_running, tier_unless_busy, ScanContext,
};
use crate::wrappers::json::{self, JsonVal};
use crate::wrappers::{env, fs};

use super::temp::is_protected_name;
use super::xcode::newest_versions;

const GRADLE_PROCESS: &str = "[G]radleDaemon|(^|/)[g]radle(w)?( |$)";
const KEEP_GRADLE_VERSIONS: usize = 2;

pub fn user_cache(home: &Path, name: &str) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library").join("Caches").join(name)
    } else {
        home.join(".cache").join(name)
    }
}

pub fn env_path(home: &Path, key: &str) -> Option<PathBuf> {
    env::var(key)
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .filter(|p| p.starts_with(home))
}

pub fn push_tiered(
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

pub fn dir_name(p: &Path) -> Option<String> {
    p.file_name().and_then(|n| n.to_str()).map(str::to_string)
}

pub fn gradle_candidates(ctx: &ScanContext) -> Vec<Candidate> {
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
    scan_gradle_caches(home, &gradle_home.join("caches"), &local_or_busy, &mut out);
    scan_gradle_dists(
        home,
        &gradle_home.join("wrapper").join("dists"),
        &local_or_busy,
        &mut out,
    );
    push_tiered(
        &mut out,
        home,
        "Gradle / Kotlin",
        vec![gradle_home.join("jdks"), home.join(".kotlin")],
        Tier::Global,
    );
    out
}

fn scan_gradle_caches(
    home: &Path,
    caches: &Path,
    local_or_busy: &dyn Fn() -> Tier,
    out: &mut Vec<Candidate>,
) {
    if !caches.is_dir() {
        return;
    }
    let subs = child_dirs(caches);
    if subs.is_empty() {
        out.push(Candidate::new(
            Category::PackageCaches,
            "Gradle / Kotlin",
            display_path(caches, home),
            Target::dir(caches.to_path_buf()),
            Size::Unknown,
            Tier::Global,
        ));
        return;
    }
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
            "Gradle / Kotlin",
            label,
            Target::dir(sub),
            Size::Unknown,
            tier,
        ));
    }
}

fn scan_gradle_dists(
    home: &Path,
    dists: &Path,
    local_or_busy: &dyn Fn() -> Tier,
    out: &mut Vec<Candidate>,
) {
    if !dists.is_dir() {
        return;
    }
    let subs = child_dirs(dists);
    if subs.is_empty() {
        out.push(Candidate::new(
            Category::PackageCaches,
            "Gradle / Kotlin",
            display_path(dists, home),
            Target::dir(dists.to_path_buf()),
            Size::Unknown,
            Tier::Global,
        ));
        return;
    }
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
        let is_old = gradle_dist_version(&name).is_some_and(|v| !keep_vers.iter().any(|k| k == v));
        let (label, tier) = if is_old {
            (format!("{shown} (old Gradle wrapper)"), local_or_busy())
        } else {
            (shown, Tier::Global)
        };
        out.push(Candidate::new(
            Category::PackageCaches,
            "Gradle / Kotlin",
            label,
            Target::dir(sub),
            Size::Unknown,
            tier,
        ));
    }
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

fn gradle_dist_version(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("gradle-")?;
    let ver = rest.split('-').next()?;
    is_pure_version(ver).then_some(ver)
}

pub fn rustup_candidates(ctx: &ScanContext) -> Vec<Candidate> {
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
    let text = fs::read_to_string(settings).ok()?;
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

pub fn active_pnpm_stores(ctx: &ScanContext) -> Vec<(PathBuf, PathBuf)> {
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

pub fn flutter_sdk_candidates(ctx: &ScanContext) -> Vec<Candidate> {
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
    .filter_map(|p| fs::canonicalize(&p).ok())
    .collect();
    let pinned = fvm_pins_by_version(ctx.projects);

    let mut out = Vec::new();
    let mut seen_versions: HashSet<PathBuf> = HashSet::new();
    for root in &version_roots {
        for sdk_dir in child_dirs(root) {
            let canon = fs::canonicalize_or_self(&sdk_dir);
            if !seen_versions.insert(canon.clone()) {
                continue;
            }
            let ver = dir_name(&sdk_dir).unwrap_or_default();
            let is_default =
                default_links.contains(&canon) || active_root.as_ref().is_some_and(|a| *a == canon);
            let shown = display_path(&sdk_dir, home);
            let label = match (is_default, pinned.get(&ver)) {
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

    if let Some(active_cache) = active_flutter_sdk_cache(ctx) {
        let canon_cache = fs::canonicalize_or_self(&active_cache);
        if !seen_versions.iter().any(|v| canon_cache.starts_with(v)) {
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

fn fvm_pins_by_version(projects: &[(ProjectType, PathBuf)]) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (_, root) in projects {
        let proj_name = dir_name(root).unwrap_or_else(|| root.display().to_string());
        if let Ok(text) = fs::read_to_string(&root.join(".fvmrc")) {
            if let Ok(v) = json::parse_str(&text) {
                if let Some(ver) = v.get("flutter").and_then(JsonVal::as_str) {
                    map.entry(ver.to_string())
                        .or_default()
                        .insert(proj_name.clone());
                }
            }
        }
        if let Ok(target) = fs::canonicalize(&root.join(".fvm/flutter_sdk")) {
            if let Some(ver) = dir_name(&target) {
                map.entry(ver).or_default().insert(proj_name);
            }
        }
    }
    map.into_iter()
        .map(|(k, s)| (k, s.into_iter().collect()))
        .collect()
}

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
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let cache = entry.path().join("bin").join("cache");
            if cache.exists() {
                out.push(cache);
            }
        }
    }
    let mut seen: HashSet<PathBuf> = HashSet::new();
    out.retain(|p| seen.insert(fs::canonicalize_or_self(p)));
    out.sort();
    out
}

fn active_flutter_sdk_root(ctx: &ScanContext) -> Option<PathBuf> {
    if let Some(root) = env_path(&ctx.home, "FLUTTER_ROOT") {
        if root.exists() {
            return Some(fs::canonicalize_or_self(&root));
        }
    }
    let flutter_bin = ctx.runner.which("flutter")?;
    let resolved = fs::canonicalize(Path::new(&flutter_bin)).ok()?;
    Some(resolved.parent()?.parent()?.to_path_buf())
}

fn active_flutter_sdk_cache(ctx: &ScanContext) -> Option<PathBuf> {
    let cache = active_flutter_sdk_root(ctx)?.join("bin").join("cache");
    cache.exists().then_some(cache)
}
