use std::collections::HashMap;

use crate::engine::agent_clean::CleanRow;
use crate::engine::agent_service::{disk_table, home_dir, CmdRunner};
pub use crate::engine::disk_clean::CleanArgs;
use crate::engine::disk_clean::{clean, rerun, Cleaned};
use crate::engine::fs_size::compact_size;
use crate::engine::output::{self, Doc, JsonVal};

pub fn run(a: &CleanArgs, runner: &(dyn CmdRunner + Sync)) -> i32 {
    match clean(a, runner) {
        Ok(cleaned) => print_report(a, cleaned),
        Err(failure) => failure.print(),
    }
}

fn print_report(a: &CleanArgs, cleaned: Cleaned) -> i32 {
    let Cleaned {
        mut rows,
        volumes,
        log,
        log_error,
        ..
    } = cleaned;
    let order: HashMap<&str, usize> = a
        .ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.trim(), i))
        .collect();
    rows.sort_by_key(|r| order.get(r.id.as_str()).copied().unwrap_or(usize::MAX));
    let freed: u64 = rows.iter().map(|r| r.freed).sum();
    let done = rows.iter().filter(|r| r.is_done()).count();
    let noops = rows.iter().filter(|r| r.is_noop()).count();

    let mut doc = Doc::new();
    if rows.is_empty() {
        doc.put("cleaned", "0 items: nothing safe to delete right now");
    } else {
        doc.put(
            "cleaned",
            output::table(
                rows.iter()
                    .map(|r| {
                        vec![
                            ("id", JsonVal::from(r.id.as_str())),
                            ("result", JsonVal::from(r.result.as_str())),
                            ("freed", JsonVal::from(compact_size(r.freed))),
                        ]
                    })
                    .collect(),
            ),
        );
    }
    doc.put(
        if a.dry_run { "would_free" } else { "freed" },
        compact_size(freed),
    );
    doc.put("disk", disk_table(&volumes, &home_dir()));
    if let Some(p) = &log {
        doc.put("log", p.display().to_string());
    }
    doc.help(build_clean_help(a, &rows, done, log_error))
        .print();
    if done > 0 || rows.is_empty() || noops == rows.len() {
        output::EXIT_OK
    } else {
        output::EXIT_ERROR
    }
}

fn build_clean_help(
    a: &CleanArgs,
    rows: &[CleanRow],
    done: usize,
    log_error: Option<String>,
) -> Vec<String> {
    let mut help = Vec::new();
    if let Some(e) = log_error {
        help.push(format!("The deletion log could not be written: {e}"));
    }
    if rows.iter().any(|r| r.result.starts_with("refused")) {
        help.push(
            "Refused items stay untouched; run `dev agent plan --status blocked` to see what is kept"
                .to_string(),
        );
    }
    if rows.iter().any(|r| r.result == "unknown id") {
        help.push("Run `dev agent plan` to get current ids".to_string());
    }
    if a.dry_run && done > 0 {
        help.push(format!(
            "Run `{}` to delete",
            rerun(a).replace(" --dry-run", "")
        ));
    }
    help
}
