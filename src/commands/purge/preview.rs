//! What the current selection will delete, summarised for the confirm
//! screen and the dry-run list. Pure: no terminal, no filesystem.

use std::collections::BTreeMap;

use super::candidate::{Candidate, Category, Size, Target, Tier};
use super::tree::SelectionTree;

/// One selected item, as shown to a human.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub category: Category,
    /// Path(s) removed, or the command run.
    pub what: String,
    pub size: Size,
    pub expensive: bool,
    pub hold: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategoryTotal {
    pub items: usize,
    pub bytes: u64,
    pub has_unknown: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preview {
    /// Every selected item, largest first, unknown sizes last.
    pub lines: Vec<Line>,
    pub per_category: BTreeMap<Category, CategoryTotal>,
    pub bytes: u64,
    pub has_unknown: bool,
    /// Selected items that are expensive to recreate (◆).
    pub expensive: usize,
    /// Selected items a scanner flagged as risky (unpushed work…).
    pub held: usize,
}

/// What `Target` touches, in one line.
pub fn describe(c: &Candidate) -> String {
    match &c.target {
        Target::Path { path, .. } => path.display().to_string(),
        Target::Paths(paths) => paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(" + "),
        Target::Action { .. } => c.target.command_line().unwrap_or_default(),
    }
}

pub fn build(tree: &SelectionTree) -> Preview {
    let mut p = Preview::default();
    for id in tree.selected_items() {
        let c = tree.candidate(id);
        let cat = p.per_category.entry(c.category).or_default();
        cat.items += 1;
        match c.size {
            Size::Bytes(b) => {
                cat.bytes = cat.bytes.saturating_add(b);
                p.bytes = p.bytes.saturating_add(b);
            }
            Size::Unknown | Size::Skipped => {
                cat.has_unknown = true;
                p.has_unknown = true;
            }
        }
        let expensive = c.tier == Tier::Global;
        p.expensive += usize::from(expensive);
        p.held += usize::from(c.hold.is_some());
        p.lines.push(Line {
            category: c.category,
            what: describe(c),
            size: c.size,
            expensive,
            hold: c.hold.clone(),
        });
    }
    p.lines.sort_by(|a, b| {
        let key = |s: Size| match s {
            Size::Bytes(b) => (0u8, std::cmp::Reverse(b)),
            Size::Unknown | Size::Skipped => (1, std::cmp::Reverse(0)),
        };
        key(a.size)
            .cmp(&key(b.size))
            .then_with(|| a.what.cmp(&b.what))
    });
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::purge::candidate::Freed;
    use proptest::prelude::*;
    use std::path::PathBuf;

    fn cand(cat: Category, path: &str, size: Size, tier: Tier) -> Candidate {
        Candidate::new(cat, "g", path, Target::dir(PathBuf::from(path)), size, tier)
    }

    #[test]
    fn largest_first_with_counts_and_flags() {
        let mut tree = SelectionTree::build(vec![
            cand(Category::Projects, "/a", Size::Bytes(10), Tier::Local),
            cand(Category::Projects, "/b", Size::Bytes(30), Tier::Local),
            cand(Category::PackageCaches, "/c", Size::Bytes(20), Tier::Global)
                .with_hold("unpushed"),
            Candidate::new(
                Category::Docker,
                "d",
                "images",
                Target::action("docker", &["image", "prune"], None, Freed::Reported),
                Size::Unknown,
                Tier::Local,
            ),
        ]);
        tree.set_all(true);
        let p = build(&tree);
        let whats: Vec<&str> = p.lines.iter().map(|l| l.what.as_str()).collect();
        assert_eq!(whats, vec!["/b", "/c", "/a", "$ docker image prune"]);
        assert_eq!(p.bytes, 60);
        assert!(p.has_unknown);
        assert_eq!(p.expensive, 1);
        assert_eq!(p.held, 1);
        assert_eq!(p.per_category[&Category::Projects].items, 2);
        assert_eq!(p.per_category[&Category::Projects].bytes, 40);
    }

    #[test]
    fn nothing_selected_is_empty() {
        let mut tree = SelectionTree::build(vec![cand(
            Category::Temp,
            "/t",
            Size::Bytes(1),
            Tier::Local,
        )]);
        tree.set_all(false);
        assert_eq!(build(&tree), Preview::default());
    }

    proptest! {
        /// The preview agrees with the tree's own totals for any selection.
        #[test]
        fn preview_matches_tree_totals(
            sizes in prop::collection::vec(prop::option::of(0u64..1 << 40), 1..60),
            picks in prop::collection::vec(any::<bool>(), 60),
        ) {
            let cands: Vec<Candidate> = sizes.iter().enumerate().map(|(i, s)| cand(
                Category::ALL[i % Category::ALL.len()],
                &format!("/p{i}"),
                s.map_or(Size::Unknown, Size::Bytes),
                if i % 3 == 0 { Tier::Global } else { Tier::Local },
            )).collect();
            let mut tree = SelectionTree::build(cands);
            tree.set_all(false);
            for root in tree.roots().to_vec() {
                for g in tree.node(root).children.clone() {
                    for leaf in tree.node(g).children.clone() {
                        if picks[leaf.0 % picks.len()] { tree.toggle(leaf); }
                    }
                }
            }
            let p = build(&tree);
            let t = tree.totals();
            prop_assert_eq!(p.lines.len(), t.selected);
            prop_assert_eq!(p.bytes, t.selected_bytes);
            prop_assert_eq!(p.per_category.values().map(|c| c.items).sum::<usize>(), t.selected);
            prop_assert_eq!(p.per_category.values().map(|c| c.bytes).sum::<u64>(), p.bytes);
            for w in p.lines.windows(2) {
                if let (Size::Bytes(a), Size::Bytes(b)) = (w[0].size, w[1].size) {
                    prop_assert!(a >= b);
                }
                prop_assert!(!(matches!(w[0].size, Size::Unknown) && matches!(w[1].size, Size::Bytes(_))));
            }
        }
    }
}
