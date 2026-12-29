use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::super::candidate::{Candidate, Category, Freed, Size, Target, Tier};
use crate::engine::scan_types::{child_dirs, process_running, ScanContext, Scanner};
use crate::wrappers::json::{self, JsonVal};
use crate::wrappers::{env, fs};

pub struct EmulatorsScanner;

const ANDROID: &str = "Android emulators";
const IOS: &str = "iOS simulators";
const BOOTED_STATE: i64 = 3;

impl Scanner for EmulatorsScanner {
    fn category(&self) -> Category {
        Category::Emulators
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let avds = avd_home(&ctx.home, env::var);
        let mut out = android(ctx, &avds);
        out.extend(ios(
            ctx,
            &ctx.home.join("Library/Developer/CoreSimulator/Devices"),
        ));
        out
    }
}

fn emulator(group: &str, label: String, target: Target) -> Candidate {
    Candidate::new(
        Category::Emulators,
        group,
        label,
        target,
        Size::Unknown,
        Tier::Global,
    )
}

pub fn avd_home(home: &Path, lookup: impl Fn(&str) -> Option<String>) -> PathBuf {
    let set = |k: &str| {
        lookup(k)
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
    };
    set("ANDROID_AVD_HOME")
        .or_else(|| set("ANDROID_EMULATOR_HOME").map(|p| p.join("avd")))
        .or_else(|| set("ANDROID_USER_HOME").map(|p| p.join("avd")))
        .unwrap_or_else(|| home.join(".android").join("avd"))
}

pub fn read_ini(path: &Path) -> HashMap<String, String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

fn android(ctx: &ScanContext, avd_home: &Path) -> Vec<Candidate> {
    let Ok(entries) = fs::read_dir(avd_home) else {
        return Vec::new();
    };
    let mut inis: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "ini"))
        .collect();
    inis.sort();

    let mut out = Vec::new();
    let mut claimed: Vec<PathBuf> = Vec::new();
    for ini in inis {
        let Some(name) = ini.file_stem().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let kv = read_ini(&ini);
        let dir = kv
            .get("path")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| avd_home.join(format!("{name}.avd")));
        claimed.push(dir.clone());
        if avd_running(ctx, &name) {
            continue;
        }
        ctx.note(&name);
        let label = match kv.get("target") {
            Some(t) => format!("{name} ({t})"),
            None => name.clone(),
        };
        let paths = if dir.is_dir() {
            vec![dir, ini]
        } else {
            vec![ini]
        };
        out.push(emulator(ANDROID, label, Target::Paths(paths)));
    }

    for dir in child_dirs(avd_home) {
        if dir.extension().is_none_or(|e| e != "avd") || claimed.contains(&dir) {
            continue;
        }
        let name = dir
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if avd_running(ctx, &name) {
            continue;
        }
        out.push(emulator(
            ANDROID,
            format!("{name} (orphaned)"),
            Target::dir(dir),
        ));
    }
    out
}

pub fn avd_process_pattern(name: &str) -> String {
    let escaped: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_string()
            } else {
                format!("\\{c}")
            }
        })
        .collect();
    format!("[q]emu-system.*(-avd |@){escaped}( |$)")
}

fn avd_running(ctx: &ScanContext, name: &str) -> bool {
    process_running(ctx, &avd_process_pattern(name))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimDevice {
    pub udid: String,
    pub available: bool,
    pub booted: bool,
}

pub fn parse_simctl(raw_json: &str) -> Vec<SimDevice> {
    let Ok(v) = json::parse_str(raw_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(devices) = v.get("devices").and_then(JsonVal::as_object) {
        for (_, list) in devices {
            for d in list.as_array().into_iter().flatten() {
                let udid = d.get("udid").and_then(JsonVal::as_str).unwrap_or("");
                if udid.is_empty() {
                    continue;
                }
                out.push(SimDevice {
                    udid: udid.to_string(),
                    available: d
                        .get("isAvailable")
                        .and_then(JsonVal::as_bool)
                        .unwrap_or(true),
                    booted: d.get("state").and_then(JsonVal::as_str) == Some("Booted"),
                });
            }
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlistDevice {
    pub name: String,
    pub runtime: String,
    pub booted: bool,
    pub deleted: bool,
}

pub fn parse_device_plist(xml: &str) -> Option<PlistDevice> {
    let name = plist_value(xml, "name", "string")?;
    let runtime = plist_value(xml, "runtime", "string")
        .map(|r| short_runtime(&r))
        .unwrap_or_default();
    let state = plist_value(xml, "state", "integer").and_then(|s| s.parse::<i64>().ok());
    Some(PlistDevice {
        name,
        runtime,
        booted: state == Some(BOOTED_STATE),
        deleted: xml_after_key(xml, "isDeleted").is_some_and(|rest| rest.starts_with("<true/>")),
    })
}

fn xml_after_key<'a>(xml: &'a str, key: &str) -> Option<&'a str> {
    let marker = format!("<key>{key}</key>");
    let at = xml.find(&marker)? + marker.len();
    Some(xml[at..].trim_start())
}

fn plist_value(xml: &str, key: &str, tag: &str) -> Option<String> {
    let rest = xml_after_key(xml, key)?.strip_prefix(&format!("<{tag}>"))?;
    let end = rest.find(&format!("</{tag}>"))?;
    Some(
        rest[..end]
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

pub fn short_runtime(runtime: &str) -> String {
    let tail = runtime.rsplit('.').next().unwrap_or(runtime);
    match tail.split_once('-') {
        Some((platform, version)) => format!("{platform} {}", version.replace('-', ".")),
        None => tail.to_string(),
    }
}

fn ios(ctx: &ScanContext, devices_dir: &Path) -> Vec<Candidate> {
    let dirs = child_dirs(devices_dir);
    if dirs.is_empty() {
        return Vec::new();
    }
    let simctl: Option<HashMap<String, SimDevice>> = if ctx.runner.which("xcrun").is_some() {
        ctx.note("xcrun simctl list devices");
        let listed = ctx
            .runner
            .run("xcrun", &["simctl", "list", "devices", "-j"], None);
        listed.is_success().then(|| {
            parse_simctl(&listed.stdout)
                .into_iter()
                .map(|d| (d.udid.clone(), d))
                .collect()
        })
    } else {
        None
    };

    let mut out = Vec::new();
    for dir in dirs {
        if let Some(cand) = ios_device_candidate(ctx, dir, simctl.as_ref()) {
            out.push(cand);
        }
    }
    out
}

fn ios_device_candidate(
    ctx: &ScanContext,
    dir: PathBuf,
    simctl: Option<&HashMap<String, SimDevice>>,
) -> Option<Candidate> {
    let udid = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let plist = dir.join("device.plist");
    ctx.note(&udid);
    let read = ctx.runner.run(
        "plutil",
        &["-convert", "xml1", "-o", "-", &plist.to_string_lossy()],
        None,
    );
    let info = read
        .is_success()
        .then(|| parse_device_plist(&read.stdout))
        .flatten()
        .filter(|d| !d.deleted);
    let listed = simctl.and_then(|m| m.get(&udid));
    if listed.is_some_and(|d| d.booted) {
        return None;
    }
    let Some(info) = info else {
        return Some(emulator(
            IOS,
            format!("{udid} (orphaned)"),
            Target::dir(dir),
        ));
    };
    if info.booted {
        return None;
    }
    let mut detail = info.runtime;
    if listed.is_some_and(|d| !d.available) {
        detail.push_str(", unavailable");
    }
    let label = if detail.is_empty() {
        info.name
    } else {
        format!("{} ({detail})", info.name)
    };
    let target = if listed.is_some() {
        Target::action(
            "xcrun",
            &["simctl", "delete", &udid],
            None,
            Freed::Paths(vec![dir]),
        )
    } else {
        Target::dir(dir)
    };
    Some(emulator(IOS, label, target))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;

    fn scan(home: &Path, runner: &FakeRunner) -> Vec<Candidate> {
        let roots: Vec<PathBuf> = vec![];
        let c = ctx(&roots, &[], home, vec![], runner);
        let mut out = android(&c, &home.join(".android/avd"));
        out.extend(ios(
            &c,
            &home.join("Library/Developer/CoreSimulator/Devices"),
        ));
        out
    }

    type Cand = Candidate;

    fn find<'a>(found: &'a [Cand], label: &str) -> &'a Cand {
        found
            .iter()
            .find(|c| c.label == label)
            .unwrap_or_else(|| panic!("{label}: {found:?}"))
    }

    fn avd(home: &Path, name: &str, target: &str) {
        let avd = home.join(".android/avd");
        let dir = avd.join(format!("{name}.avd"));
        fs::create_dir_all(&dir).unwrap();
        fs::write_string(&dir.join("userdata-qemu.img"), vec![0u8; 64]).unwrap();
        fs::write_string(
            &avd.join(format!("{name}.ini")),
            format!(
                "avd.ini.encoding=UTF-8\npath={}\npath.rel=avd/{name}.avd\ntarget={target}\n",
                dir.display()
            ),
        )
        .unwrap();
    }

    fn idle_pgrep() -> FakeRunner {
        FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::failure(1, String::new()))
    }

    #[test]
    fn android_avds_orphans_running_filter_and_env_precedence() {
        let tmp = TempSandbox::new();
        let home = tmp.path();
        avd(home, "Pixel_9", "android-35");
        avd(home, "a11-phone", "android-30");
        fs::create_dir_all(&home.join(".android/avd/Ghost.avd")).unwrap();
        let found = scan(home, &idle_pgrep());
        assert_eq!(found.len(), 3);
        let pixel = find(&found, "Pixel_9 (android-35)");
        assert_eq!(pixel.group, ANDROID);
        assert_eq!(pixel.tier, Tier::Global);
        let Target::Paths(paths) = &pixel.target else {
            panic!("{pixel:?}");
        };
        assert!(paths[0].ends_with(".android/avd/Pixel_9.avd"));
        assert!(paths[1].ends_with(".android/avd/Pixel_9.ini"));
        assert!(matches!(
            find(&found, "Ghost (orphaned)").target,
            Target::Path { .. }
        ));

        let busy = FakeRunner::new(&["pgrep"])
            .respond_if("pgrep", "Pixel_9", RunResult::success("42".into()))
            .respond("pgrep", RunResult::failure(1, String::new()));
        let busy_found = scan(home, &busy);
        assert!(!busy_found.iter().any(|c| c.label.starts_with("Pixel_9")));

        assert_eq!(
            avd_process_pattern("Pixel_9.x"),
            "[q]emu-system.*(-avd |@)Pixel_9\\.x( |$)"
        );
        let h = Path::new("/h");
        let lookup = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| (*v).to_string())
            }
        };
        assert_eq!(avd_home(h, lookup(&[])), PathBuf::from("/h/.android/avd"));
        assert_eq!(
            avd_home(h, lookup(&[("ANDROID_USER_HOME", "/u")])),
            PathBuf::from("/u/avd")
        );
        assert_eq!(
            avd_home(
                h,
                lookup(&[("ANDROID_USER_HOME", "/u"), ("ANDROID_EMULATOR_HOME", "/e")])
            ),
            PathBuf::from("/e/avd")
        );
        assert_eq!(
            avd_home(
                h,
                lookup(&[("ANDROID_EMULATOR_HOME", "/e"), ("ANDROID_AVD_HOME", "/a")])
            ),
            PathBuf::from("/a")
        );
    }

    fn sims(home: &Path, udids: &[&str]) {
        let devices = home.join("Library/Developer/CoreSimulator/Devices");
        for u in udids {
            fs::create_dir_all(&devices.join(u).join("data")).unwrap();
            fs::write_string(&devices.join(u).join("device.plist"), b"").unwrap();
        }
    }

    const PLIST_AAA: &str = "<dict><key>isDeleted</key><false/><key>name</key><string>iPhone 15</string><key>runtime</key><string>com.apple.CoreSimulator.SimRuntime.iOS-17-2</string><key>state</key><integer>1</integer></dict>";
    const PLIST_BBB: &str = "<dict><key>isDeleted</key><false/><key>name</key><string>Old</string><key>runtime</key><string>com.apple.CoreSimulator.SimRuntime.iOS-15-0</string><key>state</key><integer>1</integer></dict>";
    const PLIST_DDD: &str = "<dict><key>isDeleted</key><false/><key>name</key><string>Live</string><key>runtime</key><string>com.apple.CoreSimulator.SimRuntime.iOS-17-2</string><key>state</key><integer>3</integer></dict>";

    fn plutil(runner: FakeRunner) -> FakeRunner {
        runner
            .respond_if("plutil", "AAA", RunResult::success(PLIST_AAA.into()))
            .respond_if("plutil", "BBB", RunResult::success(PLIST_BBB.into()))
            .respond_if("plutil", "DDD", RunResult::success(PLIST_DDD.into()))
    }

    #[test]
    fn ios_simulators_with_and_without_simctl_and_xml_parsers() {
        let tmp = TempSandbox::new();
        let home = tmp.path();
        sims(home, &["AAA", "BBB", "CCC", "DDD"]);
        let no_simctl = plutil(FakeRunner::new(&["xcrun"]))
            .respond("xcrun", RunResult::failure(69, "license".into()));
        let found = scan(home, &no_simctl);
        let iphone = find(&found, "iPhone 15 (iOS 17.2)");
        assert!(iphone.target.path().is_some_and(|p| p.ends_with("AAA")));
        find(&found, "CCC (orphaned)");
        assert!(!found.iter().any(|c| c.label.starts_with("Live")));

        let tmp2 = TempSandbox::new();
        sims(tmp2.path(), &["AAA", "BBB", "DDD"]);
        let listed = r#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-17-2":[
            {"udid":"AAA","name":"iPhone 15","isAvailable":true,"state":"Shutdown"},
            {"udid":"BBB","name":"Old","isAvailable":false,"state":"Shutdown"},
            {"udid":"DDD","name":"Live","isAvailable":true,"state":"Booted"}]}}"#;
        let with_simctl =
            plutil(FakeRunner::new(&["xcrun"])).respond("xcrun", RunResult::success(listed.into()));
        let found2 = scan(tmp2.path(), &with_simctl);
        assert_eq!(found2.len(), 2);
        find(&found2, "Old (iOS 15.0, unavailable)");

        let xml = "<dict><key>lastBootedAt</key><date>2026-07-08T15:38:19Z</date>\
                   <key>name</key><string>Dan&apos;s &amp; iPad</string>\
                   <key>runtime</key><string>com.apple.CoreSimulator.SimRuntime.iOS-26-5</string>\
                   <key>state</key><integer>3</integer></dict>";
        let d = parse_device_plist(xml).unwrap();
        assert_eq!(d.name, "Dan's & iPad");
        assert_eq!(d.runtime, "iOS 26.5");
        assert!(d.booted && !d.deleted);
        assert_eq!(
            short_runtime("com.apple.CoreSimulator.SimRuntime.watchOS-10-0"),
            "watchOS 10.0"
        );
        assert!(parse_simctl("not json").is_empty());
    }
}
