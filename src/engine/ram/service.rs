use std::path::PathBuf;

use super::clean::{self, FreedRow};
use super::facts::{Facts, Limits, Probes};
use super::item::{RamItem, Status};
use super::rules::classify;
use crate::engine::output::{Failure, EXIT_ERROR, EXIT_OK};
use crate::engine::size_fmt::Tally;
use crate::engine::{agent_service, closed_sessions, trash};
use crate::wrappers::proc_table::MemoryState;

#[derive(Debug, Clone, Default)]
pub struct CleanArgs {
    pub ids: Vec<String>,
    pub safe: bool,
    pub dry_run: bool,
}

pub struct Cleaned {
    pub before: MemoryState,
    pub after: MemoryState,
    pub rows: Vec<FreedRow>,
    pub ask: Tally,
    pub log: Option<Result<PathBuf, String>>,
    pub tried: bool,
}

impl Cleaned {
    pub fn of(rows: Vec<FreedRow>) -> Self {
        Self {
            before: MemoryState::default(),
            after: MemoryState::default(),
            rows,
            ask: Tally::default(),
            log: None,
            tried: false,
        }
    }

    pub fn exit_code(&self) -> i32 {
        if self.tried && !self.rows.iter().any(|r| r.freed) {
            EXIT_ERROR
        } else {
            EXIT_OK
        }
    }
}

pub fn scan(probes: &Probes<'_>) -> Result<Vec<RamItem>, Failure> {
    let cfg = agent_service::load_config(None, None)?;
    Ok(classify(&Facts::gather(probes, Limits::of(&cfg))))
}

pub fn clean(args: &CleanArgs, probes: &Probes<'_>) -> Result<Cleaned, Failure> {
    if args.ids.is_empty() && !args.safe {
        return Err(Failure::usage(
            "nothing to free: give ids or --safe",
            vec!["Run `dev free-ram-space` to get ids".into()],
        ));
    }
    let cache_dir = trash::cache_dir();
    let _lock = clean::lock(&cache_dir).map_err(|e| Failure::error(e, vec![]))?;
    let before = probes.table.memory();
    let items = scan(probes)?;
    let ask = Tally::of(
        items
            .iter()
            .filter(|i| i.status == Status::Ask)
            .map(|i| i.bytes),
    );
    let (chosen, mut rows) = choose(args, items);
    if args.dry_run {
        rows.extend(
            chosen
                .iter()
                .map(|i| kept(&i.id, &i.name, i.bytes, "dry run: would be freed")),
        );
        return Ok(Cleaned {
            before,
            after: before,
            ask,
            ..Cleaned::of(rows)
        });
    }
    let now = probes.clock.now_system();
    let closing: Vec<_> = chosen.iter().filter_map(|i| i.session.clone()).collect();
    closed_sessions::add(&cache_dir, now, &closing).map_err(|e| Failure::error(e, vec![]))?;
    rows.extend(clean::free(probes, &chosen));
    let log = rows
        .iter()
        .any(|r| r.freed)
        .then(|| clean::write_log(&cache_dir, now, &rows));
    Ok(Cleaned {
        before,
        after: probes.table.memory(),
        rows,
        ask,
        log,
        tried: !chosen.is_empty(),
    })
}

fn kept(id: &str, name: &str, held: u64, note: &str) -> FreedRow {
    FreedRow {
        id: id.to_string(),
        name: name.to_string(),
        freed: false,
        bytes: 0,
        held,
        note: note.to_string(),
    }
}

fn choose(args: &CleanArgs, items: Vec<RamItem>) -> (Vec<RamItem>, Vec<FreedRow>) {
    if args.safe {
        let safe = items.into_iter().filter(|i| i.status == Status::Safe);
        return (safe.collect(), Vec::new());
    }
    let mut chosen: Vec<RamItem> = Vec::new();
    let mut rows = Vec::new();
    for id in &args.ids {
        match items.iter().find(|i| i.id == *id) {
            _ if chosen.iter().any(|c| c.id == *id) => {}
            Some(i) if i.status == Status::Blocked => rows.push(kept(id, &i.name, i.bytes, &i.why)),
            Some(i) => chosen.push(i.clone()),
            None => rows.push(kept(id, "", 0, "already gone")),
        }
    }
    (chosen, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::activity::capture_live;
    use crate::engine::ram::mothers::{ProcMother, NOW_S};
    use crate::engine::scan_types::test_support::FakeRunner;
    use crate::wrappers::clock::FakeClock;
    use crate::wrappers::env::with_thread_env;
    use crate::wrappers::fs;
    use crate::wrappers::proc_table::FakeProcTable;
    use crate::wrappers::process::RunResult;
    use crate::wrappers::test_support::TempSandbox;
    use std::path::Path;

    const DEV: i32 = 900;
    const CLAUDE: i32 = 2_000_000_001;
    const RECORD: &str = r#"{"pid":2000000001,"procStart":"Wed Jan 13 08:00:00 2027","status":"idle","kind":"interactive","sessionId":"abc-123","cwd":"/work/shop/wt","statusUpdatedAt":1}"#;

    fn subject(home: &Path, safe: bool) -> (Result<Cleaned, Failure>, Option<String>) {
        let table = FakeProcTable::new(
            vec![
                ProcMother::old(5, 1, "/bin/zsh"),
                ProcMother::old(CLAUDE, 5, "claude"),
            ],
            DEV,
        );
        let lsof = RunResult::success(format!("p{DEV}\ncdev\n"));
        let runner = FakeRunner::new(&[])
            .respond("/usr/sbin/lsof", lsof.clone())
            .respond("/usr/bin/lsof", lsof.clone())
            .respond("lsof", lsof);
        let clock = FakeClock::new(NOW_S);
        let probes = Probes {
            table: &table,
            runner: &runner,
            clock: &clock,
            home,
        };
        let root = home.to_string_lossy();
        let vars = [
            ("HOME", &*root),
            ("XDG_CACHE_HOME", &*root),
            ("XDG_CONFIG_HOME", &*root),
        ];
        with_thread_env(&vars, || {
            let args = CleanArgs {
                safe,
                ..CleanArgs::default()
            };
            let done = clean(&args, &probes);
            let in_use = capture_live(&runner, home, DEV).in_use(Path::new("/work/shop/wt"));
            (done, in_use)
        })
    }

    #[test]
    fn a_closed_session_keeps_its_worktree_so_that_its_resume_command_works() {
        let home = TempSandbox::new();
        fs::atomic_write(&home.path().join(".claude/sessions/1.json"), "seed", RECORD).unwrap();
        let (done, in_use) = subject(home.path(), true);
        let done = done.unwrap_or_else(|f| panic!("{f:?}"));
        assert_eq!(done.exit_code(), EXIT_OK);
        assert!(done.rows[0].freed, "{:?}", done.rows);
        assert_eq!(
            done.rows[0].note,
            "resume: cd '/work/shop/wt' && claude --resume abc-123"
        );
        let why = in_use.expect("worktree is kept");
        assert!(why.contains("session that dev closed"), "{why}");
    }

    #[test]
    fn no_choice_is_a_usage_error_and_closes_nothing() {
        let home = TempSandbox::new();
        let (done, in_use) = subject(home.path(), false);
        assert_eq!(done.err().map(|f| f.code), Some(2));
        assert_eq!(in_use, None);
    }
}
