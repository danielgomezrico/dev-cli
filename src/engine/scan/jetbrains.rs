//! JetBrains / IntelliJ IDEs: full application uninstall (`.app` bundles and
//! Toolbox installs), per-version caches (superseded versions pre-checked),
//! per-version config & plugins (`IntelliJIdea2025.3`, `IntelliJIdea2026.1`
//! superseded by `2026.2`), and shared local data / preferences.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use super::super::candidate::{display_path, Candidate, Category, Size, Target, Tier};
use super::super::safety::is_jetbrains_app_bundle;
use crate::engine::scan_types::{
    child_dirs, existing, process_running, tier_unless_busy, ScanContext,
};

const JB_PROCESS: &str =
    "[I]ntelliJ|[P]yCharm|[W]ebStorm|[C]Lion|[G]oLand|[R]ustRover|[R]ider|[D]ataGrip|[P]hpStorm|[R]ubyMine|[D]ataSpell|[A]qua|[F]leet|jetbrains-toolbox";

pub fn scan(ctx: &ScanContext) -> Vec<Candidate> {
    let home = &ctx.home;
    let mac = cfg!(target_os = "macos");
    let app_support = if mac {
        home.join("Library/Application Support/JetBrains")
    } else {
        home.join(".config/JetBrains")
    };
    let local_share = home.join(".local/share/JetBrains");
    let cache_root = if mac {
        home.join("Library/Caches/JetBrains")
    } else {
        home.join(".cache/JetBrains")
    };

    let mut all_versioned_names: Vec<String> = Vec::new();
    for root in [&app_support, &local_share, &cache_root] {
        for d in child_dirs(root) {
            if let Some(name) = dir_name(&d) {
                if split_product_version(&name).is_some() {
                    all_versioned_names.push(name);
                }
            }
        }
    }
    let newest = newest_per_product(&all_versioned_names);
    let busy = process_running(ctx, JB_PROCESS);
    let mut out = Vec::new();

    // 1. Installed JetBrains IDE applications (.app bundles + Toolbox apps).
    let mut app_dirs = ctx.app_roots.clone();
    app_dirs.push(home.join("Applications"));
    app_dirs.push(home.join("Applications/JetBrains Toolbox"));
    let mut seen_apps: HashSet<PathBuf> = HashSet::new();
    for dir in app_dirs {
        for app in child_dirs(&dir) {
            if is_jetbrains_app_bundle(&app) && seen_apps.insert(app.clone()) {
                out.push(
                    Candidate::new(
                        Category::AgentData,
                        "JetBrains IDEs (uninstall)",
                        format!("{} (uninstall app)", display_path(&app, home)),
                        Target::dir(app),
                        Size::Unknown,
                        Tier::Global,
                    )
                    .with_hold("uninstalls IDE application"),
                );
            }
        }
    }
    for tb_root in toolbox_roots(&app_support, &local_share) {
        for ch in child_dirs(&tb_root.join("apps")) {
            out.push(
                Candidate::new(
                    Category::AgentData,
                    "JetBrains IDEs (uninstall)",
                    format!("{} (uninstall Toolbox app)", display_path(&ch, home)),
                    Target::dir(ch),
                    Size::Unknown,
                    Tier::Global,
                )
                .with_hold("uninstalls Toolbox IDE application"),
            );
        }
    }

    // 2. JetBrains caches (superseded versions Local unless busy; current Global).
    for d in child_dirs(&cache_root) {
        let Some(name) = dir_name(&d) else {
            continue;
        };
        let (label, tier) = match superseded_by(&name, &newest) {
            Some(cur) => (
                format!("{} (superseded by {cur})", display_path(&d, home)),
                tier_unless_busy(busy),
            ),
            None => (display_path(&d, home), Tier::Global),
        };
        out.push(Candidate::new(
            Category::AgentData,
            "JetBrains caches",
            label,
            Target::dir(d),
            Size::Unknown,
            tier,
        ));
    }
    for tb_root in toolbox_roots(&app_support, &local_share) {
        for sub in ["download", "cache", "temp"] {
            let p = tb_root.join(sub);
            if is_real_dir(&p) {
                out.push(Candidate::new(
                    Category::AgentData,
                    "JetBrains caches",
                    display_path(&p, home),
                    Target::dir(p),
                    Size::Unknown,
                    tier_unless_busy(busy),
                ));
            }
        }
    }

    // 3. JetBrains local data: old versions (Global, unheld), active versions
    //    (Global + held), shared metadata, preferences & saved state.
    let mut data_roots = vec![app_support.clone()];
    if !mac && local_share != app_support {
        data_roots.push(local_share.clone());
    }
    for root in data_roots {
        let mut shared: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&root) {
            let mut list: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            list.sort();
            for p in list {
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                let Some(name) = dir_name(&p) else {
                    continue;
                };
                if name == "Toolbox" {
                    for tp in toolbox_local_data(&p) {
                        shared.push(tp);
                    }
                    continue;
                }
                if meta.is_dir() {
                    if let Some((prod, _)) = split_product_version(&name) {
                        if let Some(cur) = superseded_by(&name, &newest) {
                            out.push(Candidate::new(
                                Category::AgentData,
                                "JetBrains local data",
                                format!("{} (superseded by {cur})", display_path(&p, home)),
                                Target::dir(p),
                                Size::Unknown,
                                Tier::Global,
                            ));
                        } else {
                            let ver = newest.get(prod).map(|(_, v)| v.as_str()).unwrap_or("");
                            let suffix = if ver.is_empty() {
                                "settings & plugins".to_string()
                            } else {
                                format!("current {ver} settings & plugins")
                            };
                            out.push(
                                Candidate::new(
                                    Category::AgentData,
                                    "JetBrains local data",
                                    format!("{} ({suffix})", display_path(&p, home)),
                                    Target::dir(p),
                                    Size::Unknown,
                                    Tier::Global,
                                )
                                .with_hold("active IDE settings & plugins"),
                            );
                        }
                        continue;
                    }
                }
                shared.push(p);
            }
        }
        if !shared.is_empty() {
            let n = shared.len();
            out.push(
                Candidate::new(
                    Category::AgentData,
                    "JetBrains local data",
                    format!(
                        "{} (shared metadata, {n} item{})",
                        display_path(&root, home),
                        if n == 1 { "" } else { "s" }
                    ),
                    Target::Paths(shared),
                    Size::Unknown,
                    Tier::Global,
                )
                .with_hold("JetBrains shared local data"),
            );
        }
    }

    let mut prefs = existing(vec![home.join(".java/.userPrefs/jetbrains")]);
    if mac {
        prefs.extend(matching_entries(&home.join("Library/Preferences"), |n| {
            (n.starts_with("com.jetbrains.") || n.starts_with("jetbrains."))
                && n.ends_with(".plist")
        }));
        prefs.extend(matching_entries(
            &home.join("Library/Saved Application State"),
            |n| n.starts_with("com.jetbrains.") && n.ends_with(".savedState"),
        ));
    }
    if !prefs.is_empty() {
        let n = prefs.len();
        out.push(
            Candidate::new(
                Category::AgentData,
                "JetBrains local data",
                format!(
                    "JetBrains preferences & saved state ({n} item{})",
                    if n == 1 { "" } else { "s" }
                ),
                Target::Paths(prefs),
                Size::Unknown,
                Tier::Global,
            )
            .with_hold("JetBrains preferences & license state"),
        );
    }

    out
}

fn toolbox_roots(app_support: &Path, local_share: &Path) -> Vec<PathBuf> {
    let mut v = vec![app_support.join("Toolbox")];
    let ls = local_share.join("Toolbox");
    if ls != v[0] {
        v.push(ls);
    }
    v.into_iter().filter(|p| is_real_dir(p)).collect()
}

/// Toolbox entries other than `apps`, `download`, `cache`, `temp` (which are
/// listed under uninstall / caches).
fn toolbox_local_data(tb: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(tb) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        let Some(name) = dir_name(&p) else {
            continue;
        };
        if !matches!(name.as_str(), "apps" | "download" | "cache" | "temp") {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn matching_entries(dir: &Path, pred: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            std::fs::symlink_metadata(p).is_ok_and(|m| !m.file_type().is_symlink())
                && dir_name(p).is_some_and(|n| pred(&n))
        })
        .collect();
    out.sort();
    out
}

fn is_real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

fn dir_name(p: &Path) -> Option<String> {
    p.file_name().and_then(|n| n.to_str()).map(str::to_string)
}

/// Split `"IntelliJIdea2026.2"` → `("IntelliJIdea", ([2026, 2], "2026.2"))`.
pub fn split_product_version(name: &str) -> Option<(&str, (Vec<u32>, &str))> {
    let idx = name.find(|c: char| c.is_ascii_digit())?;
    let (prod, ver_str) = (&name[..idx], &name[idx..]);
    if prod.is_empty() || !prod.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
        return None;
    }
    let parts: Option<Vec<u32>> = ver_str
        .split('.')
        .map(|s| (!s.is_empty()).then(|| s.parse::<u32>().ok()).flatten())
        .collect();
    let parts = parts?;
    if parts.len() < 2 || parts[0] < 2000 {
        return None;
    }
    Some((prod, (parts, ver_str)))
}

/// Product prefix → `(parsed_max_version, max_version_text)`.
pub fn newest_per_product(names: &[String]) -> BTreeMap<String, (Vec<u32>, String)> {
    let mut map: BTreeMap<String, (Vec<u32>, String)> = BTreeMap::new();
    for n in names {
        let Some((prod, (ver, ver_text))) = split_product_version(n) else {
            continue;
        };
        let replace = map.get(prod).is_none_or(|(cur, _)| ver > *cur);
        if replace {
            map.insert(prod.to_string(), (ver, ver_text.to_string()));
        }
    }
    map
}

fn superseded_by<'a>(
    name: &str,
    newest: &'a BTreeMap<String, (Vec<u32>, String)>,
) -> Option<&'a str> {
    let (prod, (ver, _)) = split_product_version(name)?;
    let (max_ver, max_text) = newest.get(prod)?;
    (ver < *max_ver).then_some(max_text.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use std::fs;
    use tempfile::TempDir;

    fn jb_app(dir: &Path, name: &str, bundle_id: &str) {
        let app = dir.join(name);
        fs::create_dir_all(app.join("Contents")).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            format!("<plist><dict><key>CFBundleIdentifier</key><string>{bundle_id}</string></dict></plist>"),
        )
        .unwrap();
    }

    #[test]
    fn splits_product_and_finds_superseded_versions() {
        let names = vec![
            "IntelliJIdea2025.3".into(),
            "IntelliJIdea2026.1".into(),
            "IntelliJIdea2026.2".into(),
            "PyCharm2025.2".into(),
            "Toolbox".into(),
        ];
        let newest = newest_per_product(&names);
        assert_eq!(superseded_by("IntelliJIdea2025.3", &newest), Some("2026.2"));
        assert_eq!(superseded_by("IntelliJIdea2026.1", &newest), Some("2026.2"));
        assert_eq!(superseded_by("IntelliJIdea2026.2", &newest), None);
        assert_eq!(superseded_by("PyCharm2025.2", &newest), None);
        assert_eq!(superseded_by("Toolbox", &newest), None);
    }

    #[test]
    fn offers_app_uninstall_caches_old_versions_and_all_local_data() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        let sys_apps = TempDir::new().unwrap();
        jb_app(
            sys_apps.path(),
            "IntelliJ IDEA.app",
            "com.jetbrains.intellij",
        );
        jb_app(sys_apps.path(), "Safari.app", "com.apple.Safari");

        let (app_sup, caches) = if cfg!(target_os = "macos") {
            (
                home.join("Library/Application Support/JetBrains"),
                home.join("Library/Caches/JetBrains"),
            )
        } else {
            (
                home.join(".config/JetBrains"),
                home.join(".cache/JetBrains"),
            )
        };
        for v in [
            "IntelliJIdea2025.3",
            "IntelliJIdea2026.1",
            "IntelliJIdea2026.2",
        ] {
            fs::create_dir_all(app_sup.join(v).join("plugins")).unwrap();
            fs::create_dir_all(caches.join(v)).unwrap();
        }
        fs::create_dir_all(app_sup.join("consentOptions")).unwrap();
        fs::create_dir_all(app_sup.join("Toolbox/apps/IDEA-U")).unwrap();
        fs::create_dir_all(app_sup.join("Toolbox/download")).unwrap();
        fs::create_dir_all(home.join(".java/.userPrefs/jetbrains")).unwrap();
        if cfg!(target_os = "macos") {
            fs::create_dir_all(home.join("Library/Preferences")).unwrap();
            fs::write(
                home.join("Library/Preferences/com.jetbrains.intellij.plist"),
                b"x",
            )
            .unwrap();
            fs::create_dir_all(
                home.join("Library/Saved Application State/com.jetbrains.intellij.savedState"),
            )
            .unwrap();
        }

        let idle =
            FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::failure(1, String::new()));
        let roots: Vec<PathBuf> = vec![];
        let mut c = ctx(&roots, &[], home, vec![], &idle);
        c.app_roots = vec![sys_apps.path().to_path_buf()];

        let found = scan(&c);

        // App uninstalls (Safari ignored; IntelliJ + Toolbox app offered & held)
        let uninstalls: Vec<&Candidate> = found
            .iter()
            .filter(|x| x.group == "JetBrains IDEs (uninstall)")
            .collect();
        assert_eq!(uninstalls.len(), 2, "{uninstalls:?}");
        assert!(uninstalls
            .iter()
            .all(|x| x.tier == Tier::Global && x.hold.is_some()));

        // Superseded caches are Local when idle; current cache is Global
        let old_cache = found
            .iter()
            .find(|x| x.group == "JetBrains caches" && x.label.contains("IntelliJIdea2025.3"))
            .unwrap();
        assert_eq!(old_cache.tier, Tier::Local);
        assert!(old_cache.label.contains("superseded by 2026.2"));
        let cur_cache = found
            .iter()
            .find(|x| x.group == "JetBrains caches" && x.label.contains("IntelliJIdea2026.2"))
            .unwrap();
        assert_eq!(cur_cache.tier, Tier::Global);

        // Superseded local data (2025.3, 2026.1) is Global without hold; 2026.2 is held
        let old_data = found
            .iter()
            .find(|x| x.group == "JetBrains local data" && x.label.contains("IntelliJIdea2025.3"))
            .unwrap();
        assert_eq!(old_data.tier, Tier::Global);
        assert!(old_data.hold.is_none());
        let cur_data = found
            .iter()
            .find(|x| x.group == "JetBrains local data" && x.label.contains("IntelliJIdea2026.2"))
            .unwrap();
        assert_eq!(cur_data.tier, Tier::Global);
        assert!(cur_data.hold.is_some());

        assert!(found
            .iter()
            .any(|x| x.label.contains("preferences & saved state")));
        assert!(found.iter().any(|x| x.label.contains("shared metadata")));
    }
}
