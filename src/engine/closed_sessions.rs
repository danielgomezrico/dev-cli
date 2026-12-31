use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::wrappers::fs;
use crate::wrappers::json::{self, JsonVal};

pub const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);
const FILE: &str = "closed-sessions.jsonl";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedSession {
    pub id: String,
    pub cwd: PathBuf,
}

impl ClosedSession {
    pub fn resume_command(&self) -> String {
        format!(
            "cd '{}' && claude --resume {}",
            self.cwd.to_string_lossy().replace('\'', "'\\''"),
            self.id
        )
    }
}

fn millis(at: SystemTime) -> u64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn entries(cache_dir: &Path, now: SystemTime) -> Vec<(u64, ClosedSession)> {
    let oldest = millis(now).saturating_sub(KEEP.as_millis() as u64);
    fs::read_to_string(&cache_dir.join(FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| json::parse_str(line).ok())
        .filter_map(|v| {
            let closed = v.get("closed_ms")?.as_u64()?;
            let session = ClosedSession {
                id: v.get("id")?.as_str()?.to_string(),
                cwd: PathBuf::from(v.get("cwd")?.as_str()?),
            };
            (closed >= oldest).then_some((closed, session))
        })
        .collect()
}

pub fn read(cache_dir: &Path, now: SystemTime) -> Vec<ClosedSession> {
    entries(cache_dir, now)
        .into_iter()
        .map(|(_, s)| s)
        .collect()
}

pub fn add(cache_dir: &Path, now: SystemTime, closing: &[ClosedSession]) -> Result<(), String> {
    if closing.is_empty() {
        return Ok(());
    }
    let mut kept = entries(cache_dir, now);
    kept.retain(|(_, old)| closing.iter().all(|new| new.id != old.id));
    kept.extend(closing.iter().map(|s| (millis(now), s.clone())));
    let text: String = kept
        .iter()
        .map(|(closed, s)| {
            json::to_minified_string(&json::obj([
                ("closed_ms", JsonVal::from(*closed)),
                ("id", JsonVal::from(s.id.as_str())),
                ("cwd", JsonVal::from(s.cwd.to_string_lossy().into_owned())),
            ])) + "\n"
        })
        .collect();
    fs::atomic_write(&cache_dir.join(FILE), "tmp", &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::{prop::*, TempSandbox};

    fn session(id: &str, cwd: &str) -> ClosedSession {
        ClosedSession {
            id: id.into(),
            cwd: cwd.into(),
        }
    }

    #[test]
    fn closed_session_is_remembered_for_a_week_and_then_dropped() {
        let dir = TempSandbox::new();
        let start = SystemTime::now();
        let first = session("a-1", "/work/it's");
        add(dir.path(), start, std::slice::from_ref(&first)).unwrap();
        assert_eq!(read(dir.path(), start + KEEP), vec![first.clone()]);
        assert_eq!(
            first.resume_command(),
            "cd '/work/it'\\''s' && claude --resume a-1"
        );

        let later = start + KEEP + Duration::from_secs(1);
        assert!(read(dir.path(), later).is_empty());
        let second = session("b-2", "/work/b");
        add(dir.path(), later, std::slice::from_ref(&second)).unwrap();
        let text = fs::read_to_string(&dir.path().join(FILE)).unwrap();
        assert!(!text.contains("a-1"), "{text}");
        assert_eq!(read(dir.path(), later), vec![second]);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        #[test]
        fn every_added_session_is_read_back_once(
            ids in collection::vec("[a-f0-9]{1,3}", 1..8),
            cwd in "/[ -~]{0,20}",
        ) {
            let dir = TempSandbox::new();
            let now = SystemTime::now();
            for id in &ids {
                add(dir.path(), now, &[session(id, &cwd)]).unwrap();
            }
            let mut found: Vec<String> = read(dir.path(), now).into_iter().map(|s| s.id).collect();
            found.sort();
            let mut wanted = ids;
            wanted.sort();
            wanted.dedup();
            prop_assert_eq!(found, wanted);
        }
    }
}
