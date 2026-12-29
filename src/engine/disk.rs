use std::path::{Path, PathBuf};

use crate::wrappers::{fs, sys};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    pub warn_free: u64,
    pub warn_pct: u64,
    pub warn_cap: u64,
    pub critical_free: u64,
    pub critical_pct: u64,
    pub critical_cap: u64,
}

impl Thresholds {
    pub fn standard() -> Self {
        const GB: u64 = 1 << 30;
        Self {
            warn_free: 20 * GB,
            warn_pct: 15,
            warn_cap: 100 * GB,
            critical_free: 5 * GB,
            critical_pct: 5,
            critical_cap: 25 * GB,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Warn,
    Critical,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Critical => "critical",
        }
    }
}

pub fn level(free: u64, total: u64, t: &Thresholds) -> Level {
    let pct = free.saturating_mul(100).checked_div(total).unwrap_or(100);
    let below = |abs: u64, p: u64, cap: u64| free < abs || (pct < p && free < cap);
    if below(t.critical_free, t.critical_pct, t.critical_cap) {
        Level::Critical
    } else if below(t.warn_free, t.warn_pct, t.warn_cap) {
        Level::Warn
    } else {
        Level::Ok
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub mount: PathBuf,
    pub device: u64,
    pub total: u64,
    pub free: u64,
    pub level: Level,
}

impl Volume {
    pub fn pct_free(&self) -> u64 {
        self.free
            .saturating_mul(100)
            .checked_div(self.total)
            .unwrap_or(100)
    }
}

pub fn volume_of(path: &Path, t: &Thresholds) -> Option<Volume> {
    let existing = path.ancestors().find(|p| fs::symlink_metadata(p).is_ok())?;
    let (total, free) = sys::fs_space(existing)?;
    Some(Volume {
        mount: sys::mount_point(existing),
        device: sys::device_of(existing)?,
        total,
        free,
        level: level(free, total, t),
    })
}

pub fn volumes(paths: &[PathBuf], t: &Thresholds) -> Vec<Volume> {
    let mut out: Vec<Volume> = Vec::new();
    for p in paths {
        if let Some(v) = volume_of(p, t) {
            if !out.iter().any(|o| o.device == v.device) {
                out.push(v);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::env;
    use crate::wrappers::test_support::prop::*;

    const GB: u64 = 1 << 30;

    type Thresh = Thresholds;

    fn subject() -> Thresh {
        Thresholds::standard()
    }

    #[test]
    fn levels_follow_thresholds_and_volume_of_tmp_resolves() {
        let t = subject();
        assert_eq!(level(4 * GB, 1000 * GB, &t), Level::Critical);
        assert_eq!(level(12 * GB, 200 * GB, &t), Level::Warn);
        assert_eq!(level(12 * GB, 1000 * GB, &t), Level::Critical);
        assert_eq!(level(180 * GB, 1000 * GB, &t), Level::Ok);
        assert_eq!(level(500 * GB, 4000 * GB, &t), Level::Ok);
        assert_eq!(level(50 * GB, 500 * GB, &t), Level::Warn);
        assert_eq!(level(20 * GB, 500 * GB, &t), Level::Critical);
        let v = volume_of(&env::temp_dir(), &t).unwrap();
        assert!(v.total > 0);
    }

    proptest! {
        #[test]
        fn level_never_worsens_as_free_space_grows(
            a in 0u64..(2000 * GB),
            b in 0u64..(2000 * GB),
            total in (100 * GB)..(4000 * GB),
        ) {
            let (lo, hi) = (a.min(b), a.max(b));
            let t = subject();
            prop_assert!(level(hi, total, &t) <= level(lo, total, &t));
        }
    }
}
