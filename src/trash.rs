//! Deleting directories without a half-deleted window: rename into a
//! sibling `.dev-trash-<pid>-<n>` (same volume, atomic), then unlink.
//! A journal of in-flight trash dirs lets the next run finish what a
//! crashed run left behind. Also the global clean lock.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::sys;

const PREFIX: &str = ".dev-trash-";
static COUNTER: AtomicUsize = AtomicUsize::new(0);
static JOURNAL_LOCK: Mutex<()> = Mutex::new(());

pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".cache"))
        .join("dev")
}

/// Held for the whole delete phase of `dev purge` and `dev agent clean`.
pub struct CleanLock {
    _file: File,
}

/// `Ok(None)` when another dev run holds the lock.
pub fn lock(dir: &Path) -> std::io::Result<Option<CleanLock>> {
    std::fs::create_dir_all(dir)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("clean.lock"))?;
    Ok(sys::try_lock(&file)?.then_some(CleanLock { _file: file }))
}

/// Remove directory `path`: rename into trash when the parent is on the same
/// volume, then delete. Falls back to deleting in place.
pub fn remove_dir(path: &Path, journal_dir: &Path) -> std::io::Result<()> {
    let Some(parent) = path.parent() else {
        return std::fs::remove_dir_all(path);
    };
    if sys::device_of(parent) != sys::device_of(path) {
        return std::fs::remove_dir_all(path);
    }
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let trash = parent.join(format!("{PREFIX}{}-{n}", std::process::id()));
    journal_add(journal_dir, &trash)?;
    if std::fs::rename(path, &trash).is_err() {
        journal_drop(journal_dir, &trash);
        return std::fs::remove_dir_all(path);
    }
    let r = std::fs::remove_dir_all(&trash);
    if r.is_ok() {
        journal_drop(journal_dir, &trash);
    }
    r
}

/// Delete trash left by runs whose pid is gone. Returns how many were swept.
pub fn sweep(journal_dir: &Path) -> usize {
    let _g = JOURNAL_LOCK.lock();
    let path = journal_dir.join("trash.journal");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return 0;
    };
    let mut keep = String::new();
    let mut swept = 0;
    for line in text.lines() {
        let Some((pid, p)) = line.split_once('\t') else {
            continue;
        };
        let alive = pid.parse::<i32>().is_ok_and(sys::pid_alive);
        let p = PathBuf::from(p);
        let ours = p
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with(PREFIX));
        if alive {
            keep.push_str(line);
            keep.push('\n');
        } else if ours && std::fs::remove_dir_all(&p).is_ok() {
            swept += 1;
        } else if ours && p.exists() {
            keep.push_str(line);
            keep.push('\n');
        }
    }
    let _ = std::fs::write(&path, keep);
    swept
}

fn journal_add(dir: &Path, trash: &Path) -> std::io::Result<()> {
    let _g = JOURNAL_LOCK.lock();
    std::fs::create_dir_all(dir)?;
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("trash.journal"))?;
    writeln!(f, "{}\t{}", std::process::id(), trash.display())
}

fn journal_drop(dir: &Path, trash: &Path) {
    let _g = JOURNAL_LOCK.lock();
    let path = dir.join("trash.journal");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let needle = format!("\t{}", trash.display());
    let rest: String = text
        .lines()
        .filter(|l| !l.ends_with(&needle))
        .map(|l| format!("{l}\n"))
        .collect();
    let _ = std::fs::write(&path, rest);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn remove_dir_leaves_nothing_and_clears_journal() {
        let d = TempDir::new().unwrap();
        let j = d.path().join("cache");
        let target = d.path().join("proj/target");
        std::fs::create_dir_all(target.join("debug")).unwrap();
        std::fs::write(target.join("debug/x"), "1").unwrap();
        remove_dir(&target, &j).unwrap();
        assert!(!target.exists());
        let left: Vec<_> = std::fs::read_dir(d.path().join("proj")).unwrap().collect();
        assert!(left.is_empty());
        assert_eq!(
            std::fs::read_to_string(j.join("trash.journal")).unwrap(),
            ""
        );
    }

    #[test]
    fn sweep_removes_dead_runs_only() {
        let d = TempDir::new().unwrap();
        let j = d.path().join("cache");
        std::fs::create_dir_all(&j).unwrap();
        let dead = d.path().join(".dev-trash-999999-0");
        let live = d.path().join(".dev-trash-live-1");
        std::fs::create_dir_all(&dead).unwrap();
        std::fs::create_dir_all(&live).unwrap();
        std::fs::write(
            j.join("trash.journal"),
            format!(
                "999999\t{}\n{}\t{}\n",
                dead.display(),
                std::process::id(),
                live.display()
            ),
        )
        .unwrap();
        assert_eq!(sweep(&j), 1);
        assert!(!dead.exists());
        assert!(live.exists());
        assert!(std::fs::read_to_string(j.join("trash.journal"))
            .unwrap()
            .contains("live-1"));
    }

    #[test]
    fn sweep_never_touches_foreign_names() {
        let d = TempDir::new().unwrap();
        let j = d.path().join("cache");
        std::fs::create_dir_all(&j).unwrap();
        let precious = d.path().join("src");
        std::fs::create_dir_all(&precious).unwrap();
        std::fs::write(
            j.join("trash.journal"),
            format!("999999\t{}\n", precious.display()),
        )
        .unwrap();
        sweep(&j);
        assert!(precious.exists());
    }

    #[test]
    fn lock_is_exclusive_across_handles() {
        let d = TempDir::new().unwrap();
        let a = lock(d.path()).unwrap();
        assert!(a.is_some());
        assert!(lock(d.path()).unwrap().is_none());
        drop(a);
        // A child forked by a parallel test may hold the fd until it execs.
        let again = (0..50).any(|_| {
            let ok = lock(d.path()).unwrap().is_some();
            if !ok {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            ok
        });
        assert!(again);
    }
}
