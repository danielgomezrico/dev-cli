use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::super::candidate::{display_path, Candidate, Category, Freed, Size, Target, Tier};
use super::apps;
use super::code_indexes::home_index_dirs;
#[cfg(test)]
pub use super::package_runtimes::collect_flutter_sdk_caches;
use super::package_runtimes::{
    active_pnpm_stores, env_path, flutter_sdk_candidates, gradle_candidates, push_tiered,
    rustup_candidates, user_cache,
};
use super::temp::is_protected_name;
use crate::engine::scan_types::{
    child_dirs, process_running, tier_unless_busy, ScanContext, Scanner,
};

pub struct PackageCachesScanner;

const DART_ANALYZER_PROCESS: &str = "[a]nalysis_server|[l]anguage-server";
const BREW_PROCESS: &str = "(^|/)[b]rew( |$)";

impl Scanner for PackageCachesScanner {
    fn category(&self) -> Category {
        Category::PackageCaches
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let mut out = Vec::new();
        let pnpm_stores = active_pnpm_stores(ctx);
        scan_node_and_flutter(ctx, &pnpm_stores, &mut out);
        scan_rust_jvm_and_python(ctx, &mut out);
        scan_ruby_swift_and_browsers(ctx, &mut out);
        scan_models_and_go(ctx, &mut out);
        for (dir, store) in pnpm_stores {
            out.push(Candidate::new(
                Category::PackageCaches,
                "Node (npm, pnpm, yarn, bun)",
                format!("{} (prune unreferenced)", display_path(&store, &ctx.home)),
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
        out.extend(unclaimed_xdg_caches(&ctx.home, &out));
        out
    }
}

fn scan_node_and_flutter(
    ctx: &ScanContext,
    pnpm_stores: &[(PathBuf, PathBuf)],
    out: &mut Vec<Candidate>,
) {
    let home = &ctx.home;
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
    node.retain(|p| !pnpm_stores.iter().any(|(_, s)| s.starts_with(p)));
    push_tiered(out, home, "Node (npm, pnpm, yarn, bun)", node, Tier::Global);

    push_tiered(
        out,
        home,
        "Flutter / Dart",
        vec![home.join(".pub-cache")],
        Tier::Global,
    );
    out.extend(flutter_sdk_candidates(ctx));
    let shorebird = env_path(home, "SHOREBIRD_HOME").unwrap_or_else(|| home.join(".shorebird"));
    push_tiered(
        out,
        home,
        "Flutter / Dart",
        vec![shorebird.join("bin").join("cache")],
        Tier::Global,
    );
    push_tiered(
        out,
        home,
        "Flutter / Dart",
        vec![shorebird.join("logs")],
        Tier::Local,
    );
    let dart_server = home.join(".dartServer");
    if dart_server.exists() {
        let tier = tier_unless_busy(process_running(ctx, DART_ANALYZER_PROCESS));
        push_tiered(out, home, "Flutter / Dart", vec![dart_server], tier);
    }
}

fn scan_rust_jvm_and_python(ctx: &ScanContext, out: &mut Vec<Candidate>) {
    let home = &ctx.home;
    push_tiered(
        out,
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
    out.extend(gradle_candidates(ctx));
    push_tiered(
        out,
        home,
        "Maven",
        vec![home.join(".m2").join("repository")],
        Tier::Global,
    );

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
        out,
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
}

fn scan_ruby_swift_and_browsers(ctx: &ScanContext, out: &mut Vec<Candidate>) {
    let home = &ctx.home;
    push_tiered(
        out,
        home,
        "Ruby (bundler, gem)",
        vec![
            home.join(".bundle").join("cache"),
            home.join(".gem").join("cache"),
        ],
        Tier::Global,
    );
    push_tiered(
        out,
        home,
        "Swift (SwiftPM)",
        vec![user_cache(home, "org.swift.swiftpm")],
        Tier::Global,
    );
    if cfg!(target_os = "macos") {
        push_tiered(
            out,
            home,
            "CocoaPods",
            vec![home.join("Library").join("Caches").join("CocoaPods")],
            Tier::Global,
        );
        let brew_cache = home.join("Library").join("Caches").join("Homebrew");
        if brew_cache.exists() {
            let tier = tier_unless_busy(process_running(ctx, BREW_PROCESS));
            push_tiered(out, home, "Homebrew", vec![brew_cache], tier);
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
        out,
        home,
        "Test browsers (Playwright, Puppeteer, Cypress)",
        browsers,
        Tier::Global,
    );
}

fn scan_models_and_go(ctx: &ScanContext, out: &mut Vec<Candidate>) {
    let home = &ctx.home;
    let hf_home =
        env_path(home, "HF_HOME").unwrap_or_else(|| home.join(".cache").join("huggingface"));
    push_tiered(
        out,
        home,
        "Hugging Face models",
        vec![
            env_path(home, "HF_HUB_CACHE").unwrap_or_else(|| hf_home.join("hub")),
            hf_home.join("xet"),
        ],
        Tier::Global,
    );
    let rembg = env_path(home, "U2NET_HOME").unwrap_or_else(|| home.join(".rembg"));
    push_tiered(out, home, "AI / ML models", vec![rembg], Tier::Global);
    push_tiered(
        out,
        home,
        "Firebase",
        vec![home.join(".cache").join("firebase")],
        Tier::Global,
    );
    push_tiered(
        out,
        home,
        "Code search indexes",
        home_index_dirs(home),
        Tier::Global,
    );

    let mut go_caches = vec![user_cache(home, "go-build"), home.join(".cache/go-build")];
    dedup_paths(&mut go_caches);
    push_tiered(out, home, "Go", go_caches, Tier::Global);
    if ctx.runner.which("go").is_some() {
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
}

fn dedup_paths(paths: &mut Vec<PathBuf>) {
    let mut seen = HashSet::new();
    paths.retain(|p| seen.insert(p.clone()));
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::models::ProjectType;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::fs;
    use crate::wrappers::process::{RunResult, Runner};
    use crate::wrappers::test_support::TempSandbox;

    #[test]
    fn collects_fvm_caches_and_prunes_active_pnpm_stores_per_volume() {
        let tmp = TempSandbox::new();
        let versions_root = tmp.path().join("versions");
        for v in &["3.41.5", "3.41.6", "3.44.0"] {
            fs::create_dir_all(&versions_root.join(v).join("bin/cache")).unwrap();
        }
        let active = Some(versions_root.join("3.44.0/bin/cache"));
        assert_eq!(
            collect_flutter_sdk_caches(active, std::slice::from_ref(&versions_root)).len(),
            3
        );
        assert!(collect_flutter_sdk_caches(None, &[PathBuf::from("/nonexistent/path")]).is_empty());

        let ptmp = TempSandbox::new();
        let home = ptmp.path();
        let active_store = home.join(".pnpm-store/v11");
        fs::create_dir_all(&active_store).unwrap();
        let stale = if cfg!(target_os = "macos") {
            home.join("Library/pnpm/store")
        } else {
            home.join(".local/share/pnpm/store")
        };
        fs::create_dir_all(&stale).unwrap();
        let runner = FakeRunner::new(&["pnpm"]).respond(
            "pnpm",
            RunResult::success(active_store.display().to_string()),
        );
        let roots: Vec<PathBuf> = vec![];
        let found = PackageCachesScanner.scan(&ctx(&roots, &[], home, vec![], &runner));
        assert!(!found.iter().any(|c| c.label == "~/.pnpm-store"));
        let prune = found
            .iter()
            .find(|c| c.target.command_line().as_deref() == Some("$ pnpm store prune"))
            .unwrap();
        assert_eq!(prune.target.sized_paths(), vec![active_store.as_path()]);

        struct PerCwd {
            inner: FakeRunner,
            answers: Vec<(String, String)>,
        }
        impl Runner for PerCwd {
            fn run(&self, exe: &str, args: &[&str], cwd: Option<&str>) -> RunResult {
                if exe == "pnpm" && args == ["store", "path"] {
                    if let Some((_, out)) =
                        self.answers.iter().find(|(d, _)| Some(d.as_str()) == cwd)
                    {
                        return RunResult::success(out.clone());
                    }
                }
                self.inner.run(exe, args, cwd)
            }
            fn which(&self, exe: &str) -> Option<String> {
                self.inner.which(exe)
            }
        }
        let vtmp = TempSandbox::new();
        let (vhome, vol) = (vtmp.path().join("home"), vtmp.path().join("vol"));
        let (hs, vs) = (vhome.join(".pnpm-store"), vol.join(".pnpm-store"));
        fs::create_dir_all(&hs).unwrap();
        fs::create_dir_all(&vs).unwrap();
        let per_cwd = PerCwd {
            inner: FakeRunner::new(&["pnpm"]),
            answers: vec![
                (vhome.display().to_string(), hs.display().to_string()),
                (vol.display().to_string(), vs.display().to_string()),
            ],
        };
        let vfound = PackageCachesScanner.scan(&ctx(
            std::slice::from_ref(&vol),
            &[],
            &vhome,
            vec![],
            &per_cwd,
        ));
        assert_eq!(
            vfound
                .iter()
                .filter(|c| c.target.command_line().as_deref() == Some("$ pnpm store prune"))
                .count(),
            2
        );
    }

    #[test]
    fn dart_server_go_modcache_fvm_rustup_uv_gradle_and_xdg_caches() {
        let dtmp = TempSandbox::new();
        fs::create_dir_all(&dtmp.path().join(".dartServer")).unwrap();
        fs::create_dir_all(&dtmp.path().join("go/pkg/mod")).unwrap();
        let idle_go = FakeRunner::new(&["pgrep", "go"])
            .respond("pgrep", RunResult::failure(1, String::new()))
            .respond(
                "go",
                RunResult::success(dtmp.path().join("go/pkg/mod").display().to_string()),
            );
        let empty_roots: Vec<PathBuf> = vec![];
        let dfound =
            PackageCachesScanner.scan(&ctx(&empty_roots, &[], dtmp.path(), vec![], &idle_go));
        assert_eq!(
            dfound
                .iter()
                .find(|c| c.label == "~/.dartServer")
                .unwrap()
                .tier,
            Tier::Local
        );
        assert!(dfound
            .iter()
            .any(|c| c.group == "Go" && c.label.contains("go clean -modcache")));

        let tmp = TempSandbox::new();
        let home = tmp.path();
        for v in ["3.44.2", "3.50.3", "3.50.4"] {
            fs::create_dir_all(&home.join("fvm/versions").join(v).join("bin/cache")).unwrap();
        }
        #[cfg(unix)]
        fs::unix_symlink(&home.join("fvm/versions/3.50.4"), &home.join("fvm/default")).unwrap();
        let proj = home.join("projects/med");
        fs::create_dir_all(&proj).unwrap();
        fs::write_string(&proj.join(".fvmrc"), r#"{"flutter":"3.50.3"}"#).unwrap();

        for d in [
            ".shorebird/bin/cache/flutter",
            ".shorebird/logs",
            ".rustup/downloads",
            ".rustup/toolchains/stable-aarch64-apple-darwin",
            ".rustup/toolchains/nightly-2025-10-01",
            ".local/share/uv/python/cpython-3.13.1",
            ".cache/puppeteer",
            ".cache/firebase",
            ".cache/hottest",
            ".cache/dev",
            ".rembg",
            ".gradle/caches/8.4",
            ".gradle/caches/8.9",
            ".gradle/caches/8.10.2",
            ".gradle/caches/transforms-3",
            ".gradle/caches/transforms-4",
            ".gradle/wrapper/dists/gradle-8.4-all",
            ".gradle/wrapper/dists/gradle-8.9-all",
            ".gradle/wrapper/dists/gradle-8.10.2-all",
        ] {
            fs::create_dir_all(&home.join(d)).unwrap();
        }
        fs::write_string(
            &home.join(".rustup/settings.toml"),
            "default_toolchain = \"stable-aarch64-apple-darwin\"\n",
        )
        .unwrap();

        let idle = FakeRunner::new(&["pgrep", "rustup"])
            .respond("pgrep", RunResult::failure(1, String::new()));
        let projects = vec![(ProjectType::Flutter, proj.clone())];
        let roots = vec![proj];
        let found = PackageCachesScanner.scan(&ctx(&roots, &projects, home, vec![], &idle));
        let by = |needle: &str| found.iter().find(|c| c.label.contains(needle)).unwrap();

        assert!(by("fvm/versions/3.50.3").label.contains("used by med"));
        #[cfg(unix)]
        assert!(by("fvm/versions/3.50.4").hold.is_some());
        assert_eq!(by(".shorebird/logs").tier, Tier::Local);
        assert_eq!(by(".rustup/downloads").tier, Tier::Local);
        assert!(by("stable-aarch64-apple-darwin").hold.is_some());
        assert_eq!(by(".cache/hottest").group, "Other caches (~/.cache)");
        assert!(!found.iter().any(|c| c.label == "~/.cache/dev"));
        assert_eq!(by(".gradle/caches/8.4").tier, Tier::Local);
        assert_eq!(by(".gradle/caches/8.10.2").tier, Tier::Global);
        assert_eq!(by("transforms-3").tier, Tier::Local);
        assert_eq!(by("gradle-8.4-all").tier, Tier::Local);
    }
}
