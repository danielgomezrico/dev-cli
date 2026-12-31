pub mod switches;

use std::path::Path;

use crate::engine::output::{self, Doc, JsonVal};
use crate::engine::ram::facts::Probes;
use crate::engine::ram::item::Status;
pub use crate::engine::ram::service::CleanArgs;
use crate::engine::ram::{history, report, service};

#[derive(Debug, Clone, Default)]
pub struct ListArgs {
    pub status: Vec<Status>,
    pub limit: usize,
}

pub fn list(args: &ListArgs, probes: &Probes<'_>) -> i32 {
    let items = match service::scan(probes) {
        Ok(items) => items,
        Err(failure) => return failure.print(),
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
    let done = match service::clean(args, probes) {
        Ok(done) => done,
        Err(failure) => return failure.print(),
    };
    let doc = report::freed(&done.before, &done.after, &done.rows);
    match &done.log {
        None => doc,
        Some(Ok(path)) => doc.set("log", path.display().to_string()),
        Some(Err(e)) => doc.set("log_error", e.as_str()),
    }
    .print();
    done.exit_code()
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
