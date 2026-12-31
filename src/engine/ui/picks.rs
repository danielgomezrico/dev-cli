use std::time::Duration;

use super::checklist::{Checklist, Entry, Mark, Section};
use super::work::{Applied, Backend, Say, SwitchItem, SwitchKind};
use crate::engine::fs_size::human_size;
use crate::engine::ram::item::{Action, Kind, RamItem, Status};
use crate::engine::router::{ConfirmParams, Router, TuiScreen};
use crate::engine::tree::SelectionTree;
use crate::engine::tree_ui::{self, App};
use crate::engine::tree_ui_confirm::{field, keys_row};
use crate::wrappers::tui::{
    tree_width_for, Flow, Key, TuiApp, TuiColor, TuiCursor, TuiFrameView, TuiInputMode, TuiLine,
    TuiModal, TuiSpan, TuiStyle,
};

const MODAL_ROWS: usize = 12;

pub trait Pick: Send + Sized + 'static {
    const TITLE: &'static str;
    const SCANNING: &'static str;
    const APPLYING: &'static str;
    const FRESH: Option<Duration> = None;
    type Order: Send + 'static;
    fn scan(backend: &dyn Backend, say: Say<'_>) -> Result<Self, String>;
    fn order(&self) -> Self::Order;
    fn apply(order: Self::Order, backend: &dyn Backend, say: Say<'_>) -> Result<Applied, String>;
    fn is_empty(&self) -> bool;
    fn view(&mut self, width: u16, height: u16) -> TuiFrameView;
    fn cursor(&mut self) -> &mut TuiCursor;
    fn on_key(&mut self, key: Key) -> Flow;
    fn input_mode(&self) -> TuiInputMode;
    fn animating(&self) -> bool {
        false
    }
}

pub struct DiskPick(App);

impl Pick for DiskPick {
    const TITLE: &'static str = "Disk";
    const SCANNING: &'static str = "looking for what can be deleted";
    const APPLYING: &'static str = "deleting";
    const FRESH: Option<Duration> = Some(Duration::from_secs(600));
    type Order = SelectionTree;

    fn scan(backend: &dyn Backend, say: Say<'_>) -> Result<Self, String> {
        backend
            .scan_disk(say)
            .map(|tree| Self(App::new(tree, "disk").animated()))
    }

    fn order(&self) -> SelectionTree {
        self.0.tree.clone()
    }

    fn apply(tree: SelectionTree, backend: &dyn Backend, say: Say<'_>) -> Result<Applied, String> {
        backend.free_disk(&tree, say)
    }

    fn is_empty(&self) -> bool {
        self.0.tree.is_empty()
    }

    fn view(&mut self, width: u16, height: u16) -> TuiFrameView {
        let mut view = self.0.build_view(width, height);
        if let Some(keys) = view.footer.last_mut() {
            keys.spans
                .extend(keys_row(&[("r", "rescan"), ("?", "help")]).spans);
        }
        view
    }

    fn cursor(&mut self) -> &mut TuiCursor {
        &mut self.0.cursor
    }

    fn on_key(&mut self, key: Key) -> Flow {
        tree_ui::handle(&mut self.0, key)
    }

    fn input_mode(&self) -> TuiInputMode {
        self.0.input_mode()
    }

    fn animating(&self) -> bool {
        self.0.animating()
    }
}

struct Listing {
    list: Checklist,
    router: Router<TuiScreen>,
}

impl Listing {
    fn new(sections: Vec<Section>) -> Self {
        Self {
            list: Checklist::new(sections),
            router: Router::new(TuiScreen::Browse),
        }
    }

    fn back(&mut self) {
        if !self.router.back() {
            self.router.replace(TuiScreen::Browse);
        }
    }

    fn is_confirming(&self) -> bool {
        matches!(self.router.current(), TuiScreen::ConfirmDelete(_))
    }

    fn input_mode(&self) -> TuiInputMode {
        match self.router.current() {
            TuiScreen::FilterInput { .. } => TuiInputMode::FilterText,
            _ => TuiInputMode::Navigate,
        }
    }

    fn ask(&mut self, selected_items: usize, selected_bytes: u64) {
        self.router.go(TuiScreen::ConfirmDelete(ConfirmParams {
            selected_items,
            selected_bytes,
        }));
    }

    fn filter_key(&mut self, key: Key) -> Flow {
        match key {
            Key::Quit => return Flow::Abort,
            Key::Esc => {
                self.list.filter.clear();
                self.back();
            }
            Key::Enter => self.back(),
            Key::Backspace => {
                self.list.filter.pop();
            }
            Key::Char(c) => self.list.filter.push(c),
            other => self.list.navigate(other),
        }
        if self.input_mode() == TuiInputMode::FilterText {
            self.router.replace(TuiScreen::FilterInput {
                query: self.list.filter.clone(),
            });
        }
        Flow::Continue
    }

    fn confirm_key(&mut self, key: Key) -> Flow {
        match (key, self.router.current()) {
            (
                Key::Enter | Key::Char('y') | Key::Char('Y'),
                TuiScreen::ConfirmDelete(ConfirmParams { selected_items, .. }),
            ) if *selected_items > 0 => {
                self.back();
                return Flow::Confirm;
            }
            (Key::Quit, _) => return Flow::Abort,
            (Key::Esc | Key::SelectNone | Key::Backspace | Key::Left | Key::Enter, _) => {
                self.back();
            }
            _ => {}
        }
        Flow::Continue
    }

    fn browse_key(&mut self, key: Key) -> Flow {
        match key {
            Key::Esc | Key::Quit => return Flow::Abort,
            Key::Filter => self.router.go(TuiScreen::FilterInput {
                query: self.list.filter.clone(),
            }),
            Key::Backspace => self.list.filter.clear(),
            other => self.list.navigate(other),
        }
        Flow::Continue
    }

    fn view(
        &mut self,
        width: u16,
        height: u16,
        header: TuiLine,
        hint: TuiLine,
        keys: &[(&str, &str)],
        modal: Option<TuiModal>,
    ) -> TuiFrameView {
        let filtering = self.input_mode() == TuiInputMode::FilterText;
        let first = if filtering || !self.list.filter.is_empty() {
            let end = if filtering {
                "▏ (Enter keep · Esc clear)"
            } else {
                "  (Backspace clears)"
            };
            TuiLine::from_spans(vec![
                TuiSpan::styled(" filter: ", TuiStyle::new().fg(TuiColor::Yellow)),
                TuiSpan::raw(self.list.filter.clone()),
                TuiSpan::styled(end, TuiStyle::new().dim()),
            ])
        } else {
            hint
        };
        TuiFrameView {
            tabs: None,
            gauges: Vec::new(),
            header,
            items: self.list.nodes(tree_width_for(width, height) as usize),
            details: self.list.details(),
            footer: vec![first, keys_row(keys)],
            modal,
        }
    }
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn header(title: &str, will: String, style: TuiStyle, rest: String) -> TuiLine {
    TuiLine::from_spans(vec![
        TuiSpan::styled(
            format!(" {title} "),
            TuiStyle::new().fg(TuiColor::Cyan).bold(),
        ),
        TuiSpan::raw("—"),
        TuiSpan::styled(format!(" {will} "), style.bold()),
        TuiSpan::styled(format!("{rest} "), TuiStyle::new().dim()),
    ])
}

fn yes_no(lines: &mut Vec<TuiLine>, yes: &str) {
    lines.push(TuiLine::default());
    lines.push(keys_row(&[("y/⏎", yes), ("esc", "back")]));
}

pub struct MemoryPick(Listing);

const KINDS: [(Kind, &str); 8] = [
    (Kind::Orphan, "Leftovers of finished tasks"),
    (Kind::Session, "Agent sessions"),
    (Kind::Mcp, "MCP servers"),
    (Kind::Daemon, "Build daemons"),
    (Kind::Model, "Loaded models"),
    (Kind::Simulator, "Simulators"),
    (Kind::Service, "Login services"),
    (Kind::App, "Apps"),
];

fn ending(action: &Action) -> &'static str {
    match action {
        Action::Signal => "ends the process",
        Action::CloseTerminal { .. } => "closes the session and its terminal",
        Action::Unload { .. } => "unloads the model",
        Action::Quit { .. } => "asks the app to quit, never forces it",
        Action::StopSimulators => "shuts the simulators down",
        Action::StopService { .. } => "stops the login service",
    }
}

fn memory_entry(item: &RamItem) -> Entry {
    let (mark, color) = match item.status {
        Status::Safe => (Mark::On, TuiColor::Green),
        Status::Ask => (Mark::Off, TuiColor::Yellow),
        Status::Blocked => (Mark::Locked, TuiColor::Red),
    };
    let mut details = vec![
        TuiLine::styled(item.name.clone(), TuiStyle::new().bold()),
        field("memory", human_size(item.bytes), TuiStyle::new()),
        field("status", item.status.as_str(), TuiStyle::new().fg(color)),
        field("why", item.why.clone(), TuiStyle::new()),
    ];
    if item.status != Status::Blocked {
        details.push(field("then", ending(&item.action), TuiStyle::new()));
    }
    if let Some(resume) = &item.resume {
        details.push(field("again", resume.clone(), TuiStyle::new()));
    }
    Entry {
        key: item.id.clone(),
        label: item.name.clone(),
        note: item.why.clone(),
        bytes: Some(item.bytes),
        mark,
        details,
    }
}

impl MemoryPick {
    pub fn new(mut items: Vec<RamItem>) -> Self {
        items.sort_by_key(|i| (i.status, std::cmp::Reverse(i.bytes)));
        let sections = KINDS
            .iter()
            .map(|(kind, title)| Section {
                title: (*title).to_string(),
                entries: items
                    .iter()
                    .filter(|i| i.kind == *kind)
                    .map(memory_entry)
                    .collect(),
            })
            .collect();
        Self(Listing::new(sections))
    }

    fn modal(&self) -> TuiModal {
        let mut chosen = self.0.list.chosen();
        chosen.sort_by_key(|e| std::cmp::Reverse(e.bytes));
        let mut lines: Vec<TuiLine> = chosen
            .iter()
            .take(MODAL_ROWS)
            .map(|e| {
                TuiLine::plain(format!(
                    "{:>10}  {}",
                    human_size(e.bytes.unwrap_or(0)),
                    e.label
                ))
            })
            .collect();
        if chosen.len() > MODAL_ROWS {
            lines.push(TuiLine::styled(
                format!("            and {} more", chosen.len() - MODAL_ROWS),
                TuiStyle::new().dim(),
            ));
        }
        if chosen.is_empty() {
            lines.push(TuiLine::plain("Nothing selected."));
        }
        yes_no(&mut lines, "free them");
        TuiModal {
            title: "confirm: end these programs".into(),
            color: TuiColor::Red,
            lines,
        }
    }
}

impl Pick for MemoryPick {
    const TITLE: &'static str = "Memory";
    const SCANNING: &'static str = "looking for memory that nobody uses";
    const APPLYING: &'static str = "freeing memory";
    type Order = Vec<String>;

    fn scan(backend: &dyn Backend, _say: Say<'_>) -> Result<Self, String> {
        backend.scan_memory().map(Self::new)
    }

    fn order(&self) -> Vec<String> {
        self.0.list.chosen().iter().map(|e| e.key.clone()).collect()
    }

    fn apply(ids: Vec<String>, backend: &dyn Backend, _say: Say<'_>) -> Result<Applied, String> {
        backend.free_memory(&ids)
    }

    fn is_empty(&self) -> bool {
        self.0.list.is_empty()
    }

    fn view(&mut self, width: u16, height: u16) -> TuiFrameView {
        let (chosen, all) = (self.0.list.chosen_sum(), self.0.list.total());
        let (will, style) = if chosen.entries == 0 {
            (
                "nothing selected".to_string(),
                TuiStyle::new().fg(TuiColor::Yellow),
            )
        } else {
            (
                format!(
                    "will free {} · {}",
                    count(chosen.entries, "item"),
                    human_size(chosen.bytes)
                ),
                TuiStyle::new().fg(TuiColor::Green),
            )
        };
        let rest = format!("of {} · {}", all.entries, human_size(all.bytes));
        let modal = self.0.is_confirming().then(|| self.modal());
        self.0.view(
            width,
            height,
            header("memory", will, style, rest),
            TuiLine::styled(
                " [x] proven unused · [ ] your choice · [-] protected or in use",
                TuiStyle::new().dim(),
            ),
            &[
                ("↑↓", "move"),
                ("␣", "toggle"),
                ("a", "all"),
                ("n", "none"),
                ("/", "filter"),
                ("⏎", "review & free"),
                ("r", "rescan"),
                ("?", "help"),
                ("q", "quit"),
            ],
            modal,
        )
    }

    fn cursor(&mut self) -> &mut TuiCursor {
        &mut self.0.list.cursor
    }

    fn on_key(&mut self, key: Key) -> Flow {
        if self.0.is_confirming() {
            return self.0.confirm_key(key);
        }
        if self.input_mode() == TuiInputMode::FilterText {
            return self.0.filter_key(key);
        }
        match key {
            Key::Space => self.0.list.toggle_focused(),
            Key::SelectAll => self.0.list.set_all(true),
            Key::SelectNone => self.0.list.set_all(false),
            Key::Enter => {
                let sum = self.0.list.chosen_sum();
                self.0.ask(sum.entries, sum.bytes);
            }
            other => return self.0.browse_key(other),
        }
        Flow::Continue
    }

    fn input_mode(&self) -> TuiInputMode {
        self.0.input_mode()
    }
}

pub struct SwitchPick {
    listing: Listing,
    items: Vec<SwitchItem>,
}

fn switch_section(kind: &SwitchKind) -> &'static str {
    match kind {
        SwitchKind::Startup { sudo: None } => "Starts at login",
        SwitchKind::Startup { sudo: Some(_) } => "Starts with the system",
        SwitchKind::Mcp { .. } => "MCP servers of your agents",
    }
}

fn state(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn switch_entry(index: usize, item: &SwitchItem) -> Entry {
    let mut details = vec![
        TuiLine::styled(item.name.clone(), TuiStyle::new().bold()),
        field("state", state(item.on), TuiStyle::new()),
    ];
    let note = match &item.kind {
        SwitchKind::Startup { sudo } => {
            if let Some(command) = sudo {
                details.push(field("needs", "sudo, run it yourself:", TuiStyle::new()));
                details.push(TuiLine::styled(
                    command.clone(),
                    TuiStyle::new().fg(TuiColor::Yellow),
                ));
            }
            String::new()
        }
        SwitchKind::Mcp { tool, copies } => {
            details.push(field("agent", *tool, TuiStyle::new()));
            details.push(field("running", copies.to_string(), TuiStyle::new()));
            format!("{tool} · {copies} running")
        }
    };
    Entry {
        key: index.to_string(),
        label: item.name.clone(),
        note,
        bytes: item.bytes,
        mark: if item.on { Mark::On } else { Mark::Off },
        details,
    }
}

impl SwitchPick {
    pub fn new(items: Vec<SwitchItem>) -> Self {
        let mut sections: Vec<Section> = Vec::new();
        for title in [
            "Starts at login",
            "MCP servers of your agents",
            "Starts with the system",
        ] {
            sections.push(Section {
                title: title.to_string(),
                entries: items
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| switch_section(&i.kind) == title)
                    .map(|(index, i)| switch_entry(index, i))
                    .collect(),
            });
        }
        Self {
            listing: Listing::new(sections),
            items,
        }
    }

    fn focused(&self) -> Option<&SwitchItem> {
        let key = &self.listing.list.focused()?.key;
        self.items.get(key.parse::<usize>().ok()?)
    }

    fn may_flip(item: &SwitchItem) -> bool {
        !matches!(item.kind, SwitchKind::Startup { sudo: Some(_) })
    }

    fn modal(&self) -> Option<TuiModal> {
        let item = self.focused()?;
        let to = state(!item.on);
        let mut lines = vec![TuiLine::plain(format!("Turn {} {to}?", item.name))];
        match &item.kind {
            SwitchKind::Startup {
                sudo: Some(command),
            } => {
                lines = vec![
                    TuiLine::plain("This one belongs to the system. Run it yourself:"),
                    TuiLine::styled(command.clone(), TuiStyle::new().fg(TuiColor::Yellow)),
                    TuiLine::default(),
                    keys_row(&[("esc", "back")]),
                ];
                return Some(TuiModal {
                    title: "needs sudo".into(),
                    color: TuiColor::Yellow,
                    lines,
                });
            }
            SwitchKind::Startup { sudo: None } => {
                lines.push(TuiLine::styled(
                    "It applies at the next login.",
                    TuiStyle::new().dim(),
                ));
            }
            SwitchKind::Mcp { tool, .. } => {
                lines.push(TuiLine::styled(
                    format!("For {tool}, everywhere. Open sessions keep it until they restart."),
                    TuiStyle::new().dim(),
                ));
            }
        }
        yes_no(&mut lines, &format!("turn {to}"));
        Some(TuiModal {
            title: "confirm".into(),
            color: TuiColor::Yellow,
            lines,
        })
    }
}

impl Pick for SwitchPick {
    const TITLE: &'static str = "Startup & MCP";
    const SCANNING: &'static str = "reading what starts by itself";
    const APPLYING: &'static str = "switching";
    type Order = Option<SwitchItem>;

    fn scan(backend: &dyn Backend, _say: Say<'_>) -> Result<Self, String> {
        backend.switches().map(Self::new)
    }

    fn order(&self) -> Option<SwitchItem> {
        self.focused().filter(|i| Self::may_flip(i)).cloned()
    }

    fn apply(
        item: Option<SwitchItem>,
        backend: &dyn Backend,
        _say: Say<'_>,
    ) -> Result<Applied, String> {
        item.map_or_else(|| Ok(Applied::default()), |item| backend.flip(&item))
    }

    fn is_empty(&self) -> bool {
        self.listing.list.is_empty()
    }

    fn view(&mut self, width: u16, height: u16) -> TuiFrameView {
        let on = self.items.iter().filter(|i| i.on).count();
        let modal = self.listing.is_confirming().then(|| self.modal()).flatten();
        self.listing.view(
            width,
            height,
            header(
                "startup & mcp",
                format!("{on} on"),
                TuiStyle::new().fg(TuiColor::Green),
                format!("of {}", self.items.len()),
            ),
            TuiLine::styled(
                " [x] on · [ ] off · one switch at a time, each with a yes",
                TuiStyle::new().dim(),
            ),
            &[
                ("↑↓", "move"),
                ("␣/⏎", "switch"),
                ("/", "filter"),
                ("r", "rescan"),
                ("?", "help"),
                ("q", "quit"),
            ],
            modal,
        )
    }

    fn cursor(&mut self) -> &mut TuiCursor {
        &mut self.listing.list.cursor
    }

    fn on_key(&mut self, key: Key) -> Flow {
        if self.listing.is_confirming() {
            return self.listing.confirm_key(key);
        }
        if self.input_mode() == TuiInputMode::FilterText {
            return self.listing.filter_key(key);
        }
        match key {
            Key::Space | Key::Enter => {
                if let Some(item) = self.focused() {
                    let flips = usize::from(Self::may_flip(item));
                    self.listing.ask(flips, item.bytes.unwrap_or(0));
                }
                Flow::Continue
            }
            other => self.listing.browse_key(other),
        }
    }

    fn input_mode(&self) -> TuiInputMode {
        self.listing.input_mode()
    }
}
