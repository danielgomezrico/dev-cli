use std::path::{Path, PathBuf};

use super::super::candidate::{Candidate, Category, Freed, Size, Target, Tier};
use super::plist;
use crate::engine::scan_types::{ScanContext, Scanner};
use crate::wrappers::process::Runner;

pub struct SnapshotsScanner;

const DATA_VOLUME: &str = "/System/Volumes/Data";
const SYSTEM_VOLUMES: &str = "/System/Volumes";

impl Scanner for SnapshotsScanner {
    fn category(&self) -> Category {
        Category::Snapshots
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        if ctx.runner.which("diskutil").is_none() {
            return Vec::new();
        }
        let mounts = ctx.runner.run("mount", &[], None);
        if !mounts.is_success() {
            ctx.warn("mounted volumes could not be read, snapshots not listed");
            return Vec::new();
        }
        parse_apfs_volumes(&mounts.stdout)
            .iter()
            .flat_map(|volume| volume_candidates(ctx, volume))
            .collect()
    }
}

fn volume_candidates(ctx: &ScanContext, volume: &Path) -> Vec<Candidate> {
    ctx.note(format!("diskutil apfs listSnapshots {}", volume.display()));
    let Some(found) = list(ctx.runner, &volume.to_string_lossy()) else {
        ctx.warn(format!(
            "snapshots of {} could not be read",
            volume.display()
        ));
        return Vec::new();
    };
    found
        .iter()
        .filter_map(|s| Some(candidate(volume, s, &restore_point_label(volume, &s.name)?)))
        .collect()
}

fn candidate(volume: &Path, snapshot: &Snapshot, label: &str) -> Candidate {
    let mount = volume.to_string_lossy();
    Candidate::new(
        Category::Snapshots,
        mount.as_ref(),
        label,
        Target::action(
            "diskutil",
            &["apfs", "deleteSnapshot", &mount, "-uuid", &snapshot.uuid],
            None,
            Freed::VolumeSpace(volume.to_path_buf()),
        ),
        Size::Unknown,
        Tier::Global,
    )
    .with_hold(if snapshot.purgeable {
        "restore point; macOS drops it when space runs low"
    } else {
        "restore point; keeps its space until deleted"
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub name: String,
    pub uuid: String,
    pub purgeable: bool,
}

fn list(runner: &dyn Runner, volume: &str) -> Option<Vec<Snapshot>> {
    let listed = runner.run(
        "diskutil",
        &["apfs", "listSnapshots", "-plist", volume],
        None,
    );
    listed.is_success().then(|| parse_snapshots(&listed.stdout))
}

pub fn parse_snapshots(xml: &str) -> Vec<Snapshot> {
    xml.split("<dict>")
        .filter_map(|entry| {
            Some(Snapshot {
                name: plist::value(entry, "SnapshotName", "string")?,
                uuid: plist::value(entry, "SnapshotUUID", "string")?,
                purgeable: plist::is_true(entry, "Purgeable"),
            })
        })
        .collect()
}

pub fn parse_apfs_volumes(mounts: &str) -> Vec<PathBuf> {
    mounts
        .lines()
        .filter_map(|line| {
            let (_, rest) = line.split_once(" on ")?;
            let (path, options) = rest.rsplit_once(" (")?;
            let mut options = options.trim_end_matches(')').split(", ");
            let is_writable_apfs =
                options.next() == Some("apfs") && options.all(|o| o != "read-only");
            let volume = PathBuf::from(path);
            let is_os_volume =
                volume.starts_with(SYSTEM_VOLUMES) && volume != Path::new(DATA_VOLUME);
            (is_writable_apfs && !is_os_volume).then_some(volume)
        })
        .collect()
}

pub fn restore_point_label(volume: &Path, name: &str) -> Option<String> {
    if let Some(date) = name
        .strip_prefix("com.apple.TimeMachine.")
        .and_then(|rest| rest.strip_suffix(".local"))
    {
        return Some(format!("Time Machine {}", readable_date(date)));
    }
    let is_of_backup_tool = !name.starts_with("com.apple.") && volume == Path::new(DATA_VOLUME);
    is_of_backup_tool.then(|| name.to_string())
}

fn readable_date(date: &str) -> String {
    match date.rsplit_once('-') {
        Some((day, time)) if time.len() == 6 && time.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{day} {}:{}:{}", &time[..2], &time[2..4], &time[4..])
        }
        _ => date.to_string(),
    }
}

pub fn is_already_gone(runner: &dyn Runner, exe: &str, args: &[&str]) -> bool {
    let ("diskutil", ["apfs", "deleteSnapshot", volume, "-uuid", uuid]) = (exe, args) else {
        return false;
    };
    list(runner, volume).is_some_and(|left| left.iter().all(|s| s.uuid != *uuid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::prop::*;
    use crate::wrappers::test_support::TempSandbox;
    use std::sync::Mutex;

    const MOUNTS: &str = "/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)
devfs on /dev (devfs, local, nobrowse)
/dev/disk3s6 on /System/Volumes/VM (apfs, local, noexec, journaled, noatime, nobrowse)
/dev/disk3s5 on /System/Volumes/Data (apfs, local, journaled, nobrowse, protect, root data)
/dev/disk5s1 on /Volumes/work on (ssd) (apfs, local, nodev, nosuid, journaled, noowners)
/dev/disk8s3 on /Volumes/Installer (hfs, local, nodev, nosuid, read-only, noowners)
";

    fn listed(snapshots: &[(&str, &str, bool)]) -> RunResult {
        let entries: String = snapshots
            .iter()
            .map(|(name, uuid, purgeable)| {
                format!(
                    "<dict>\n<key>LimitingContainerShrink</key>\n<true/>\n<key>Purgeable</key>\n<{purgeable}/>\n\
                     <key>SnapshotName</key>\n<string>{name}</string>\n<key>SnapshotUUID</key>\n\
                     <string>{uuid}</string>\n<key>SnapshotXID</key>\n<integer>1</integer>\n</dict>"
                )
            })
            .collect();
        RunResult::success(format!(
            "<plist version=\"1.0\"><dict><key>Snapshots</key><array>{entries}</array></dict></plist>"
        ))
    }

    fn subject(runner: &FakeRunner) -> (Vec<Candidate>, Vec<String>) {
        let home = TempSandbox::new();
        let warned = Mutex::new(Vec::new());
        let sink = |m: &str| warned.lock().unwrap().push(m.to_string());
        let mut c = ctx(&[], &[], home.path(), vec![], runner);
        c.warnings = &sink;
        let found = SnapshotsScanner.scan(&c);
        (found, warned.into_inner().unwrap())
    }

    fn mac() -> FakeRunner {
        FakeRunner::new(&["diskutil"]).respond("mount", RunResult::success(MOUNTS.into()))
    }

    #[test]
    fn lists_time_machine_and_backup_tool_snapshots_as_held_and_skips_the_rest() {
        let runner = mac()
            .respond_if(
                "diskutil",
                "/System/Volumes/Data",
                listed(&[
                    ("com.apple.TimeMachine.2026-12-31-122334.local", "TM", true),
                    ("com.apple.os.update-60587424", "OS", false),
                    ("com.bombich.ccc.A1", "CCC", false),
                ]),
            )
            .respond_if(
                "diskutil",
                "/Volumes/work",
                listed(&[
                    (
                        "com.apple.TimeMachine.2026-12-30-010203.backup",
                        "BAK",
                        false,
                    ),
                    ("com.bombich.ccc.B2", "HISTORY", false),
                    ("com.apple.TimeMachine.2026-12-30-010203.local", "EXT", true),
                ]),
            );
        let (found, warned) = subject(&runner);
        let labels: Vec<(&str, &str)> = found
            .iter()
            .map(|c| (c.group.as_str(), c.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            vec![
                ("/System/Volumes/Data", "Time Machine 2026-12-31 12:23:34"),
                ("/System/Volumes/Data", "com.bombich.ccc.A1"),
                ("/Volumes/work on (ssd)", "Time Machine 2026-12-30 01:02:03"),
            ]
        );
        assert!(found
            .iter()
            .all(|c| c.hold.is_some() && !c.default_selected() && c.size == Size::Unknown));
        assert!(found[0].hold.as_deref().unwrap().contains("macOS drops it"));
        assert!(found[1].hold.as_deref().unwrap().contains("until deleted"));
        assert_eq!(
            found[2].target,
            Target::action(
                "diskutil",
                &[
                    "apfs",
                    "deleteSnapshot",
                    "/Volumes/work on (ssd)",
                    "-uuid",
                    "EXT"
                ],
                None,
                Freed::VolumeSpace(PathBuf::from("/Volumes/work on (ssd)")),
            )
        );
        assert!(warned.is_empty());
    }

    #[test]
    fn missing_diskutil_is_silent_and_unreadable_tools_warn() {
        let linux = FakeRunner::new(&[]);
        assert_eq!(subject(&linux), (Vec::new(), Vec::new()));
        assert!(linux.calls().is_empty());

        let (found, warned) = subject(&FakeRunner::new(&["diskutil"]));
        assert!(found.is_empty());
        assert!(warned[0].contains("mounted volumes could not be read"));

        let (found, warned) = subject(&mac());
        assert!(found.is_empty());
        assert_eq!(warned.len(), 2);
        assert!(warned[0].contains("/System/Volumes/Data"));
    }

    #[test]
    fn a_snapshot_is_gone_only_when_a_readable_list_lacks_it() {
        let args = ["apfs", "deleteSnapshot", "/v", "-uuid", "A"];
        let holding = |snapshots| FakeRunner::new(&[]).respond("diskutil", listed(snapshots));
        assert!(is_already_gone(&holding(&[]), "diskutil", &args));
        assert!(is_already_gone(
            &holding(&[("n", "B", true)]),
            "diskutil",
            &args
        ));
        assert!(!is_already_gone(
            &holding(&[("n", "A", true)]),
            "diskutil",
            &args
        ));
        assert!(!is_already_gone(&FakeRunner::new(&[]), "diskutil", &args));
        assert!(!is_already_gone(
            &holding(&[]),
            "docker",
            &["image", "prune"]
        ));
    }

    proptest! {
        #[test]
        fn apple_snapshots_other_than_local_time_machine_are_never_listed(
            tail in "[A-Za-z0-9.-]{0,40}",
            on_data in any::<bool>(),
        ) {
            let volume = Path::new(if on_data { DATA_VOLUME } else { "/Volumes/x" });
            let name = format!("com.apple.{tail}");
            let is_local = tail.starts_with("TimeMachine.") && tail.ends_with(".local");
            prop_assert!(restore_point_label(volume, &name).is_none() || is_local);
        }

        #[test]
        fn parsers_never_panic_on_arbitrary_text(text in "\\PC{0,200}") {
            prop_assert!(parse_apfs_volumes(&text).len() <= text.lines().count());
            prop_assert!(parse_snapshots(&text).is_empty());
            prop_assert!(readable_date(&text).len() >= text.len());
        }
    }
}
