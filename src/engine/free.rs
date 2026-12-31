use std::collections::HashSet;
use std::path::PathBuf;

use crate::engine::agent_clean::CleanRow;
use crate::engine::agent_service::{disk_table, home_dir, load_config, path_exists};
use crate::engine::candidate::Category;
use crate::engine::classify;
use crate::engine::disk_clean::{self, category_flags, Chosen, Cleaned};
use crate::engine::install_service::is_interactive_terminal;
use crate::engine::output::{self, Doc, Failure, JsonVal, EXIT_ERROR, EXIT_OK};
use crate::engine::plan_cache;
use crate::engine::ram::clean::FreedRow;
use crate::engine::ram::facts::Probes;
use crate::engine::ram::report::memory_line;
use crate::engine::ram::service;
use crate::engine::size_fmt::{compact_size, Tally};
use crate::engine::text_ui;
use crate::engine::trash;
use crate::engine::tree::SelectionTree;
use crate::engine::tree_ui::select_tree;
use crate::wrappers::parallel;
use crate::wrappers::progress::{progress_bar, spinner};
use crate::wrappers::stdio::transcribe;
use crate::wrappers::tui::{terminal_width, SelectOutcome};

const WHAT_MAX: usize = 100;

#[derive(Debug, Clone, Default)]
pub struct FreeArgs {
    pub paths: Vec<PathBuf>,
    pub only: Vec<Category>,
    pub skip: Vec<Category>,
    pub limit: usize,
    pub dry_run: bool,
}

pub struct Disk {
    pub cleaned: Cleaned,
    pub waiting: Vec<CleanRow>,
    pub kept: Tally,
}

pub struct Halves {
    pub memory: Result<service::Cleaned, Failure>,
    pub disk: Result<Disk, Failure>,
}

pub trait Person: Send + Sync {
    fn is_there(&self) -> bool;
    fn choose(&self, tree: &mut SelectionTree, title: &str) -> std::io::Result<SelectOutcome>;
}

pub struct AtTerminal;

impl Person for AtTerminal {
    fn is_there(&self) -> bool {
        is_interactive_terminal()
    }

    fn choose(&self, tree: &mut SelectionTree, title: &str) -> std::io::Result<SelectOutcome> {
        select_tree(tree, title)
    }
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

pub fn free(args: &FreeArgs, probes: &Probes<'_>, person: &dyn Person) -> Result<Halves, Failure> {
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
    let scope = disk_scope(args);
    let can_ask = !args.dry_run && person.is_there();
    let busy = can_ask.then(|| spinner("Freeing memory and scanning the disk…"));
    let (memory, scanned) = parallel::both(
        || service::clean(&memory, probes),
        || disk_clean::scan_safe(&scope, probes.runner),
    );
    if let Some(busy) = busy {
        busy.finish_and_clear();
    }
    let disk = scanned.and_then(|chosen| {
        if can_ask && !chosen.plan.items.is_empty() {
            let bytes = memory
                .as_ref()
                .map_or(0, |m| m.rows.iter().map(|r| r.bytes).sum());
            let title = format!("dev free · {} memory freed", compact_size(bytes));
            ask_and_delete(args, chosen, probes, person, &title)
        } else {
            list_only(&chosen)
        }
    });
    Ok(Halves { memory, disk })
}

fn disk_scope(args: &FreeArgs) -> disk_clean::CleanArgs {
    disk_clean::CleanArgs {
        safe: true,
        path: args.paths.clone(),
        only: args.only.clone(),
        skip: args.skip.clone(),
        ..disk_clean::CleanArgs::default()
    }
}

fn list_only(chosen: &Chosen) -> Result<Disk, Failure> {
    plan_cache::save(&trash::cache_dir(), &chosen.plan).map_err(|e| Failure::error(e, vec![]))?;
    let home = home_dir();
    let waiting = chosen.plan.items.iter().map(|i| CleanRow {
        what: classify::shown_path(&i.candidate, &home),
        ..CleanRow::new(&i.id, "needs a yes", i.candidate.size.bytes())
    });
    Ok(Disk {
        waiting: waiting.collect(),
        cleaned: disk_clean::leave(chosen)?,
        kept: Tally::default(),
    })
}

fn ask_and_delete(
    args: &FreeArgs,
    mut chosen: Chosen,
    probes: &Probes<'_>,
    person: &dyn Person,
    title: &str,
) -> Result<Disk, Failure> {
    let candidates = chosen.plan.items.iter().map(|i| i.candidate.clone());
    let mut tree = SelectionTree::build(candidates.collect());
    let answer = person.choose(&mut tree, title);
    transcribe(&text_ui::render(&tree, terminal_width().unwrap_or(100)));
    let answer = answer.map_err(|e| {
        Failure::error(
            format!("the question could not be shown, so nothing was deleted from the disk: {e}"),
            vec![format!(
                "Run `dev free{} --dry-run` to list the items",
                scope(args)
            )],
        )
    })?;
    let approved: HashSet<String> = match answer {
        SelectOutcome::Abort => HashSet::new(),
        SelectOutcome::Confirm => tree
            .selected_items()
            .into_iter()
            .map(|i| classify::id_of(tree.candidate(i)))
            .collect(),
    };
    let (yes, no): (Vec<_>, Vec<_>) = chosen
        .plan
        .items
        .into_iter()
        .partition(|i| approved.contains(&i.id));
    chosen.plan.items = yes;
    let cleaned = if chosen.plan.items.is_empty() {
        disk_clean::leave(&chosen)?
    } else {
        delete_with_progress(args, chosen, probes)?
    };
    Ok(Disk {
        cleaned,
        waiting: Vec::new(),
        kept: Tally::of(no.iter().map(|i| i.candidate.size.bytes())),
    })
}

fn delete_with_progress(
    args: &FreeArgs,
    chosen: Chosen,
    probes: &Probes<'_>,
) -> Result<Cleaned, Failure> {
    let bar = progress_bar(chosen.plan.items.len() as u64, "deleting…");
    let cleaned = disk_clean::delete(&disk_scope(args), chosen, probes.runner, &|row| {
        bar.inc(1);
        bar.set_message(row.what.clone());
    });
    bar.finish_and_clear();
    cleaned.map_err(|failure| Failure {
        help: vec![format!("Run `dev free{}` again later", scope(args))],
        ..failure
    })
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
            let found: Vec<Row> = d.cleaned.rows.iter().map(disk_row).collect();
            if d.waiting.is_empty() {
                doc.put(&format!("{verb}_disk"), compact_size(freed_bytes(&found)));
            } else {
                doc.put("disk_to_confirm", waiting(d).text());
            }
            if d.kept.items > 0 {
                doc.put("disk_kept", format!("{}, not confirmed", d.kept.text()));
            }
            doc.put("disk", disk_table(&d.cleaned.volumes, &home_dir()));
            logs.extend(d.cleaned.log.iter().map(|path| path.display().to_string()));
            rows.extend(found);
            rows.extend(d.waiting.iter().map(waiting_row));
            if let Some(e) = &d.cleaned.log_error {
                help.push(format!("The deletion log could not be written: {e}"));
            }
        }
        Err(failure) => put_failure(&mut doc, &mut help, "disk_error", failure),
    }
    let any_done = rows.iter().any(|r| r.done);
    let nothing_worked = !any_done && rows.iter().any(|r| !r.noop);
    let (shown, hidden) = cut(rows, args.limit);
    let kept = halves.disk.as_ref().is_ok_and(|d| d.kept.items > 0);
    put_items(&mut doc, &shown, hidden, kept);
    if !logs.is_empty() {
        doc.put("logs", logs);
    }
    help.extend(next_steps(args, halves, hidden));
    let half_failed = halves.memory.is_err() || halves.disk.is_err();
    let code = if half_failed || nothing_worked {
        EXIT_ERROR
    } else {
        EXIT_OK
    };
    (doc.help(help), code)
}

fn waiting(d: &Disk) -> Tally {
    Tally::of(d.waiting.iter().map(|r| r.freed))
}

fn waiting_row(r: &CleanRow) -> Row {
    Row {
        noop: true,
        must_show: false,
        ..disk_row(r)
    }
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

fn disk_row(r: &CleanRow) -> Row {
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

fn put_items(doc: &mut Doc, shown: &[Row], hidden: Tally, kept: bool) {
    if shown.is_empty() && hidden.items == 0 {
        let none = if kept {
            "0 items freed"
        } else {
            "0 items: nothing safe to free right now"
        };
        doc.put("items", none);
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

fn next_steps(args: &FreeArgs, halves: &Halves, hidden: Tally) -> Vec<String> {
    let mut help = Vec::new();
    let waiting = halves.disk.as_ref().map_or(0, |d| d.waiting.len());
    if args.dry_run {
        help.push(format!(
            "Run `dev free{}` in a terminal: it frees the memory and asks on a screen what to delete from the disk",
            scope(args)
        ));
    } else if waiting > 0 {
        help.push(format!(
            "Disk: nothing was deleted, because nobody could be asked here. Ask the user; only after a yes run `{}` for all {waiting}, or `dev agent clean <id>...` for some",
            disk_clean::rerun(&disk_scope(args))
        ));
    }
    if (args.dry_run || waiting > 0) && hidden.items > 0 {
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
    if let Some(d) = halves
        .disk
        .as_ref()
        .ok()
        .filter(|d| d.cleaned.shared.items > 0)
    {
        help.push(format!(
            "Disk: {} more in shared caches; run `dev agent plan{}` to list them",
            d.cleaned.shared.text(),
            scope(args)
        ));
    }
    help
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn disk(rows: Vec<CleanRow>) -> Disk {
        Disk {
            cleaned: Cleaned {
                rows,
                volumes: Vec::new(),
                shared: Tally::default(),
                log: None,
                log_error: None,
            },
            waiting: Vec::new(),
            kept: Tally::default(),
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

    #[test]
    fn disk_items_without_an_answer_are_listed_as_waiting_and_say_to_ask_the_user() {
        let mut waiting = disk(Vec::new());
        waiting.waiting = vec![CleanRow::new("ccc", "needs a yes", GB)];
        let halves = Halves {
            memory: Ok(memory(Vec::new(), Tally::default())),
            disk: Ok(waiting),
        };
        let (doc, code) = subject(20, &halves);
        assert_eq!(code, EXIT_OK);
        assert!(doc.contains("disk_to_confirm: \"1 item, 1GB\""), "{doc}");
        assert!(!doc.contains("freed_disk"), "{doc}");
        assert!(
            doc.contains("only after a yes run `dev agent clean --safe`"),
            "{doc}"
        );
    }

    #[test]
    fn a_no_on_the_screen_is_a_success_that_names_what_stayed() {
        let mut declined = disk(Vec::new());
        declined.kept = Tally {
            items: 2,
            bytes: GB,
        };
        let halves = Halves {
            memory: Ok(memory(Vec::new(), Tally::default())),
            disk: Ok(declined),
        };
        let (doc, code) = subject(20, &halves);
        assert_eq!(code, EXIT_OK);
        assert!(
            doc.contains("disk_kept: \"2 items, 1GB, not confirmed\""),
            "{doc}"
        );
        assert!(doc.contains("0 items freed"), "{doc}");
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
