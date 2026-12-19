//! Checkbox tree over a `SelectionTree`. Pure `handle` + `render` so both
//! are testable without a real terminal; `run` owns the event loop.
//!
//! Layout: header with the live "will delete" counter, the tree (share bars,
//! per-category subtotals), a details pane for the focused row (right on
//! wide terminals, bottom on narrow ones), footer keys. Enter opens a
//! confirm screen listing what will go; only there does Enter/y delete.

use std::time::{Duration, Instant};

use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};
use ratatui::Frame;
use tui_tree_widget::{Tree, TreeItem, TreeState};

use crate::commands::purge::candidate::{Candidate, Target, Tier};
use crate::commands::purge::preview::{self, Preview};
use crate::commands::purge::text_ui::{
    branch_bar, category_note, item_size_text, mark, size_text, truncate, BAR_COL,
};
use crate::commands::purge::tree::{Check, NodeId, NodeKind, SelectionTree, Totals};
use crate::fs_size::human_size;

use super::keys::{self, Key};
use super::SelectOutcome;

const PAGE: usize = 10;
/// Details pane goes to the right at this width or more, else below.
const WIDE: u16 = 110;
const SIDE_PANE: u16 = 46;
const BOTTOM_PANE: u16 = 8;
const CONFIRM_TOP: usize = 10;
const TWEEN: Duration = Duration::from_millis(180);

pub struct App<'a> {
    pub tree: &'a mut SelectionTree,
    pub state: TreeState<NodeId>,
    pub filter: String,
    pub filter_mode: bool,
    pub title: String,
    /// The confirm screen is open.
    pub confirming: bool,
    counter: Tween,
    width: u16,
    /// Per-node totals for the frame being drawn (`node_totals`).
    stats: Vec<Totals>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Confirm,
    Abort,
}

/// Eased number for the header counter, so a toggle visibly rolls the
/// total instead of jumping. Zero duration = instant (tests).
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
        // ease-out cubic
        let e = 1.0 - (1.0 - t).powi(3);
        let (a, b) = (self.from as f64, self.to as f64);
        (a + (b - a) * e).round() as u64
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
        let mut state = TreeState::default();
        for root in tree.roots() {
            state.open(vec![*root]);
        }
        if let Some(first) = tree.roots().first() {
            state.select(vec![*first]);
        }
        let selected = tree.totals().selected_bytes;
        Self {
            tree,
            state,
            filter: String::new(),
            filter_mode: false,
            title: title.to_string(),
            confirming: false,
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

    fn selected_node(&self) -> Option<NodeId> {
        self.state.selected().last().copied()
    }

    /// Visible items honouring the filter; branches containing matches are
    /// opened so the matches show.
    fn items(&mut self) -> Vec<TreeItem<'static, NodeId>> {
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

    fn item_for(&mut self, id: NodeId, depth: usize) -> Option<TreeItem<'static, NodeId>> {
        if !self.tree.matches(id, &self.filter) {
            return None;
        }
        let children: Vec<NodeId> = self.tree.node(id).children.clone();
        let text = self.row(id, depth);
        if children.is_empty() {
            return Some(TreeItem::new_leaf(id, text));
        }
        let kids: Vec<TreeItem<'static, NodeId>> = children
            .into_iter()
            .filter_map(|c| self.item_for(c, depth + 1))
            .collect();
        if !self.filter.is_empty() {
            self.state.open(self.tree.path_of(id));
        }
        TreeItem::new(id, text, kids).ok()
    }

    fn row(&self, id: NodeId, depth: usize) -> Line<'static> {
        let node = self.tree.node(id);
        let check = self.stats[id.0].check();
        let mut label = node.label.clone();
        let mut tags: Vec<Span<'static>> = Vec::new();
        if let NodeKind::Item(item) = node.kind {
            let cand = self.tree.candidate(item);
            label = cand.display_label();
            if cand.tier == Tier::Global {
                tags.push(Span::styled(" ◆", Style::new().fg(Color::Yellow)));
            }
            if cand.hold.is_some() {
                tags.push(Span::styled(" [held]", Style::new().fg(Color::Red).dim()));
            }
        }
        if let Some(note) = category_note(self.tree, &self.stats, id) {
            tags.push(Span::styled(format!("  {note}"), Style::new().dim()));
        }
        let size = size_text(&self.stats[id.0]);
        let bar = branch_bar(self.tree, &self.stats, id);
        // borders (2) + indent per depth (2) + open/closed symbol (2) + mark (4)
        let fixed = 2 + depth * 2 + 2 + 4;
        let tag_len: usize = tags.iter().map(|t| t.content.chars().count()).sum();
        let right = BAR_COL + 1 + size.chars().count().max(10);
        let room = (self.width as usize).saturating_sub(fixed + tag_len + right + 1);
        let label = truncate(&label, room.max(8));
        let used = fixed + label.chars().count() + tag_len + right;
        let pad = (self.width as usize).saturating_sub(used).max(1);
        let dim_if_off = |s: Style| match check {
            Check::Unchecked => s.dim(),
            Check::Checked | Check::Partial => s,
        };
        let mark_style = match check {
            Check::Checked => Style::new().fg(Color::Green),
            Check::Partial => Style::new().fg(Color::Yellow),
            Check::Unchecked => Style::new().dim(),
        };
        let mut spans = vec![
            Span::styled(mark(check).to_string(), mark_style),
            Span::raw(" "),
            Span::styled(label, dim_if_off(Style::new())),
        ];
        spans.extend(tags);
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(
            bar.unwrap_or_else(|| " ".repeat(BAR_COL)),
            dim_if_off(Style::new().fg(Color::Blue)),
        ));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            format!("{size:>10}"),
            dim_if_off(Style::new().fg(Color::Cyan)),
        ));
        Line::from(spans)
    }
}

/// Apply one key. Pure with respect to the terminal.
pub fn handle(app: &mut App, key: Key) -> Flow {
    let flow = handle_inner(app, key);
    let selected = app.tree.totals().selected_bytes;
    app.counter.retarget(selected, Instant::now());
    flow
}

fn handle_inner(app: &mut App, key: Key) -> Flow {
    if app.confirming {
        match key {
            Key::Enter | Key::Char('y') | Key::Char('Y') => {
                if app.tree.totals().selected > 0 {
                    return Flow::Confirm;
                }
            }
            Key::Esc | Key::SelectNone | Key::Backspace | Key::Left => app.confirming = false,
            Key::Quit => return Flow::Abort,
            _ => {}
        }
        return Flow::Continue;
    }
    if app.filter_mode {
        match key {
            Key::Esc => {
                app.filter.clear();
                app.filter_mode = false;
            }
            Key::Enter => app.filter_mode = false,
            Key::Backspace => {
                app.filter.pop();
            }
            Key::Char(c) => app.filter.push(c),
            Key::Up => {
                app.state.key_up();
            }
            Key::Down => {
                app.state.key_down();
            }
            Key::Quit => return Flow::Abort,
            _ => {}
        }
        return Flow::Continue;
    }
    match key {
        Key::Up => {
            app.state.key_up();
        }
        Key::Down => {
            app.state.key_down();
        }
        Key::Left => {
            app.state.key_left();
        }
        Key::Right => {
            app.state.key_right();
        }
        Key::PageUp => {
            for _ in 0..PAGE {
                app.state.key_up();
            }
        }
        Key::PageDown => {
            for _ in 0..PAGE {
                app.state.key_down();
            }
        }
        Key::Home => {
            app.state.select_first();
        }
        Key::End => {
            app.state.select_last();
        }
        Key::Space => {
            if let Some(id) = app.selected_node() {
                app.tree.toggle(id);
            }
        }
        Key::SelectAll => app.tree.set_all(true),
        Key::SelectNone => app.tree.set_all(false),
        Key::Filter => app.filter_mode = true,
        Key::Enter => app.confirming = true,
        Key::Esc | Key::Quit => return Flow::Abort,
        Key::Backspace => {
            app.filter.clear();
        }
        Key::Char(_) | Key::Other => {}
    }
    Flow::Continue
}

pub fn render(app: &mut App, frame: &mut Frame) {
    let area = frame.area();
    let [main_area, footer_area] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(2)]).areas(area);

    let (tree_area, details_area) = if main_area.width >= WIDE {
        let [t, d] = Layout::horizontal([Constraint::Min(40), Constraint::Length(SIDE_PANE)])
            .areas(main_area);
        (t, Some(d))
    } else if main_area.height >= BOTTOM_PANE + 8 {
        let [t, d] = Layout::vertical([Constraint::Min(5), Constraint::Length(BOTTOM_PANE)])
            .areas(main_area);
        (t, Some(d))
    } else {
        (main_area, None)
    };
    app.width = tree_area.width;

    let block = Block::bordered().title(header(app));
    let items = app.items();
    match Tree::new(&items) {
        Ok(tree) => {
            let tree = tree
                .block(block)
                .node_closed_symbol("▸ ")
                .node_open_symbol("▾ ")
                .node_no_children_symbol("  ")
                .highlight_style(
                    Style::new()
                        .bg(Color::DarkGray)
                        .add_modifier(Modifier::BOLD),
                );
            frame.render_stateful_widget(tree, tree_area, &mut app.state);
        }
        Err(_) => frame.render_widget(block, tree_area),
    }

    if let Some(d) = details_area {
        render_details(app, frame, d);
    }
    render_footer(app, frame, footer_area);
    if app.confirming {
        render_confirm(&preview::build(app.tree), frame, main_area);
    }
}

/// ` dev purge  will delete 12 items · 3.4 GB  of 40 · 9.1 GB found `
fn header(app: &App) -> Line<'static> {
    let t = app.tree.totals();
    let approx = if t.has_unknown { "~" } else { "" };
    let shown = app.counter.value(Instant::now());
    let will = if t.selected == 0 {
        Span::styled(" nothing selected ", Style::new().yellow().bold())
    } else {
        Span::styled(
            format!(
                " will delete {} item{} · {approx}{} ",
                t.selected,
                if t.selected == 1 { "" } else { "s" },
                human_size(shown)
            ),
            Style::new().green().bold(),
        )
    };
    Line::from(vec![
        Span::styled(format!(" {} ", app.title), Style::new().bold().cyan()),
        Span::raw("—"),
        will,
        Span::styled(
            format!(
                "of {} · {approx}{} found ",
                t.total,
                human_size(t.total_bytes)
            ),
            Style::new().dim(),
        ),
    ])
}

fn field(name: &str, value: impl Into<String>, style: Style) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{name:<9}"), Style::new().dim()),
        Span::styled(value.into(), style),
    ])
}

fn item_lines(c: &Candidate, checked: bool) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        c.label.clone(),
        Style::new().bold(),
    ))];
    match &c.target {
        Target::Path { path, .. } => {
            lines.push(field("Deletes", path.display().to_string(), Style::new()))
        }
        Target::Paths(paths) => {
            for (i, p) in paths.iter().enumerate() {
                let name = if i == 0 { "Deletes" } else { "" };
                lines.push(field(name, p.display().to_string(), Style::new()));
            }
        }
        Target::Action { cwd, .. } => {
            lines.push(field(
                "Runs",
                c.target.command_line().unwrap_or_default(),
                Style::new().magenta(),
            ));
            if let Some(dir) = cwd {
                lines.push(field("In", dir.display().to_string(), Style::new()));
            }
        }
    }
    lines.push(field("Size", item_size_text(c.size), Style::new().cyan()));
    lines.push(field("Category", c.category.label(), Style::new()));
    let (recreate, style) = if c.tier == Tier::Global {
        (
            format!("◆ expensive — {}", c.category.recreate_hint()),
            Style::new().yellow(),
        )
    } else {
        (c.category.recreate_hint().to_string(), Style::new())
    };
    lines.push(field("Restore", recreate, style));
    if let Some(h) = &c.hold {
        lines.push(field("Held", h.clone(), Style::new().red()));
    }
    lines.push(if checked {
        Line::from(Span::styled(
            "✓ will be deleted",
            Style::new().green().bold(),
        ))
    } else {
        Line::from(Span::styled("○ kept", Style::new().dim()))
    });
    lines
}

fn branch_lines(tree: &SelectionTree, t: Totals, id: NodeId) -> Vec<Line<'static>> {
    let node = tree.node(id);
    let approx = if t.has_unknown { "~" } else { "" };
    let mut lines = vec![
        Line::from(Span::styled(node.label.clone(), Style::new().bold())),
        field(
            "Selected",
            format!("{}/{} items", t.selected, t.total),
            Style::new(),
        ),
        field(
            "Frees",
            format!(
                "{approx}{} of {approx}{}",
                human_size(t.selected_bytes),
                human_size(t.total_bytes)
            ),
            Style::new().green(),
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
        lines.push(field("Restore", c.recreate_hint(), Style::new()));
    }
    let mut leaves: Vec<(u64, String)> = Vec::new();
    collect_leaves(tree, id, &mut leaves);
    leaves.sort_by(|a, b| b.0.cmp(&a.0));
    if !leaves.is_empty() {
        lines.push(Line::from(Span::styled("Largest", Style::new().dim())));
        for (bytes, what) in leaves.into_iter().take(3) {
            lines.push(Line::from(format!("  {:>9}  {what}", human_size(bytes))));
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

fn render_details(app: &App, frame: &mut Frame, area: Rect) {
    let lines = match app.selected_node() {
        Some(id) => match app.tree.node(id).kind {
            NodeKind::Item(item) => item_lines(app.tree.candidate(item), app.tree.is_checked(item)),
            _ => branch_lines(app.tree, app.stats[id.0], id),
        },
        None => vec![Line::from(Span::styled(
            "nothing focused",
            Style::new().dim(),
        ))],
    };
    let block = Block::bordered()
        .title(Span::styled(" details ", Style::new().dim()))
        .border_style(Style::new().dim());
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn confirm_lines(p: &Preview, width: usize) -> Vec<Line<'static>> {
    if p.lines.is_empty() {
        return vec![
            Line::from(Span::styled(
                "Nothing selected.",
                Style::new().yellow().bold(),
            )),
            Line::from(""),
            Line::from(vec![key("esc", "back"), key("q", "quit")]),
        ];
    }
    let approx = if p.has_unknown { "~" } else { "" };
    let mut lines = vec![
        Line::from(vec![
            Span::raw("Delete "),
            Span::styled(
                format!(
                    "{} item{}",
                    p.lines.len(),
                    if p.lines.len() == 1 { "" } else { "s" }
                ),
                Style::new().bold(),
            ),
            Span::raw(" and free "),
            Span::styled(
                format!("{approx}{}", human_size(p.bytes)),
                Style::new().green().bold(),
            ),
            Span::raw("?"),
        ]),
        Line::from(""),
    ];
    for (cat, t) in &p.per_category {
        let a = if t.has_unknown { "~" } else { "" };
        lines.push(Line::from(vec![
            Span::raw(format!("  {:<16}", cat.label())),
            Span::styled(format!("{:>4} ", t.items), Style::new().dim()),
            Span::styled(
                format!("{:>11}", format!("{a}{}", human_size(t.bytes))),
                Style::new().cyan(),
            ),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("Largest", Style::new().dim())));
    let what_width = width.saturating_sub(16).max(10);
    for l in p.lines.iter().take(CONFIRM_TOP) {
        let mut spans = vec![
            Span::styled(
                format!("  {:>10}  ", item_size_text(l.size)),
                Style::new().cyan(),
            ),
            Span::raw(truncate(&l.what, what_width)),
        ];
        if l.expensive {
            spans.push(Span::styled(" ◆", Style::new().yellow()));
        }
        if l.hold.is_some() {
            spans.push(Span::styled(" [held]", Style::new().red()));
        }
        lines.push(Line::from(spans));
    }
    if p.lines.len() > CONFIRM_TOP {
        lines.push(Line::from(Span::styled(
            format!("  … and {} more", p.lines.len() - CONFIRM_TOP),
            Style::new().dim(),
        )));
    }
    if p.expensive > 0 || p.held > 0 {
        lines.push(Line::from(""));
    }
    if p.expensive > 0 {
        lines.push(Line::from(Span::styled(
            format!(
                "◆ {} expensive to recreate (re-download / rebuild)",
                p.expensive
            ),
            Style::new().yellow(),
        )));
    }
    if p.held > 0 {
        lines.push(Line::from(Span::styled(
            format!(
                "⚠ {} flagged by the scan — see details before deleting",
                p.held
            ),
            Style::new().red().bold(),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        key("⏎/y", "delete now"),
        key("esc", "back"),
        key("q", "quit"),
    ]));
    lines
}

fn render_confirm(p: &Preview, frame: &mut Frame, area: Rect) {
    let width = area.width.saturating_sub(4).clamp(30, 96);
    let inner_w = width.saturating_sub(2) as usize;
    let lines = confirm_lines(p, inner_w);
    let height = (lines.len() as u16 + 2).min(area.height);
    let [v] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(area);
    let [rect] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(v);
    let block = Block::bordered()
        .title(Span::styled(" confirm delete ", Style::new().red().bold()))
        .border_style(Style::new().red());
    frame.render_widget(Clear, rect);
    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

fn render_footer(app: &App, frame: &mut Frame, area: Rect) {
    let filter_line = if app.filter_mode {
        Line::from(vec![
            Span::styled(" filter: ", Style::new().yellow()),
            Span::raw(app.filter.clone()),
            Span::styled("▏", Style::new().yellow()),
            Span::styled("  (Enter keep · Esc clear)", Style::new().dim()),
        ])
    } else if !app.filter.is_empty() {
        Line::from(vec![
            Span::styled(" filter: ", Style::new().yellow()),
            Span::raw(app.filter.clone()),
            Span::styled("  (Backspace clears)", Style::new().dim()),
        ])
    } else {
        Line::from(Span::styled(
            " ◆ = expensive to recreate (unchecked by default) · [held] = flagged by the scan",
            Style::new().dim(),
        ))
    };
    let keys_line = Line::from(vec![
        key("↑↓", "move"),
        key("␣", "toggle"),
        key("←→", "fold"),
        key("a", "all"),
        key("n", "none"),
        key("/", "filter"),
        key("⏎", "review & delete"),
        key("q", "quit"),
    ]);
    frame.render_widget(Paragraph::new(vec![filter_line, keys_line]), area);
}

fn key(k: &str, what: &str) -> Span<'static> {
    Span::raw(format!(" {} {} ", k.bold(), what.dim()))
}

pub fn run(tree: &mut SelectionTree, title: &str) -> std::io::Result<SelectOutcome> {
    let mut terminal = ratatui::init();
    let mut app = App::new(tree, title).animated();
    let outcome = loop {
        terminal.draw(|frame| render(&mut app, frame))?;
        let wait = if app.animating() {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(250)
        };
        if !event::poll(wait)? {
            continue;
        }
        if let Event::Key(ev) = event::read()? {
            if ev.kind != KeyEventKind::Press {
                continue;
            }
            let key = keys::from_event(&ev, app.filter_mode);
            match handle(&mut app, key) {
                Flow::Continue => {}
                Flow::Confirm => break SelectOutcome::Confirm,
                Flow::Abort => break SelectOutcome::Abort,
            }
        }
    };
    ratatui::restore();
    Ok(outcome)
}

#[cfg(test)]
pub fn render_to_string(tree: &mut SelectionTree, width: u16, height: u16) -> String {
    use ratatui::backend::TestBackend;
    let mut terminal = ratatui::Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut app = App::new(tree, "dev purge");
    terminal.draw(|f| render(&mut app, f)).unwrap();
    let buf = terminal.backend().buffer();
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::purge::candidate::{Candidate, Category, Size, Target};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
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

    /// Render (so the tree state knows the visible rows) then apply the key,
    /// exactly like the event loop does.
    fn press(app: &mut App, key: Key) -> Flow {
        screen(app, 80, 20);
        handle(app, key)
    }

    fn screen(app: &mut App, w: u16, h: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| render(app, f)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let mut lines = Vec::new();
        for y in 0..buf.area.height {
            let mut line = String::new();
            for x in 0..buf.area.width {
                line.push_str(buf[(x, y)].symbol());
            }
            lines.push(line);
        }
        lines.join("\n")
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
        assert!(app.confirming, "Enter opens the confirm screen first");
        assert_eq!(handle(&mut app, Key::Enter), Flow::Confirm);
        assert_eq!(handle(&mut app, Key::Quit), Flow::Abort);
    }

    #[test]
    fn navigation_reaches_items_and_all_none_work() {
        let mut tree = sample();
        let mut app = App::new(&mut tree, "t");
        press(&mut app, Key::Down); // group ~/app
        press(&mut app, Key::Right); // open group
        press(&mut app, Key::Down); // first item (node_modules)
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
        assert!(app.filter_mode);
        handle(&mut app, Key::Char('n'));
        handle(&mut app, Key::Char('p'));
        assert_eq!(app.filter, "np");
        handle(&mut app, Key::Enter);
        assert!(!app.filter_mode);
        assert_eq!(app.filter, "np");
        let items = app.items();
        assert_eq!(items.len(), 1, "only Package caches matches 'np'");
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
    fn details_pane_right_on_wide_terminal_shows_path_and_cost() {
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
        // pane is on the right: same row as the tree title
        let first = text.lines().next().unwrap();
        assert!(first.contains("details"), "{first}");
    }

    #[test]
    fn details_pane_below_on_narrow_terminal_and_hidden_when_tiny() {
        let mut tree = sample();
        let mut app = App::new(&mut tree, "dev purge");
        let text = screen(&mut app, 70, 24);
        let first = text.lines().next().unwrap();
        assert!(!first.contains("details"), "{first}");
        assert!(text.contains("details"), "{text}");
        assert!(text.contains("Selected 2/2 items"), "{text}");
        assert!(text.contains("Largest"), "{text}");
        let tiny = screen(&mut app, 70, 12);
        assert!(!tiny.contains("details"), "{tiny}");
    }

    #[test]
    fn branch_rows_show_share_bars() {
        let mut tree = sample();
        let mut app = App::new(&mut tree, "t");
        let text = screen(&mut app, 100, 14);
        // Projects = 3 KB of 7 KB total ≈ 43% of a 10-cell bar
        let row = text.lines().find(|l| l.contains("Projects")).unwrap();
        assert!(row.contains("████▎"), "{row}");
        let row = text.lines().find(|l| l.contains("Package caches")).unwrap();
        assert!(row.contains("█████▊"), "{row}");
    }

    #[test]
    fn held_and_expensive_items_are_marked() {
        let mut tree = held_sample();
        let mut app = App::new(&mut tree, "t");
        let text = screen(&mut app, 140, 24);
        assert!(text.contains("[held]"), "{text}");
        assert!(text.contains("◆"), "{text}");
        let mut tree = held_sample();
        let mut app = App::new(&mut tree, "t");
        screen(&mut app, 140, 24);
        handle(&mut app, Key::Down);
        handle(&mut app, Key::Down);
        handle(&mut app, Key::Down);
        handle(&mut app, Key::Right);
        screen(&mut app, 140, 24);
        handle(&mut app, Key::Down);
        let text = screen(&mut app, 140, 24);
        assert!(text.contains("Held     unpushed commits"), "{text}");
        assert!(text.contains("◆ expensive"), "{text}");
        assert!(text.contains("○ kept"), "{text}");
    }

    #[test]
    fn confirm_screen_lists_what_goes_and_esc_returns() {
        let mut tree = held_sample();
        tree.set_all(true);
        let mut app = App::new(&mut tree, "t");
        assert_eq!(press(&mut app, Key::Enter), Flow::Continue);
        let text = screen(&mut app, 100, 30);
        assert!(text.contains("confirm delete"), "{text}");
        assert!(text.contains("Delete 2 items and free 3.00 GB?"), "{text}");
        assert!(text.contains("Projects"), "{text}");
        assert!(text.contains("/app/target"), "{text}");
        let big = text.find("/app/target").unwrap();
        let small = text.find("/repo/.wt/feature-x").unwrap();
        assert!(big < small, "largest first: {text}");
        assert!(text.contains("1 expensive to recreate"), "{text}");
        assert!(text.contains("1 flagged by the scan"), "{text}");
        assert_eq!(
            press(&mut app, Key::Space),
            Flow::Continue,
            "toggles ignored"
        );
        assert_eq!(app.tree.totals().selected, 2);
        assert_eq!(press(&mut app, Key::Esc), Flow::Continue);
        assert!(!app.confirming);
        assert!(!screen(&mut app, 100, 30).contains("confirm delete"));
        press(&mut app, Key::Enter);
        assert_eq!(press(&mut app, Key::Char('y')), Flow::Confirm);
    }

    #[test]
    fn confirm_with_nothing_selected_cannot_delete() {
        let mut tree = sample();
        tree.set_all(false);
        let mut app = App::new(&mut tree, "t");
        let text = screen(&mut app, 100, 20);
        assert!(text.contains("nothing selected"), "{text}");
        press(&mut app, Key::Enter);
        let text = screen(&mut app, 100, 20);
        assert!(text.contains("Nothing selected."), "{text}");
        assert_eq!(press(&mut app, Key::Enter), Flow::Continue);
        assert_eq!(press(&mut app, Key::Quit), Flow::Abort);
    }

    #[test]
    fn confirm_screen_caps_list_at_ten() {
        let cands = (0..25)
            .map(|i| {
                Candidate::new(
                    Category::Temp,
                    "g",
                    format!("t{i}"),
                    Target::dir(PathBuf::from(format!("/tmp/t{i:02}"))),
                    Size::Bytes(1000 + i),
                    Tier::Local,
                )
            })
            .collect();
        let mut tree = SelectionTree::build(cands);
        let mut app = App::new(&mut tree, "t");
        press(&mut app, Key::Enter);
        let text = screen(&mut app, 100, 40);
        assert!(text.contains("/tmp/t24"), "{text}");
        assert!(!text.contains("/tmp/t00"), "{text}");
        assert!(text.contains("… and 15 more"), "{text}");
    }

    #[test]
    fn counter_tween_eases_to_target() {
        let start = Instant::now();
        let mut t = Tween::new(0, Duration::from_millis(100));
        t.retarget(1000, start);
        assert_eq!(t.value(start), 0);
        assert!(t.running(start));
        let mid = t.value(start + Duration::from_millis(50));
        assert!(mid > 500 && mid < 1000, "ease-out is past halfway: {mid}");
        assert_eq!(t.value(start + Duration::from_millis(200)), 1000);
        assert!(!t.running(start + Duration::from_millis(200)));
        // retarget mid-flight continues from the shown value
        t.retarget(0, start + Duration::from_millis(50));
        assert_eq!(t.value(start + Duration::from_millis(50)), mid);
        let z = Tween::new(5, Duration::ZERO);
        assert!(!z.running(start));
    }

    #[test]
    fn long_labels_are_truncated_not_wrapped() {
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
        assert!(text.contains("…"), "{text}");
        assert!(text.contains("1 B"), "{text}");
    }
}
