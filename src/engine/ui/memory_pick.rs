use super::checklist::{count, Choice, Mark, Section};
use super::listing::{header, yes_no, Listing};
use super::picks::Pick;
use super::work::{Applied, Backend, Say};
use crate::engine::fs_size::human_size;
use crate::engine::ram::item::{Action, Kind, RamItem, Status};
use crate::engine::tree_ui_confirm::field;
use crate::wrappers::tui::{
    Flow, Key, TuiColor, TuiCursor, TuiFrameView, TuiInputMode, TuiLine, TuiModal, TuiStyle,
};

const MODAL_ROWS: usize = 12;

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

fn memory_entry(item: &RamItem) -> Choice {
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
    if let Some(session) = &item.session {
        details.push(field("again", session.resume_command(), TuiStyle::new()));
    }
    Choice {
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
                    count(chosen.entries, "item", "items"),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ram::mothers::item_mother;
    use crate::wrappers::test_support::prop::*;
    use crate::wrappers::tui::render_buffer;

    fn subject(statuses: &[Status]) -> MemoryPick {
        let items = statuses
            .iter()
            .enumerate()
            .map(|(i, status)| item_mother(&format!("id{i}"), KINDS[i % KINDS.len()].0, *status))
            .collect();
        MemoryPick::new(items)
    }

    fn press(pick: &mut MemoryPick, key: Key) -> Flow {
        if matches!(
            key,
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End
        ) {
            let view = pick.view(60, 12);
            render_buffer(pick.cursor(), 60, 12, view);
        }
        pick.on_key(key)
    }

    #[test]
    fn safe_items_are_checked_and_a_yes_is_needed_first() {
        let mut pick = subject(&[Status::Safe, Status::Ask, Status::Blocked]);
        assert_eq!(pick.order(), ["id0"]);
        assert_eq!(press(&mut pick, Key::Char('y')), Flow::Continue);
        press(&mut pick, Key::SelectAll);
        assert_eq!(press(&mut pick, Key::Enter), Flow::Continue);
        assert_eq!(press(&mut pick, Key::Enter), Flow::Confirm);
        assert_eq!(pick.order(), ["id0", "id1"]);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn no_order_of_keys_frees_an_unchecked_or_blocked_item(
            statuses in collection::vec(
                prop_sample::select(vec![Status::Safe, Status::Ask, Status::Blocked]),
                0..12,
            ),
            keys in collection::vec(
                prop_sample::select(vec![
                    Key::Up, Key::Down, Key::Left, Key::Right, Key::Home, Key::End, Key::Space,
                    Key::SelectAll, Key::SelectNone, Key::Enter, Key::Esc, Key::Filter,
                    Key::Backspace, Key::Char('y'), Key::Char('i'),
                ]),
                0..40,
            ),
        ) {
            let mut pick = subject(&statuses);
            for key in keys {
                let asked = pick.0.is_confirming();
                let shown = pick.0.list.chosen_sum().entries;
                if press(&mut pick, key) == Flow::Confirm {
                    prop_assert!(asked && shown > 0);
                    let order = pick.order();
                    prop_assert_eq!(order.len(), shown);
                    for id in order {
                        let at: usize = id[2..].parse().unwrap();
                        prop_assert_ne!(statuses[at], Status::Blocked);
                    }
                }
            }
        }
    }
}
