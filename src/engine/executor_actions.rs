use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::engine::candidate::{EntryKind, Freed, ItemId, Outcome, Size, Target};
use crate::engine::fs_size::{dir_size, SizeMode};
use crate::engine::safety::{assert_deletable, SafetyCtx};
use crate::engine::scan::docker::reclaimed;
use crate::engine::scan::snapshots;
use crate::engine::scan_types::existing;
use crate::engine::tree::SelectionTree;
use crate::wrappers::fs;
use crate::wrappers::process::{RunResult, Runner};
use crate::wrappers::sys;

pub struct ExecOptions {
    pub dry_run: bool,
    pub safety: SafetyCtx,
    pub size_mode: SizeMode,
    pub journal: PathBuf,
}

impl ExecOptions {
    pub fn for_home(home: &Path) -> Self {
        Self {
            dry_run: false,
            safety: SafetyCtx::from_home(home),
            size_mode: SizeMode::Apparent,
            journal: home.join(".cache/dev"),
        }
    }
}

pub fn remove(path: &Path, kind: EntryKind, journal: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || kind == EntryKind::File || !meta.is_dir() {
        fs::remove_file(path)
    } else {
        crate::engine::trash::remove_dir(path, journal)
    }
}

pub(crate) fn remove_all(
    paths: &[PathBuf],
    safety: &SafetyCtx,
    journal: &Path,
) -> Result<(), String> {
    for p in paths {
        if fs::symlink_metadata(p).is_err() {
            continue;
        }
        assert_deletable(p, safety).map_err(|e| format!("refused: {e}"))?;
    }
    for p in paths {
        match remove(p, EntryKind::Dir, journal) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", p.display())),
        }
    }
    Ok(())
}

pub(crate) fn done(
    item: ItemId,
    bytes_freed: u64,
    error: Option<String>,
    on_done: &(dyn Fn(&Outcome) + Sync),
) -> Outcome {
    let o = Outcome {
        item,
        bytes_freed,
        error,
    };
    on_done(&o);
    o
}

pub(crate) fn execute_actions(
    tree: &SelectionTree,
    actions: &[ItemId],
    runner: &dyn Runner,
    opts: &ExecOptions,
    on_done: &(dyn Fn(&Outcome) + Sync),
    outcomes: &mut Vec<Outcome>,
) {
    for &id in actions {
        if let Target::Paths(paths) = &tree.candidate(id).target {
            let size = tree.candidate(id).size.bytes();
            let result = if opts.dry_run {
                Ok(())
            } else {
                remove_all(paths, &opts.safety, &opts.journal)
            };
            outcomes.push(match result {
                Ok(()) => done(id, size, None, on_done),
                Err(e) => done(id, 0, Some(e), on_done),
            });
            continue;
        }
        if let Target::Action {
            exe,
            args,
            cwd,
            freed,
        } = &tree.candidate(id).target
        {
            let size = tree.candidate(id).size.bytes();
            if opts.dry_run {
                outcomes.push(done(id, size, None, on_done));
                continue;
            }
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let cwd_str = cwd.as_ref().map(|p| p.to_string_lossy().into_owned());
            let space_before = volume_free(freed);
            let result = run_action_command(runner, exe, &arg_refs, cwd_str.as_deref());
            if result.is_success() {
                let bytes = match freed {
                    Freed::Paths(affects) => {
                        freed_by_action(affects, tree.candidate(id).size, opts.size_mode)
                    }
                    Freed::Reported => reclaimed(&result.stdout).unwrap_or(size),
                    Freed::ScanSize => size,
                    Freed::VolumeSpace(_) => volume_free(freed).saturating_sub(space_before),
                };
                outcomes.push(done(id, bytes, None, on_done));
            } else if snapshots::is_already_gone(runner, exe, &arg_refs) {
                outcomes.push(done(id, 0, None, on_done));
            } else {
                let msg = if result.stderr.is_empty() {
                    format!("exit {}", result.exit_code)
                } else {
                    result.stderr.lines().last().unwrap_or("").to_string()
                };
                outcomes.push(done(id, 0, Some(msg), on_done));
            }
        }
    }
}

fn run_action_command(
    runner: &dyn Runner,
    exe: &str,
    args: &[&str],
    cwd: Option<&str>,
) -> RunResult {
    const ACTION_TIMEOUT: Duration = Duration::from_secs(60);
    let mut result = runner.run_timeout(exe, args, cwd, ACTION_TIMEOUT);
    if !result.is_success() && exe == "docker" && is_transient_docker_timeout(&result.stderr) {
        for _ in 0..2 {
            result = runner.run_timeout(exe, args, cwd, ACTION_TIMEOUT);
            if result.is_success() || !is_transient_docker_timeout(&result.stderr) {
                break;
            }
        }
    }
    result
}

pub fn is_transient_docker_timeout(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("_ping") && lower.contains("context deadline exceeded")
}

fn volume_free(freed: &Freed) -> u64 {
    match freed {
        Freed::VolumeSpace(volume) => sys::fs_space(volume).map_or(0, |(_, free)| free),
        _ => 0,
    }
}

fn freed_by_action(affects: &[PathBuf], size: Size, mode: SizeMode) -> u64 {
    match size {
        Size::Bytes(b) => b.saturating_sub(
            existing(affects.to_vec())
                .iter()
                .map(|p| dir_size(p, mode))
                .sum(),
        ),
        Size::Unknown | Size::Skipped => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::candidate::Category;
    use crate::engine::mothers::{candidate_mother, FakeRunner};
    use crate::wrappers::test_support::prop::*;
    use crate::wrappers::test_support::TempSandbox;

    fn delete_snapshot(runner: &FakeRunner) -> (u64, Option<String>) {
        let home = TempSandbox::new();
        let snapshot = candidate_mother()
            .category(Category::Snapshots)
            .target(Target::action(
                "diskutil",
                &["apfs", "deleteSnapshot", "/v", "-uuid", "A"],
                None,
                Freed::VolumeSpace(home.path().to_path_buf()),
            ))
            .size(Size::Unknown)
            .build();
        let tree = SelectionTree::build(vec![snapshot]);
        let opts = ExecOptions::for_home(home.path());
        let mut outcomes = Vec::new();
        execute_actions(&tree, &[ItemId(0)], runner, &opts, &|_| {}, &mut outcomes);
        let only = outcomes.remove(0);
        (only.bytes_freed, only.error)
    }

    #[test]
    fn a_snapshot_that_macos_already_dropped_is_no_failure_but_a_kept_one_is() {
        let refused = || RunResult::failure(1, "Error: not permitted (-69863)".into());
        let list = |uuid: &str| {
            RunResult::success(format!(
                "<dict><key>SnapshotName</key><string>n</string>\
                 <key>SnapshotUUID</key><string>{uuid}</string></dict>"
            ))
        };
        let dropped = FakeRunner::new(&[])
            .respond_if("diskutil", "deleteSnapshot", refused())
            .respond_if("diskutil", "listSnapshots", list("B"));
        assert_eq!(delete_snapshot(&dropped), (0, None));

        let kept = FakeRunner::new(&[])
            .respond_if("diskutil", "deleteSnapshot", refused())
            .respond_if("diskutil", "listSnapshots", list("A"));
        assert_eq!(
            delete_snapshot(&kept),
            (0, Some("Error: not permitted (-69863)".into()))
        );
    }

    #[test]
    fn detects_docker_ping_deadline_errors() {
        assert!(is_transient_docker_timeout(
            "ERROR: Get \"http://docker.sock/_ping\": context deadline exceeded"
        ));
        assert!(!is_transient_docker_timeout(
            "Cannot connect to the Docker daemon"
        ));
    }

    proptest! {
        #[test]
        fn non_ping_messages_are_not_transient_docker_timeouts(msg in "[a-z ]{0,40}") {
            if !msg.contains("_ping") {
                prop_assert!(!is_transient_docker_timeout(&msg));
            }
        }
    }
}
