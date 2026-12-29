use std::path::{Path, PathBuf};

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

pub fn device_of(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|m| m.dev())
}

pub fn mount_point(path: &Path) -> PathBuf {
    let Some(dev) = device_of(path) else {
        return path.to_path_buf();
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

pub fn pid_alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

pub(super) fn try_flock_fd(raw_fd: i32) -> std::io::Result<bool> {
    let r = unsafe { libc::flock(raw_fd, libc::LOCK_EX | libc::LOCK_NB) };
    if r == 0 {
        return Ok(true);
    }
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EWOULDBLOCK) {
        Ok(false)
    } else {
        Err(err)
    }
}

pub(super) fn flock_fd_blocking(raw_fd: i32) -> std::io::Result<()> {
    let r = unsafe { libc::flock(raw_fd, libc::LOCK_EX) };
    if r == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

pub(super) fn unlock_fd(raw_fd: i32) {
    unsafe {
        libc::flock(raw_fd, libc::LOCK_UN);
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
    fn mount_point_is_ancestor() {
        let t = std::env::temp_dir();
        assert!(t.starts_with(mount_point(&t)));
    }
}
