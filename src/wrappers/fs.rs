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
    let f = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(max_bytes.min(4096));
    f.take(max_bytes as u64).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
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

fn unique_tmp_path(path: &Path, ext: &str) -> PathBuf {
    use std::cell::Cell;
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
    let name = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let tmp_name = format!(".{name}.{}-t{tid}-{n}.{ext}", super::env::process_id());
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

pub fn atomic_write(path: &Path, ext: &str, contents: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
    }
    let tmp = unique_tmp_path(path, ext);
    std::fs::write(&tmp, contents).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot write {}: {e}", path.display())
    })
}

pub fn replace_contents(path: &Path, contents: &str, new_mode: u32) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let path = canonicalize_or_self(path);
    let describe = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(describe)?;
    }
    let mode = std::fs::metadata(&path).map_or(new_mode, |m| m.permissions().mode() & 0o777);
    let tmp = unique_tmp_path(&path, "tmp");
    let written = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(mode)
        .open(&tmp)
        .and_then(|mut file| {
            file.write_all(contents.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&tmp, &path));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        describe(e)
    })
}

pub fn each_line(path: &Path, mut visit: impl FnMut(&str)) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader};
    let mut reader = BufReader::with_capacity(1 << 18, File::open(path)?);
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line)? > 0 {
        visit(&String::from_utf8_lossy(&line));
        line.clear();
    }
    Ok(())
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

pub fn metadata_mode(meta: &Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode()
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
    use crate::wrappers::test_support::prop::*;
    use crate::wrappers::test_support::TempSandbox;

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
        let dir = TempSandbox::new();
        assert_store_contract(&OsTextStore, dir.path());
        assert_store_contract(&subject(), Path::new("/mem"));

        let lock_path = dir.path().join("clean.lock");
        let first = try_lock_file(&lock_path).unwrap();
        assert!(first.is_some());
        assert!(try_lock_file(&lock_path).unwrap().is_none());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(12))]

        #[test]
        fn os_text_store_and_fake_text_store_behave_identically(
            ops in collection::vec(
                (any::<bool>(), "[a-z]{1,4}/[a-z]{1,6}\\.txt", "[A-Za-z0-9 _\\n:-]{0,48}"),
                1..8
            )
        ) {
            let dir = TempSandbox::new();
            let fake = subject();
            let fake_root = Path::new("/virtual");
            for (is_save, rel, content) in ops {
                let os_path = dir.path().join(&rel);
                let mem_path = fake_root.join(&rel);
                if is_save {
                    OsTextStore.save(&os_path, &content).unwrap();
                    fake.save(&mem_path, &content).unwrap();
                    let parent_entries: Vec<String> = read_dir(os_path.parent().unwrap())
                        .unwrap()
                        .flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect();
                    prop_assert!(parent_entries.iter().all(|n| !n.ends_with(".tmp")));
                }
                prop_assert_eq!(
                    OsTextStore.load(&os_path).unwrap(),
                    fake.load(&mem_path).unwrap()
                );
            }
        }

        #[test]
        fn append_lines_and_bounded_head_tail_reads_match_slices(
            lines in collection::vec("[A-Za-z0-9 _:-]{0,24}", 1..12),
            window in 0usize..64,
        ) {
            let dir = TempSandbox::new();
            let log_path = dir.path().join("events.log");
            for line in &lines {
                append_line(&log_path, line).unwrap();
            }
            prop_assert_eq!(read_lines(&log_path).unwrap(), lines);

            let full = read_to_string(&log_path).unwrap();
            let head_cap = window.min(full.len());
            let tail_start = full.len().saturating_sub(window);
            prop_assert_eq!(
                read_head_lossy(&log_path, window).unwrap(),
                full[..head_cap].to_string()
            );
            prop_assert_eq!(
                read_tail_lossy(&log_path, window as u64).unwrap(),
                full[tail_start..].to_string()
            );
            let expected_head_line = full[..head_cap].lines().next().map(str::to_string);
            prop_assert_eq!(read_head_line(&log_path, window), expected_head_line);
        }
    }
}
