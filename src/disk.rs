//! Free-space status per volume and the ok/warn/critical level.

use std::path::{Path, PathBuf};

use crate::sys;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    pub warn_free: u64,
    pub warn_pct: u64,
    pub warn_cap: u64,
    pub critical_free: u64,
    pub critical_pct: u64,
    pub critical_cap: u64,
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

/// Big disks don't warn forever: the % rule only applies under the cap.
pub fn level(free: u64, total: u64, t: &Thresholds) -> Level {
    let pct = if total == 0 {
        100
    } else {
        free.saturating_mul(100) / total
    };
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
        if self.total == 0 {
            100
        } else {
            self.free.saturating_mul(100) / self.total
        }
    }
}

pub fn volume_of(path: &Path, t: &Thresholds) -> Option<Volume> {
    let existing = path.ancestors().find(|p| p.exists())?;
    let (total, free) = sys::fs_space(existing)?;
    Some(Volume {
        mount: sys::mount_point(existing),
        device: sys::device_of(existing)?,
        total,
        free,
        level: level(free, total, t),
    })
}

/// Distinct volumes holding `paths`, in first-seen order.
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

    const GB: u64 = 1 << 30;

    fn t() -> Thresholds {
        Thresholds {
            warn_free: 20 * GB,
            warn_pct: 15,
            warn_cap: 100 * GB,
            critical_free: 5 * GB,
            critical_pct: 5,
            critical_cap: 25 * GB,
        }
    }

    #[test]
    fn levels_follow_thresholds() {
        assert_eq!(level(4 * GB, 1000 * GB, &t()), Level::Critical);
        assert_eq!(level(12 * GB, 200 * GB, &t()), Level::Warn);
        // 1.2% free and under the critical cap → critical even with 12 GB.
        assert_eq!(level(12 * GB, 1000 * GB, &t()), Level::Critical);
        assert_eq!(level(180 * GB, 1000 * GB, &t()), Level::Ok);
        // 4 TB disk, 500 GB free = 12.5%: above the cap, so no warning.
        assert_eq!(level(500 * GB, 4000 * GB, &t()), Level::Ok);
        // 10% free and under the cap → warn.
        assert_eq!(level(50 * GB, 500 * GB, &t()), Level::Warn);
        // 4% free, under the critical cap → critical.
        assert_eq!(level(20 * GB, 500 * GB, &t()), Level::Critical);
    }

    #[test]
    fn volume_of_tmp() {
        let v = volume_of(&std::env::temp_dir(), &t()).unwrap();
        assert!(v.total > 0);
    }
}
