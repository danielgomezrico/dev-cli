use std::cmp::Reverse;
use std::time::{Duration, Instant};

use crate::engine::candidate::{Candidate, Target, Tier};
use crate::engine::fs_size::human_size;
use crate::engine::preview::{self, Preview};
use crate::engine::text_ui::{
    branch_bar, category_note, item_size_text, mark, size_text, truncate, BAR_COL,
};
use crate::engine::tree::{Check, NodeId, NodeKind, SelectionTree, Totals};
use crate::wrappers::tui::{
    confirm_inner_width_for, render_buffer, run_event_loop, tree_width_for, Flow, Key,
    SelectOutcome, TuiColor, TuiCursor, TuiFrameView, TuiInputMode, TuiLine, TuiSpan, TuiStyle,
    TuiTreeNode,
};

const PAGE: usize = 10;
const CONFIRM_TOP: usize = 10;
const TWEEN: Duration = Duration::from_millis(180);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiMode {
    Browse,
    FilterInput,
    ConfirmModal,
}

pub struct App<'a> {
    pub tree: &'a mut SelectionTree,
    pub cursor: TuiCursor,
    pub filter: String,
    pub mode: UiMode,
    pub title: String,
    counter: Tween,
    width: u16,
    stats: Vec<Totals>,
}

#[derive(Debug, Clone, Copy)]
struct Tween {
    from: u64,
    to: u64,
    since: Instant,
    dur: Duration,
}

impl Tween {
    fn new(value: u64, dur: Duration) -> Self {
        Self {
            from: value,
            to: value,
            since: Instant::now(),
            dur,
        }
    }

    fn value(&self, now: Instant) -> u64 {
        let t = self.progress(now);
        let eased = 1.0 - (1.0 - t).powi(3);
        let (a, b) = (self.from as f64, self.to as f64);
        (a + (b - a) * eased).round() as u64
    }

    fn progress(&self, now: Instant) -> f64 {
        if self.dur.is_zero() {
            return 1.0;
        }
        (now.saturating_duration_since(self.since).as_secs_f64() / self.dur.as_secs_f64())
            .clamp(0.0, 1.0)
    }

    fn retarget(&mut self, to: u64, now: Instant) {
        if to != self.to {
            self.from = self.value(now);
            self.to = to;
            self.since = now;
        }
    }

    fn running(&self, now: Instant) -> bool {
        self.progress(now) < 1.0
    }
}

impl<'a> App<'a> {
    pub fn new(tree: &'a mut SelectionTree, title: &str) -> Self {
        let mut cursor = TuiCursor::new();
        for root in tree.roots() {
            cursor.open(vec![root.0]);
        }
        if let Some(first) = tree.roots().first() {
            cursor.select(vec![first.0]);
        }
        let selected = tree.totals().selected_bytes;
        Self {
            tree,
            cursor,
            filter: String::new(),
            mode: UiMode::Browse,
            title: title.to_string(),
            counter: Tween::new(selected, Duration::ZERO),
            width: 100,
            stats: Vec::new(),
        }
    }

    fn animated(mut self) -> Self {
        self.counter.dur = TWEEN;
        self
    }

    fn animating(&self) -> bool {
        self.counter.running(Instant::now())
    }

    fn is_confirming(&self) -> bool {
        self.mode == UiMode::ConfirmModal
    }

    fn is_filtering(&self) -> bool {
        self.mode == UiMode::FilterInput
    }

    fn input_mode(&self) -> TuiInputMode {
        if self.is_filtering() {
            TuiInputMode::FilterText
        } else {
            TuiInputMode::Navigate
        }
    }

    fn selected_node(&self) -> Option<NodeId> {
        self.cursor.selected_leaf().map(NodeId)
    }

    fn items(&mut self) -> Vec<TuiTreeNode> {
        self.stats = self.tree.node_totals();
        let roots: Vec<NodeId> = self.tree.roots().to_vec();
        let mut out = Vec::new();
        for root in roots {
            if let Some(item) = self.item_for(root, 0) {
                out.push(item);
            }
        }
        out
    }

    fn item_for(&mut self, id: NodeId, depth: usize) -> Option<TuiTreeNode> {
        if !self.tree.matches(id, &self.filter) {
            return None;
        }
        let children: Vec<NodeId> = self.tree.node(id).children.clone();
        let line = self.row(id, depth);
        if children.is_empty() {
            return Some(TuiTreeNode {
                id: id.0,
                line,
                children: Vec::new(),
            });
        }
        let kids: Vec<TuiTreeNode> = children
            .into_iter()
            .filter_map(|c| self.item_for(c, depth + 1))
            .collect();
        if !self.filter.is_empty() {
            let path_ids = self.tree.path_of(id).into_iter().map(|n| n.0).collect();
            self.cursor.open(path_ids);
        }
        Some(TuiTreeNode {
            id: id.0,
            line,
            children: kids,
        })
    }

    fn row(&self, id: NodeId, depth: usize) -> TuiLine {
        let node = self.tree.node(id);
        let check = self.stats[id.0].check();
        let mut label = node.label.clone();
        let mut tags: Vec<TuiSpan> = Vec::new();
        if let NodeKind::Item(item) = node.kind {
            let cand = self.tree.candidate(item);
            label = cand.display_label();
            if cand.tier == Tier::Global {
                tags.push(TuiSpan::styled(" ◆", TuiStyle::new().fg(TuiColor::Yellow)));
            }
            if cand.hold.is_some() {
                tags.push(TuiSpan::styled(
                    " [held]",
                    TuiStyle::new().fg(TuiColor::Red).dim(),
                ));
            }
        }
        if let Some(note) = category_note(self.tree, &self.stats, id) {
            tags.push(TuiSpan::styled(format!("  {note}"), TuiStyle::new().dim()));
        }
        let size = size_text(&self.stats[id.0]);
        let bar = branch_bar(self.tree, &self.stats, id);
        let fixed = 2 + depth * 2 + 2 + 4;
        let tag_len: usize = tags.iter().map(TuiSpan::char_count).sum();
        let right = BAR_COL + 1 + size.chars().count().max(10);
        let room = (self.width as usize).saturating_sub(fixed + tag_len + right + 1);
        let label = truncate(&label, room.max(8));
        let used = fixed + label.chars().count() + tag_len + right;
        let pad = (self.width as usize).saturating_sub(used).max(1);
        let dim_if_off = |s: TuiStyle| match check {
            Check::Unchecked => s.dim(),
            Check::Checked | Check::Partial => s,
        };
        let mark_style = match check {
            Check::Checked => TuiStyle::new().fg(TuiColor::Green),
            Check::Partial => TuiStyle::new().fg(TuiColor::Yellow),
            Check::Unchecked => TuiStyle::new().dim(),
        };
        let mut spans = vec![
            TuiSpan::styled(mark(check).to_string(), mark_style),
            TuiSpan::raw(" "),
            TuiSpan::styled(label, dim_if_off(TuiStyle::new())),
        ];
        spans.extend(tags);
        spans.push(TuiSpan::raw(" ".repeat(pad)));
        spans.push(TuiSpan::styled(
            bar.unwrap_or_else(|| " ".repeat(BAR_COL)),
            dim_if_off(TuiStyle::new().fg(TuiColor::Blue)),
        ));
        spans.push(TuiSpan::raw(" "));
        spans.push(TuiSpan::styled(
            format!("{size:>10}"),
            dim_if_off(TuiStyle::new().fg(TuiColor::Cyan)),
        ));
        TuiLine::from_spans(spans)
    }

    pub fn build_view(&mut self, area_width: u16, area_height: u16) -> TuiFrameView {
        self.width = tree_width_for(area_width, area_height);
        let items = self.items();
        let hdr = header(self);
        let details = details_lines(self);
        let footer = footer_lines(self);
        let confirm_lines = self.is_confirming().then(|| {
            let p = preview::build(self.tree);
            confirm_modal_lines(&p, confirm_inner_width_for(area_width))
        });
        TuiFrameView {
            header: hdr,
            items,
            details,
            footer,
            confirm_lines,
        }
    }
}

pub fn handle(app: &mut App<'_>, key: Key) -> Flow {
    let flow = handle_inner(app, key);
    let selected = app.tree.totals().selected_bytes;
    app.counter.retarget(selected, Instant::now());
    flow
}

fn handle_inner(app: &mut App<'_>, key: Key) -> Flow {
    if app.is_confirming() {
        return handle_confirm_key(app, key);
    }
    if app.is_filtering() {
        return handle_filter_key(app, key);
    }
    handle_browse_key(app, key)
}

fn handle_confirm_key(app: &mut App<'_>, key: Key) -> Flow {
    match key {
        Key::Enter | Key::Char('y') | Key::Char('Y') if app.tree.totals().selected > 0 => {
            return Flow::Confirm;
        }
        Key::Esc | Key::SelectNone | Key::Backspace | Key::Left => app.mode = UiMode::Browse,
        Key::Quit => return Flow::Abort,
        _ => {}
    }
    Flow::Continue
}

fn handle_filter_key(app: &mut App<'_>, key: Key) -> Flow {
    match key {
        Key::Esc => {
            app.filter.clear();
            app.mode = UiMode::Browse;
        }
        Key::Enter => app.mode = UiMode::Browse,
        Key::Backspace => {
            app.filter.pop();
        }
        Key::Char(c) => app.filter.push(c),
        Key::Up => app.cursor.key_up(),
        Key::Down => app.cursor.key_down(),
        Key::Quit => return Flow::Abort,
        _ => {}
    }
    Flow::Continue
}

fn handle_browse_key(app: &mut App<'_>, key: Key) -> Flow {
    match key {
        Key::Up => app.cursor.key_up(),
        Key::Down => app.cursor.key_down(),
        Key::Left => app.cursor.key_left(),
        Key::Right => app.cursor.key_right(),
        Key::PageUp => {
            for _ in 0..PAGE {
                app.cursor.key_up();
            }
        }
        Key::PageDown => {
            for _ in 0..PAGE {
                app.cursor.key_down();
            }
        }
        Key::Home => app.cursor.select_first(),
        Key::End => app.cursor.select_last(),
        Key::Space => {
            if let Some(id) = app.selected_node() {
                app.tree.toggle(id);
            }
        }
        Key::SelectAll => app.tree.set_all(true),
        Key::SelectNone => app.tree.set_all(false),
        Key::Filter => app.mode = UiMode::FilterInput,
        Key::Enter => app.mode = UiMode::ConfirmModal,
        Key::Esc | Key::Quit => return Flow::Abort,
        Key::Backspace => app.filter.clear(),
        Key::Char(_) | Key::Other => {}
    }
    Flow::Continue
}

fn header(app: &App<'_>) -> TuiLine {
    let t = app.tree.totals();
    let approx = if t.has_unknown { "~" } else { "" };
    let shown = app.counter.value(Instant::now());
    let will = if t.selected == 0 {
        TuiSpan::styled(
            " nothing selected ",
            TuiStyle::new().fg(TuiColor::Yellow).bold(),
        )
    } else {
        TuiSpan::styled(
            format!(
                " will delete {} item{} · {approx}{} ",
                t.selected,
                if t.selected == 1 { "" } else { "s" },
                human_size(shown)
            ),
            TuiStyle::new().fg(TuiColor::Green).bold(),
        )
    };
    TuiLine::from_spans(vec![
        TuiSpan::styled(
            format!(" {} ", app.title),
            TuiStyle::new().fg(TuiColor::Cyan).bold(),
        ),
        TuiSpan::raw("—"),
        will,
        TuiSpan::styled(
            format!(
                "of {} · {approx}{} found ",
                t.total,
                human_size(t.total_bytes)
            ),
            TuiStyle::new().dim(),
        ),
    ])
}

fn field(name: &str, value: impl Into<String>, style: TuiStyle) -> TuiLine {
    TuiLine::from_spans(vec![
        TuiSpan::styled(format!("{name:<9}"), TuiStyle::new().dim()),
        TuiSpan::styled(value.into(), style),
    ])
}

fn item_lines(c: &Candidate, checked: bool) -> Vec<TuiLine> {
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

fn branch_lines(tree: &SelectionTree, t: Totals, id: NodeId) -> Vec<TuiLine> {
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

fn details_lines(app: &App<'_>) -> Vec<TuiLine> {
    match app.selected_node() {
        Some(id) if id.0 < app.stats.len() => match app.tree.node(id).kind {
            NodeKind::Item(item) => item_lines(app.tree.candidate(item), app.tree.is_checked(item)),
            _ => branch_lines(app.tree, app.stats[id.0], id),
        },
        _ => vec![TuiLine::styled("nothing focused", TuiStyle::new().dim())],
    }
}

fn key_spans(k: &str, what: &str) -> Vec<TuiSpan> {
    vec![
        TuiSpan::raw(" "),
        TuiSpan::styled(k.to_string(), TuiStyle::new().bold()),
        TuiSpan::raw(" "),
        TuiSpan::styled(what.to_string(), TuiStyle::new().dim()),
        TuiSpan::raw(" "),
    ]
}

fn keys_row(pairs: &[(&str, &str)]) -> TuiLine {
    let mut spans = Vec::new();
    for (k, w) in pairs {
        spans.extend(key_spans(k, w));
    }
    TuiLine::from_spans(spans)
}

fn confirm_modal_lines(p: &Preview, width: usize) -> Vec<TuiLine> {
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
    lines.push(TuiLine::plain(""));
    lines.push(keys_row(&[
        ("⏎/y", "delete now"),
        ("esc", "back"),
        ("q", "quit"),
    ]));
    lines
}

fn footer_lines(app: &App<'_>) -> Vec<TuiLine> {
    let filter_line = if app.is_filtering() {
        TuiLine::from_spans(vec![
            TuiSpan::styled(" filter: ", TuiStyle::new().fg(TuiColor::Yellow)),
            TuiSpan::raw(app.filter.clone()),
            TuiSpan::styled("▏", TuiStyle::new().fg(TuiColor::Yellow)),
            TuiSpan::styled("  (Enter keep · Esc clear)", TuiStyle::new().dim()),
        ])
    } else if !app.filter.is_empty() {
        TuiLine::from_spans(vec![
            TuiSpan::styled(" filter: ", TuiStyle::new().fg(TuiColor::Yellow)),
            TuiSpan::raw(app.filter.clone()),
            TuiSpan::styled("  (Backspace clears)", TuiStyle::new().dim()),
        ])
    } else {
        TuiLine::styled(
            " ◆ = expensive to recreate (unchecked by default) · [held] = flagged by the scan",
            TuiStyle::new().dim(),
        )
    };
    let keys_line = keys_row(&[
        ("↑↓", "move"),
        ("␣", "toggle"),
        ("←→", "fold"),
        ("a", "all"),
        ("n", "none"),
        ("/", "filter"),
        ("⏎", "review & delete"),
        ("q", "quit"),
    ]);
    vec![filter_line, keys_line]
}

pub fn select_tree(tree: &mut SelectionTree, title: &str) -> std::io::Result<SelectOutcome> {
    let mut app = App::new(tree, title).animated();
    run_event_loop(
        &mut app,
        |state, w, h| {
            let view = state.build_view(w, h);
            (view, &mut state.cursor)
        },
        handle,
        App::animating,
        App::input_mode,
    )
}

pub fn render_app_frame(app: &mut App<'_>, width: u16, height: u16) -> String {
    let view = app.build_view(width, height);
    render_buffer(&mut app.cursor, width, height, view)
}

pub fn render_to_string(tree: &mut SelectionTree, width: u16, height: u16) -> String {
    let mut app = App::new(tree, "dev purge");
    render_app_frame(&mut app, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::candidate::{Candidate, Category, Size, Target};
    use std::path::PathBuf;

    fn sample() -> SelectionTree {
        SelectionTree::build(vec![
            Candidate::new(
                Category::Projects,
                "~/app",
                "node_modules",
                Target::dir(PathBuf::from("/app/node_modules")),
                Size::Bytes(2048),
                Tier::Local,
            ),
            Candidate::new(
                Category::Projects,
                "~/app",
                "dist",
                Target::dir(PathBuf::from("/app/dist")),
                Size::Bytes(1024),
                Tier::Local,
            ),
            Candidate::new(
                Category::PackageCaches,
                "npm",
                "~/.npm",
                Target::dir(PathBuf::from("/home/.npm")),
                Size::Bytes(4096),
                Tier::Global,
            ),
        ])
    }

    fn press(app: &mut App<'_>, key: Key) -> Flow {
        render_app_frame(app, 80, 20);
        handle(app, key)
    }

    fn screen(app: &mut App<'_>, w: u16, h: u16) -> String {
        render_app_frame(app, w, h)
    }

    #[test]
    fn space_toggles_selected_category_and_enter_confirms() {
        let mut tree = sample();
        let mut app = App::new(&mut tree, "t");
        let projects = app.tree.roots()[0];
        assert_eq!(handle(&mut app, Key::Space), Flow::Continue);
        assert_eq!(app.tree.check(projects), Check::Unchecked);
        handle(&mut app, Key::Space);
        assert_eq!(app.tree.check(projects), Check::Checked);
        assert_eq!(handle(&mut app, Key::Enter), Flow::Continue);
        assert!(app.is_confirming());
        assert_eq!(handle(&mut app, Key::Enter), Flow::Confirm);
        assert_eq!(handle(&mut app, Key::Quit), Flow::Abort);
    }

    #[test]
    fn navigation_reaches_items_and_all_none_work() {
        let mut tree = sample();
        let mut app = App::new(&mut tree, "t");
        press(&mut app, Key::Down);
        press(&mut app, Key::Right);
        press(&mut app, Key::Down);
        let sel = app.selected_node().unwrap();
        assert_eq!(app.tree.node(sel).label, "node_modules");
        press(&mut app, Key::Space);
        assert_eq!(app.tree.check(app.tree.roots()[0]), Check::Partial);
        press(&mut app, Key::SelectAll);
        assert_eq!(app.tree.totals().selected, 3);
        press(&mut app, Key::SelectNone);
        assert_eq!(app.tree.totals().selected, 0);
    }

    #[test]
    fn filter_mode_collects_text_and_esc_clears() {
        let mut tree = sample();
        let mut app = App::new(&mut tree, "t");
        handle(&mut app, Key::Filter);
        assert!(app.is_filtering());
        handle(&mut app, Key::Char('n'));
        handle(&mut app, Key::Char('p'));
        assert_eq!(app.filter, "np");
        handle(&mut app, Key::Enter);
        assert!(!app.is_filtering());
        assert_eq!(app.filter, "np");
        let items = app.items();
        assert_eq!(items.len(), 1);
        handle(&mut app, Key::Filter);
        handle(&mut app, Key::Esc);
        assert!(app.filter.is_empty());
    }

    #[test]
    fn render_shows_marks_sizes_and_totals() {
        let mut tree = sample();
        let mut app = App::new(&mut tree, "dev purge");
        let text = screen(&mut app, 80, 12);
        assert!(text.contains("dev purge"), "{text}");
        assert!(text.contains("will delete 2 items · 3.0 KB"), "{text}");
        assert!(text.contains("of 3 · 7.0 KB found"), "{text}");
        assert!(text.contains("2/2 selected"), "{text}");
        assert!(text.contains("[x] Projects"), "{text}");
        assert!(text.contains("3.0 KB"), "{text}");
        assert!(text.contains("[ ] Package caches"), "{text}");
        assert!(text.contains("toggle"), "{text}");
        assert!(text.contains("◆"), "{text}");
        press(&mut app, Key::Down);
        press(&mut app, Key::Right);
        press(&mut app, Key::Down);
        press(&mut app, Key::Space);
        let text = screen(&mut app, 80, 12);
        assert!(text.contains("[-] Projects"), "{text}");
        assert!(text.contains("[ ] node_modules"), "{text}");
    }

    fn held_sample() -> SelectionTree {
        SelectionTree::build(vec![
            Candidate::new(
                Category::Worktrees,
                "~/repo",
                "feature-x",
                Target::dir(PathBuf::from("/repo/.wt/feature-x")),
                Size::Bytes(5 << 20),
                Tier::Global,
            )
            .with_hold("unpushed commits"),
            Candidate::new(
                Category::Projects,
                "~/app",
                "target",
                Target::dir(PathBuf::from("/app/target")),
                Size::Bytes(3 << 30),
                Tier::Local,
            ),
        ])
    }

    #[test]
    fn details_pane_right_on_wide_terminal_and_below_on_narrow() {
        let mut tree = sample();
        let mut app = App::new(&mut tree, "dev purge");
        screen(&mut app, 140, 24);
        handle(&mut app, Key::Down);
        handle(&mut app, Key::Right);
        screen(&mut app, 140, 24);
        handle(&mut app, Key::Down);
        let text = screen(&mut app, 140, 24);
        assert!(text.contains("details"), "{text}");
        assert!(text.contains("Deletes  /app/node_modules"), "{text}");
        assert!(
            text.contains("Restore  rebuilt by the next build"),
            "{text}"
        );
        assert!(text.contains("✓ will be deleted"), "{text}");
        let first = text.lines().next().unwrap();
        assert!(first.contains("details"), "{first}");

        let mut tree2 = sample();
        let mut app2 = App::new(&mut tree2, "dev purge");
        let narrow = screen(&mut app2, 70, 24);
        assert!(!narrow.lines().next().unwrap().contains("details"));
        assert!(narrow.contains("details"));
        let tiny = screen(&mut app2, 70, 12);
        assert!(!tiny.contains("details"));
    }

    #[test]
    fn branch_rows_show_share_bars_and_held_markers() {
        let mut tree = sample();
        let mut app = App::new(&mut tree, "t");
        let text = screen(&mut app, 100, 14);
        let row = text.lines().find(|l| l.contains("Projects")).unwrap();
        assert!(row.contains("████▎"), "{row}");
        let row2 = text.lines().find(|l| l.contains("Package caches")).unwrap();
        assert!(row2.contains("█████▊"), "{row2}");

        let mut htree = held_sample();
        let mut happ = App::new(&mut htree, "t");
        let htext = screen(&mut happ, 140, 24);
        assert!(htext.contains("[held]"), "{htext}");
        assert!(htext.contains("◆"), "{htext}");
    }

    #[test]
    fn confirm_screen_lists_what_goes_and_caps_at_ten_and_blocks_empty() {
        let mut tree = held_sample();
        tree.set_all(true);
        let mut app = App::new(&mut tree, "t");
        assert_eq!(press(&mut app, Key::Enter), Flow::Continue);
        let text = screen(&mut app, 100, 30);
        assert!(text.contains("confirm delete"), "{text}");
        assert!(text.contains("Delete 2 items and free 3.00 GB?"), "{text}");
        assert!(text.find("/app/target").unwrap() < text.find("/repo/.wt/feature-x").unwrap());
        assert_eq!(press(&mut app, Key::Esc), Flow::Continue);
        assert!(!app.is_confirming());
        press(&mut app, Key::Enter);
        assert_eq!(press(&mut app, Key::Char('y')), Flow::Confirm);

        let mut empty_tree = sample();
        empty_tree.set_all(false);
        let mut empty_app = App::new(&mut empty_tree, "t");
        press(&mut empty_app, Key::Enter);
        assert!(screen(&mut empty_app, 100, 20).contains("Nothing selected."));
        assert_eq!(press(&mut empty_app, Key::Enter), Flow::Continue);
    }

    #[test]
    fn counter_tween_eases_and_long_labels_truncate() {
        let start = Instant::now();
        let mut t = Tween::new(0, Duration::from_millis(100));
        t.retarget(1000, start);
        assert_eq!(t.value(start), 0);
        let mid = t.value(start + Duration::from_millis(50));
        assert!(mid > 500 && mid < 1000);
        assert_eq!(t.value(start + Duration::from_millis(200)), 1000);

        let mut tree = SelectionTree::build(vec![Candidate::new(
            Category::Projects,
            "g",
            "x".repeat(300),
            Target::dir(PathBuf::from("/x")),
            Size::Bytes(1),
            Tier::Local,
        )]);
        let mut app = App::new(&mut tree, "t");
        screen(&mut app, 60, 20);
        handle(&mut app, Key::Down);
        handle(&mut app, Key::Right);
        let text = screen(&mut app, 60, 20);
        assert!(text.contains("…"));
        assert!(text.contains("1 B"));
    }
}
