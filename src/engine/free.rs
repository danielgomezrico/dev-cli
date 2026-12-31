use std::path::PathBuf;

use crate::engine::agent_service::{disk_table, home_dir, load_config, path_exists};
use crate::engine::candidate::Category;
use crate::engine::disk_clean::{self, category_flags};
use crate::engine::output::{self, Doc, Failure, JsonVal, EXIT_ERROR, EXIT_OK};
use crate::engine::ram::clean::FreedRow;
use crate::engine::ram::facts::Probes;
use crate::engine::ram::report::memory_line;
use crate::engine::ram::service;
use crate::engine::size_fmt::{compact_size, Tally};
use crate::wrappers::parallel;

const WHAT_MAX: usize = 100;

#[derive(Debug, Clone, Default)]
pub struct FreeArgs {
    pub paths: Vec<PathBuf>,
    pub only: Vec<Category>,
    pub skip: Vec<Category>,
    pub limit: usize,
    pub dry_run: bool,
}

pub struct Halves {
    pub memory: Result<service::Cleaned, Failure>,
    pub disk: Result<disk_clean::Cleaned, Failure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    from: &'static str,
    id: String,
    size: u64,
    what: String,
    result: String,
    done: bool,
    noop: bool,
    must_show: bool,
}

pub fn free(args: &FreeArgs, probes: &Probes<'_>) -> Result<Halves, Failure> {
    if let Some(missing) = args.paths.iter().find(|p| !path_exists(p)) {
        return Err(Failure::usage(
            format!("path does not exist: {}", missing.display()),
            vec!["dev free [<existing dir>...]".into()],
        ));
    }
    load_config(None, None)?;
    let memory = service::CleanArgs {
        ids: Vec::new(),
        safe: true,
        dry_run: args.dry_run,
    };
    let disk = disk_clean::CleanArgs {
        ids: Vec::new(),
        safe: true,
        path: args.paths.clone(),
        only: args.only.clone(),
        skip: args.skip.clone(),
        global: false,
        dry_run: args.dry_run,
    };
    let (memory, disk) = parallel::both(
        || service::clean(&memory, probes),
        || disk_clean::clean(&disk, probes.runner),
    );
    Ok(Halves { memory, disk })
}

pub fn report(args: &FreeArgs, halves: &Halves) -> (Doc, i32) {
    let mut rows = Vec::new();
    let mut doc = Doc::new();
    let mut help = Vec::new();
    let mut logs = Vec::new();
    let verb = if args.dry_run { "would_free" } else { "freed" };
    match &halves.memory {
        Ok(m) => {
            let found: Vec<Row> = m.rows.iter().map(|r| memory_row(r, args.dry_run)).collect();
            doc.put(&format!("{verb}_memory"), compact_size(freed_bytes(&found)));
            doc.put("memory", memory_line(&m.after));
            rows.extend(found);
            match &m.log {
                Some(Ok(path)) => logs.push(path.display().to_string()),
                Some(Err(e)) => help.push(format!("The memory log could not be written: {e}")),
                None => {}
            }
        }
        Err(failure) => put_failure(&mut doc, &mut help, "memory_error", failure),
    }
    match &halves.disk {
        Ok(d) => {
            let found: Vec<Row> = d.rows.iter().map(disk_row).collect();
            doc.put(&format!("{verb}_disk"), compact_size(freed_bytes(&found)));
            doc.put("disk", disk_table(&d.volumes, &home_dir()));
            logs.extend(
                d.log
                    .iter()
                    .filter(|_| !found.is_empty())
                    .map(|path| path.display().to_string()),
            );
            rows.extend(found);
            if let Some(e) = &d.log_error {
                help.push(format!("The deletion log could not be written: {e}"));
            }
        }
        Err(failure) => put_failure(&mut doc, &mut help, "disk_error", failure),
    }
    let (shown, hidden) = cut(rows, args.limit);
    put_items(&mut doc, &shown, hidden);
    if !logs.is_empty() {
        doc.put("logs", logs);
    }
    let any_done = shown.iter().any(|r| r.done) || hidden.items > 0;
    help.extend(next_steps(args, halves, hidden, any_done));
    let half_failed = halves.memory.is_err() || halves.disk.is_err();
    let nothing_worked = !any_done && shown.iter().any(|r| !r.noop);
    let code = if half_failed || nothing_worked {
        EXIT_ERROR
    } else {
        EXIT_OK
    };
    (doc.help(help), code)
}

fn put_failure(doc: &mut Doc, help: &mut Vec<String>, key: &str, failure: &Failure) {
    doc.put(key, failure.message.as_str());
    help.extend(failure.help.iter().cloned());
}

fn memory_row(r: &FreedRow, dry_run: bool) -> Row {
    let result = match (r.freed, dry_run) {
        (_, true) => "would free".to_string(),
        (true, _) if r.note.is_empty() => "freed".to_string(),
        (true, _) => format!("freed; {}", r.note),
        (false, _) => format!("kept: {}", r.note),
    };
    Row {
        from: "memory",
        id: r.id.clone(),
        size: r.held,
        what: r.name.clone(),
        result,
        done: r.freed || dry_run,
        noop: false,
        must_show: !dry_run && !r.note.is_empty(),
    }
}

fn disk_row(r: &crate::engine::agent_clean::CleanRow) -> Row {
    let result = match r.result.as_str() {
        "deleted" => "freed",
        "would delete" => "would free",
        other => other,
    };
    Row {
        from: "disk",
        id: r.id.clone(),
        size: r.freed,
        what: output::truncate_middle(&r.what, WHAT_MAX).0,
        result: result.to_string(),
        done: r.is_done(),
        noop: r.is_noop(),
        must_show: !r.is_done() && !r.is_noop(),
    }
}

fn freed_bytes(rows: &[Row]) -> u64 {
    rows.iter().filter(|r| r.done).map(|r| r.size).sum()
}

fn cut(mut rows: Vec<Row>, limit: usize) -> (Vec<Row>, Tally) {
    rows.sort_by_key(|r| (!r.must_show, !r.done, std::cmp::Reverse(r.size)));
    let must_show = rows.iter().filter(|r| r.must_show).count();
    let rest = rows.split_off(limit.max(must_show).min(rows.len()));
    let hidden = Tally::of(rest.iter().map(|r| r.size));
    (rows, hidden)
}

fn put_items(doc: &mut Doc, shown: &[Row], hidden: Tally) {
    if shown.is_empty() && hidden.items == 0 {
        doc.put("items", "0 items: nothing safe to free right now");
        return;
    }
    let table = shown
        .iter()
        .map(|r| {
            vec![
                ("from", JsonVal::from(r.from)),
                ("id", JsonVal::from(r.id.as_str())),
                ("size", JsonVal::from(compact_size(r.size))),
                ("what", JsonVal::from(r.what.as_str())),
                ("result", JsonVal::from(r.result.as_str())),
            ]
        })
        .collect();
    doc.put("count", shown.len() + hidden.items);
    doc.put("items", output::table(table));
    if hidden.items > 0 {
        doc.put("hidden", hidden.text());
    }
}

fn scope(args: &FreeArgs) -> String {
    let paths: String = args
        .paths
        .iter()
        .map(|p| format!(" {}", p.display()))
        .collect();
    paths + &category_flags(&args.only, &args.skip)
}

fn next_steps(args: &FreeArgs, halves: &Halves, hidden: Tally, any_done: bool) -> Vec<String> {
    let mut help = Vec::new();
    if args.dry_run && any_done {
        help.push(format!("Run `dev free{}` to free them", scope(args)));
    }
    if args.dry_run && hidden.items > 0 {
        help.push(format!(
            "Run `dev free{} --dry-run --limit {}` to see all",
            scope(args),
            args.limit + hidden.items
        ));
    }
    if let Some(m) = halves.memory.as_ref().ok().filter(|m| m.ask.items > 0) {
        help.push(format!(
            "Memory: {} more need a yes from the user; run `dev free-ram-space` to list them",
            m.ask.text()
        ));
    }
    if let Some(d) = halves.disk.as_ref().ok().filter(|d| d.shared.items > 0) {
        help.push(format!(
            "Disk: {} more in shared caches; run `dev agent plan{}` to list them",
            d.shared.text(),
            scope(args)
        ));
    }
    help
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::agent_clean::CleanRow;
    use crate::wrappers::test_support::prop::*;

    const GB: u64 = 1 << 30;

    fn freed(id: &str, bytes: u64, note: &str) -> FreedRow {
        FreedRow {
            id: id.into(),
            name: format!("process {id}"),
            freed: true,
            bytes,
            held: bytes,
            note: note.into(),
        }
    }

    fn deleted(id: &str, bytes: u64) -> CleanRow {
        CleanRow {
            what: format!("~/app/{id}"),
            ..CleanRow::new(id, "deleted", bytes)
        }
    }

    fn memory(rows: Vec<FreedRow>, ask: Tally) -> service::Cleaned {
        service::Cleaned {
            ask,
            ..service::Cleaned::of(rows)
        }
    }

    fn disk(rows: Vec<CleanRow>) -> disk_clean::Cleaned {
        disk_clean::Cleaned {
            rows,
            volumes: Vec::new(),
            shared: Tally::default(),
            log: None,
            log_error: None,
        }
    }

    fn subject(limit: usize, halves: &Halves) -> (String, i32) {
        let args = FreeArgs {
            limit,
            ..FreeArgs::default()
        };
        let (doc, code) = report(&args, halves);
        (doc.render(), code)
    }

    #[test]
    fn one_table_holds_both_halves_and_never_hides_how_to_resume_a_session() {
        let ask = Tally {
            items: 3,
            bytes: GB,
        };
        let rows = vec![
            freed("aaa", 2 * GB, ""),
            freed("bbb", 1, "resume: claude --resume x"),
        ];
        let (doc, code) = subject(
            2,
            &Halves {
                memory: Ok(memory(rows, ask)),
                disk: Ok(disk(vec![deleted("ccc", 5 * GB)])),
            },
        );
        assert_eq!(code, EXIT_OK);
        assert!(doc.contains("freed_memory: 2GB"), "{doc}");
        assert!(doc.contains("freed_disk: 5GB"), "{doc}");
        assert!(doc.contains("items[2]{from,id,size,what,result}:"), "{doc}");
        assert!(doc.contains("claude --resume x"), "{doc}");
        assert!(doc.contains("disk,ccc,5GB,~/app/ccc,freed"), "{doc}");
        assert!(doc.contains("1 item, 2GB"), "{doc}");
        assert!(doc.contains("3 items, 1GB more need a yes"), "{doc}");
    }

    #[test]
    fn a_half_that_cannot_run_is_reported_and_the_other_half_still_counts() {
        let busy = Failure::error("another clean is running", vec!["try later".into()]);
        let (doc, code) = subject(
            20,
            &Halves {
                memory: Ok(memory(vec![freed("aaa", GB, "")], Tally::default())),
                disk: Err(busy),
            },
        );
        assert_eq!(code, EXIT_ERROR);
        assert!(
            doc.contains("disk_error: another clean is running"),
            "{doc}"
        );
        assert!(doc.contains("freed_memory: 1GB"), "{doc}");
        assert!(doc.contains("try later"), "{doc}");
    }

    #[test]
    fn nothing_to_free_is_a_success_and_a_refused_item_alone_is_not() {
        let none = Halves {
            memory: Ok(memory(Vec::new(), Tally::default())),
            disk: Ok(disk(Vec::new())),
        };
        let (doc, code) = subject(20, &none);
        assert_eq!(code, EXIT_OK);
        assert!(doc.contains("nothing safe to free"), "{doc}");
        let refused = Halves {
            disk: Ok(disk(vec![CleanRow::new("ccc", "refused: in use", 0)])),
            ..none
        };
        assert_eq!(subject(20, &refused).1, EXIT_ERROR);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        #[test]
        fn cutting_loses_no_item_and_no_byte(
            sizes in collection::vec((0u64..GB, any::<bool>()), 0..40),
            limit in 0usize..30,
        ) {
            let rows: Vec<Row> = sizes
                .iter()
                .enumerate()
                .map(|(i, (size, noted))| {
                    let note = if *noted { "resume: x" } else { "" };
                    memory_row(&freed(&i.to_string(), *size, note), false)
                })
                .collect();
            let total = Tally::of(rows.iter().map(|r| r.size));
            let noted = rows.iter().filter(|r| r.must_show).count();
            let (shown, hidden) = cut(rows, limit);
            let seen = Tally::of(shown.iter().map(|r| r.size));
            prop_assert_eq!(seen.items + hidden.items, total.items);
            prop_assert_eq!(seen.bytes + hidden.bytes, total.bytes);
            prop_assert_eq!(shown.iter().filter(|r| r.must_show).count(), noted);
        }
    }
}
