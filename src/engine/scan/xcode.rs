//! Xcode leftovers and simulator runtimes; simulator devices themselves are
//! in `emulators`. Only yields candidates when `~/Library/Developer` exists
//! (macOS).

use std::collections::HashMap;
use std::path::Path;

use super::super::candidate::{display_path, Candidate, Category, Freed, Size, Target, Tier};
use crate::engine::scan_types::{
    child_dirs, existing, process_running, tier_unless_busy, ScanContext, Scanner,
};

pub struct XcodeScanner;

/// How many newest DeviceSupport versions stay unchecked by default.
const KEEP_DEVICE_SUPPORT: usize = 2;
/// Processes that write DerivedData.
const XCODE_PROCESS: &str = "[X]code.app/Contents/MacOS/Xcode|[x]codebuild";

impl Scanner for XcodeScanner {
    fn category(&self) -> Category {
        Category::Xcode
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let dev = ctx.home.join("Library").join("Developer");
        if !dev.is_dir() {
            return Vec::new();
        }
        let xcode = dev.join("Xcode");
        let mut out = Vec::new();
        let name_of = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };

        let derived = child_dirs(&xcode.join("DerivedData"));
        if !derived.is_empty() {
            let tier = tier_unless_busy(process_running(ctx, XCODE_PROCESS));
            for p in derived {
                out.push(Candidate::new(
                    Category::Xcode,
                    "DerivedData",
                    name_of(&p),
                    Target::dir(p),
                    Size::Unknown,
                    tier,
                ));
            }
        }

        for p in child_dirs(&xcode.join("Archives")) {
            out.push(Candidate::new(
                Category::Xcode,
                "Archives",
                name_of(&p),
                Target::dir(p),
                Size::Unknown,
                Tier::Global,
            ));
        }

        for platform in ["iOS", "watchOS", "tvOS", "visionOS"] {
            let group = format!("{platform} DeviceSupport");
            let dir = xcode.join(&group);
            let dirs = child_dirs(&dir);
            let names: Vec<String> = dirs.iter().map(|p| name_of(p)).collect();
            let keep = newest_versions(&names, KEEP_DEVICE_SUPPORT);
            for (p, name) in dirs.into_iter().zip(names) {
                let tier = if keep.contains(&name) {
                    Tier::Global
                } else {
                    Tier::Local
                };
                out.push(Candidate::new(
                    Category::Xcode,
                    group.clone(),
                    name,
                    Target::dir(p),
                    Size::Unknown,
                    tier,
                ));
            }
        }

        let mut misc = vec![
            xcode.join("Products"),
            ctx.home
                .join("Library")
                .join("Caches")
                .join("com.apple.dt.Xcode"),
        ];
        misc.push(dev.join("CoreSimulator").join("Caches"));
        for p in existing(misc) {
            out.push(Candidate::new(
                Category::Xcode,
                "Xcode caches",
                display_path(&p, &ctx.home),
                Target::dir(p),
                Size::Unknown,
                Tier::Local,
            ));
        }

        out.extend(runtimes(ctx));
        out
    }
}

/// One `xcrun simctl runtime list -j` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimRuntime {
    pub id: String,
    pub runtime_identifier: String,
    pub version: String,
    pub build: String,
    pub size: u64,
    pub last_used: Option<String>,
    pub deletable: bool,
}

/// Parse `xcrun simctl runtime list -j` (an object keyed by image id).
pub fn parse_runtimes(json: &str) -> Vec<SimRuntime> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    let text = |v: &serde_json::Value, k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let mut out: Vec<SimRuntime> = map
        .iter()
        .map(|(id, v)| SimRuntime {
            id: id.clone(),
            runtime_identifier: text(v, "runtimeIdentifier"),
            version: text(v, "version"),
            build: text(v, "build"),
            size: v.get("sizeBytes").and_then(|x| x.as_u64()).unwrap_or(0),
            last_used: v
                .get("lastUsedAt")
                .and_then(|x| x.as_str())
                .map(|d| d.chars().take(10).collect()),
            deletable: v
                .get("deletable")
                .and_then(|x| x.as_bool())
                .unwrap_or(false),
        })
        .collect();
    out.sort_by(|a, b| a.runtime_identifier.cmp(&b.runtime_identifier));
    out
}

/// Devices per runtime identifier from `xcrun simctl list devices -j`:
/// `(count, any booted)`.
pub fn devices_per_runtime(json: &str) -> HashMap<String, (usize, bool)> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let Some(serde_json::Value::Object(map)) = v.get("devices") else {
        return HashMap::new();
    };
    map.iter()
        .map(|(rt, list)| {
            let devs = list.as_array().map(Vec::as_slice).unwrap_or_default();
            let booted = devs
                .iter()
                .any(|d| d.get("state").and_then(|s| s.as_str()) == Some("Booted"));
            (rt.clone(), (devs.len(), booted))
        })
        .collect()
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-26-3` → `iOS`.
fn platform_name(runtime_identifier: &str) -> &str {
    runtime_identifier
        .rsplit('.')
        .next()
        .and_then(|t| t.split('-').next())
        .filter(|p| !p.is_empty())
        .unwrap_or("Simulator")
}

/// Installed simulator runtimes (multi-GB disk images), deleted through
/// `simctl runtime delete`. Runtimes with a booted device are not offered.
fn runtimes(ctx: &ScanContext) -> Vec<Candidate> {
    if ctx.runner.which("xcrun").is_none() {
        return Vec::new();
    }
    ctx.note("xcrun simctl runtime list");
    let listed = ctx
        .runner
        .run("xcrun", &["simctl", "runtime", "list", "-j"], None);
    if !listed.is_success() {
        return Vec::new();
    }
    let devices = ctx
        .runner
        .run("xcrun", &["simctl", "list", "devices", "-j"], None);
    let per_runtime = if devices.is_success() {
        devices_per_runtime(&devices.stdout)
    } else {
        HashMap::new()
    };
    parse_runtimes(&listed.stdout)
        .into_iter()
        .filter(|r| r.deletable)
        .filter_map(|r| {
            let (count, booted) = per_runtime
                .get(&r.runtime_identifier)
                .copied()
                .unwrap_or((0, false));
            if booted {
                return None;
            }
            let mut label = format!(
                "{} {} ({}) · {} device(s)",
                platform_name(&r.runtime_identifier),
                r.version,
                r.build,
                count
            );
            if let Some(d) = &r.last_used {
                label.push_str(&format!(" · last used {d}"));
            }
            Some(Candidate::new(
                Category::Xcode,
                "Simulator runtimes",
                label,
                Target::action(
                    "xcrun",
                    &["simctl", "runtime", "delete", &r.id],
                    None,
                    Freed::ScanSize,
                ),
                Size::Bytes(r.size),
                Tier::Global,
            ))
        })
        .collect()
}

/// Names whose leading `major.minor[.patch]` version ranks among the `keep`
/// newest. Names without a version are never kept.
pub fn newest_versions(names: &[String], keep: usize) -> Vec<String> {
    let mut versioned: Vec<(Vec<u32>, &String)> = names
        .iter()
        .filter_map(|n| leading_version(n).map(|v| (v, n)))
        .collect();
    versioned.sort_by(|a, b| b.0.cmp(&a.0));
    versioned
        .into_iter()
        .take(keep)
        .map(|(_, n)| n.clone())
        .collect()
}

fn leading_version(name: &str) -> Option<Vec<u32>> {
    let head: String = name
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if head.is_empty() {
        return None;
    }
    let parts: Vec<u32> = head
        .split('.')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    (!parts.is_empty()).then_some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    #[test]
    fn newest_versions_keeps_two_highest_and_ignores_unversioned() {
        let names: Vec<String> = [
            "16.4 (20E247)",
            "17.0.1 (21A340)",
            "15.5 (19F70)",
            "17.2 (21C62)",
            "Symbols",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let keep = newest_versions(&names, 2);
        assert_eq!(keep, vec!["17.2 (21C62)", "17.0.1 (21A340)"]);
    }

    #[test]
    fn scanner_groups_derived_data_and_device_support_but_not_simulators() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        let xcode = home.join("Library/Developer/Xcode");
        fs::create_dir_all(xcode.join("DerivedData/App-abc")).unwrap();
        fs::create_dir_all(xcode.join("DerivedData/ModuleCache.noindex")).unwrap();
        fs::create_dir_all(xcode.join("Archives/2026-01-01")).unwrap();
        for v in ["15.5 (19F70)", "16.4 (20E247)", "17.2 (21C62)"] {
            fs::create_dir_all(xcode.join("iOS DeviceSupport").join(v)).unwrap();
        }
        let devices = home.join("Library/Developer/CoreSimulator/Devices");
        fs::create_dir_all(devices.join("AAA/data")).unwrap();
        let runner = FakeRunner::new(&[]);
        let roots: Vec<PathBuf> = vec![];
        let c = ctx(&roots, &[], home, vec![], &runner);

        let found = XcodeScanner.scan(&c);

        let find = |label: &str| {
            found
                .iter()
                .find(|c| c.label == label)
                .unwrap_or_else(|| panic!("{label}: {found:?}"))
        };
        assert_eq!(find("App-abc").group, "DerivedData");
        assert_eq!(find("2026-01-01").tier, Tier::Global);
        assert_eq!(find("17.2 (21C62)").tier, Tier::Global);
        assert_eq!(find("16.4 (20E247)").tier, Tier::Global);
        assert_eq!(find("15.5 (19F70)").tier, Tier::Local);
        assert!(
            !found
                .iter()
                .any(|c| c.target.path().is_some_and(|p| p.starts_with(&devices))),
            "simulators belong to `emulators`: {found:?}"
        );
    }

    #[test]
    fn derived_data_is_global_while_xcode_runs() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join("Library/Developer/Xcode/DerivedData/App-abc")).unwrap();
        let roots: Vec<PathBuf> = vec![];
        let tier = |runner: &FakeRunner| {
            XcodeScanner.scan(&ctx(&roots, &[], home, vec![], runner))[0].tier
        };
        let busy = FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::success("1".into()));
        let idle =
            FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::failure(1, String::new()));
        assert_eq!(tier(&busy), Tier::Global);
        assert_eq!(tier(&idle), Tier::Local);
        assert_eq!(tier(&FakeRunner::new(&[])), Tier::Global);
    }

    const RUNTIMES: &str = r#"{
      "AAA": {"identifier":"AAA","runtimeIdentifier":"com.apple.CoreSimulator.SimRuntime.iOS-26-3",
              "version":"26.3","build":"23D8133","sizeBytes":8000,"deletable":true,
              "lastUsedAt":"2026-07-08T13:15:11Z"},
      "BBB": {"identifier":"BBB","runtimeIdentifier":"com.apple.CoreSimulator.SimRuntime.iOS-26-5",
              "version":"26.5","build":"23F77","sizeBytes":9000,"deletable":true},
      "CCC": {"identifier":"CCC","runtimeIdentifier":"com.apple.CoreSimulator.SimRuntime.watchOS-11-0",
              "version":"11.0","build":"22R1","sizeBytes":5000,"deletable":false}
    }"#;
    const DEVICES: &str = r#"{"devices":{
      "com.apple.CoreSimulator.SimRuntime.iOS-26-3":[{"state":"Shutdown"},{"state":"Shutdown"}],
      "com.apple.CoreSimulator.SimRuntime.iOS-26-5":[{"state":"Booted"}]
    }}"#;

    #[test]
    fn runtimes_are_global_actions_skipping_booted_and_undeletable() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join("Library/Developer")).unwrap();
        let runner = FakeRunner::new(&["xcrun"])
            .respond_if("xcrun", "runtime", RunResult::success(RUNTIMES.into()))
            .respond_if("xcrun", "devices", RunResult::success(DEVICES.into()));
        let roots: Vec<PathBuf> = vec![];
        let found = XcodeScanner.scan(&ctx(&roots, &[], home, vec![], &runner));
        let rts: Vec<&Candidate> = found
            .iter()
            .filter(|c| c.group == "Simulator runtimes")
            .collect();
        assert_eq!(rts.len(), 1, "{found:?}");
        let rt = rts[0];
        assert_eq!(
            rt.label,
            "iOS 26.3 (23D8133) · 2 device(s) · last used 2026-07-08"
        );
        assert_eq!(rt.size, Size::Bytes(8000));
        assert_eq!(rt.tier, Tier::Global);
        assert_eq!(
            rt.target.command_line().unwrap(),
            "$ xcrun simctl runtime delete AAA"
        );
    }

    #[test]
    fn platform_name_from_runtime_identifier() {
        assert_eq!(
            platform_name("com.apple.CoreSimulator.SimRuntime.watchOS-11-0"),
            "watchOS"
        );
        assert_eq!(platform_name(""), "Simulator");
    }

    #[test]
    fn no_developer_dir_means_no_candidates() {
        let tmp = TempDir::new().unwrap();
        let runner = FakeRunner::new(&[]);
        let roots: Vec<PathBuf> = vec![];
        let c = ctx(&roots, &[], tmp.path(), vec![], &runner);
        assert!(XcodeScanner.scan(&c).is_empty());
    }
}
