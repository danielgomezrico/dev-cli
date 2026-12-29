use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::super::candidate::{display_path, Candidate, Category, Size, Target, Tier};
use super::worktrees::{discover_tmp_zombies, prune_covered_descendants, worktree_gitdir};
use crate::engine::scan_types::{ScanContext, Scanner};
use crate::wrappers::{fs, sys};

pub struct TempScanner;

impl Scanner for TempScanner {
    fn category(&self) -> Category {
        Category::Temp
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let mut out = Vec::new();

        for z in prune_covered_descendants(&discover_tmp_zombies(&ctx.tmp_roots)) {
            out.push(Candidate::new(
                Category::Temp,
                "zombie worktrees",
                display_path(&z, &ctx.home),
                Target::dir(z),
                Size::Skipped,
                Tier::Local,
            ));
        }

        let owner = fs::metadata(&ctx.home)
            .ok()
            .and_then(|m| fs::metadata_uid(&m));
        for root in &ctx.tmp_roots {
            ctx.note(format!("listing {}", root.display()));
            let group = display_path(root, &ctx.home);
            for (path, is_dir) in stale_entries(root, ctx.now, ctx.tmp_age, owner) {
                let label = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let target = if is_dir {
                    Target::dir(path)
                } else {
                    Target::file(path)
                };
                out.push(Candidate::new(
                    Category::Temp,
                    group.clone(),
                    label,
                    target,
                    Size::Unknown,
                    Tier::Local,
                ));
            }
        }
        out
    }
}

pub fn is_protected_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with("com.apple.")
        || lower.contains("lock")
        || name.ends_with(".sock")
        || name.starts_with(".X11-unix")
        || name.starts_with(".ICE-unix")
        || name.starts_with(".font-unix")
        || name.starts_with(".XIM-unix")
        || name.starts_with("tmux-")
        || name.starts_with("ssh-")
        || matches!(name, "powerlog" | "sessions" | "KSOutOfProcessFetcher")
}

pub fn stale_entries(
    root: &Path,
    now: SystemTime,
    age: std::time::Duration,
    owner: Option<u32>,
) -> Vec<(PathBuf, bool)> {
    let cutoff = now.checked_sub(age).unwrap_or(SystemTime::UNIX_EPOCH);
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_protected_name(name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let ft = meta.file_type();
        if ft.is_symlink() || fs::is_special_file(&meta) || sys::is_os_undeletable(&path) {
            continue;
        }
        if let (Some(owner), Some(uid)) = (owner, fs::metadata_uid(&meta)) {
            if uid != owner {
                continue;
            }
        }
        if ft.is_dir() && worktree_gitdir(&path).is_some() {
            continue;
        }
        if newest_mtime(&path, &meta, STALE_DEPTH).is_some_and(|m| m < cutoff) {
            out.push((path, ft.is_dir()));
        }
    }
    out.sort();
    out
}

const STALE_DEPTH: usize = 2;

pub(super) fn newest_mtime(path: &Path, meta: &fs::Metadata, depth: usize) -> Option<SystemTime> {
    let own = meta.modified().ok()?;
    if depth == 0 || !meta.is_dir() {
        return Some(own);
    }
    let children = fs::read_dir(path).into_iter().flatten().flatten();
    Some(
        children
            .filter_map(|e| {
                let m = fs::symlink_metadata(&e.path()).ok()?;
                newest_mtime(&e.path(), &m, depth - 1)
            })
            .fold(own, SystemTime::max),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::test_support::TempSandbox;
    use std::time::Duration;

    fn age(path: &Path, days: u64) {
        let when = SystemTime::now() - Duration::from_secs(days * 24 * 3600);
        fs::set_modified_time(path, when).unwrap();
    }

    #[test]
    fn lists_only_old_owned_plain_entries_and_respects_protected_names() {
        let tmp = TempSandbox::new();
        let root = tmp.path();
        fs::create_dir_all(&root.join("old-dir/inner")).unwrap();
        fs::write_string(&root.join("old-dir/inner/f"), b"x").unwrap();
        age(&root.join("old-dir/inner/f"), 10);
        age(&root.join("old-dir/inner"), 10);
        age(&root.join("old-dir"), 10);
        fs::write_string(&root.join("old.txt"), b"x").unwrap();
        age(&root.join("old.txt"), 10);
        fs::write_string(&root.join("fresh.txt"), b"x").unwrap();
        fs::create_dir_all(&root.join("com.apple.launchd.abc")).unwrap();
        age(&root.join("com.apple.launchd.abc"), 10);
        fs::create_dir_all(&root.join("powerlog")).unwrap();
        age(&root.join("powerlog"), 10);
        #[cfg(unix)]
        fs::unix_symlink(&root.join("old.txt"), &root.join("link")).unwrap();

        let got = stale_entries(
            root,
            SystemTime::now(),
            Duration::from_secs(3 * 86_400),
            None,
        );
        let names: Vec<String> = got
            .iter()
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["old-dir", "old.txt"]);
        assert!(got[0].1 && !got[1].1);

        for n in [
            "com.apple.launchd.9jkZ",
            "com.apple.CoreSimulator.SimDevice.ABC",
            "agent.sock",
            "powerlog",
            "sessions",
            "tmux-501",
            "logioptionsplus_agent_instance_lock",
            "foo.LOCK",
        ] {
            assert!(is_protected_name(n), "{n}");
        }
        for n in ["claude-501", "pip-build-abc", "foo.txt"] {
            assert!(!is_protected_name(n), "{n}");
        }
    }

    #[test]
    fn skips_live_and_unmounted_worktrees_and_recent_descendant_writes() {
        let tmp = TempSandbox::new();
        let root = tmp.path().to_path_buf();
        let live_gitdir = root.join("repo/.git/worktrees/live");
        fs::create_dir_all(&live_gitdir).unwrap();
        fs::create_dir_all(&root.join("live")).unwrap();
        fs::write_string(
            &root.join("live/.git"),
            format!("gitdir: {}\n", live_gitdir.display()),
        )
        .unwrap();
        age(&root.join("live"), 30);
        fs::create_dir_all(&root.join("zombie")).unwrap();
        fs::write_string(&root.join("zombie/.git"), "gitdir: /nonexistent/x\n").unwrap();
        let runner = FakeRunner::new(&[]);
        let roots: Vec<PathBuf> = vec![];
        let found = TempScanner.scan(&ctx(&roots, &[], tmp.path(), vec![root], &runner));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].group, "zombie worktrees");
        assert_eq!(found[0].size, Size::Skipped);

        let deep = TempSandbox::new();
        fs::create_dir_all(&deep.path().join("session/inner")).unwrap();
        fs::write_string(&deep.path().join("session/inner/live.json"), b"x").unwrap();
        age(&deep.path().join("session/inner"), 10);
        age(&deep.path().join("session"), 10);
        fs::create_dir_all(&deep.path().join("offline")).unwrap();
        fs::write_string(
            &deep.path().join("offline/.git"),
            "gitdir: /Volumes/dev-test-not-mounted-7f3a/r/.git/worktrees/x\n",
        )
        .unwrap();
        age(&deep.path().join("offline"), 30);
        assert!(stale_entries(
            deep.path(),
            SystemTime::now(),
            Duration::from_secs(3 * 86_400),
            None
        )
        .is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn skips_macos_immutable_or_nounlink_flagged_entries() {
        let tmp = TempSandbox::new();
        let locked_dir = tmp.path().join("AudioComponentRegistrar");
        let normal_dir = tmp.path().join("normal-cache");
        fs::create_dir_all(&locked_dir).unwrap();
        fs::create_dir_all(&normal_dir).unwrap();
        age(&locked_dir, 10);
        age(&normal_dir, 10);
        sys::set_user_immutable(&locked_dir, true).unwrap();

        let got = stale_entries(
            tmp.path(),
            SystemTime::now(),
            Duration::from_secs(3 * 86_400),
            None,
        );
        sys::set_user_immutable(&locked_dir, false).unwrap();
        let names: Vec<String> = got
            .iter()
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["normal-cache"]);
        assert!(sys::has_undeletable_flags(0x0010_0000));
    }
}
