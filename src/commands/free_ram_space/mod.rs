pub mod switches;

use std::path::Path;

use crate::engine::output::{self, Doc, JsonVal};
use crate::engine::ram::clean::{self, FreedRow};
use crate::engine::ram::facts::{Facts, Limits, Probes};
use crate::engine::ram::item::{RamItem, Status};
use crate::engine::ram::rules::classify;
use crate::engine::ram::{history, report};
use crate::engine::{agent_service, trash};

#[derive(Debug, Clone, Default)]
pub struct ListArgs {
    pub status: Vec<Status>,
    pub limit: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CleanArgs {
    pub ids: Vec<String>,
    pub safe: bool,
    pub dry_run: bool,
}

fn scan(probes: &Probes<'_>) -> Result<Vec<RamItem>, i32> {
    let cfg = agent_service::load_config(None, None)?;
    Ok(classify(&Facts::gather(probes, Limits::of(&cfg))))
}

pub fn list(args: &ListArgs, probes: &Probes<'_>) -> i32 {
    let items = match scan(probes) {
        Ok(items) => items,
        Err(code) => return code,
    };
    let wanted = if args.status.is_empty() {
        vec![Status::Safe, Status::Ask]
    } else {
        args.status.clone()
    };
    report::list(&probes.table.memory(), &items, &wanted, args.limit).print();
    output::EXIT_OK
}

pub fn clean(args: &CleanArgs, probes: &Probes<'_>) -> i32 {
    if args.ids.is_empty() && !args.safe {
        return output::error(
            "nothing to free: give ids or --safe",
            vec!["Run `dev free-ram-space` to get ids".into()],
            output::EXIT_USAGE,
        );
    }
    let cache_dir = trash::cache_dir();
    let _lock = match clean::lock(&cache_dir) {
        Ok(lock) => lock,
        Err(e) => return output::error(&e, vec![], output::EXIT_ERROR),
    };
    let before = probes.table.memory();
    let items = match scan(probes) {
        Ok(items) => items,
        Err(code) => return code,
    };
    let (chosen, mut rows) = choose(args, items);
    if args.dry_run {
        rows.extend(
            chosen
                .iter()
                .map(|i| kept(&i.id, &i.name, "dry run: would be freed")),
        );
        report::freed(&before, &before, &rows).print();
        return output::EXIT_OK;
    }
    rows.extend(clean::free(probes, &chosen));
    let mut doc = report::freed(&before, &probes.table.memory(), &rows);
    if rows.iter().any(|r| r.freed) {
        doc = with_log(
            doc,
            clean::write_log(&cache_dir, probes.clock.now_system(), &rows),
        );
    }
    doc.print();
    let failed = !chosen.is_empty() && !rows.iter().any(|r| r.freed);
    if failed {
        output::EXIT_ERROR
    } else {
        output::EXIT_OK
    }
}

pub fn show_history(days: u64, limit: usize, probes: &Probes<'_>) -> i32 {
    let dirs = history::dirs(Path::new("/"), probes.home);
    let found = history::read(&dirs, probes.clock.now_system(), days);
    let rows = found
        .programs
        .iter()
        .take(limit)
        .map(|p| {
            vec![
                ("name", JsonVal::from(p.name.as_str())),
                ("peak_mb", JsonVal::from(report::mb(p.peak_bytes))),
                ("processes", JsonVal::from(p.count)),
                ("reports", JsonVal::from(p.reports)),
                ("last", JsonVal::from(p.last.as_str())),
            ]
        })
        .collect();
    let mut doc = Doc::new()
        .set("days", days)
        .set("low_memory_reports", found.reports)
        .set("programs", output::table(rows));
    if found.unreadable > 0 {
        doc = doc.set("unreadable", found.unreadable);
    }
    if found.reports == 0 {
        doc = doc.set("note", "macOS wrote no low-memory report in this time");
    }
    doc.print();
    output::EXIT_OK
}

fn with_log(doc: Doc, written: Result<std::path::PathBuf, String>) -> Doc {
    match written {
        Ok(path) => doc.set("log", path.display().to_string()),
        Err(e) => doc.set("log_error", e),
    }
}

fn kept(id: &str, name: &str, note: &str) -> FreedRow {
    FreedRow {
        id: id.to_string(),
        name: name.to_string(),
        freed: false,
        bytes: 0,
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
            Some(i) if i.status == Status::Blocked => rows.push(kept(id, &i.name, &i.why)),
            Some(i) => chosen.push(i.clone()),
            None => rows.push(kept(id, "", "already gone")),
        }
    }
    (chosen, rows)
}
