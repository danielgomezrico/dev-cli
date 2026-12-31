use std::path::PathBuf;

use super::clean::{self, FreedRow};
use super::facts::{Facts, Limits, Probes};
use super::item::{RamItem, Status};
use super::rules::classify;
use crate::engine::output::{Failure, EXIT_ERROR, EXIT_OK};
use crate::engine::size_fmt::Tally;
use crate::engine::{agent_service, trash};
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
