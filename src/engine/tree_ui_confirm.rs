use std::cmp::Reverse;

use crate::engine::candidate::{Candidate, Target, Tier};
use crate::engine::fs_size::human_size;
use crate::engine::preview::Preview;
use crate::engine::text_ui::{item_size_text, truncate};
use crate::engine::tree::{NodeId, NodeKind, SelectionTree, Totals};
use crate::wrappers::tui::{TuiColor, TuiLine, TuiSpan, TuiStyle};

const CONFIRM_TOP: usize = 10;

pub fn field(name: &str, value: impl Into<String>, style: TuiStyle) -> TuiLine {
    TuiLine::from_spans(vec![
        TuiSpan::styled(format!("{name:<9}"), TuiStyle::new().dim()),
        TuiSpan::styled(value.into(), style),
    ])
}

pub fn item_lines(c: &Candidate, checked: bool) -> Vec<TuiLine> {
    let mut lines = vec![TuiLine::styled(c.label.clone(), TuiStyle::new().bold())];
    match &c.target {
        Target::Path { path, .. } => {
            lines.push(field(
                "Deletes",
                path.display().to_string(),
                TuiStyle::new(),
            ));
        }
        Target::Paths(paths) => {
            for (i, p) in paths.iter().enumerate() {
                let name = if i == 0 { "Deletes" } else { "" };
                lines.push(field(name, p.display().to_string(), TuiStyle::new()));
            }
        }
        Target::Action { cwd, .. } => {
            lines.push(field(
                "Runs",
                c.target.command_line().unwrap_or_default(),
                TuiStyle::new().fg(TuiColor::Magenta),
            ));
            if let Some(dir) = cwd {
                lines.push(field("In", dir.display().to_string(), TuiStyle::new()));
            }
        }
    }
    lines.push(field(
        "Size",
        item_size_text(c.size),
        TuiStyle::new().fg(TuiColor::Cyan),
    ));
    lines.push(field("Category", c.category.label(), TuiStyle::new()));
    let (recreate, style) = if c.tier == Tier::Global {
        (
            format!("◆ expensive — {}", c.category.recreate_hint()),
            TuiStyle::new().fg(TuiColor::Yellow),
        )
    } else {
        (c.category.recreate_hint().to_string(), TuiStyle::new())
    };
    lines.push(field("Restore", recreate, style));
    if let Some(h) = &c.hold {
        lines.push(field("Held", h.clone(), TuiStyle::new().fg(TuiColor::Red)));
    }
    lines.push(if checked {
        TuiLine::styled(
            "✓ will be deleted",
            TuiStyle::new().fg(TuiColor::Green).bold(),
        )
    } else {
        TuiLine::styled("○ kept", TuiStyle::new().dim())
    });
    lines
}

pub fn branch_lines(tree: &SelectionTree, t: Totals, id: NodeId) -> Vec<TuiLine> {
    let node = tree.node(id);
    let approx = if t.has_unknown { "~" } else { "" };
    let mut lines = vec![
        TuiLine::styled(node.label.clone(), TuiStyle::new().bold()),
        field(
            "Selected",
            format!("{}/{} items", t.selected, t.total),
            TuiStyle::new(),
        ),
        field(
            "Frees",
            format!(
                "{approx}{} of {approx}{}",
                human_size(t.selected_bytes),
                human_size(t.total_bytes)
            ),
            TuiStyle::new().fg(TuiColor::Green),
        ),
    ];
    let cat = match node.kind {
        NodeKind::Category(c) => Some(c),
        _ => node.parent.and_then(|p| match tree.node(p).kind {
            NodeKind::Category(c) => Some(c),
            _ => None,
        }),
    };
    if let Some(c) = cat {
        lines.push(field("Restore", c.recreate_hint(), TuiStyle::new()));
    }
    let mut leaves: Vec<(u64, String)> = Vec::new();
    collect_leaves(tree, id, &mut leaves);
    leaves.sort_by_key(|entry| Reverse(entry.0));
    if !leaves.is_empty() {
        lines.push(TuiLine::styled("Largest", TuiStyle::new().dim()));
        for (bytes, what) in leaves.into_iter().take(3) {
            lines.push(TuiLine::plain(format!(
                "  {:>9}  {what}",
                human_size(bytes)
            )));
        }
    }
    lines
}

fn collect_leaves(tree: &SelectionTree, id: NodeId, out: &mut Vec<(u64, String)>) {
    let node = tree.node(id);
    if let NodeKind::Item(item) = node.kind {
        let c = tree.candidate(item);
        out.push((c.size.bytes(), c.label.clone()));
    }
    for child in &node.children {
        collect_leaves(tree, *child, out);
    }
}

pub fn keys_row(pairs: &[(&str, &str)]) -> TuiLine {
    let mut spans = Vec::new();
    for (k, w) in pairs {
        spans.extend([
            TuiSpan::raw(" "),
            TuiSpan::styled((*k).to_string(), TuiStyle::new().bold()),
            TuiSpan::raw(" "),
            TuiSpan::styled((*w).to_string(), TuiStyle::new().dim()),
            TuiSpan::raw(" "),
        ]);
    }
    TuiLine::from_spans(spans)
}

pub fn confirm_modal_lines(p: &Preview, width: usize) -> Vec<TuiLine> {
    if p.lines.is_empty() {
        return vec![
            TuiLine::styled(
                "Nothing selected.",
                TuiStyle::new().fg(TuiColor::Yellow).bold(),
            ),
            TuiLine::plain(""),
            keys_row(&[("esc", "back"), ("q", "quit")]),
        ];
    }
    let approx = if p.has_unknown { "~" } else { "" };
    let mut lines = vec![
        TuiLine::from_spans(vec![
            TuiSpan::raw("Delete "),
            TuiSpan::styled(
                format!(
                    "{} item{}",
                    p.lines.len(),
                    if p.lines.len() == 1 { "" } else { "s" }
                ),
                TuiStyle::new().bold(),
            ),
            TuiSpan::raw(" and free "),
            TuiSpan::styled(
                format!("{approx}{}", human_size(p.bytes)),
                TuiStyle::new().fg(TuiColor::Green).bold(),
            ),
            TuiSpan::raw("?"),
        ]),
        TuiLine::plain(""),
    ];
    append_confirm_categories(&mut lines, p);
    append_confirm_largest(&mut lines, p, width);
    append_confirm_warnings(&mut lines, p);
    lines.push(TuiLine::plain(""));
    lines.push(keys_row(&[
        ("⏎/y", "delete now"),
        ("esc", "back"),
        ("q", "quit"),
    ]));
    lines
}

fn append_confirm_categories(lines: &mut Vec<TuiLine>, p: &Preview) {
    for (cat, t) in &p.per_category {
        let a = if t.has_unknown { "~" } else { "" };
        lines.push(TuiLine::from_spans(vec![
            TuiSpan::raw(format!("  {:<16}", cat.label())),
            TuiSpan::styled(format!("{:>4} ", t.items), TuiStyle::new().dim()),
            TuiSpan::styled(
                format!("{:>11}", format!("{a}{}", human_size(t.bytes))),
                TuiStyle::new().fg(TuiColor::Cyan),
            ),
        ]));
    }
    lines.push(TuiLine::plain(""));
}

fn append_confirm_largest(lines: &mut Vec<TuiLine>, p: &Preview, width: usize) {
    lines.push(TuiLine::styled("Largest", TuiStyle::new().dim()));
    let what_width = width.saturating_sub(16).max(10);
    for l in p.lines.iter().take(CONFIRM_TOP) {
        let mut spans = vec![
            TuiSpan::styled(
                format!("  {:>10}  ", item_size_text(l.size)),
                TuiStyle::new().fg(TuiColor::Cyan),
            ),
            TuiSpan::raw(truncate(&l.what, what_width)),
        ];
        if l.expensive {
            spans.push(TuiSpan::styled(" ◆", TuiStyle::new().fg(TuiColor::Yellow)));
        }
        if l.hold.is_some() {
            spans.push(TuiSpan::styled(
                " [held]",
                TuiStyle::new().fg(TuiColor::Red),
            ));
        }
        lines.push(TuiLine::from_spans(spans));
    }
    if p.lines.len() > CONFIRM_TOP {
        lines.push(TuiLine::styled(
            format!("  … and {} more", p.lines.len() - CONFIRM_TOP),
            TuiStyle::new().dim(),
        ));
    }
}

fn append_confirm_warnings(lines: &mut Vec<TuiLine>, p: &Preview) {
    if p.expensive > 0 || p.held > 0 {
        lines.push(TuiLine::plain(""));
    }
    if p.expensive > 0 {
        lines.push(TuiLine::styled(
            format!(
                "◆ {} expensive to recreate (re-download / rebuild)",
                p.expensive
            ),
            TuiStyle::new().fg(TuiColor::Yellow),
        ));
    }
    if p.held > 0 {
        lines.push(TuiLine::styled(
            format!(
                "⚠ {} flagged by the scan — see details before deleting",
                p.held
            ),
            TuiStyle::new().fg(TuiColor::Red).bold(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::candidate::{Category, Size};
    use crate::engine::mothers::candidate_mother;
    use crate::engine::preview::build;
    use crate::wrappers::test_support::prop::*;
    use std::path::PathBuf;

    #[test]
    fn confirm_modal_handles_empty_and_populated_previews() {
        let empty = confirm_modal_lines(&Preview::default(), 80);
        assert_eq!(empty.len(), 3);

        let mut tree = SelectionTree::build(vec![candidate_mother()
            .category(Category::Projects)
            .label("target")
            .target(Target::dir(PathBuf::from("/app/target")))
            .size(Size::Bytes(1024))
            .build()]);
        tree.set_all(true);
        let lines = confirm_modal_lines(&build(&tree), 80);
        assert!(lines.len() >= 6);
    }

    proptest! {
        #[test]
        fn confirm_modal_caps_largest_at_ten_rows(n in 1usize..25) {
            let cands: Vec<Candidate> = (0..n)
                .map(|i| {
                    candidate_mother()
                        .category(Category::Projects)
                        .label(format!("item-{i}"))
                        .target(Target::dir(PathBuf::from(format!("/p/{i}"))))
                        .size(Size::Bytes((i as u64 + 1) * 10))
                        .build()
                })
                .collect();
            let mut tree = SelectionTree::build(cands);
            tree.set_all(true);
            let lines = confirm_modal_lines(&build(&tree), 80);
            prop_assert!(lines.len() <= 20);
        }
    }
}
