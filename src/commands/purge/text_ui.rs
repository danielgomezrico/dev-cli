//! Non-interactive rendering of the selection tree (dry-run, non-TTY), plus
//! the text helpers the full-screen UI shares (marks, sizes, share bars).

use crate::fs_size::human_size;

use super::candidate::Size;
use super::preview::Preview;
use super::tree::{Check, NodeId, NodeKind, SelectionTree, Totals};

const SIZE_COL: usize = 10;
pub const BAR_COL: usize = 10;

pub fn mark(check: Check) -> &'static str {
    match check {
        Check::Checked => "[x]",
        Check::Unchecked => "[ ]",
        Check::Partial => "[-]",
    }
}

/// Size text for a node: `1.2 GB`, `~1.2 GB` when partly unknown, `unknown`
/// when nothing below it could be measured.
pub fn size_text(t: &Totals) -> String {
    match (t.total_bytes, t.has_unknown) {
        (0, true) => "unknown".to_string(),
        (b, true) => format!("~{}", human_size(b)),
        (b, false) => human_size(b),
    }
}

/// Size of a single item.
pub fn item_size_text(size: Size) -> String {
    match size {
        Size::Bytes(b) => human_size(b),
        Size::Unknown => "unknown".to_string(),
        Size::Skipped => "not sized".to_string(),
    }
}

/// `width`-cell bar filled to `part / whole`, eighth-block precision. Any
/// non-zero part shows at least a sliver.
pub fn share_bar(part: u64, whole: u64, width: usize) -> String {
    const EIGHTHS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    if width == 0 {
        return String::new();
    }
    let frac = if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0)
    };
    let mut eighths = (frac * (width * 8) as f64).round() as usize;
    if part > 0 && whole > 0 && eighths == 0 {
        eighths = 1;
    }
    let full = eighths / 8;
    let mut out = "█".repeat(full);
    if full < width {
        out.push(EIGHTHS[eighths % 8]);
        out.push_str(&" ".repeat(width - full - 1));
    }
    out
}

/// Share bar for a branch row: categories against the grand total, groups
/// against their category. `None` for items (no bar). `stats` comes from
/// `SelectionTree::node_totals`.
pub fn branch_bar(tree: &SelectionTree, stats: &[Totals], id: NodeId) -> Option<String> {
    let node = tree.node(id);
    let whole = match node.kind {
        NodeKind::Item(_) => return None,
        NodeKind::Category(_) => tree
            .roots()
            .iter()
            .map(|r| stats[r.0].total_bytes)
            .fold(0u64, u64::saturating_add),
        NodeKind::Group => node.parent.map_or(0, |p| stats[p.0].total_bytes),
    };
    Some(share_bar(stats[id.0].total_bytes, whole, BAR_COL))
}

/// `3/5 selected` note for category rows.
pub fn category_note(tree: &SelectionTree, stats: &[Totals], id: NodeId) -> Option<String> {
    match tree.node(id).kind {
        NodeKind::Category(_) => {
            let t = stats[id.0];
            Some(format!("{}/{} selected", t.selected, t.total))
        }
        _ => None,
    }
}

/// Full tree, every node expanded, one line per node.
pub fn render(tree: &SelectionTree, width: usize) -> String {
    let stats = tree.node_totals();
    let mut out = String::new();
    for root in tree.roots() {
        render_node(tree, &stats, *root, 0, width, &mut out);
    }
    out
}

fn render_node(
    tree: &SelectionTree,
    stats: &[Totals],
    id: NodeId,
    depth: usize,
    width: usize,
    out: &mut String,
) {
    let node = tree.node(id);
    let indent = "  ".repeat(depth);
    let mut label = match node.kind {
        NodeKind::Item(item) => tree.candidate(item).display_label(),
        _ => node.label.clone(),
    };
    if let Some(note) = category_note(tree, stats, id) {
        label = format!("{label}  ({note})");
    }
    let room = width.saturating_sub(indent.len() + 4 + BAR_COL + 2 + SIZE_COL + 1);
    let label = truncate(&label, room.max(12));
    let left = format!("{}{} {}", indent, mark(stats[id.0].check()), label);
    let bar = match branch_bar(tree, stats, id) {
        Some(b) => format!(" {b} "),
        None => " ".repeat(BAR_COL + 2),
    };
    let size = size_text(&stats[id.0]);
    let used = left.chars().count() + BAR_COL + 2 + SIZE_COL;
    let pad = width.saturating_sub(used).max(1);
    out.push_str(&format!(
        "{}{}{}{:>SIZE_COL$}\n",
        left,
        " ".repeat(pad),
        bar,
        size
    ));
    for child in &node.children {
        render_node(tree, stats, *child, depth + 1, width, out);
    }
}

/// The exact list a real run would delete, largest first, with totals.
pub fn render_would_delete(p: &Preview, width: usize) -> String {
    if p.lines.is_empty() {
        return "\nNothing selected — nothing would be deleted.\n".to_string();
    }
    let approx = if p.has_unknown { "~" } else { "" };
    let mut out = format!(
        "\nWould delete {} item(s), {}{}:\n",
        p.lines.len(),
        approx,
        human_size(p.bytes)
    );
    for l in &p.lines {
        let flag = match (&l.hold, l.expensive) {
            (Some(h), _) => format!("  [held: {h}]"),
            (None, true) => "  ◆".to_string(),
            (None, false) => String::new(),
        };
        let room = width
            .max(40)
            .saturating_sub(SIZE_COL + 4 + flag.chars().count());
        out.push_str(&format!(
            "  {:>SIZE_COL$}  {}{}\n",
            item_size_text(l.size),
            truncate(&l.what, room.max(12)),
            flag
        ));
    }
    if p.expensive > 0 {
        out.push_str(&format!(
            "  ◆ {} item(s) are expensive to recreate\n",
            p.expensive
        ));
    }
    out
}

/// Fit `s` in `width` chars by replacing its middle with `…`, keeping
/// more of the end: for paths the last components say what is deleted.
pub fn truncate(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n <= width {
        return s.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let keep = width - 1;
    let head = keep / 3;
    let tail = keep - head;
    let mut out: String = s.chars().take(head).collect();
    out.push('…');
    out.extend(s.chars().skip(n - tail));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::purge::candidate::{Candidate, Category, Freed, Size, Target, Tier};
    use std::path::PathBuf;

    #[test]
    fn renders_marks_labels_and_sizes() {
        let tree = SelectionTree::build(vec![
            Candidate::new(
                Category::Projects,
                "~/app",
                "node_modules",
                Target::dir(PathBuf::from("/app/node_modules")),
                Size::Bytes(2048),
                Tier::Local,
            ),
            Candidate::new(
                Category::Docker,
                "docker",
                "unused images",
                Target::action("docker", &["image", "prune", "-af"], None, Freed::Reported),
                Size::Unknown,
                Tier::Global,
            ),
        ]);
        let text = render(&tree, 90);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 6);
        assert!(lines.iter().all(|l| l.chars().count() <= 90), "{text}");
        let narrow = render(&tree, 50);
        assert!(narrow.contains('…'), "{narrow}");
        assert!(lines[0].starts_with("[x] Projects"));
        assert!(lines[0].ends_with("2.0 KB"));
        assert!(lines[2].starts_with("    [x] node_modules"));
        assert!(lines[3].starts_with("[ ] Docker"));
        assert!(lines[3].ends_with("unknown"));
        assert!(lines[0].contains("(1/1 selected)"));
        assert!(lines[0].contains("██████████"), "{}", lines[0]);
        assert!(lines[5].contains("$ docker image prune -af"));
    }

    #[test]
    fn size_text_marks_partial_unknown() {
        let tree = SelectionTree::build(vec![
            Candidate::new(
                Category::Xcode,
                "g",
                "a",
                Target::dir(PathBuf::from("/a")),
                Size::Bytes(1024),
                Tier::Local,
            ),
            Candidate::new(
                Category::Xcode,
                "g",
                "b",
                Target::action("x", &[], None, Freed::Paths(vec![])),
                Size::Unknown,
                Tier::Local,
            ),
        ]);
        assert_eq!(size_text(&tree.subtotal(tree.roots()[0])), "~1.0 KB");
    }

    #[test]
    fn share_bar_edges() {
        assert_eq!(share_bar(0, 100, 4), "    ");
        assert_eq!(share_bar(100, 100, 4), "████");
        assert_eq!(share_bar(50, 100, 4), "██  ");
        assert_eq!(share_bar(1, 1_000_000, 4), "▏   ");
        assert_eq!(share_bar(5, 0, 4), "    ");
        assert_eq!(share_bar(5, 5, 0), "");
    }

    #[test]
    fn would_delete_lists_largest_first_with_flags() {
        let mut tree = SelectionTree::build(vec![
            Candidate::new(
                Category::Projects,
                "g",
                "a",
                Target::dir(PathBuf::from("/small")),
                Size::Bytes(10),
                Tier::Local,
            ),
            Candidate::new(
                Category::PackageCaches,
                "g",
                "b",
                Target::dir(PathBuf::from("/big")),
                Size::Bytes(4096),
                Tier::Global,
            ),
        ]);
        tree.set_all(true);
        let text = render_would_delete(&crate::commands::purge::preview::build(&tree), 80);
        let big = text.find("/big").unwrap();
        let small = text.find("/small").unwrap();
        assert!(big < small, "{text}");
        assert!(text.contains("Would delete 2 item(s), 4.0 KB"), "{text}");
        assert!(text.contains("/big  ◆"), "{text}");
        assert!(text.contains("1 item(s) are expensive"), "{text}");
        tree.set_all(false);
        let none = render_would_delete(&crate::commands::purge::preview::build(&tree), 80);
        assert!(none.contains("Nothing selected"));
    }

    proptest::proptest! {
        /// A bar is always exactly `width` cells and never shrinks as the
        /// part grows.
        #[test]
        fn share_bar_width_and_monotonic(a in 0u64..10_000, b in 0u64..10_000, whole in 1u64..10_000, w in 1usize..30) {
            let (lo, hi) = (a.min(b), a.max(b));
            let fill = |s: &str| -> usize {
                s.chars()
                    .map(|c| if c == '█' { 8 } else { " ▏▎▍▌▋▊▉".chars().position(|x| x == c).unwrap_or(0) })
                    .sum()
            };
            let bl = share_bar(lo, whole, w);
            let bh = share_bar(hi, whole, w);
            proptest::prop_assert_eq!(bl.chars().count(), w);
            proptest::prop_assert_eq!(bh.chars().count(), w);
            proptest::prop_assert!(fill(&bl) <= fill(&bh), "{:?} {:?}", bl, bh);
        }
    }

    #[test]
    fn truncate_keeps_both_ends() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(
            truncate("/home/me/projects/app/node_modules", 16),
            "/home…de_modules"
        );
        assert_eq!(truncate("abc", 0), "");
        assert_eq!(truncate("abcdef", 1), "…");
    }

    proptest::proptest! {
        /// Never longer than asked, unchanged when it fits, ends preserved.
        #[test]
        fn truncate_fits_and_keeps_tail(s in "[a-z/._-]{0,80}", w in 1usize..60) {
            let t = truncate(&s, w);
            let n = s.chars().count();
            proptest::prop_assert!(t.chars().count() <= w);
            if n <= w {
                proptest::prop_assert_eq!(&t, &s);
            } else {
                let keep = w - 1;
                let tail: String = s.chars().skip(n - (keep - keep / 3)).collect();
                proptest::prop_assert!(t.ends_with(&tail));
                proptest::prop_assert!(t.contains('…'));
            }
        }
    }
}
