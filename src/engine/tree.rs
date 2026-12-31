use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use super::candidate::{outermost, Candidate, Category, ItemId, Size, Tier};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub usize);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    Category(Category),
    Group,
    Item(ItemId),
}

#[derive(Debug, Clone)]
pub struct Node {
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub label: String,
    pub kind: NodeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    Checked,
    Unchecked,
    Partial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totals {
    pub selected: usize,
    pub total: usize,
    pub selected_bytes: u64,
    pub total_bytes: u64,
    pub has_unknown: bool,
}

impl Totals {
    pub fn check(&self) -> Check {
        if self.selected == 0 {
            Check::Unchecked
        } else if self.selected == self.total {
            Check::Checked
        } else {
            Check::Partial
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SelectionTree {
    nodes: Vec<Node>,
    roots: Vec<NodeId>,
    candidates: Vec<Candidate>,
    checked: Vec<bool>,
}

fn size_key(size: Size) -> (u8, std::cmp::Reverse<u64>) {
    match size {
        Size::Bytes(b) => (0, std::cmp::Reverse(b)),
        Size::Unknown | Size::Skipped => (1, std::cmp::Reverse(0)),
    }
}

impl SelectionTree {
    pub fn build(candidates: Vec<Candidate>) -> Self {
        let checked: Vec<bool> = candidates.iter().map(Candidate::default_selected).collect();
        let mut tree = Self {
            nodes: Vec::new(),
            roots: Vec::new(),
            candidates,
            checked,
        };

        for &cat in Category::ALL {
            let mut groups: BTreeMap<String, Vec<ItemId>> = BTreeMap::new();
            for (i, c) in tree.candidates.iter().enumerate() {
                if c.category == cat {
                    groups.entry(c.group.clone()).or_default().push(ItemId(i));
                }
            }
            if groups.is_empty() {
                continue;
            }
            let cat_id = tree.push(None, cat.label().to_string(), NodeKind::Category(cat));
            tree.roots.push(cat_id);

            let mut group_list: Vec<(String, Vec<ItemId>)> = groups.into_iter().collect();
            group_list.sort_by_key(|(_, items)| {
                let known: Vec<u64> = items
                    .iter()
                    .filter_map(|i| match tree.candidates[i.0].size {
                        Size::Bytes(b) => Some(b),
                        Size::Unknown | Size::Skipped => None,
                    })
                    .collect();
                if known.is_empty() {
                    size_key(Size::Unknown)
                } else {
                    size_key(Size::Bytes(known.iter().sum()))
                }
            });

            for (group, mut items) in group_list {
                let gid = tree.push(Some(cat_id), group, NodeKind::Group);
                items.sort_by_key(|i| size_key(tree.candidates[i.0].size));
                for item in items {
                    let label = tree.candidates[item.0].label.clone();
                    tree.push(Some(gid), label, NodeKind::Item(item));
                }
            }
        }
        tree
    }

    fn push(&mut self, parent: Option<NodeId>, label: String, kind: NodeKind) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            parent,
            children: Vec::new(),
            label,
            kind,
        });
        if let Some(p) = parent {
            self.nodes[p.0].children.push(id);
        }
        id
    }

    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0]
    }

    pub fn is_empty(&self) -> bool {
        self.candidates.is_empty()
    }

    pub fn candidate(&self, id: ItemId) -> &Candidate {
        &self.candidates[id.0]
    }

    pub fn path_of(&self, id: NodeId) -> Vec<NodeId> {
        let mut path = vec![id];
        let mut cur = id;
        while let Some(p) = self.nodes[cur.0].parent {
            path.push(p);
            cur = p;
        }
        path.reverse();
        path
    }

    fn leaves(&self, id: NodeId, out: &mut Vec<ItemId>) {
        match self.nodes[id.0].kind {
            NodeKind::Item(item) => out.push(item),
            _ => {
                for c in &self.nodes[id.0].children {
                    self.leaves(*c, out);
                }
            }
        }
    }

    pub fn check(&self, id: NodeId) -> Check {
        let mut leaves = Vec::new();
        self.leaves(id, &mut leaves);
        if leaves.is_empty() {
            return Check::Unchecked;
        }
        let on = leaves.iter().filter(|i| self.checked[i.0]).count();
        if on == 0 {
            Check::Unchecked
        } else if on == leaves.len() {
            Check::Checked
        } else {
            Check::Partial
        }
    }

    pub fn toggle(&mut self, id: NodeId) {
        let target = self.check(id) != Check::Checked;
        let mut leaves = Vec::new();
        self.leaves(id, &mut leaves);
        for leaf in leaves {
            self.checked[leaf.0] = target;
        }
    }

    pub fn set_all(&mut self, on: bool) {
        self.checked.iter_mut().for_each(|c| *c = on);
    }

    #[cfg(test)]
    pub fn select_defaults(&mut self) {
        for (i, c) in self.candidates.iter().enumerate() {
            self.checked[i] = c.default_selected();
        }
    }

    pub fn select_tier(&mut self, tier: Tier, on: bool) {
        for (i, c) in self.candidates.iter().enumerate() {
            if c.tier == tier {
                self.checked[i] = on;
            }
        }
    }

    #[cfg(test)]
    pub fn size(&self, id: NodeId) -> (u64, bool) {
        let mut leaves = Vec::new();
        self.leaves(id, &mut leaves);
        let mut total = 0u64;
        let mut unknown = false;
        for i in leaves {
            match self.candidates[i.0].size {
                Size::Bytes(b) => total = total.saturating_add(b),
                Size::Unknown | Size::Skipped => unknown = true,
            }
        }
        (total, unknown)
    }

    pub fn totals(&self) -> Totals {
        let mut t = Totals::default();
        for (i, c) in self.candidates.iter().enumerate() {
            t.total += 1;
            match c.size {
                Size::Bytes(b) => t.total_bytes = t.total_bytes.saturating_add(b),
                Size::Unknown | Size::Skipped => t.has_unknown = true,
            }
            if self.checked[i] {
                t.selected += 1;
                t.selected_bytes = t.selected_bytes.saturating_add(c.size.bytes());
            }
        }
        t
    }

    #[cfg(test)]
    pub fn subtotal(&self, id: NodeId) -> Totals {
        let mut leaves = Vec::new();
        self.leaves(id, &mut leaves);
        let mut t = Totals::default();
        for i in leaves {
            let c = &self.candidates[i.0];
            t.total += 1;
            match c.size {
                Size::Bytes(b) => t.total_bytes = t.total_bytes.saturating_add(b),
                Size::Unknown | Size::Skipped => t.has_unknown = true,
            }
            if self.checked[i.0] {
                t.selected += 1;
                t.selected_bytes = t.selected_bytes.saturating_add(c.size.bytes());
            }
        }
        t
    }

    pub fn node_totals(&self) -> Vec<Totals> {
        let mut out = vec![Totals::default(); self.nodes.len()];
        for i in (0..self.nodes.len()).rev() {
            if let NodeKind::Item(item) = self.nodes[i].kind {
                let c = &self.candidates[item.0];
                let t = &mut out[i];
                t.total = 1;
                match c.size {
                    Size::Bytes(b) => t.total_bytes = b,
                    Size::Unknown | Size::Skipped => t.has_unknown = true,
                }
                if self.checked[item.0] {
                    t.selected = 1;
                    t.selected_bytes = c.size.bytes();
                }
            }
            if let Some(p) = self.nodes[i].parent {
                let t = out[i];
                let pt = &mut out[p.0];
                pt.total += t.total;
                pt.selected += t.selected;
                pt.total_bytes = pt.total_bytes.saturating_add(t.total_bytes);
                pt.selected_bytes = pt.selected_bytes.saturating_add(t.selected_bytes);
                pt.has_unknown |= t.has_unknown;
            }
        }
        out
    }

    pub fn is_checked(&self, id: ItemId) -> bool {
        self.checked[id.0]
    }

    pub fn selected_items(&self) -> Vec<ItemId> {
        (0..self.candidates.len())
            .filter(|i| self.checked[*i])
            .map(ItemId)
            .collect()
    }

    pub fn matches(&self, id: NodeId, filter: &str) -> bool {
        if filter.is_empty() {
            return true;
        }
        let needle = filter.to_lowercase();
        let node = &self.nodes[id.0];
        if node.label.to_lowercase().contains(&needle) {
            return true;
        }
        if let NodeKind::Item(item) = node.kind {
            if self.candidates[item.0]
                .target
                .sized_paths()
                .iter()
                .any(|p| p.to_string_lossy().to_lowercase().contains(&needle))
            {
                return true;
            }
        }
        node.children.iter().any(|c| self.matches(*c, filter))
    }
}

pub fn covered_by_parent(tree: &SelectionTree, items: &[ItemId]) -> Vec<ItemId> {
    use crate::engine::candidate::{Freed, Target};
    let paths: Vec<(ItemId, &Path)> = items
        .iter()
        .filter_map(|id| tree.candidate(*id).target.path().map(|p| (*id, p)))
        .collect();
    let action_roots: Vec<&Path> = items
        .iter()
        .flat_map(|id| match &tree.candidate(*id).target {
            Target::Action {
                freed: Freed::Paths(ps),
                ..
            } => ps.iter().map(|p| p.as_path()).collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .collect();
    let mut all_candidates: Vec<&Path> = paths.iter().map(|(_, p)| *p).collect();
    all_candidates.extend(action_roots.iter().copied());
    let roots: HashSet<&Path> = outermost(all_candidates).into_iter().collect();
    paths
        .into_iter()
        .filter(|(_, p)| {
            !roots.contains(p) || action_roots.iter().any(|ar| *p != *ar && p.starts_with(ar))
        })
        .map(|(id, _)| id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::candidate::Target;
    use crate::engine::mothers::candidate_mother;
    use crate::wrappers::test_support::prop::*;
    use std::path::PathBuf;

    fn subject(cands: Vec<Candidate>) -> SelectionTree {
        SelectionTree::build(cands)
    }

    type Cand = Candidate;

    fn cand(cat: Category, group: &str, label: &str, size: Size, tier: Tier) -> Cand {
        candidate_mother()
            .category(cat)
            .group(group)
            .label(label)
            .target(Target::dir(PathBuf::from(format!("/{}/{}", group, label))))
            .size(size)
            .tier(tier)
            .build()
    }

    fn sample() -> SelectionTree {
        subject(vec![
            cand(Category::Temp, "tmp", "small", Size::Bytes(10), Tier::Local),
            cand(
                Category::Projects,
                "app",
                "node_modules",
                Size::Bytes(100),
                Tier::Local,
            ),
            cand(
                Category::Projects,
                "app",
                "dist",
                Size::Bytes(300),
                Tier::Local,
            ),
            cand(
                Category::Projects,
                "lib",
                "target",
                Size::Bytes(1000),
                Tier::Local,
            ),
            cand(
                Category::PackageCaches,
                "npm",
                "~/.npm",
                Size::Unknown,
                Tier::Global,
            ),
        ])
    }

    fn child_labels(t: &SelectionTree, id: NodeId) -> Vec<String> {
        t.node(id)
            .children
            .iter()
            .map(|c| t.node(*c).label.clone())
            .collect()
    }

    #[test]
    fn build_orders_categories_groups_and_items_and_defaults_follow_tier() {
        let t = sample();
        let roots: Vec<String> = t.roots().iter().map(|r| t.node(*r).label.clone()).collect();
        assert_eq!(roots, vec!["Projects", "Temp dirs", "Package caches"]);
        let projects = t.roots()[0];
        assert_eq!(child_labels(&t, projects), vec!["lib", "app"]);
        let app = t.node(projects).children[1];
        assert_eq!(child_labels(&t, app), vec!["dist", "node_modules"]);
        assert_eq!(t.check(t.roots()[0]), Check::Checked);
        assert_eq!(t.check(t.roots()[2]), Check::Unchecked);
        assert_eq!(t.totals().selected, 4);
    }

    #[test]
    fn toggle_set_all_totals_filter_path_and_selected_items() {
        let mut t = sample();
        let projects = t.roots()[0];
        let app = t.node(projects).children[1];
        let dist = t.node(app).children[0];
        assert_eq!(t.path_of(dist), vec![projects, app, dist]);
        assert!(t.matches(projects, "DIST"));
        assert!(!t.matches(projects, "npm"));
        assert!(t.matches(t.roots()[2], "/npm/"));
        assert!(t.matches(projects, ""));

        t.toggle(dist);
        assert_eq!(t.check(dist), Check::Unchecked);
        assert_eq!(t.check(app), Check::Partial);
        assert_eq!(t.check(projects), Check::Partial);
        t.toggle(projects);
        assert_eq!(t.check(projects), Check::Checked);
        t.toggle(projects);
        assert_eq!(t.check(projects), Check::Unchecked);
        assert_eq!(t.check(t.roots()[1]), Check::Checked);

        t.set_all(true);
        assert_eq!(t.totals().selected, 5);
        assert_eq!(t.totals().total_bytes, 1410);
        assert_eq!(t.totals().selected_bytes, 1410);
        assert!(t.totals().has_unknown);
        assert_eq!(t.size(t.roots()[2]), (0, true));

        t.set_all(false);
        assert_eq!(t.totals().selected, 0);
        t.select_defaults();
        assert_eq!(t.totals().selected, 4);
        t.select_tier(Tier::Global, true);
        assert_eq!(t.totals().selected, 5);

        t.set_all(false);
        t.toggle(t.roots()[1]);
        assert_eq!(t.selected_items(), vec![ItemId(0)]);
    }

    fn tree() -> impl Strategy<Value = SelectionTree> {
        collection::vec(
            (
                0usize..10,
                0u8..4,
                prop_option::of(0u64..1 << 30),
                any::<bool>(),
            ),
            1..60,
        )
        .prop_map(|v| {
            subject(
                v.into_iter()
                    .enumerate()
                    .map(|(i, (cat, g, size, global))| {
                        cand(
                            Category::ALL[cat],
                            &format!("g{g}"),
                            &format!("i{i}"),
                            size.map_or(Size::Unknown, Size::Bytes),
                            if global { Tier::Global } else { Tier::Local },
                        )
                    })
                    .collect(),
            )
        })
    }

    fn all_nodes(t: &SelectionTree) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> = t.roots().to_vec();
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(t.node(n).children.iter().copied());
        }
        out
    }

    proptest! {
        #[test]
        fn totals_are_sum_of_selected_leaves_and_match_node_totals(
            t in tree(),
            toggles in collection::vec(any::<prop_sample::Index>(), 0..20)
        ) {
            let mut t = t;
            let nodes = all_nodes(&t);
            for ix in toggles {
                t.toggle(*ix.get(&nodes));
            }
            let tot = t.totals();
            let sel = t.selected_items();
            prop_assert_eq!(tot.selected, sel.len());
            prop_assert_eq!(tot.selected_bytes, sel.iter().map(|i| t.candidate(*i).size.bytes()).sum::<u64>());
            let all = t.node_totals();
            for n in &nodes {
                prop_assert_eq!(all[n.0], t.subtotal(*n));
                prop_assert_eq!(all[n.0].check(), t.check(*n));
                prop_assert_eq!((all[n.0].total_bytes, all[n.0].has_unknown), t.size(*n));
            }
            let subs: Vec<Totals> = t.roots().iter().map(|r| all[r.0]).collect();
            prop_assert_eq!(subs.iter().map(|s| s.selected).sum::<usize>(), tot.selected);
            prop_assert_eq!(subs.iter().map(|s| s.total).sum::<usize>(), tot.total);
            prop_assert_eq!(subs.iter().map(|s| s.selected_bytes).sum::<u64>(), tot.selected_bytes);
            prop_assert_eq!(subs.iter().map(|s| s.total_bytes).sum::<u64>(), tot.total_bytes);
        }

        #[test]
        fn toggle_twice_and_parent_check_and_covered_unnested(
            t in tree(),
            pick in any::<prop_sample::Index>()
        ) {
            let mut t = t;
            let nodes = all_nodes(&t);
            let id = *pick.get(&nodes);
            let before = t.selected_items();
            t.toggle(id);
            t.toggle(id);
            if t.node(id).children.is_empty() {
                prop_assert_eq!(t.selected_items(), before);
            } else {
                prop_assert_ne!(t.check(id), Check::Partial);
            }
            for n in &nodes {
                let kids = &t.node(*n).children;
                if kids.is_empty() { continue; }
                let checks: Vec<Check> = kids.iter().map(|c| t.check(*c)).collect();
                let want = if checks.iter().all(|c| *c == Check::Checked) {
                    Check::Checked
                } else if checks.iter().all(|c| *c == Check::Unchecked) {
                    Check::Unchecked
                } else {
                    Check::Partial
                };
                prop_assert_eq!(t.check(*n), want);
            }
            t.set_all(true);
            let items = t.selected_items();
            let covered = covered_by_parent(&t, &items);
            let left: Vec<PathBuf> = items.iter()
                .filter(|i| !covered.contains(i))
                .filter_map(|i| t.candidate(*i).target.path().map(|p| p.to_path_buf()))
                .collect();
            for (i, a) in left.iter().enumerate() {
                for (j, b) in left.iter().enumerate() {
                    prop_assert!(i == j || !b.starts_with(a));
                }
            }
        }
    }
}
