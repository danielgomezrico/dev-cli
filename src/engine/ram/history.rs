use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::wrappers::fs;
use crate::wrappers::json::{self, JsonVal};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    pub peak_bytes: u64,
    pub count: u64,
    pub reports: u64,
    pub last: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct History {
    pub reports: u64,
    pub unreadable: u64,
    pub programs: Vec<Program>,
}

type Usage = HashMap<String, (u64, u64)>;

pub fn parse_report(raw: &str) -> Option<(String, Usage)> {
    let (_, body) = raw.split_once('\n')?;
    let report = json::parse_str(body).ok()?;
    let page = report.get("memoryStatus")?.get("pageSize")?.as_u64()?;
    let date = report.get("date")?.as_str()?.chars().take(16).collect();
    let mut usage = Usage::new();
    for p in report.get("processes")?.as_array()? {
        let (Some(name), Some(pages)) = (
            p.get("name").and_then(JsonVal::as_str),
            p.get("rpages").and_then(JsonVal::as_u64),
        ) else {
            continue;
        };
        let entry = usage.entry(name.to_string()).or_default();
        entry.0 += pages * page;
        entry.1 += 1;
    }
    Some((date, usage))
}

fn report_files(dirs: &[PathBuf], now: SystemTime, days: u64) -> Vec<PathBuf> {
    let oldest = now.checked_sub(Duration::from_secs(days * 86_400));
    let mut files: Vec<PathBuf> = dirs
        .iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("JetsamEvent-") && name.ends_with(".ips")
        })
        .filter(|e| {
            let changed = e.metadata().and_then(|m| m.modified()).ok();
            changed >= oldest
        })
        .map(|e| e.path())
        .collect();
    files.sort();
    files
}

pub fn read(dirs: &[PathBuf], now: SystemTime, days: u64) -> History {
    let mut out = History::default();
    let mut seen: HashMap<String, Program> = HashMap::new();
    for file in report_files(dirs, now, days) {
        let parsed = fs::read_to_string(&file)
            .ok()
            .and_then(|raw| parse_report(&raw));
        let Some((date, usage)) = parsed else {
            out.unreadable += 1;
            continue;
        };
        out.reports += 1;
        for (name, (bytes, count)) in usage {
            let p = seen.entry(name.clone()).or_insert_with(|| Program {
                name,
                peak_bytes: 0,
                count: 0,
                reports: 0,
                last: String::new(),
            });
            p.reports += 1;
            p.last = p.last.clone().max(date.clone());
            if bytes > p.peak_bytes {
                p.peak_bytes = bytes;
                p.count = count;
            }
        }
    }
    out.programs = seen.into_values().collect();
    out.programs
        .sort_by(|a, b| (b.peak_bytes, &a.name).cmp(&(a.peak_bytes, &b.name)));
    out
}

pub fn dirs(root: &Path, home: &Path) -> Vec<PathBuf> {
    [root, home]
        .iter()
        .map(|d| d.join("Library/Logs/DiagnosticReports"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::TempSandbox;

    const REPORT: &str = r#"{"bug_type":"298"}
{"date":"2026-12-31 11:56:38.18 -0500","memoryStatus":{"pageSize":16384},
"processes":[{"name":"node","rpages":100},{"name":"node","rpages":50},{"name":"java","rpages":20}]}"#;

    #[test]
    fn programs_are_summed_and_ranked_from_a_recorded_report() {
        let home = TempSandbox::new();
        let logs = dirs(Path::new("/nonexistent"), home.path());
        fs::create_dir_all(&logs[1]).unwrap();
        fs::atomic_write(
            &logs[1].join("JetsamEvent-2026-12-31-115650.ips"),
            "t",
            REPORT,
        )
        .unwrap();
        fs::atomic_write(
            &logs[1].join("JetsamEvent-2026-12-31-115651.ips"),
            "t",
            "cut",
        )
        .unwrap();
        fs::atomic_write(&logs[1].join("other.ips"), "t", REPORT).unwrap();
        let history = read(&logs, SystemTime::now(), 7);
        assert_eq!((history.reports, history.unreadable), (1, 1));
        assert_eq!(
            history.programs[0],
            Program {
                name: "node".into(),
                peak_bytes: 150 * 16384,
                count: 2,
                reports: 1,
                last: "2026-12-31 11:56".into(),
            }
        );
        assert_eq!(history.programs[1].name, "java");
    }
}
