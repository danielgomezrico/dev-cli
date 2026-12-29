use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::super::candidate::{display_path, Candidate, Category, Size, Target, Tier};
use super::emulators::{avd_home, read_ini};
use crate::engine::scan_types::{
    child_dirs, existing, process_running, tier_unless_busy, ScanContext, Scanner,
};
use crate::wrappers::{env, fs};

pub struct AndroidSdkScanner;

const EMULATOR_PROCESS: &str = "[q]emu-system";
const GRADLE_DAEMON_PROCESS: &str = "[G]radleDaemon";

impl Scanner for AndroidSdkScanner {
    fn category(&self) -> Category {
        Category::Android
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let home = &ctx.home;
        let android = home.join(".android");
        let mut out = Vec::new();

        let gradle_home = env::var("GRADLE_USER_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".gradle"));
        let daemon = gradle_home.join("daemon");
        for p in existing(vec![
            android.join("cache"),
            android.join("build-cache"),
            daemon.clone(),
        ]) {
            let tier = if p == daemon {
                tier_unless_busy(process_running(ctx, GRADLE_DAEMON_PROCESS))
            } else {
                Tier::Local
            };
            out.push(Candidate::new(
                Category::Android,
                "SDK caches",
                display_path(&p, home),
                Target::dir(p),
                Size::Unknown,
                tier,
            ));
        }

        let emulator_running = process_running(ctx, EMULATOR_PROCESS);
        let locks = avd_lock_files(&android.join("avd"));
        if !locks.is_empty() && !emulator_running {
            for p in locks {
                out.push(Candidate::new(
                    Category::Android,
                    "Stale AVD lock files",
                    display_path(&p, home),
                    Target::file(p),
                    Size::Unknown,
                    Tier::Local,
                ));
            }
        }

        if let Some(sdk) = sdk_root(home, env::var) {
            let avds = avd_home(home, env::var);
            out.extend(system_images(&sdk, &avds, emulator_running));
            out.extend(ndks(&sdk));
        }
        out
    }
}

pub fn sdk_root(home: &Path, lookup: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let default = if cfg!(target_os = "macos") {
        home.join("Library/Android/sdk")
    } else {
        home.join("Android/Sdk")
    };
    ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .filter_map(|k| {
            lookup(k)
                .filter(|v| !v.trim().is_empty())
                .map(PathBuf::from)
        })
        .chain(std::iter::once(default))
        .find(|p| p.starts_with(home) && p.is_dir())
}

pub fn avds_per_image(avd_home: &Path) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for avd in child_dirs(avd_home) {
        if avd.extension().is_none_or(|e| e != "avd") {
            continue;
        }
        let kv = read_ini(&avd.join("config.ini"));
        let Some(api) = kv
            .get("image.sysdir.1")
            .and_then(|s| s.split('/').skip_while(|c| *c != "system-images").nth(1))
        else {
            continue;
        };
        let name = avd
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        map.entry(api.to_string()).or_default().push(name);
    }
    map
}

fn system_images(sdk: &Path, avd_home: &Path, emulator_running: bool) -> Vec<Candidate> {
    let used = avds_per_image(avd_home);
    child_dirs(&sdk.join("system-images"))
        .into_iter()
        .filter_map(|dir| {
            let api = dir.file_name()?.to_string_lossy().into_owned();
            let (label, tier) = match used.get(&api) {
                Some(_) if emulator_running => return None,
                Some(avds) => (format!("{api} · used by {}", avds.join(", ")), Tier::Global),
                None => (format!("{api} · no AVD uses it"), Tier::Local),
            };
            Some(Candidate::new(
                Category::Android,
                "System images",
                label,
                Target::dir(dir),
                Size::Unknown,
                tier,
            ))
        })
        .collect()
}

fn ndks(sdk: &Path) -> Vec<Candidate> {
    let mut dirs = child_dirs(&sdk.join("ndk"));
    dirs.extend(existing(vec![sdk.join("ndk-bundle")]));
    dirs.into_iter()
        .map(|dir| {
            let label = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            Candidate::new(
                Category::Android,
                "NDK",
                label,
                Target::dir(dir),
                Size::Unknown,
                Tier::Global,
            )
        })
        .collect()
}

pub fn avd_lock_files(avd_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for avd in child_dirs(avd_dir) {
        if avd.extension().and_then(|e| e.to_str()) != Some("avd") {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&avd) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("lock") {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;

    fn fixture(home: &Path) {
        fs::create_dir_all(&home.join(".android/cache")).unwrap();
        fs::create_dir_all(&home.join(".android/avd/Pixel.avd")).unwrap();
        fs::write_string(
            &home.join(".android/avd/Pixel.avd/hardware-qemu.ini.lock"),
            b"",
        )
        .unwrap();
        fs::write_string(&home.join(".android/avd/Pixel.avd/config.ini"), b"").unwrap();
        fs::create_dir_all(&home.join(".gradle/daemon")).unwrap();
    }

    fn sdk_fixture(home: &Path) -> PathBuf {
        let sdk = home.join("sdk");
        for d in [
            "system-images/android-35/google_apis/arm64-v8a",
            "system-images/android-27/default/arm64-v8a",
            "ndk/27.0.1",
            "ndk/28.2.1",
        ] {
            fs::create_dir_all(&sdk.join(d)).unwrap();
        }
        let avd = home.join(".android/avd/Pixel.avd");
        fs::create_dir_all(&avd).unwrap();
        fs::write_string(
            &avd.join("config.ini"),
            "image.sysdir.1=system-images/android-35/google_apis/arm64-v8a/\n",
        )
        .unwrap();
        sdk
    }

    #[test]
    fn lists_caches_locks_and_respects_running_processes() {
        let tmp = TempSandbox::new();
        fixture(tmp.path());
        let idle =
            FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::failure(1, String::new()));
        let roots: Vec<PathBuf> = vec![];
        let found = AndroidSdkScanner.scan(&ctx(&roots, &[], tmp.path(), vec![], &idle));
        let labels: Vec<&str> = found.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "~/.android/cache",
                "~/.gradle/daemon",
                "~/.android/avd/Pixel.avd/hardware-qemu.ini.lock"
            ]
        );

        let busy = FakeRunner::new(&["pgrep"]).respond("pgrep", RunResult::success("123".into()));
        let busy_found = AndroidSdkScanner.scan(&ctx(&roots, &[], tmp.path(), vec![], &busy));
        assert!(busy_found.iter().all(|c| !c.label.ends_with(".lock")));
        let daemon = busy_found
            .iter()
            .find(|c| c.label == "~/.gradle/daemon")
            .unwrap();
        assert_eq!(daemon.tier, Tier::Global);
        assert_eq!(busy_found[0].tier, Tier::Local);
    }

    #[test]
    fn sdk_root_and_system_images_and_ndks() {
        let tmp = TempSandbox::new();
        let sdk = sdk_fixture(tmp.path());
        let env_sdk = sdk.display().to_string();
        assert_eq!(
            sdk_root(tmp.path(), |k| (k == "ANDROID_SDK_ROOT")
                .then(|| env_sdk.clone())),
            Some(sdk.clone())
        );
        assert_eq!(sdk_root(tmp.path(), |_| None), None);
        assert_eq!(sdk_root(tmp.path(), |_| Some("/opt".into())), None);

        let avds = tmp.path().join(".android/avd");
        let labels = |running: bool| -> Vec<(String, Tier)> {
            system_images(&sdk, &avds, running)
                .into_iter()
                .map(|c| (c.label, c.tier))
                .collect()
        };
        assert_eq!(
            labels(false),
            vec![
                ("android-27 · no AVD uses it".into(), Tier::Local),
                ("android-35 · used by Pixel".into(), Tier::Global),
            ]
        );
        assert_eq!(
            labels(true),
            vec![("android-27 · no AVD uses it".into(), Tier::Local)]
        );
        let ndk: Vec<String> = ndks(&sdk).into_iter().map(|c| c.label).collect();
        assert_eq!(ndk, vec!["27.0.1", "28.2.1"]);
    }
}
