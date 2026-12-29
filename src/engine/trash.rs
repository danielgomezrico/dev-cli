use std::cell::Cell;
use std::path::{Path, PathBuf};

use crate::wrappers::env;
use crate::wrappers::fs::{self, FileLock};
use crate::wrappers::sys;

const PREFIX: &str = ".dev-trash-";

pub fn cache_dir() -> PathBuf {
    env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| fs::home_dir().join(".cache"))
        .join("dev")
}

pub struct CleanLock {
    _lock: FileLock,
}

pub fn lock(dir: &Path) -> std::io::Result<Option<CleanLock>> {
    fs::create_dir_all(dir)?;
    Ok(fs::try_lock_file(&dir.join("clean.lock"))?.map(|l| CleanLock { _lock: l }))
}

fn unique_suffix() -> String {
    thread_local! {
        static SEQ: Cell<u64> = const { Cell::new(0) };
    }
    let n = SEQ.with(|c| {
        let cur = c.get();
        c.set(cur.wrapping_add(1));
        cur
    });
    let tid: String = format!("{:?}", std::thread::current().id())
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .collect();
    format!("t{tid}-{n}")
}

pub fn remove_dir(path: &Path, journal_dir: &Path) -> std::io::Result<()> {
    let Some(parent) = path.parent() else {
        return fs::remove_dir_all(path);
    };
    if sys::device_of(parent) != sys::device_of(path) {
        return fs::remove_dir_all(path);
    }
    let trash = parent.join(format!("{PREFIX}{}-{}", env::process_id(), unique_suffix()));
    journal_add(journal_dir, &trash)?;
    if fs::rename(path, &trash).is_err() {
        journal_drop(journal_dir, &trash);
        return fs::remove_dir_all(path);
    }
    let res = fs::remove_dir_all(&trash);
    if res.is_ok() {
        journal_drop(journal_dir, &trash);
    }
    res
}

pub fn sweep(journal_dir: &Path) -> usize {
    let _guard = fs::lock_file_blocking(&journal_dir.join("trash.journal.lock")).ok();
    let path = journal_dir.join("trash.journal");
    let Ok(text) = fs::read_to_string(&path) else {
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
        } else if ours && fs::remove_dir_all(&p).is_ok() {
            swept += 1;
        } else if ours && fs::symlink_metadata(&p).is_ok() {
            keep.push_str(line);
            keep.push('\n');
        }
    }
    if let Err(err) = fs::write_string(&path, keep) {
        crate::logger::w(format!("trash journal update failed: {err}"));
    }
    swept
}

fn journal_add(dir: &Path, trash: &Path) -> std::io::Result<()> {
    let _guard = fs::lock_file_blocking(&dir.join("trash.journal.lock"))?;
    fs::append_line(
        &dir.join("trash.journal"),
        &format!("{}\t{}", env::process_id(), trash.display()),
    )
}

fn journal_drop(dir: &Path, trash: &Path) {
    let _guard = fs::lock_file_blocking(&dir.join("trash.journal.lock")).ok();
    let path = dir.join("trash.journal");
    let Ok(text) = fs::read_to_string(&path) else {
        return;
    };
    let needle = format!("\t{}", trash.display());
    let rest: String = text
        .lines()
        .filter(|l| !l.ends_with(&needle))
        .map(|l| format!("{l}\n"))
        .collect();
    if let Err(err) = fs::write_string(&path, rest) {
        crate::logger::w(format!("trash journal cleanup failed: {err}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::TempSandbox;

    #[test]
    fn remove_dir_leaves_nothing_and_clears_journal() {
        let d = TempSandbox::new();
        let j = d.path().join("cache");
        let target = d.path().join("proj/target");
        fs::create_dir_all(&target.join("debug")).unwrap();
        fs::write_string(&target.join("debug/x"), "1").unwrap();
        remove_dir(&target, &j).unwrap();
        assert!(fs::symlink_metadata(&target).is_err());
        let left: Vec<_> = fs::read_dir(&d.path().join("proj")).unwrap().collect();
        assert!(left.is_empty());
        assert_eq!(fs::read_to_string(&j.join("trash.journal")).unwrap(), "");
    }

    #[test]
    fn sweep_removes_dead_runs_only_and_ignores_foreign_names() {
        let d = TempSandbox::new();
        let j = d.path().join("cache");
        fs::create_dir_all(&j).unwrap();
        let dead = d.path().join(".dev-trash-999999-0");
        let live = d.path().join(".dev-trash-live-1");
        let precious = d.path().join("src");
        fs::create_dir_all(&dead).unwrap();
        fs::create_dir_all(&live).unwrap();
        fs::create_dir_all(&precious).unwrap();
        fs::write_string(
            &j.join("trash.journal"),
            format!(
                "999999\t{}\n{}\t{}\n999999\t{}\n",
                dead.display(),
                env::process_id(),
                live.display(),
                precious.display()
            ),
        )
        .unwrap();
        assert_eq!(sweep(&j), 1);
        assert!(fs::symlink_metadata(&dead).is_err());
        assert!(fs::symlink_metadata(&live).is_ok());
        assert!(fs::symlink_metadata(&precious).is_ok());
    }

    #[test]
    fn lock_is_exclusive_across_handles() {
        let d = TempSandbox::new();
        let a = lock(d.path()).unwrap();
        assert!(a.is_some());
        assert!(lock(d.path()).unwrap().is_none());
        drop(a);
        assert!(lock(d.path()).unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn remove_dir_handles_readonly_sdk_subdirectories() {
        let d = TempSandbox::new();
        let j = d.path().join("cache");
        let sdk = d.path().join("fvm/versions/3.50.4");
        let ro_sub = sdk.join("bin/cache/pkg");
        fs::create_dir_all(&ro_sub).unwrap();
        fs::write_string(&ro_sub.join("engine.stamp"), "abc").unwrap();
        fs::set_unix_mode(&ro_sub, 0o555).unwrap();
        let res = remove_dir(&sdk, &j);
        if fs::symlink_metadata(&ro_sub).is_ok() {
            let _ = fs::set_unix_mode(&ro_sub, 0o755);
        }
        res.unwrap();
        assert!(fs::symlink_metadata(&sdk).is_err());
    }
}
