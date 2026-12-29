//! Append-only record of what `dev purge` / `dev agent clean` deleted.
//!
//! One JSON object per line in `<cache>/purge.log`: a `run-start` record, one
//! `item` record per attempted target, then a `run-end` record with totals.
//! Rotated to `purge.log.1` once it passes `MAX_BYTES`. Safe to call from
//! worker threads. Logging never fails a deletion: write errors are kept and
//! reported once at the end.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use super::candidate::{Category, ItemId, Outcome};
use super::preview;
use super::tree::SelectionTree;
use std::collections::HashSet;

pub const FILE_NAME: &str = "purge.log";
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Deleted,
    /// Skipped because a selected parent directory removes it.
    Covered,
    Refused,
    Failed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Deleted => "deleted",
            Status::Covered => "covered",
            Status::Refused => "refused",
            Status::Failed => "failed",
        }
    }

    /// Classify an executor error message.
    pub fn from_error(error: Option<&str>) -> Self {
        match error {
            None => Status::Deleted,
            Some(e) if e.starts_with("refused") => Status::Refused,
            Some(_) => Status::Failed,
        }
    }
}

/// One attempted target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub category: Category,
    pub label: String,
    /// Path(s) removed or command run.
    pub target: String,
    pub bytes_freed: u64,
    pub status: Status,
    pub error: Option<String>,
}

struct State {
    file: Option<File>,
    items: usize,
    deleted: usize,
    bytes: u64,
    write_error: Option<String>,
}

pub struct DeletionLog {
    path: PathBuf,
    run_id: String,
    started: Instant,
    state: Mutex<State>,
}

pub fn path_in(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

pub fn open_in(dir: &Path, source: &str) -> DeletionLog {
    DeletionLog::open_with_limit(dir, source, MAX_BYTES)
}

pub fn log_entry(tree: &SelectionTree, o: &Outcome, covered: &HashSet<ItemId>) -> Entry {
    let c = tree.candidate(o.item);
    let status = if o.error.is_none() && covered.contains(&o.item) {
        Status::Covered
    } else {
        Status::from_error(o.error.as_deref())
    };
    Entry {
        category: c.category,
        label: c.label.clone(),
        target: preview::describe(c),
        bytes_freed: o.bytes_freed,
        status,
        error: o.error.clone(),
    }
}

impl DeletionLog {
    /// Open (rotating first if too big) and write the `run-start` record.
    /// `source` names the command (`purge`, `agent-clean`).
    pub fn open(dir: &Path, source: &str) -> Self {
        Self::open_with_limit(dir, source, MAX_BYTES)
    }

    pub(crate) fn open_with_limit(dir: &Path, source: &str, max_bytes: u64) -> Self {
        let path = path_in(dir);
        let mut write_error = None;
        let file = std::fs::create_dir_all(dir)
            .and_then(|()| {
                rotate_if_big(&path, max_bytes)?;
                OpenOptions::new().create(true).append(true).open(&path)
            })
            .map_err(|e| write_error = Some(e.to_string()))
            .ok();
        let now = SystemTime::now();
        let run_id = format!(
            "{}-{}",
            now.duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            std::process::id()
        );
        let log = Self {
            path,
            run_id,
            started: Instant::now(),
            state: Mutex::new(State {
                file,
                items: 0,
                deleted: 0,
                bytes: 0,
                write_error,
            }),
        };
        log.write(json!({
            "ts": rfc3339(now),
            "run": log.run_id,
            "event": "run-start",
            "source": source,
        }));
        log
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn record(&self, e: &Entry) {
        if let Ok(mut s) = self.state.lock() {
            s.items += 1;
            if e.status == Status::Deleted {
                s.deleted += 1;
                s.bytes = s.bytes.saturating_add(e.bytes_freed);
            }
        }
        let mut v = json!({
            "ts": rfc3339(SystemTime::now()),
            "run": self.run_id,
            "event": "item",
            "status": e.status.as_str(),
            "category": e.category.slug(),
            "label": e.label,
            "target": e.target,
            "bytes_freed": e.bytes_freed,
        });
        if let Some(err) = &e.error {
            v["error"] = Value::String(err.clone());
        }
        self.write(v);
    }

    /// Write the `run-end` record. Returns the first write error, if any.
    pub fn finish(self) -> Option<String> {
        let (items, deleted, bytes) = match self.state.lock() {
            Ok(s) => (s.items, s.deleted, s.bytes),
            Err(_) => (0, 0, 0),
        };
        self.write(json!({
            "ts": rfc3339(SystemTime::now()),
            "run": self.run_id,
            "event": "run-end",
            "items": items,
            "deleted": deleted,
            "bytes_freed": bytes,
            "elapsed_ms": self.started.elapsed().as_millis() as u64,
        }));
        self.state.into_inner().ok().and_then(|s| s.write_error)
    }

    fn write(&self, v: Value) {
        let Ok(mut s) = self.state.lock() else {
            return;
        };
        let line = format!("{v}\n");
        let res = match s.file.as_mut() {
            Some(f) => f.write_all(line.as_bytes()),
            None => return,
        };
        if let Err(e) = res {
            s.write_error.get_or_insert_with(|| e.to_string());
        }
    }
}

fn rotate_if_big(path: &Path, max_bytes: u64) -> std::io::Result<()> {
    match std::fs::metadata(path) {
        Ok(m) if m.len() >= max_bytes => {
            let mut old = path.as_os_str().to_owned();
            old.push(".1");
            std::fs::rename(path, PathBuf::from(old))
        }
        _ => Ok(()),
    }
}

/// Records of the most recent run in the log (start, items, end).
pub fn last_run(dir: &Path) -> std::io::Result<Vec<Value>> {
    let file = File::open(path_in(dir))?;
    let mut run: Vec<Value> = Vec::new();
    for line in BufReader::new(file).lines() {
        let Ok(v) = serde_json::from_str::<Value>(&line?) else {
            continue;
        };
        if v["event"] == "run-start" {
            run.clear();
        }
        run.push(v);
    }
    Ok(run)
}

/// UTC `YYYY-MM-DDTHH:MM:SSZ` without a date library (Howard Hinnant's
/// civil-from-days).
pub fn rfc3339(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::time::Duration;
    use tempfile::TempDir;

    fn entry(i: usize, status: Status) -> Entry {
        Entry {
            category: Category::Projects,
            label: format!("item{i}"),
            target: format!("/p/{i}"),
            bytes_freed: 10,
            status,
            error: (status != Status::Deleted).then(|| "boom".to_string()),
        }
    }

    fn lines(dir: &Path) -> Vec<Value> {
        std::fs::read_to_string(path_in(dir))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn writes_start_items_end_as_jsonl() {
        let tmp = TempDir::new().unwrap();
        let log = DeletionLog::open(tmp.path(), "purge");
        log.record(&entry(0, Status::Deleted));
        log.record(&entry(1, Status::Failed));
        log.record(&entry(2, Status::Refused));
        assert!(log.finish().is_none());
        let v = lines(tmp.path());
        assert_eq!(v.len(), 5);
        assert_eq!(v[0]["event"], "run-start");
        assert_eq!(v[0]["source"], "purge");
        assert_eq!(v[1]["status"], "deleted");
        assert_eq!(v[1]["target"], "/p/0");
        assert_eq!(v[1]["category"], "projects");
        assert!(v[1].get("error").is_none());
        assert_eq!(v[2]["error"], "boom");
        assert_eq!(v[3]["status"], "refused");
        assert_eq!(v[4]["event"], "run-end");
        assert_eq!(v[4]["items"], 3);
        assert_eq!(v[4]["deleted"], 1);
        assert_eq!(v[4]["bytes_freed"], 10);
        let run = &v[0]["run"];
        assert!(v.iter().all(|r| &r["run"] == run));
    }

    #[test]
    fn concurrent_records_never_interleave() {
        let tmp = TempDir::new().unwrap();
        let log = DeletionLog::open(tmp.path(), "purge");
        let got = crate::wrappers::parallel::map((0..500).collect(), |i| {
            log.record(&entry(i, Status::Deleted));
        });
        assert_eq!(got.len(), 500);
        log.finish();
        let v = lines(tmp.path());
        assert_eq!(v.len(), 502);
        assert_eq!(v[501]["bytes_freed"], 5000);
    }

    #[test]
    fn rotates_when_over_limit_and_keeps_one_old_file() {
        let tmp = TempDir::new().unwrap();
        for _ in 0..3 {
            let log = DeletionLog::open_with_limit(tmp.path(), "purge", 200);
            for i in 0..5 {
                log.record(&entry(i, Status::Deleted));
            }
            log.finish();
        }
        let current = std::fs::read_to_string(path_in(tmp.path())).unwrap();
        assert_eq!(current.lines().count(), 7, "only the last run");
        assert!(tmp.path().join("purge.log.1").exists());
        assert!(!tmp.path().join("purge.log.2").exists());
    }

    #[test]
    fn last_run_returns_only_newest_run() {
        let tmp = TempDir::new().unwrap();
        let a = DeletionLog::open(tmp.path(), "purge");
        a.record(&entry(0, Status::Deleted));
        a.finish();
        let b = DeletionLog::open(tmp.path(), "agent-clean");
        b.record(&entry(1, Status::Deleted));
        b.record(&entry(2, Status::Deleted));
        b.finish();
        let run = last_run(tmp.path()).unwrap();
        assert_eq!(run.len(), 4);
        assert_eq!(run[0]["source"], "agent-clean");
    }

    #[test]
    fn unwritable_dir_reports_error_without_panicking() {
        let tmp = TempDir::new().unwrap();
        let blocker = tmp.path().join("file");
        std::fs::write(&blocker, "").unwrap();
        let log = DeletionLog::open(&blocker.join("sub"), "purge");
        log.record(&entry(0, Status::Deleted));
        assert!(log.finish().is_some());
    }

    #[test]
    fn status_from_error() {
        assert_eq!(Status::from_error(None), Status::Deleted);
        assert_eq!(
            Status::from_error(Some("refused: outside home")),
            Status::Refused
        );
        assert_eq!(
            Status::from_error(Some("Permission denied")),
            Status::Failed
        );
    }

    #[test]
    fn rfc3339_known_dates() {
        assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let t = UNIX_EPOCH + Duration::from_secs(951_782_400); // leap day
        assert_eq!(rfc3339(t), "2000-02-29T00:00:00Z");
        let t = UNIX_EPOCH + Duration::from_secs(1_798_761_599);
        assert_eq!(rfc3339(t), "2026-12-31T23:59:59Z");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        /// One item record per entry; run-end totals equal the deleted sum.
        #[test]
        fn one_record_per_entry(statuses in prop::collection::vec(0u8..4, 0..80)) {
            let tmp = TempDir::new().unwrap();
            let log = DeletionLog::open(tmp.path(), "purge");
            let all = [Status::Deleted, Status::Covered, Status::Refused, Status::Failed];
            for (i, s) in statuses.iter().enumerate() {
                log.record(&entry(i, all[*s as usize]));
            }
            log.finish();
            let v = lines(tmp.path());
            prop_assert_eq!(v.len(), statuses.len() + 2);
            let deleted = statuses.iter().filter(|s| **s == 0).count() as u64;
            prop_assert_eq!(v.last().unwrap()["deleted"].as_u64(), Some(deleted));
            prop_assert_eq!(v.last().unwrap()["bytes_freed"].as_u64(), Some(deleted * 10));
        }

        /// Formatting is monotonic and always well-formed.
        #[test]
        fn rfc3339_is_sortable(a in 0u64..4_000_000_000, b in 0u64..4_000_000_000) {
            let fa = rfc3339(UNIX_EPOCH + Duration::from_secs(a));
            let fb = rfc3339(UNIX_EPOCH + Duration::from_secs(b));
            prop_assert_eq!(fa.len(), 20);
            prop_assert_eq!(a.cmp(&b), fa.cmp(&fb));
        }
    }
}
