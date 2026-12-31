use super::checklist::{Choice, Mark, Section};
use super::listing::{header, yes_no, Listing};
use super::picks::Pick;
use super::work::{Applied, Backend, Say, SwitchItem, SwitchKind};
use crate::engine::tree_ui_confirm::{field, keys_row};
use crate::wrappers::tui::{
    Flow, Key, TuiColor, TuiCursor, TuiFrameView, TuiInputMode, TuiLine, TuiModal, TuiStyle,
};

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

fn switch_entry(index: usize, item: &SwitchItem) -> Choice {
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
            details.push(field("agent", tool.as_str(), TuiStyle::new()));
            details.push(field("running", copies.to_string(), TuiStyle::new()));
            format!("{} · {copies} running", tool.as_str())
        }
    };
    Choice {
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
                    format!(
                        "For {}, everywhere. Open sessions keep it until they restart.",
                        tool.as_str()
                    ),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ram::mcp::config::Tool;
    use crate::wrappers::test_support::prop::*;
    use crate::wrappers::tui::render_buffer;

    fn subject() -> SwitchPick {
        let item = |name: &str, kind: SwitchKind| SwitchItem {
            name: name.into(),
            kind,
            on: true,
            bytes: None,
        };
        let sudo = Some("sudo launchctl disable system/com.big".to_string());
        SwitchPick::new(vec![
            item("com.big", SwitchKind::Startup { sudo }),
            item(
                "docs",
                SwitchKind::Mcp {
                    tool: Tool::Codex,
                    copies: 2,
                },
            ),
        ])
    }

    fn press(pick: &mut SwitchPick, key: Key) -> Flow {
        if matches!(
            key,
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End
        ) {
            let view = pick.view(60, 12);
            render_buffer(pick.cursor(), 60, 12, view);
        }
        pick.on_key(key)
    }

    fn text(lines: &[TuiLine]) -> String {
        lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.text.as_str()))
            .collect()
    }

    #[test]
    fn only_a_yes_switches_and_a_system_item_shows_its_sudo_command() {
        let mut pick = subject();
        press(&mut pick, Key::Down);
        assert_eq!(pick.focused().unwrap().name, "docs");
        assert_eq!(press(&mut pick, Key::Space), Flow::Continue);
        assert_eq!(press(&mut pick, Key::Enter), Flow::Confirm);
        assert_eq!(pick.order().unwrap().name, "docs");
        press(&mut pick, Key::End);
        assert_eq!(pick.focused().unwrap().name, "com.big");
        press(&mut pick, Key::Enter);
        let modal = pick.view(100, 30).modal.unwrap();
        assert!(text(&modal.lines).contains("sudo launchctl disable system/com.big"));
        assert_eq!(press(&mut pick, Key::Enter), Flow::Continue);
        assert_eq!(pick.order(), None);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn a_system_item_is_never_switched_by_any_order_of_keys(
            keys in collection::vec(
                prop_sample::select(vec![
                    Key::Up, Key::Down, Key::Home, Key::End, Key::Space, Key::Enter, Key::Esc,
                    Key::Char('y'),
                ]),
                0..40,
            ),
        ) {
            let mut pick = subject();
            for key in keys {
                if press(&mut pick, key) == Flow::Confirm {
                    prop_assert_eq!(pick.order().unwrap().name, "docs");
                }
            }
        }
    }
}
