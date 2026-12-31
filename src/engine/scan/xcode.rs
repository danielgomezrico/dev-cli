use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::super::candidate::{display_path, Candidate, Category, Freed, Size, Target, Tier};
use crate::engine::scan_types::{
    child_dirs, existing, process_running, tier_unless_busy, ScanContext, Scanner,
};
use crate::wrappers::json::{self, JsonVal};

pub struct XcodeScanner;

const KEEP_DEVICE_SUPPORT: usize = 2;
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

        let misc = vec![
            xcode.join("Products"),
            ctx.home
                .join("Library")
                .join("Caches")
                .join("com.apple.dt.Xcode"),
            dev.join("CoreSimulator").join("Caches"),
        ];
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

pub fn parse_runtimes(raw_json: &str) -> Vec<SimRuntime> {
    let Ok(parsed) = json::parse_str(raw_json) else {
        return Vec::new();
    };
    let Some(entries) = parsed.as_object() else {
        return Vec::new();
    };
    let text = |v: &JsonVal, k: &str| {
        v.get(k)
            .and_then(JsonVal::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let mut out: Vec<SimRuntime> = entries
        .iter()
        .map(|(id, v)| SimRuntime {
            id: id.clone(),
            runtime_identifier: text(v, "runtimeIdentifier"),
            version: text(v, "version"),
            build: text(v, "build"),
            size: v.get("sizeBytes").and_then(JsonVal::as_u64).unwrap_or(0),
            last_used: v
                .get("lastUsedAt")
                .and_then(JsonVal::as_str)
                .map(|d| d.chars().take(10).collect()),
            deletable: v
                .get("deletable")
                .and_then(JsonVal::as_bool)
                .unwrap_or(false),
        })
        .collect();
    out.sort_by(|a, b| a.runtime_identifier.cmp(&b.runtime_identifier));
    out
}

pub fn devices_per_runtime(raw_json: &str) -> HashMap<String, (usize, bool)> {
    let Ok(v) = json::parse_str(raw_json) else {
        return HashMap::new();
    };
    let Some(entries) = v.get("devices").and_then(JsonVal::as_object) else {
        return HashMap::new();
    };
    entries
        .iter()
        .map(|(rt, list)| {
            let devs = list.as_array().unwrap_or(&[]);
            let booted = devs
                .iter()
                .any(|d| d.get("state").and_then(JsonVal::as_str) == Some("Booted"));
            (rt.clone(), (devs.len(), booted))
        })
        .collect()
}

fn platform_name(runtime_identifier: &str) -> &str {
    runtime_identifier
        .rsplit('.')
        .next()
        .and_then(|t| t.split('-').next())
        .filter(|p| !p.is_empty())
        .unwrap_or("Simulator")
}

fn newest_of_each_platform(installed: &[SimRuntime]) -> HashSet<String> {
    let mut newest: HashMap<&str, &SimRuntime> = HashMap::new();
    for runtime in installed {
        let best = newest
            .entry(platform_name(&runtime.runtime_identifier))
            .or_insert(runtime);
        if leading_version(&runtime.version) > leading_version(&best.version) {
            *best = runtime;
        }
    }
    newest.into_values().map(|r| r.id.clone()).collect()
}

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
    let installed = parse_runtimes(&listed.stdout);
    let kept = newest_of_each_platform(&installed);
    installed
        .into_iter()
        .filter(|r| r.deletable && !kept.contains(&r.id))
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
    use crate::wrappers::fs;
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;
    use std::path::PathBuf;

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
    fn newest_versions_derived_data_device_support_and_runtimes() {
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
        assert_eq!(
            newest_versions(&names, 2),
            vec!["17.2 (21C62)", "17.0.1 (21A340)"]
        );
        assert_eq!(
            platform_name("com.apple.CoreSimulator.SimRuntime.watchOS-11-0"),
            "watchOS"
        );
        assert_eq!(platform_name(""), "Simulator");

        let empty = TempSandbox::new();
        let roots: Vec<PathBuf> = vec![];
        assert!(XcodeScanner
            .scan(&ctx(
                &roots,
                &[],
                empty.path(),
                vec![],
                &FakeRunner::new(&[])
            ))
            .is_empty());

        let tmp = TempSandbox::new();
        let home = tmp.path();
        let xcode = home.join("Library/Developer/Xcode");
        fs::create_dir_all(&xcode.join("DerivedData/App-abc")).unwrap();
        fs::create_dir_all(&xcode.join("Archives/2026-01-01")).unwrap();
        for v in ["15.5 (19F70)", "16.4 (20E247)", "17.2 (21C62)"] {
            fs::create_dir_all(&xcode.join("iOS DeviceSupport").join(v)).unwrap();
        }
        let devices = home.join("Library/Developer/CoreSimulator/Devices");
        fs::create_dir_all(&devices.join("AAA/data")).unwrap();

        let idle =
            FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::failure(1, String::new()));
        let found = XcodeScanner.scan(&ctx(&roots, &[], home, vec![], &idle));
        let find = |label: &str| found.iter().find(|c| c.label == label).unwrap();
        assert_eq!(find("App-abc").tier, Tier::Local);
        assert_eq!(find("2026-01-01").tier, Tier::Global);
        assert_eq!(find("17.2 (21C62)").tier, Tier::Global);
        assert_eq!(find("16.4 (20E247)").tier, Tier::Global);
        assert_eq!(find("15.5 (19F70)").tier, Tier::Local);
        assert!(!found
            .iter()
            .any(|c| c.target.path().is_some_and(|p| p.starts_with(&devices))));

        let busy = FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::success("1".into()));
        let busy_found = XcodeScanner.scan(&ctx(&roots, &[], home, vec![], &busy));
        assert_eq!(
            busy_found
                .iter()
                .find(|c| c.label == "App-abc")
                .unwrap()
                .tier,
            Tier::Global
        );

        let xc = FakeRunner::new(&["xcrun"])
            .respond_if("xcrun", "runtime", RunResult::success(RUNTIMES.into()))
            .respond_if("xcrun", "devices", RunResult::success(DEVICES.into()));
        let rt_found = XcodeScanner.scan(&ctx(&roots, &[], home, vec![], &xc));
        let rts: Vec<&Candidate> = rt_found
            .iter()
            .filter(|c| c.group == "Simulator runtimes")
            .collect();
        assert_eq!(rts.len(), 1);
        assert_eq!(
            rts[0].label,
            "iOS 26.3 (23D8133) · 2 device(s) · last used 2026-07-08"
        );
        assert_eq!(rts[0].size, Size::Bytes(8000));
    }

    fn runtime(platform: &str, version: &str) -> String {
        format!(
            r#""{platform}-{version}": {{"runtimeIdentifier":"com.apple.CoreSimulator.SimRuntime.{platform}-{}",
               "version":"{version}","build":"1","sizeBytes":1,"deletable":true}}"#,
            version.replace('.', "-")
        )
    }

    fn offered_runtimes(installed: &[(&str, &str)]) -> Vec<String> {
        let entries: Vec<String> = installed.iter().map(|(p, v)| runtime(p, v)).collect();
        let listed = format!("{{{}}}", entries.join(","));
        let home = TempSandbox::new();
        fs::create_dir_all(&home.path().join("Library/Developer/Xcode")).unwrap();
        let runner = FakeRunner::new(&["xcrun"])
            .respond_if("xcrun", "runtime", RunResult::success(listed))
            .respond_if("xcrun", "devices", RunResult::success("{}".into()));
        XcodeScanner
            .scan(&ctx(&[], &[], home.path(), vec![], &runner))
            .iter()
            .map(|c| c.label.split(" (").next().unwrap_or_default().to_string())
            .collect()
    }

    #[test]
    fn newest_runtime_of_each_platform_is_not_offered() {
        assert!(offered_runtimes(&[("iOS", "27.2")]).is_empty());
        assert_eq!(
            offered_runtimes(&[
                ("iOS", "9.3"),
                ("iOS", "27.2"),
                ("iOS", "27.10"),
                ("watchOS", "11.0"),
            ]),
            vec!["iOS 27.2", "iOS 9.3"]
        );
    }
}
