//! Thin wrappers over OS calls (libc). Nothing else in the crate uses libc.

use std::fs::File;
use std::path::{Path, PathBuf};

/// Total and available bytes of the filesystem holding `path`.
pub fn fs_space(path: &Path) -> Option<(u64, u64)> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let frsize = st.f_frsize as u64;
    Some((st.f_blocks as u64 * frsize, st.f_bavail as u64 * frsize))
}

/// Device id of `path` (no symlink follow).
pub fn device_of(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|m| m.dev())
}

/// Mount point of the filesystem holding `path`: the highest ancestor on the same device.
pub fn mount_point(path: &Path) -> PathBuf {
    let dev = match device_of(path) {
        Some(d) => d,
        None => return path.to_path_buf(),
    };
    let mut cur = path.to_path_buf();
    while let Some(parent) = cur.parent() {
        if device_of(parent) != Some(dev) {
            break;
        }
        cur = parent.to_path_buf();
    }
    cur
}

/// Process exists (EPERM still means it exists).
pub fn pid_alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Exclusive non-blocking lock on `file`; held while the File lives.
/// `Ok(false)` when another process holds it.
pub fn try_lock(file: &File) -> std::io::Result<bool> {
    use std::os::unix::io::AsRawFd;
    let r = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if r == 0 {
        return Ok(true);
    }
    let e = std::io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
        Ok(false)
    } else {
        Err(e)
    }
}

pub fn stdin_is_tty() -> bool {
    unsafe { libc::isatty(libc::STDIN_FILENO) == 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_of_tmp_is_known() {
        let (total, avail) = fs_space(&std::env::temp_dir()).unwrap();
        assert!(total > 0 && avail <= total);
    }

    #[test]
    fn own_pid_alive_and_bogus_not() {
        assert!(pid_alive(std::process::id() as i32));
        assert!(!pid_alive(0));
    }

    #[test]
    fn lock_is_exclusive() {
        let dir = tempfile::TempDir::new().unwrap();
        let p = dir.path().join("l");
        let a = File::create(&p).unwrap();
        let b = File::open(&p).unwrap();
        assert!(try_lock(&a).unwrap());
        assert!(!try_lock(&b).unwrap());
    }

    #[test]
    fn mount_point_is_ancestor() {
        let t = std::env::temp_dir();
        assert!(t.starts_with(mount_point(&t)));
    }
}
