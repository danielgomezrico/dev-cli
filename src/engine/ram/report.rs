use super::clean::FreedRow;
use super::item::{RamItem, Status};
use crate::engine::output::{self, Doc, JsonVal};
pub use crate::wrappers::proc_table::MemoryState;
use crate::wrappers::proc_table::Pressure;

const MB: u64 = 1 << 20;

pub fn mb(bytes: u64) -> u64 {
    bytes / MB
}

pub fn level(state: &MemoryState) -> &'static str {
    match state.pressure {
        Pressure::Ok => "ok",
        Pressure::Warn => "warn",
        Pressure::Critical => "critical",
    }
}

pub fn memory_line(state: &MemoryState) -> String {
    format!(
        "{}: {} MB available of {} MB, {} MB in swap",
        level(state),
        mb(state.available),
        mb(state.total),
        mb(state.swap_used)
    )
}

pub fn memory_hint(state: &MemoryState) -> String {
    if state.pressure == Pressure::Ok {
        return String::new();
    }
    format!(
        "; memory: {} {} MB available; run `dev free-ram-space`, then `dev free-ram-space clean --safe`",
        level(state),
        mb(state.available)
    )
}

fn total(items: &[RamItem], status: Status) -> String {
    let chosen = || items.iter().filter(move |i| i.status == status);
    format!(
        "{} items, {} MB",
        chosen().count(),
        mb(chosen().map(|i| i.bytes).sum())
    )
}

pub fn list(state: &MemoryState, items: &[RamItem], wanted: &[Status], limit: usize) -> Doc {
    let shown: Vec<&RamItem> = items
        .iter()
        .filter(|i| wanted.contains(&i.status))
        .collect();
    let rows = shown
        .iter()
        .take(limit)
        .map(|i| {
            vec![
                ("id", JsonVal::from(i.id.as_str())),
                ("mb", JsonVal::from(mb(i.bytes))),
                ("kind", JsonVal::from(i.kind.as_str())),
                ("name", JsonVal::from(i.name.as_str())),
                ("status", JsonVal::from(i.status.as_str())),
                ("why", JsonVal::from(i.why.as_str())),
            ]
        })
        .collect();
    let mut doc = Doc::new()
        .set("memory", memory_line(state))
        .set("safe", total(items, Status::Safe))
        .set("ask", total(items, Status::Ask))
        .set("blocked", total(items, Status::Blocked))
        .set("items", output::table(rows));
    let mut help = Vec::new();
    if shown.len() > limit {
        doc.put("hidden", JsonVal::from(shown.len() - limit));
        help.push(format!("Run with --limit {} to see all", shown.len()));
    }
    if items.iter().any(|i| i.status == Status::Safe) {
        help.push("Run `dev free-ram-space clean --safe` to free every safe item".into());
    }
    if items.iter().any(|i| i.status == Status::Ask) {
        help.push(
            "Run `dev free-ram-space clean <id>...` for an ask item only when the user agrees"
                .into(),
        );
    }
    if !wanted.contains(&Status::Blocked) {
        help.push("Run `dev free-ram-space --status blocked` to see what is kept and why".into());
    }
    doc.help(help)
}

pub fn freed(before: &MemoryState, after: &MemoryState, rows: &[FreedRow]) -> Doc {
    let table = rows
        .iter()
        .map(|r| {
            vec![
                ("id", JsonVal::from(r.id.as_str())),
                ("name", JsonVal::from(r.name.as_str())),
                (
                    "result",
                    JsonVal::from(if r.freed { "freed" } else { "kept" }),
                ),
                ("mb", JsonVal::from(mb(r.bytes))),
                ("note", JsonVal::from(r.note.as_str())),
            ]
        })
        .collect();
    Doc::new()
        .set("freed_mb", mb(rows.iter().map(|r| r.bytes).sum()))
        .set("before", memory_line(before))
        .set("after", memory_line(after))
        .set("items", output::table(table))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ram::mothers::{FactsMother, ProcMother};

    fn state(pressure: Pressure) -> MemoryState {
        MemoryState {
            total: 100 * MB,
            available: 9 * MB,
            swap_used: 0,
            pressure,
        }
    }

    #[test]
    fn session_hint_shows_only_under_pressure_and_fits_one_line() {
        assert_eq!(memory_hint(&state(Pressure::Ok)), "");
        for pressure in [Pressure::Warn, Pressure::Critical] {
            let hint = memory_hint(&state(pressure));
            assert!(hint.contains("9 MB available") && !hint.contains('\n'));
        }
    }

    #[test]
    fn list_cuts_rows_at_the_limit_and_says_how_many_are_hidden() {
        let facts = FactsMother::of(
            (10..15)
                .map(|pid| ProcMother::old(pid, 1, "node a.js"))
                .collect(),
            900,
        );
        let items = crate::engine::ram::rules::classify(&facts);
        let doc = list(&state(Pressure::Ok), &items, &[Status::Safe], 2).render();
        assert!(
            doc.contains("items[2]") && doc.contains("hidden: 3"),
            "{doc}"
        );
        assert!(doc.contains("5 items, 50 MB"), "{doc}");
    }
}
