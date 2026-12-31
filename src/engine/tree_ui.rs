use std::time::{Duration, Instant};

use crate::engine::candidate::Tier;
use crate::engine::fs_size::human_size;
use crate::engine::preview;
use crate::engine::router::{ConfirmParams, Router, TuiScreen};
use crate::engine::text_ui::{branch_bar, category_note, mark, size_text, truncate, BAR_COL};
use crate::engine::tree::{Check, NodeId, NodeKind, SelectionTree, Totals};
use crate::engine::tree_ui_confirm::{branch_lines, confirm_modal_lines, item_lines, keys_row};
use crate::wrappers::tui::{
    confirm_inner_width_for, render_buffer, run_app, tree_width_for, Flow, Key, SelectOutcome,
    TuiApp, TuiColor, TuiCursor, TuiFrameView, TuiInputMode, TuiLine, TuiModal, TuiSpan, TuiStyle,
    TuiTreeNode, FRAME, IDLE,
};

const PAGE: usize = 10;
const TWEEN: Duration = Duration::from_millis(180);

pub struct App {
    pub tree: SelectionTree,
    pub cursor: TuiCursor,
    pub filter: String,
    pub router: Router<TuiScreen>,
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

impl App {
    pub fn new(tree: SelectionTree, title: &str) -> Self {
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
            router: Router::new(TuiScreen::Browse),
            title: title.to_string(),
            counter: Tween::new(selected, Duration::ZERO),
            width: 100,
            stats: Vec::new(),
        }
    }

    fn animating(&self) -> bool {
        self.counter.running(Instant::now())
    }

    pub fn is_confirming(&self) -> bool {
        matches!(self.router.current(), TuiScreen::ConfirmDelete(_))
    }

    pub fn is_filtering(&self) -> bool {
        matches!(self.router.current(), TuiScreen::FilterInput { .. })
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
        if let Some(note) = category_note(&self.tree, &self.stats, id) {
            tags.push(TuiSpan::styled(format!("  {note}"), TuiStyle::new().dim()));
        }
        let size = size_text(&self.stats[id.0]);
        let bar = branch_bar(&self.tree, &self.stats, id);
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
        let modal = self.is_confirming().then(|| {
            let p = preview::build(&self.tree);
            TuiModal {
                title: "confirm delete".into(),
                color: TuiColor::Red,
                lines: confirm_modal_lines(&p, confirm_inner_width_for(area_width)),
            }
        });
        TuiFrameView {
            tabs: None,
            gauges: Vec::new(),
            header: hdr,
            items,
            details,
            footer,
            modal,
        }
    }
}

impl TuiApp for App {
    fn view(&mut self, width: u16, height: u16) -> (TuiFrameView, &mut TuiCursor) {
        let view = self.build_view(width, height);
        (view, &mut self.cursor)
    }

    fn on_key(&mut self, key: Key) -> Flow {
        handle(self, key)
    }

    fn input_mode(&self) -> TuiInputMode {
        if self.is_filtering() {
            TuiInputMode::FilterText
        } else {
            TuiInputMode::Navigate
        }
    }

    fn wait(&self) -> Duration {
        if self.animating() {
            FRAME
        } else {
            IDLE
        }
    }
}

pub fn handle(app: &mut App, key: Key) -> Flow {
    let flow = handle_inner(app, key);
    let selected = app.tree.totals().selected_bytes;
    app.counter.retarget(selected, Instant::now());
    flow
}

fn handle_inner(app: &mut App, key: Key) -> Flow {
    if app.is_confirming() {
        return handle_confirm_key(app, key);
    }
    if app.is_filtering() {
        return handle_filter_key(app, key);
    }
    handle_browse_key(app, key)
}

fn handle_confirm_key(app: &mut App, key: Key) -> Flow {
    match key {
        Key::Enter | Key::Char('y') | Key::Char('Y') if app.tree.totals().selected > 0 => {
            return Flow::Confirm;
        }
        Key::Esc | Key::SelectNone | Key::Backspace | Key::Left => {
            if !app.router.back() {
                app.router.replace(TuiScreen::Browse);
            }
        }
        Key::Quit => return Flow::Abort,
        _ => {}
    }
    Flow::Continue
}

fn handle_filter_key(app: &mut App, key: Key) -> Flow {
    match key {
        Key::Esc => {
            app.filter.clear();
            if !app.router.back() {
                app.router.replace(TuiScreen::Browse);
            }
        }
        Key::Enter => {
            if !app.router.back() {
                app.router.replace(TuiScreen::Browse);
            }
        }
        Key::Backspace => {
            app.filter.pop();
            app.router.replace(TuiScreen::FilterInput {
                query: app.filter.clone(),
            });
        }
        Key::Char(c) => {
            app.filter.push(c);
            app.router.replace(TuiScreen::FilterInput {
                query: app.filter.clone(),
            });
        }
        Key::Up => app.cursor.key_up(),
        Key::Down => app.cursor.key_down(),
        Key::Quit => return Flow::Abort,
        _ => {}
    }
    Flow::Continue
}

fn handle_browse_key(app: &mut App, key: Key) -> Flow {
    match key {
        Key::Up => app.cursor.key_up(),
        Key::Down => app.cursor.key_down(),
        Key::Left => app.cursor.key_left(),
        Key::Right => app.cursor.key_right(),
        Key::PageUp => (0..PAGE).for_each(|_| app.cursor.key_up()),
        Key::PageDown => (0..PAGE).for_each(|_| app.cursor.key_down()),
        Key::Home => app.cursor.select_first(),
        Key::End => app.cursor.select_last(),
        Key::Space => {
            if let Some(id) = app.selected_node() {
                app.tree.toggle(id);
            }
        }
        Key::SelectAll => app.tree.set_all(true),
        Key::SelectNone => app.tree.set_all(false),
        Key::Filter => app.router.go(TuiScreen::FilterInput {
            query: app.filter.clone(),
        }),
        Key::Enter => {
            let t = app.tree.totals();
            app.router.go(TuiScreen::ConfirmDelete(ConfirmParams {
                selected_items: t.selected,
                selected_bytes: t.selected_bytes,
            }));
        }
        Key::Esc | Key::Quit => return Flow::Abort,
        Key::Backspace => app.filter.clear(),
        Key::Char(_) | Key::Tab | Key::BackTab | Key::Other => {}
    }
    Flow::Continue
}

fn header(app: &App) -> TuiLine {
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

fn details_lines(app: &App) -> Vec<TuiLine> {
    match app.selected_node() {
        Some(id) if id.0 < app.stats.len() => match app.tree.node(id).kind {
            NodeKind::Item(item) => item_lines(app.tree.candidate(item), app.tree.is_checked(item)),
            _ => branch_lines(&app.tree, app.stats[id.0], id),
        },
        _ => vec![TuiLine::styled("nothing focused", TuiStyle::new().dim())],
    }
}

fn footer_lines(app: &App) -> Vec<TuiLine> {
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

fn with_app<R>(tree: &mut SelectionTree, title: &str, run: impl FnOnce(&mut App) -> R) -> R {
    let mut app = App::new(std::mem::take(tree), title);
    let out = run(&mut app);
    *tree = app.tree;
    out
}

pub fn select_tree(tree: &mut SelectionTree, title: &str) -> std::io::Result<SelectOutcome> {
    with_app(tree, title, |app| {
        app.counter.dur = TWEEN;
        run_app(app)
    })
}

pub fn render_app_frame(app: &mut App, width: u16, height: u16) -> String {
    let view = app.build_view(width, height);
    render_buffer(&mut app.cursor, width, height, view)
}

pub fn render_to_string(tree: &mut SelectionTree, width: u16, height: u16) -> String {
    with_app(tree, "dev free-disk-space", |app| {
        render_app_frame(app, width, height)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::candidate::{Category, Size, Target};
    use crate::engine::mothers::candidate_mother;
    use crate::wrappers::test_support::prop::*;
    use std::path::PathBuf;

    fn subject(tree: SelectionTree, title: &str) -> App {
        App::new(tree, title)
    }

    fn sample() -> SelectionTree {
        SelectionTree::build(vec![
            candidate_mother()
                .category(Category::Projects)
                .group("~/app")
                .label("node_modules")
                .target(Target::dir(PathBuf::from("/app/node_modules")))
                .size(Size::Bytes(2048))
                .build(),
            candidate_mother()
                .category(Category::Projects)
                .group("~/app")
                .label("dist")
                .target(Target::dir(PathBuf::from("/app/dist")))
                .size(Size::Bytes(1024))
                .build(),
            candidate_mother()
                .category(Category::PackageCaches)
                .group("npm")
                .label("~/.npm")
                .target(Target::dir(PathBuf::from("/home/.npm")))
                .size(Size::Bytes(4096))
                .tier(Tier::Global)
                .build(),
        ])
    }

    fn held_sample() -> SelectionTree {
        SelectionTree::build(vec![
            candidate_mother()
                .category(Category::Worktrees)
                .group("~/repo")
                .label("feature-x")
                .target(Target::dir(PathBuf::from("/repo/.wt/feature-x")))
                .size(Size::Bytes(5 << 20))
                .tier(Tier::Global)
                .hold("unpushed commits")
                .build(),
            candidate_mother()
                .category(Category::Projects)
                .group("~/app")
                .label("target")
                .target(Target::dir(PathBuf::from("/app/target")))
                .size(Size::Bytes(3 << 30))
                .build(),
        ])
    }

    fn press(app: &mut App, key: Key) -> Flow {
        render_app_frame(app, 80, 20);
        handle(app, key)
    }

    fn screen(app: &mut App, w: u16, h: u16) -> String {
        render_app_frame(app, w, h)
    }

    #[test]
    fn space_toggles_navigation_filters_and_enter_confirms() {
        let tree = sample();
        let mut app = subject(tree, "t");
        let projects = app.tree.roots()[0];
        assert_eq!(handle(&mut app, Key::Space), Flow::Continue);
        assert_eq!(app.tree.check(projects), Check::Unchecked);
        handle(&mut app, Key::Space);
        assert_eq!(app.tree.check(projects), Check::Checked);
        assert_eq!(handle(&mut app, Key::Enter), Flow::Continue);
        assert!(app.is_confirming());
        assert_eq!(handle(&mut app, Key::Enter), Flow::Confirm);
        assert_eq!(handle(&mut app, Key::Quit), Flow::Abort);

        let tree2 = sample();
        let mut nav = subject(tree2, "t");
        press(&mut nav, Key::Down);
        press(&mut nav, Key::Right);
        press(&mut nav, Key::Down);
        let sel = nav.selected_node().unwrap();
        assert_eq!(nav.tree.node(sel).label, "node_modules");
        press(&mut nav, Key::Space);
        assert_eq!(nav.tree.check(nav.tree.roots()[0]), Check::Partial);
        press(&mut nav, Key::SelectAll);
        assert_eq!(nav.tree.totals().selected, 3);
        press(&mut nav, Key::SelectNone);
        assert_eq!(nav.tree.totals().selected, 0);

        handle(&mut nav, Key::Filter);
        assert!(nav.is_filtering());
        handle(&mut nav, Key::Char('n'));
        handle(&mut nav, Key::Char('p'));
        assert_eq!(nav.filter, "np");
        handle(&mut nav, Key::Enter);
        assert!(!nav.is_filtering());
        assert_eq!(nav.items().len(), 1);
        handle(&mut nav, Key::Filter);
        handle(&mut nav, Key::Esc);
        assert!(nav.filter.is_empty());
    }

    #[test]
    fn render_shows_marks_details_bars_and_confirm_modal() {
        let tree = sample();
        let mut app = subject(tree, "dev free-disk-space");
        let text = screen(&mut app, 140, 24);
        assert!(text.contains("will delete 2 items · 3.0 KB"), "{text}");
        assert!(text.contains("of 3 · 7.0 KB found"), "{text}");
        assert!(text.contains("2/2 selected"), "{text}");
        assert!(text.contains("[x] Projects"), "{text}");
        assert!(text.contains("[ ] Package caches"), "{text}");
        assert!(text.contains("████▎"), "{text}");
        assert!(text.lines().next().unwrap().contains("details"));

        handle(&mut app, Key::Down);
        handle(&mut app, Key::Right);
        screen(&mut app, 140, 24);
        handle(&mut app, Key::Down);
        let detail_text = screen(&mut app, 140, 24);
        assert!(detail_text.contains("Deletes  /app/node_modules"));
        assert!(detail_text.contains("✓ will be deleted"));

        let tree2 = sample();
        let mut narrow_app = subject(tree2, "dev free-disk-space");
        let narrow = screen(&mut narrow_app, 70, 24);
        assert!(!narrow.lines().next().unwrap().contains("details"));
        assert!(narrow.contains("details"));
        assert!(!screen(&mut narrow_app, 70, 12).contains("details"));

        let mut htree = held_sample();
        htree.set_all(true);
        let mut happ = subject(htree, "t");
        assert!(screen(&mut happ, 140, 24).contains("[held]"));
        assert_eq!(press(&mut happ, Key::Enter), Flow::Continue);
        let modal = screen(&mut happ, 100, 30);
        assert!(modal.contains("confirm delete") && modal.contains("Delete 2 items"));
        assert_eq!(press(&mut happ, Key::Esc), Flow::Continue);
        assert!(!happ.is_confirming());
        press(&mut happ, Key::Enter);
        assert_eq!(press(&mut happ, Key::Char('y')), Flow::Confirm);

        let mut empty_tree = sample();
        empty_tree.set_all(false);
        let mut empty_app = subject(empty_tree, "t");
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

        let tree = SelectionTree::build(vec![candidate_mother()
            .category(Category::Projects)
            .label("x".repeat(300))
            .target(Target::dir(PathBuf::from("/x")))
            .size(Size::Bytes(1))
            .build()]);
        let mut app = subject(tree, "t");
        screen(&mut app, 60, 20);
        handle(&mut app, Key::Down);
        handle(&mut app, Key::Right);
        let text = screen(&mut app, 60, 20);
        assert!(text.contains("…") && text.contains("1 B"));
    }

    proptest! {
        #[test]
        fn tween_stays_within_endpoints(from in 0u64..1_000_000, to in 0u64..1_000_000, ms in 0u64..250) {
            let start = Instant::now();
            let mut t = Tween::new(from, Duration::from_millis(100));
            t.retarget(to, start);
            let v = t.value(start + Duration::from_millis(ms));
            let (lo, hi) = (from.min(to), from.max(to));
            prop_assert!(v >= lo && v <= hi);
        }
    }
}
