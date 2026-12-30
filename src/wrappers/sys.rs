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

pub const fn has_undeletable_flags(flags: u32) -> bool {
    const MASK: u32 = 0x0000_0002
        | 0x0000_0004
        | 0x0000_0010
        | 0x0002_0000
        | 0x0004_0000
        | 0x0008_0000
        | 0x0010_0000;
    (flags & MASK) != 0
}

#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd"
))]
pub fn is_os_undeletable(path: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::lstat(c.as_ptr(), &mut st) } != 0 {
        return false;
    }
    has_undeletable_flags(st.st_flags)
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd"
)))]
pub fn is_os_undeletable(_path: &Path) -> bool {
    false
}

#[cfg(target_os = "macos")]
pub fn set_user_immutable(path: &Path, immutable: bool) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let flags: libc::c_uint = if immutable { 0x0000_0002 } else { 0 };
    if unsafe { libc::chflags(c.as_ptr(), flags) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

pub fn stdin_is_tty() -> bool {
    unsafe { libc::isatty(libc::STDIN_FILENO) == 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    const PROTECTED_BITS: [u32; 7] = [
        0x0000_0002,
        0x0000_0004,
        0x0000_0010,
        0x0002_0000,
        0x0004_0000,
        0x0008_0000,
        0x0010_0000,
    ];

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

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn undeletable_flag_mask_matches_exact_bsd_immutable_and_nounlink_bits(
            raw in any::<u32>(),
            extra in any::<u32>(),
            bit_idx in 0usize..7,
        ) {
            let union_mask = PROTECTED_BITS.iter().fold(0u32, |acc, &b| acc | b);
            let cleared = raw & !union_mask;
            prop_assert!(!has_undeletable_flags(cleared));
            prop_assert!(has_undeletable_flags(cleared | PROTECTED_BITS[bit_idx]));
            prop_assert_eq!(has_undeletable_flags(raw), (raw & union_mask) != 0);
            if has_undeletable_flags(raw) {
                prop_assert!(has_undeletable_flags(raw | extra));
            }
        }

        #[test]
        fn non_positive_pids_are_never_alive(non_positive in i32::MIN..=0i32) {
            prop_assert!(!pid_alive(non_positive));
        }
    }
}
