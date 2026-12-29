use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

pub use super::size_fmt::{compact_size, human_size, parse_size};
use crate::wrappers::{fs, parallel};

const PARALLEL_THRESHOLD: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeMode {
    Apparent,
    Disk,
}

pub fn dir_size(path: &Path, mode: SizeMode) -> u64 {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(_) => return 0,
    };
    let ft = meta.file_type();
    if ft.is_symlink() {
        return 0;
    }
    if ft.is_dir() {
        return Walk::new(mode, fs::metadata_device(&meta)).dir(path);
    }
    file_size(&meta, mode)
}

struct Walk {
    mode: SizeMode,
    dev: Option<u64>,
    seen: Mutex<HashSet<(u64, u64)>>,
}

impl Walk {
    fn new(mode: SizeMode, dev: Option<u64>) -> Self {
        Self {
            mode,
            dev,
            seen: Mutex::new(HashSet::new()),
        }
    }

    fn dir(&self, dir: &Path) -> u64 {
        let entries: Vec<_> = match fs::read_dir(dir) {
            Ok(rd) => rd.flatten().collect(),
            Err(_) => return 0,
        };
        if entries.len() < PARALLEL_THRESHOLD {
            entries
                .into_iter()
                .fold(0u64, |acc, e| acc.saturating_add(self.entry(e)))
        } else {
            parallel::map(entries, |e| self.entry(e))
                .into_iter()
                .fold(0u64, |acc, s| acc.saturating_add(s))
        }
    }

    fn entry(&self, entry: fs::DirEntry) -> u64 {
        let ft = match entry.file_type() {
            Ok(t) => t,
            Err(_) => return 0,
        };
        if ft.is_symlink() {
            return 0;
        }
        let Ok(meta) = entry.metadata() else {
            return 0;
        };
        if ft.is_dir() {
            if fs::metadata_device(&meta) != self.dev {
                return 0;
            }
            return self.dir(&entry.path());
        }
        let first_sighting = fs::metadata_hardlink_id(&meta).is_none_or(|id| {
            self.seen
                .lock()
                .map(|mut seen| seen.insert(id))
                .unwrap_or(true)
        });
        if first_sighting {
            file_size(&meta, self.mode)
        } else {
            0
        }
    }
}

fn file_size(meta: &fs::Metadata, mode: SizeMode) -> u64 {
    match mode {
        SizeMode::Apparent => meta.len(),
        SizeMode::Disk => fs::metadata_disk_bytes(meta),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::TempSandbox;

    #[test]
    fn sums_nested_files() {
        let tmp = TempSandbox::new();
        let root = tmp.path();
        fs::create_dir_all(&root.join("a/b")).unwrap();
        fs::write_string(&root.join("x"), vec![0u8; 100]).unwrap();
        fs::write_string(&root.join("a/y"), vec![0u8; 200]).unwrap();
        fs::write_string(&root.join("a/b/z"), vec![0u8; 300]).unwrap();
        assert_eq!(dir_size(root, SizeMode::Apparent), 600);
    }

    #[test]
    fn wide_dir_uses_parallel_path_and_still_sums() {
        let tmp = TempSandbox::new();
        for i in 0..(PARALLEL_THRESHOLD + 10) {
            fs::write_string(&tmp.path().join(format!("f{i}")), vec![0u8; 10]).unwrap();
        }
        assert_eq!(
            dir_size(tmp.path(), SizeMode::Apparent),
            10 * (PARALLEL_THRESHOLD as u64 + 10)
        );
    }

    #[test]
    fn file_root_returns_its_size_and_missing_is_zero() {
        let tmp = TempSandbox::new();
        let f = tmp.path().join("f");
        fs::write_string(&f, vec![0u8; 42]).unwrap();
        assert_eq!(dir_size(&f, SizeMode::Apparent), 42);
        assert_eq!(
            dir_size(Path::new("/definitely/not/here"), SizeMode::Apparent),
            0
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let tmp = TempSandbox::new();
        let outside = TempSandbox::new();
        fs::write_string(&outside.path().join("big"), vec![0u8; 10_000]).unwrap();
        fs::unix_symlink(outside.path(), &tmp.path().join("link")).unwrap();
        fs::write_string(&tmp.path().join("own"), vec![0u8; 5]).unwrap();
        assert_eq!(dir_size(tmp.path(), SizeMode::Apparent), 5);
        assert_eq!(dir_size(&tmp.path().join("link"), SizeMode::Apparent), 0);
    }

    #[cfg(unix)]
    #[test]
    fn disk_mode_counts_blocks_and_hardlinks_count_once() {
        let tmp = TempSandbox::new();
        fs::write_string(&tmp.path().join("f"), vec![0u8; 1]).unwrap();
        let disk = dir_size(tmp.path(), SizeMode::Disk);
        assert!(
            disk == 0 || disk.is_multiple_of(512),
            "disk size {disk} not block-aligned"
        );

        let hl = TempSandbox::new();
        fs::create_dir_all(&hl.path().join("a")).unwrap();
        fs::write_string(&hl.path().join("orig"), vec![0u8; 1000]).unwrap();
        fs::hard_link(&hl.path().join("orig"), &hl.path().join("a/link")).unwrap();
        for i in 0..PARALLEL_THRESHOLD {
            fs::hard_link(&hl.path().join("orig"), &hl.path().join(format!("l{i}"))).unwrap();
        }
        assert_eq!(dir_size(hl.path(), SizeMode::Apparent), 1000);
        assert_eq!(dir_size(&hl.path().join("a"), SizeMode::Apparent), 1000);
    }

    #[cfg(unix)]
    #[test]
    fn does_not_descend_into_other_devices() {
        let tmp = TempSandbox::new();
        fs::create_dir_all(&tmp.path().join("mnt")).unwrap();
        fs::write_string(&tmp.path().join("mnt/f"), vec![0u8; 100]).unwrap();
        fs::write_string(&tmp.path().join("own"), vec![0u8; 5]).unwrap();
        let walk = Walk::new(SizeMode::Apparent, Some(u64::MAX));
        assert_eq!(walk.dir(tmp.path()), 5);
    }
}
