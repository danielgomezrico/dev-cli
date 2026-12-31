use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::wrappers::env::process_id;
use crate::wrappers::fs::{self, AppendFile};
use crate::wrappers::json::{self, obj, JsonVal};

use super::candidate::{Category, ItemId, Outcome};
use super::preview;
use super::tree::SelectionTree;

pub const FILE_NAME: &str = "free-disk-space.log";
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Deleted,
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

    pub fn from_error(error: Option<&str>) -> Self {
        match error {
            None => Status::Deleted,
            Some(e) if e.starts_with("refused") => Status::Refused,
            Some(_) => Status::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub category: Category,
    pub label: String,
    pub target: String,
    pub bytes_freed: u64,
    pub status: Status,
    pub error: Option<String>,
}

impl Entry {
    pub fn sample(index: usize, status: Status) -> Self {
        Self {
            category: Category::Projects,
            label: format!("item{index}"),
            target: format!("/p/{index}"),
            bytes_freed: 10,
            status,
            error: (status != Status::Deleted).then(|| "boom".to_string()),
        }
    }
}

struct State {
    file: Option<AppendFile>,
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
    pub fn open(dir: &Path, source: &str) -> Self {
        Self::open_with_limit(dir, source, MAX_BYTES)
    }

    pub(crate) fn open_with_limit(dir: &Path, source: &str, max_bytes: u64) -> Self {
        let path = path_in(dir);
        let mut write_error = None;
        let file = fs::create_dir_all(dir)
            .and_then(|()| {
                rotate_if_big(&path, max_bytes)?;
                AppendFile::open(&path)
            })
            .map_err(|e| write_error = Some(e.to_string()))
            .ok();
        let now = SystemTime::now();
        let run_id = format!(
            "{}-{}",
            now.duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            process_id()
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
        log.write(&obj([
            ("ts", JsonVal::from(rfc3339(now))),
            ("run", JsonVal::from(log.run_id.as_str())),
            ("event", JsonVal::from("run-start")),
            ("source", JsonVal::from(source)),
        ]));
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
        let mut v = obj([
            ("ts", JsonVal::from(rfc3339(SystemTime::now()))),
            ("run", JsonVal::from(self.run_id.as_str())),
            ("event", JsonVal::from("item")),
            ("status", JsonVal::from(e.status.as_str())),
            ("category", JsonVal::from(e.category.slug())),
            ("label", JsonVal::from(e.label.as_str())),
            ("target", JsonVal::from(e.target.as_str())),
            ("bytes_freed", JsonVal::from(e.bytes_freed)),
        ]);
        if let Some(err) = &e.error {
            v.set_field("error", err.as_str());
        }
        self.write(&v);
    }

    pub fn finish(self) -> Option<String> {
        let (items, deleted, bytes) = match self.state.lock() {
            Ok(s) => (s.items, s.deleted, s.bytes),
            Err(_) => (0, 0, 0),
        };
        self.write(&obj([
            ("ts", JsonVal::from(rfc3339(SystemTime::now()))),
            ("run", JsonVal::from(self.run_id.as_str())),
            ("event", JsonVal::from("run-end")),
            ("items", JsonVal::from(items)),
            ("deleted", JsonVal::from(deleted)),
            ("bytes_freed", JsonVal::from(bytes)),
            (
                "elapsed_ms",
                JsonVal::from(self.started.elapsed().as_millis() as u64),
            ),
        ]));
        self.state.into_inner().ok().and_then(|s| s.write_error)
    }

    fn write(&self, v: &JsonVal) {
        let Ok(mut s) = self.state.lock() else {
            return;
        };
        let line = json::to_minified_string(v);
        let res = match s.file.as_mut() {
            Some(f) => f.write_line(&line),
            None => return,
        };
        if let Err(e) = res {
            s.write_error.get_or_insert_with(|| e.to_string());
        }
    }
}

pub fn rotate_if_big(path: &Path, max_bytes: u64) -> std::io::Result<()> {
    match fs::metadata(path) {
        Ok(m) if m.len() >= max_bytes => {
            let mut old = path.as_os_str().to_owned();
            old.push(".1");
            fs::rename(path, &PathBuf::from(old))
        }
        _ => Ok(()),
    }
}

pub fn last_run(dir: &Path) -> std::io::Result<Vec<JsonVal>> {
    let mut run: Vec<JsonVal> = Vec::new();
    for line in fs::read_lines(&path_in(dir))? {
        let Ok(v) = json::parse_str(&line) else {
            continue;
        };
        if v.get("event").and_then(JsonVal::as_str) == Some("run-start") {
            run.clear();
        }
        run.push(v);
    }
    Ok(run)
}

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
    use crate::wrappers::test_support::{prop::*, TempSandbox};
    use std::time::Duration;

    type LogEntry = Entry;

    fn subject(dir: &Path, source: &str) -> DeletionLog {
        DeletionLog::open(dir, source)
    }

    fn entry(i: usize, status: Status) -> LogEntry {
        Entry::sample(i, status)
    }

    fn lines(dir: &Path) -> Vec<JsonVal> {
        fs::read_to_string(&path_in(dir))
            .unwrap()
            .lines()
            .map(|l| json::parse_str(l).unwrap())
            .collect()
    }

    fn str_at<'a>(v: &'a JsonVal, k: &str) -> Option<&'a str> {
        v.get(k).and_then(JsonVal::as_str)
    }

    #[test]
    fn writes_start_items_end_as_jsonl() {
        let tmp = TempSandbox::new();
        let log = subject(tmp.path(), "free-disk-space");
        log.record(&entry(0, Status::Deleted));
        log.record(&entry(1, Status::Failed));
        log.record(&entry(2, Status::Refused));
        assert!(log.finish().is_none());
        let v = lines(tmp.path());
        assert_eq!(v.len(), 5);
        assert_eq!(str_at(&v[0], "event"), Some("run-start"));
        assert_eq!(str_at(&v[0], "source"), Some("free-disk-space"));
        assert_eq!(str_at(&v[1], "status"), Some("deleted"));
        assert_eq!(str_at(&v[1], "target"), Some("/p/0"));
        assert_eq!(str_at(&v[1], "category"), Some("projects"));
        assert!(v[1].get("error").is_none());
        assert_eq!(str_at(&v[2], "error"), Some("boom"));
        assert_eq!(str_at(&v[3], "status"), Some("refused"));
        assert_eq!(str_at(&v[4], "event"), Some("run-end"));
        assert_eq!(v[4].get("items").and_then(JsonVal::as_u64), Some(3));
        assert_eq!(v[4].get("deleted").and_then(JsonVal::as_u64), Some(1));
        assert_eq!(v[4].get("bytes_freed").and_then(JsonVal::as_u64), Some(10));
        let run = str_at(&v[0], "run").unwrap();
        assert!(v.iter().all(|r| str_at(r, "run") == Some(run)));
    }

    #[test]
    fn concurrent_records_never_interleave() {
        let tmp = TempSandbox::new();
        let log = subject(tmp.path(), "free-disk-space");
        let got = crate::wrappers::parallel::map((0..500).collect(), |i| {
            log.record(&entry(i, Status::Deleted));
        });
        assert_eq!(got.len(), 500);
        log.finish();
        let v = lines(tmp.path());
        assert_eq!(v.len(), 502);
        assert_eq!(
            v[501].get("bytes_freed").and_then(JsonVal::as_u64),
            Some(5000)
        );
    }

    #[test]
    fn rotates_when_over_limit_and_keeps_one_old_file() {
        let tmp = TempSandbox::new();
        for _ in 0..3 {
            let log = DeletionLog::open_with_limit(tmp.path(), "free-disk-space", 200);
            for i in 0..5 {
                log.record(&entry(i, Status::Deleted));
            }
            log.finish();
        }
        let current = fs::read_to_string(&path_in(tmp.path())).unwrap();
        assert_eq!(current.lines().count(), 7);
        assert!(tmp.path().join("free-disk-space.log.1").exists());
        assert!(!tmp.path().join("free-disk-space.log.2").exists());
    }

    #[test]
    fn last_run_returns_only_newest_run() {
        let tmp = TempSandbox::new();
        let a = subject(tmp.path(), "free-disk-space");
        a.record(&entry(0, Status::Deleted));
        a.finish();
        let b = subject(tmp.path(), "agent-clean");
        b.record(&entry(1, Status::Deleted));
        b.record(&entry(2, Status::Deleted));
        b.finish();
        let run = last_run(tmp.path()).unwrap();
        assert_eq!(run.len(), 4);
        assert_eq!(str_at(&run[0], "source"), Some("agent-clean"));
    }

    #[test]
    fn unwritable_dir_reports_error_without_panicking() {
        let tmp = TempSandbox::new();
        let blocker = tmp.path().join("file");
        fs::write_string(&blocker, "").unwrap();
        let log = subject(&blocker.join("sub"), "free-disk-space");
        log.record(&entry(0, Status::Deleted));
        assert!(log.finish().is_some());
    }

    #[test]
    fn status_from_error_and_rfc3339_known_dates() {
        assert_eq!(Status::from_error(None), Status::Deleted);
        assert_eq!(
            Status::from_error(Some("refused: outside home")),
            Status::Refused
        );
        assert_eq!(
            Status::from_error(Some("Permission denied")),
            Status::Failed
        );

        assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let t = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(rfc3339(t), "2000-02-29T00:00:00Z");
        let t = UNIX_EPOCH + Duration::from_secs(1_798_761_599);
        assert_eq!(rfc3339(t), "2026-12-31T23:59:59Z");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]
        #[test]
        fn one_record_per_entry(statuses in collection::vec(0u8..4, 0..60)) {
            let tmp = TempSandbox::new();
            let log = subject(tmp.path(), "free-disk-space");
            let all = [Status::Deleted, Status::Covered, Status::Refused, Status::Failed];
            for (i, s) in statuses.iter().enumerate() {
                log.record(&entry(i, all[*s as usize]));
            }
            log.finish();
            let v = lines(tmp.path());
            prop_assert_eq!(v.len(), statuses.len() + 2);
            let deleted = statuses.iter().filter(|s| **s == 0).count() as u64;
            prop_assert_eq!(v.last().unwrap().get("deleted").and_then(JsonVal::as_u64), Some(deleted));
            prop_assert_eq!(v.last().unwrap().get("bytes_freed").and_then(JsonVal::as_u64), Some(deleted * 10));
        }

        #[test]
        fn rfc3339_is_sortable(a in 0u64..4_000_000_000, b in 0u64..4_000_000_000) {
            let fa = rfc3339(UNIX_EPOCH + Duration::from_secs(a));
            let fb = rfc3339(UNIX_EPOCH + Duration::from_secs(b));
            prop_assert_eq!(fa.len(), 20);
            prop_assert_eq!(a.cmp(&b), fa.cmp(&fb));
        }
    }
}
