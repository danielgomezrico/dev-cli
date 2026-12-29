use std::collections::BTreeMap;
use std::time::Duration;

use crate::engine::fs_size::human_size;
use crate::wrappers::json::JsonVal;
use crate::wrappers::style::{bold, cyan_bold, dimmed, green, green_bold, red, red_bold, yellow};

use super::candidate::{Category, Outcome};
use super::tree::SelectionTree;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CategoryStats {
    pub attempted: usize,
    pub succeeded: usize,
    pub bytes: u64,
}

#[derive(Debug, Default)]
pub struct Summary {
    pub per_category: BTreeMap<Category, CategoryStats>,
    pub total_bytes: u64,
    pub failures: Vec<(String, String)>,
}

pub fn summarize(tree: &SelectionTree, outcomes: &[Outcome]) -> Summary {
    let mut s = Summary::default();
    for o in outcomes {
        let cand = tree.candidate(o.item);
        let stats = s.per_category.entry(cand.category).or_default();
        stats.attempted += 1;
        match &o.error {
            None => {
                stats.succeeded += 1;
                stats.bytes = stats.bytes.saturating_add(o.bytes_freed);
                s.total_bytes = s.total_bytes.saturating_add(o.bytes_freed);
            }
            Some(e) => {
                let what = cand
                    .target
                    .path()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| cand.label.clone());
                s.failures.push((what, e.clone()));
            }
        }
    }
    s
}

pub fn render(summary: &Summary, elapsed: Duration, dry_run: bool) -> String {
    let verb = if dry_run { "would free" } else { "freed" };
    let mut out = String::new();
    out.push_str(&format!(
        "\n{} ({:.1}s)\n",
        cyan_bold("Purge summary"),
        elapsed.as_secs_f64()
    ));
    for (cat, st) in &summary.per_category {
        let failed = st.attempted - st.succeeded;
        let tail = if failed > 0 {
            format!("   {}", red(&format!("{failed} failed")))
        } else {
            String::new()
        };
        out.push_str(&format!(
            "  {:<16} {:>3}/{:<3} {:>10}{}\n",
            cat.label(),
            st.succeeded,
            st.attempted,
            human_size(st.bytes),
            tail
        ));
    }
    out.push_str(&format!(
        "  {} {}\n",
        bold(&format!("Total {verb}:")),
        green_bold(&human_size(summary.total_bytes))
    ));
    if !summary.failures.is_empty() {
        out.push_str(&format!("\n{}\n", red_bold("Failures")));
        for (what, err) in &summary.failures {
            out.push_str(&format!("  {} {}: {}\n", red("✗"), what, err));
        }
    }
    out
}

fn str_at<'a>(v: &'a JsonVal, k: &str) -> Option<&'a str> {
    v.get(k).and_then(JsonVal::as_str)
}

pub fn render_log(run: &[JsonVal]) -> String {
    let u64_at = |v: &JsonVal, k: &str| v.get(k).and_then(JsonVal::as_u64).unwrap_or(0);
    let mut out = String::new();
    if let Some(start) = run
        .first()
        .filter(|v| str_at(v, "event") == Some("run-start"))
    {
        out.push_str(&format!(
            "{} {} ({})\n",
            cyan_bold("Last run"),
            str_at(start, "ts").unwrap_or("?"),
            str_at(start, "source").unwrap_or("?")
        ));
    }
    for v in run.iter().filter(|v| str_at(v, "event") == Some("item")) {
        let status = str_at(v, "status").unwrap_or("?");
        let mark = match status {
            "deleted" => green("✓"),
            "covered" => dimmed("↳"),
            _ => red("✗"),
        };
        let size = human_size(u64_at(v, "bytes_freed"));
        let tail = match str_at(v, "error") {
            Some(e) => format!("  {}", red(e)),
            None if status == "covered" => format!("  {}", dimmed("inside a deleted parent")),
            None => String::new(),
        };
        out.push_str(&format!(
            "  {mark} {:>10}  {}{tail}\n",
            size,
            str_at(v, "target").unwrap_or("?")
        ));
    }
    match run.last().filter(|v| str_at(v, "event") == Some("run-end")) {
        Some(end) => out.push_str(&format!(
            "  {} {} in {} item(s)\n",
            bold("Freed"),
            green_bold(&human_size(u64_at(end, "bytes_freed"))),
            u64_at(end, "deleted")
        )),
        None => out.push_str(&format!(
            "  {}\n",
            yellow("run did not finish (interrupted?)")
        )),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::candidate::{ItemId, Size, Target};
    use crate::engine::mothers::candidate_mother;
    use crate::wrappers::json::obj;
    use crate::wrappers::style::set_color_override;
    use std::path::PathBuf;

    #[test]
    fn summarize_groups_by_category_and_collects_failures() {
        let tree = SelectionTree::build(vec![
            candidate_mother()
                .category(Category::Projects)
                .label("a")
                .target(Target::dir(PathBuf::from("/a")))
                .size(Size::Bytes(10))
                .build(),
            candidate_mother()
                .category(Category::Projects)
                .label("b")
                .target(Target::dir(PathBuf::from("/b")))
                .size(Size::Bytes(10))
                .build(),
            candidate_mother()
                .category(Category::Temp)
                .label("c")
                .target(Target::dir(PathBuf::from("/c")))
                .size(Size::Bytes(5))
                .build(),
        ]);
        let outcomes = vec![
            Outcome {
                item: ItemId(0),
                bytes_freed: 10,
                error: None,
            },
            Outcome {
                item: ItemId(1),
                bytes_freed: 0,
                error: Some("busy".into()),
            },
            Outcome {
                item: ItemId(2),
                bytes_freed: 5,
                error: None,
            },
        ];
        let s = summarize(&tree, &outcomes);
        assert_eq!(s.total_bytes, 15);
        assert_eq!(s.per_category[&Category::Projects].attempted, 2);
        assert_eq!(s.per_category[&Category::Projects].succeeded, 1);
        assert_eq!(s.failures, vec![("/b".to_string(), "busy".to_string())]);
        let text = render(&s, Duration::from_millis(1500), false);
        assert!(text.contains("Projects"));
        assert!(text.contains("1 failed"));
        assert!(text.contains("/b: busy"));
        assert!(text.contains("15 B"));
    }

    #[test]
    fn render_log_lists_items_and_totals() {
        set_color_override(false);
        let run = vec![
            obj([
                ("event", JsonVal::from("run-start")),
                ("ts", JsonVal::from("2026-01-01T00:00:00Z")),
                ("source", JsonVal::from("purge")),
            ]),
            obj([
                ("event", JsonVal::from("item")),
                ("status", JsonVal::from("deleted")),
                ("target", JsonVal::from("/a")),
                ("bytes_freed", JsonVal::from(2048_u64)),
            ]),
            obj([
                ("event", JsonVal::from("item")),
                ("status", JsonVal::from("failed")),
                ("target", JsonVal::from("/b")),
                ("bytes_freed", JsonVal::from(0_u64)),
                ("error", JsonVal::from("busy")),
            ]),
            obj([
                ("event", JsonVal::from("item")),
                ("status", JsonVal::from("covered")),
                ("target", JsonVal::from("/a/x")),
                ("bytes_freed", JsonVal::from(0_u64)),
            ]),
            obj([
                ("event", JsonVal::from("run-end")),
                ("deleted", JsonVal::from(1_u64)),
                ("bytes_freed", JsonVal::from(2048_u64)),
            ]),
        ];
        let text = render_log(&run);
        assert!(text.contains("2026-01-01T00:00:00Z (purge)"), "{text}");
        assert!(text.contains("✓     2.0 KB  /a"), "{text}");
        assert!(text.contains("/b  busy"), "{text}");
        assert!(text.contains("inside a deleted parent"), "{text}");
        assert!(text.contains("Freed 2.0 KB in 1 item(s)"), "{text}");
        let cut = render_log(&run[..2]);
        assert!(cut.contains("did not finish"), "{cut}");
    }
}
