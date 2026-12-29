use std::collections::HashMap;
pub use std::fs::{DirEntry, Metadata};
use std::fs::{File, OpenOptions, ReadDir};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub fn home_dir() -> PathBuf {
    if let Some(override_home) = super::env::var_os("HOME") {
        let p = PathBuf::from(override_home);
        if p.is_absolute() {
            return p;
        }
    }
    dirs::home_dir().unwrap_or_default()
}

pub struct FileLock {
    _file: File,
}

impl Drop for FileLock {
    fn drop(&mut self) {
        use std::os::unix::io::AsRawFd;
        super::sys::unlock_fd(self._file.as_raw_fd());
    }
}

pub fn try_lock_file(lock_path: &Path) -> std::io::Result<Option<FileLock>> {
    use std::os::unix::io::AsRawFd;
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path)?;
    Ok(super::sys::try_flock_fd(file.as_raw_fd())?.then_some(FileLock { _file: file }))
}

pub fn lock_file_blocking(lock_path: &Path) -> std::io::Result<FileLock> {
    use std::os::unix::io::AsRawFd;
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path)?;
    super::sys::flock_fd_blocking(file.as_raw_fd())?;
    Ok(FileLock { _file: file })
}

pub fn read_to_string(path: &Path) -> std::io::Result<String> {
    std::fs::read_to_string(path)
}

pub fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("cannot read {}: {err}", path.display())),
    }
}

pub fn write_string(path: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    std::fs::write(path, contents)
}

pub fn create_empty_file(path: &Path) -> std::io::Result<()> {
    File::create(path).map(|_| ())
}

pub fn read_head_line(path: &Path, max_bytes: usize) -> Option<String> {
    read_head_lossy(path, max_bytes)?
        .lines()
        .next()
        .map(str::to_string)
}

pub fn read_head_lossy(path: &Path, max_bytes: usize) -> Option<String> {
    use std::io::Read;
    let mut f = File::open(path).ok()?;
    let mut buf = vec![0u8; max_bytes];
    let n = f.read(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf[..n]).into_owned())
}

pub fn read_tail_lossy(path: &Path, max_bytes: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(max_bytes)))
        .ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

pub fn atomic_write(path: &Path, ext: &str, contents: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension(ext);
    std::fs::write(&tmp, contents).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub fn append_line(path: &Path, line: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{line}")
}

pub struct AppendFile {
    file: File,
}

impl AppendFile {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self { file })
    }

    pub fn write_line(&mut self, line: &str) -> std::io::Result<()> {
        writeln!(self.file, "{line}")
    }
}

pub fn read_lines(path: &Path) -> std::io::Result<Vec<String>> {
    use std::io::{BufRead, BufReader};
    let file = File::open(path)?;
    BufReader::new(file).lines().collect()
}

#[cfg(unix)]
pub fn metadata_device(meta: &Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.dev())
}

#[cfg(not(unix))]
pub fn metadata_device(_meta: &Metadata) -> Option<u64> {
    None
}

#[cfg(unix)]
pub fn metadata_hardlink_id(meta: &Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    (meta.nlink() > 1).then(|| (meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
pub fn metadata_hardlink_id(_meta: &Metadata) -> Option<(u64, u64)> {
    None
}

#[cfg(unix)]
pub fn metadata_disk_bytes(meta: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks().saturating_mul(512)
}

#[cfg(not(unix))]
pub fn metadata_disk_bytes(meta: &Metadata) -> u64 {
    meta.len()
}

#[cfg(unix)]
pub fn metadata_uid(meta: &Metadata) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.uid())
}

#[cfg(not(unix))]
pub fn metadata_uid(_meta: &Metadata) -> Option<u32> {
    None
}

#[cfg(unix)]
pub fn is_special_file(meta: &Metadata) -> bool {
    use std::os::unix::fs::FileTypeExt;
    let ft = meta.file_type();
    ft.is_socket() || ft.is_fifo() || ft.is_block_device() || ft.is_char_device()
}

#[cfg(not(unix))]
pub fn is_special_file(_meta: &Metadata) -> bool {
    false
}

pub fn set_modified_time(path: &Path, when: std::time::SystemTime) -> std::io::Result<()> {
    let f = File::open(path)?;
    f.set_modified(when)
}

pub fn create_dir_all(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

pub fn remove_file(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

pub fn remove_dir_all(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(err)
            if err.kind() == std::io::ErrorKind::PermissionDenied
                || err.kind() == std::io::ErrorKind::DirectoryNotEmpty
                || err.raw_os_error() == Some(66) =>
        {
            let mut last_err = err;
            for _ in 0..3 {
                match force_remove_dir_tree(path) {
                    Ok(()) => return Ok(()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                    Err(e) => last_err = e,
                }
            }
            Err(last_err)
        }
        Err(err) => Err(err),
    }
}

fn make_writable(path: &Path, is_dir: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if !meta.file_type().is_symlink() {
                let mode = meta.permissions().mode();
                let needed = if is_dir { mode | 0o700 } else { mode | 0o600 };
                if needed != mode {
                    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(needed));
                }
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = is_dir;
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                perms.set_readonly(false);
                let _ = std::fs::set_permissions(path, perms);
            }
        }
    }
}

fn force_remove_dir_tree(dir: &Path) -> std::io::Result<()> {
    make_writable(dir, true);
    loop {
        let entries: Vec<_> = match std::fs::read_dir(dir) {
            Ok(rd) => rd.collect::<Result<Vec<_>, _>>()?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        if entries.is_empty() {
            break;
        }
        for entry in entries {
            let p = entry.path();
            let ft = match entry.file_type() {
                Ok(t) => t,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            if ft.is_dir() && !ft.is_symlink() {
                force_remove_dir_tree(&p)?;
            } else {
                make_writable(&p, false);
                match std::fs::remove_file(&p) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
        }
    }
    match std::fs::remove_dir(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

pub fn canonicalize(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path)
}

pub fn canonicalize_or_self(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn metadata(path: &Path) -> std::io::Result<Metadata> {
    std::fs::metadata(path)
}

pub fn symlink_metadata(path: &Path) -> std::io::Result<Metadata> {
    std::fs::symlink_metadata(path)
}

pub fn read_dir(path: &Path) -> std::io::Result<ReadDir> {
    std::fs::read_dir(path)
}

pub fn hard_link(original: &Path, link: &Path) -> std::io::Result<()> {
    std::fs::hard_link(original, link)
}

#[cfg(unix)]
pub fn unix_symlink(original: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(original, link)
}

#[cfg(unix)]
pub fn set_unix_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

pub trait TextStore: Send + Sync {
    fn load(&self, path: &Path) -> Result<Option<String>, String>;
    fn save(&self, path: &Path, contents: &str) -> Result<(), String>;
}

pub struct OsTextStore;

impl TextStore for OsTextStore {
    fn load(&self, path: &Path) -> Result<Option<String>, String> {
        read_optional(path)
    }

    fn save(&self, path: &Path, contents: &str) -> Result<(), String> {
        atomic_write(path, "tmp", contents)
    }
}

#[derive(Default)]
pub struct FakeTextStore {
    files: Mutex<HashMap<PathBuf, String>>,
}

impl FakeTextStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl TextStore for FakeTextStore {
    fn load(&self, path: &Path) -> Result<Option<String>, String> {
        Ok(self.files.lock().unwrap().get(path).cloned())
    }

    fn save(&self, path: &Path, contents: &str) -> Result<(), String> {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), contents.to_string());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject() -> FakeTextStore {
        FakeTextStore::new()
    }

    fn assert_store_contract(store: &dyn TextStore, root: &Path) {
        let p = root.join("sub/sample.txt");
        assert_eq!(store.load(&p).unwrap(), None);
        store.save(&p, "hello").unwrap();
        assert_eq!(store.load(&p).unwrap().as_deref(), Some("hello"));
    }

    #[test]
    fn os_and_fake_text_stores_satisfy_contract_and_locks_are_exclusive() {
        let dir = tempfile::TempDir::new().unwrap();
        assert_store_contract(&OsTextStore, dir.path());
        assert_store_contract(&subject(), Path::new("/mem"));

        let lock_path = dir.path().join("clean.lock");
        let first = try_lock_file(&lock_path).unwrap();
        assert!(first.is_some());
        assert!(try_lock_file(&lock_path).unwrap().is_none());
    }
}
