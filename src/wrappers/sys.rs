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

pub(super) fn end_process(pid: i32, by_force: bool) -> bool {
    let signal = if by_force {
        libc::SIGKILL
    } else {
        libc::SIGTERM
    };
    pid > 1 && unsafe { libc::kill(pid, signal) } == 0
}

pub fn thread_cpu_time() -> std::time::Duration {
    let mut now: libc::timespec = unsafe { std::mem::zeroed() };
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut now) };
    std::time::Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

pub(super) fn own_uid() -> u32 {
    unsafe { libc::getuid() }
}

#[cfg(target_os = "linux")]
pub(super) fn ticks_per_second() -> u64 {
    unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64
}

#[cfg(target_os = "macos")]
pub(super) mod mac {
    use std::ffi::{c_char, c_int, c_void, CStr};
    use std::mem::{size_of, zeroed};
    use std::ptr;

    pub struct ShortInfo {
        pub ppid: i32,
        pub uid: u32,
        pub name: String,
        pub is_zombie: bool,
    }

    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }

    extern "C" {
        fn mach_timebase_info(info: *mut Timebase) -> c_int;
    }

    fn nanoseconds(mach_ticks: u64) -> u64 {
        let mut base = Timebase { numer: 1, denom: 1 };
        let status = unsafe { mach_timebase_info(&mut base) };
        if status != 0 || base.denom == 0 {
            return mach_ticks;
        }
        (u128::from(mach_ticks) * u128::from(base.numer) / u128::from(base.denom)) as u64
    }

    pub fn all_pids() -> Vec<i32> {
        let count = unsafe { libc::proc_listallpids(ptr::null_mut(), 0) };
        if count <= 0 {
            return Vec::new();
        }
        let mut pids = vec![0i32; count as usize + 64];
        let bytes = (pids.len() * size_of::<i32>()) as c_int;
        let filled = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast::<c_void>(), bytes) };
        pids.truncate(filled.max(0) as usize);
        pids.retain(|pid| *pid > 0);
        pids
    }

    fn pid_info<T>(pid: i32, flavor: c_int) -> Option<T> {
        let mut info: T = unsafe { zeroed() };
        let size = size_of::<T>() as c_int;
        let got = unsafe {
            libc::proc_pidinfo(
                pid,
                flavor,
                0,
                ptr::addr_of_mut!(info).cast::<c_void>(),
                size,
            )
        };
        (got == size).then_some(info)
    }

    pub fn short_info(pid: i32) -> Option<ShortInfo> {
        let info: libc::proc_bsdshortinfo = pid_info(pid, libc::PROC_PIDT_SHORTBSDINFO)?;
        Some(ShortInfo {
            ppid: info.pbsi_ppid as i32,
            uid: info.pbsi_uid,
            name: text_of(&info.pbsi_comm),
            is_zombie: info.pbsi_status == libc::SZOMB,
        })
    }

    pub fn started_us(pid: i32) -> Option<u64> {
        let info: libc::proc_bsdinfo = pid_info(pid, libc::PROC_PIDTBSDINFO)?;
        (info.pbi_status != libc::SZOMB)
            .then_some(info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
    }

    pub fn usage(pid: i32) -> Option<(u64, u64)> {
        let mut info: libc::rusage_info_v0 = unsafe { zeroed() };
        let status = unsafe {
            libc::proc_pid_rusage(
                pid,
                libc::RUSAGE_INFO_V0,
                ptr::addr_of_mut!(info).cast::<libc::rusage_info_t>(),
            )
        };
        (status == 0).then_some((
            info.ri_phys_footprint,
            nanoseconds(info.ri_user_time + info.ri_system_time),
        ))
    }

    pub fn raw_args(pid: i32, buffer: &mut [u8]) -> Option<&[u8]> {
        let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        let mut size = buffer.len();
        let status = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                mib.len() as u32,
                buffer.as_mut_ptr().cast::<c_void>(),
                &mut size,
                ptr::null_mut(),
                0,
            )
        };
        if status != 0 {
            return None;
        }
        Some(&buffer[..size.min(buffer.len())])
    }

    fn text_of(raw: &[c_char]) -> String {
        let bytes: Vec<u8> = raw
            .iter()
            .take_while(|c| **c != 0)
            .map(|c| *c as u8)
            .collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn sysctl_value<T>(name: &CStr) -> Option<T> {
        let mut value: T = unsafe { zeroed() };
        let mut size = size_of::<T>();
        let status = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                ptr::addr_of_mut!(value).cast::<c_void>(),
                &mut size,
                ptr::null_mut(),
                0,
            )
        };
        (status == 0).then_some(value)
    }

    pub fn number_u64(name: &CStr) -> Option<u64> {
        sysctl_value(name)
    }

    pub fn number_i32(name: &CStr) -> Option<i32> {
        sysctl_value(name)
    }

    pub fn swap_used() -> Option<u64> {
        sysctl_value::<libc::xsw_usage>(c"vm.swapusage").map(|s| s.xsu_used)
    }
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
