//! Desktop apps, browser caches, auto-updater payloads (`*-updater`,
//! `*.ShipIt`), and macOS sandboxed dev-app containers (`~/Library/Containers/<id>`
//! matching a discovered project's `PRODUCT_BUNDLE_IDENTIFIER`).
//!
//! Never walks `~/Library/Containers` broadly (avoids macOS TCC prompts and
//! never touches personal messaging apps like WhatsApp). For Electron apps
//! (Discord, Slack), only regenerable Chromium cache/log subdirectories are
//! targeted so login tokens, cookies and settings stay intact.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::engine::fs_size::{dir_size, human_size};

use super::super::candidate::{display_path, Candidate, Category, Size, Target, Tier};
use crate::engine::scan_types::{
    child_dirs, existing, process_running, tier_unless_busy, ScanContext, Scanner,
};

pub struct AppsScanner;

/// Electron/Chromium cache & crash subdirectories safe to remove without
/// touching `Cookies`, `Local Storage`, `Session Storage` or `settings.json`.
const ELECTRON_CACHE_SUBDIRS: &[&str] = &[
    "Cache",
    "Cache.noindex",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "Service Worker/CacheStorage",
    "Service Worker/ScriptCache",
    "Crashpad/completed",
    "logs",
];

/// `(label, folder under Application Support / ~/.config, pgrep pattern)`.
const DESKTOP_ELECTRON_APPS: &[(&str, &str, &str)] = &[
    ("Discord", "discord", "[D]iscord"),
    ("Slack", "Slack", "[S]lack"),
];

impl Scanner for AppsScanner {
    fn category(&self) -> Category {
        Category::Apps
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let home = &ctx.home;
        let mac = cfg!(target_os = "macos");
        let mut out = Vec::new();

        // 1. Auto-updater payload caches (`*-updater`, `*.ShipIt`) -> Local.
        let mut cache_roots = vec![home.join(".cache")];
        if mac {
            cache_roots.insert(0, home.join("Library/Caches"));
        }
        for root in cache_roots {
            for dir in child_dirs(&root) {
                let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if is_updater_cache_name(name) {
                    out.push(Candidate::new(
                        Category::Apps,
                        "App updaters",
                        display_path(&dir, home),
                        Target::dir(dir),
                        Size::Unknown,
                        Tier::Local,
                    ));
                }
            }
        }

        // 2. Desktop apps (Discord, Slack, Spotify): caches only, never auth.
        let app_support = if mac {
            home.join("Library/Application Support")
        } else {
            home.join(".config")
        };
        for (_label, folder, proc_pat) in DESKTOP_ELECTRON_APPS {
            let app_dir = app_support.join(folder);
            if !is_real_dir(&app_dir) {
                continue;
            }
            let subdirs: Vec<PathBuf> = ELECTRON_CACHE_SUBDIRS
                .iter()
                .map(|rel| app_dir.join(rel))
                .filter(|p| is_real_dir(p))
                .collect();
            if subdirs.is_empty() {
                continue;
            }
            let tier = tier_unless_busy(process_running(ctx, proc_pat));
            let n = subdirs.len();
            out.push(Candidate::new(
                Category::Apps,
                "Desktop apps",
                format!(
                    "{} (caches, {n} dir{})",
                    display_path(&app_dir, home),
                    if n == 1 { "" } else { "s" }
                ),
                Target::Paths(subdirs),
                Size::Unknown,
                tier,
            ));
        }
        let spotify_cache = if mac {
            home.join("Library/Caches/com.spotify.client")
        } else {
            home.join(".cache/spotify")
        };
        if is_real_dir(&spotify_cache) {
            let tier = tier_unless_busy(process_running(ctx, "[S]potify"));
            out.push(Candidate::new(
                Category::Apps,
                "Desktop apps",
                display_path(&spotify_cache, home),
                Target::dir(spotify_cache),
                Size::Unknown,
                tier,
            ));
        }

        // 3. Browser caches (strictly Caches / ~/.cache — never profiles/cookies).
        let browser_caches = if mac {
            let c = home.join("Library/Caches");
            vec![
                c.join("BraveSoftware"),
                c.join("Google"),
                c.join("Firefox"),
                c.join("Microsoft Edge"),
                c.join("company.thebrowser.Browser"),
                c.join("Chromium"),
            ]
        } else {
            let c = home.join(".cache");
            vec![
                c.join("BraveSoftware"),
                c.join("google-chrome"),
                c.join("chromium"),
                c.join("mozilla/firefox"),
                c.join("microsoft-edge"),
            ]
        };
        for p in existing(browser_caches)
            .into_iter()
            .filter(|p| is_real_dir(p))
        {
            out.push(Candidate::new(
                Category::Apps,
                "Browsers",
                display_path(&p, home),
                Target::dir(p),
                Size::Unknown,
                Tier::Global,
            ));
        }

        // 4. Sandboxed macOS dev-app containers matching discovered projects'
        //    PRODUCT_BUNDLE_IDENTIFIER (direct stat only — never lists
        //    ~/Library/Containers, so zero TCC prompts and zero third-party apps).
        if mac {
            let containers = home.join("Library/Containers");
            for (bundle_id, project_root) in project_bundle_ids(ctx.projects) {
                let container = containers.join(&bundle_id);
                if !is_real_dir(&container) {
                    continue;
                }
                let proj_label = display_path(&project_root, home);
                out.push(
                    Candidate::new(
                        Category::Apps,
                        "Sandboxed dev apps",
                        format!("{} (from {proj_label})", display_path(&container, home)),
                        Target::dir(container),
                        Size::Unknown,
                        Tier::Global,
                    )
                    .with_hold("sandboxed app container data (local DB & files)"),
                );
            }

            // Warn about large root-owned /Library/Updates payloads on real macOS runs.
            if home.starts_with("/Users/") {
                let updates = Path::new("/Library/Updates");
                if !child_dirs(updates).is_empty() {
                    let bytes = dir_size(updates, ctx.size_mode);
                    if bytes >= 10 * 1024 * 1024 {
                        ctx.warn(format!(
                            "/Library/Updates holds {} (system-owned macOS update files; install pending updates or clear with sudo)",
                            human_size(bytes)
                        ));
                    }
                }
            }
        }

        out
    }
}

pub fn is_updater_cache_name(name: &str) -> bool {
    (name.ends_with("-updater") && name.len() > "-updater".len())
        || (name.ends_with(".ShipIt") && name.len() > ".ShipIt".len())
}

/// Linux `~/.cache/<name>` entries owned by `AppsScanner`, so
/// `PackageCachesScanner`'s catch-all `~/.cache` sweep does not double-list them.
pub fn owns_xdg_cache_name(name: &str) -> bool {
    is_updater_cache_name(name)
        || matches!(
            name,
            "BraveSoftware"
                | "google-chrome"
                | "chromium"
                | "mozilla"
                | "microsoft-edge"
                | "spotify"
        )
}

fn is_real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

/// Extract non-Apple, non-test `PRODUCT_BUNDLE_IDENTIFIER` values from
/// discovered Flutter/Xcode projects: `(bundle_id, first_project_root)`.
pub fn project_bundle_ids(
    projects: &[(crate::engine::models::ProjectType, PathBuf)],
) -> Vec<(String, PathBuf)> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for (_, root) in projects {
        let mut config_files = vec![
            root.join("macos/Runner/Configs/AppInfo.xcconfig"),
            root.join("macos/Runner.xcodeproj/project.pbxproj"),
            root.join("ios/Runner.xcodeproj/project.pbxproj"),
        ];
        if let Ok(entries) = std::fs::read_dir(root) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("xcodeproj") {
                    config_files.push(p.join("project.pbxproj"));
                }
            }
        }
        for file in config_files {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            for id in parse_bundle_ids(&text) {
                if seen.insert(id.clone()) {
                    out.push((id, root.clone()));
                }
            }
        }
    }
    out
}

pub fn parse_bundle_ids(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }
        let Some((_, rhs)) = trimmed.split_once("PRODUCT_BUNDLE_IDENTIFIER") else {
            continue;
        };
        let Some((_, val)) = rhs.split_once('=') else {
            continue;
        };
        let id = val
            .trim()
            .trim_end_matches(';')
            .trim()
            .trim_matches('"')
            .trim();
        if is_valid_dev_bundle_id(id) && !out.iter().any(|x| x == id) {
            out.push(id.to_string());
        }
    }
    out
}

fn is_valid_dev_bundle_id(id: &str) -> bool {
    !id.is_empty()
        && !id.contains('$')
        && !id.contains('/')
        && !id.starts_with("com.apple.")
        && !id.ends_with("Tests")
        && !id.ends_with(".RunnerTests")
        && id.contains('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::models::ProjectType;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn parses_bundle_ids_skipping_variables_apple_and_tests() {
        let sample = r#"
            // PRODUCT_BUNDLE_IDENTIFIER = com.ignored.comment
            PRODUCT_BUNDLE_IDENTIFIER = com.medpill.app;
            PRODUCT_BUNDLE_IDENTIFIER = "com.medpill.app.RunnerTests";
            PRODUCT_BUNDLE_IDENTIFIER = $(BUNDLE_ID);
            PRODUCT_BUNDLE_IDENTIFIER = com.apple.Safari;
        "#;
        assert_eq!(parse_bundle_ids(sample), vec!["com.medpill.app"]);
    }

    #[test]
    fn scans_updaters_discord_caches_browsers_and_dev_containers_preserving_auth() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        let cache_dir = if cfg!(target_os = "macos") {
            home.join("Library/Caches")
        } else {
            home.join(".cache")
        };
        for u in [
            "antigravity-updater",
            "tradingview-desktop-updater",
            "gitify-updater",
            "com.anthropic.claudefordesktop.ShipIt",
        ] {
            fs::create_dir_all(cache_dir.join(u)).unwrap();
        }
        fs::create_dir_all(cache_dir.join("BraveSoftware/Brave-Browser")).unwrap();
        if cfg!(target_os = "macos") {
            fs::create_dir_all(cache_dir.join("Google/Chrome")).unwrap();
        } else {
            fs::create_dir_all(cache_dir.join("google-chrome")).unwrap();
        }

        let discord = if cfg!(target_os = "macos") {
            home.join("Library/Application Support/discord")
        } else {
            home.join(".config/discord")
        };
        fs::create_dir_all(discord.join("Cache/Cache_Data")).unwrap();
        fs::create_dir_all(discord.join("Code Cache")).unwrap();
        fs::create_dir_all(discord.join("Local Storage/leveldb")).unwrap();
        fs::write(discord.join("settings.json"), b"{}").unwrap();

        let proj = home.join("projects/med");
        fs::create_dir_all(proj.join("macos/Runner/Configs")).unwrap();
        fs::write(
            proj.join("macos/Runner/Configs/AppInfo.xcconfig"),
            "PRODUCT_BUNDLE_IDENTIFIER = com.medpill.app\n",
        )
        .unwrap();
        if cfg!(target_os = "macos") {
            fs::create_dir_all(home.join("Library/Containers/com.medpill.app/Data")).unwrap();
            fs::create_dir_all(home.join("Library/Containers/net.whatsapp.WhatsApp/Data")).unwrap();
        }

        let idle =
            FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::failure(1, String::new()));
        let projects = vec![(ProjectType::Flutter, proj.clone())];
        let roots = vec![proj];
        let found = AppsScanner.scan(&ctx(&roots, &projects, home, vec![], &idle));

        let updaters: Vec<&Candidate> =
            found.iter().filter(|c| c.group == "App updaters").collect();
        assert_eq!(updaters.len(), 4);
        assert!(updaters.iter().all(|c| c.tier == Tier::Local));

        let disc = found
            .iter()
            .find(|c| c.group == "Desktop apps" && c.label.contains("discord"))
            .unwrap();
        assert_eq!(disc.tier, Tier::Local);
        let removed = disc.target.removed_paths();
        assert_eq!(removed.len(), 2);
        assert!(removed.iter().all(|p| !p.ends_with("Local Storage")));

        assert!(found.iter().any(|c| c.group == "Browsers"
            && c.label.contains("BraveSoftware")
            && c.tier == Tier::Global));

        if cfg!(target_os = "macos") {
            let cont = found
                .iter()
                .find(|c| c.group == "Sandboxed dev apps")
                .unwrap();
            assert!(cont.label.contains("com.medpill.app"));
            assert_eq!(cont.tier, Tier::Global);
            assert!(cont.hold.is_some());
            assert!(!found.iter().any(|c| c.label.contains("WhatsApp")));
        }
    }
}
