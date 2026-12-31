use super::checklist::{Checklist, Section};
use crate::engine::router::{ConfirmParams, Router, TuiScreen};
use crate::engine::tree_ui_confirm::keys_row;
use crate::wrappers::tui::{
    tree_width_for, Flow, Key, TuiColor, TuiFrameView, TuiInputMode, TuiLine, TuiModal, TuiSpan,
    TuiStyle,
};

pub(super) struct Listing {
    pub list: Checklist,
    router: Router<TuiScreen>,
}

impl Listing {
    pub fn new(sections: Vec<Section>) -> Self {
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

    pub fn is_confirming(&self) -> bool {
        matches!(self.router.current(), TuiScreen::ConfirmDelete(_))
    }

    pub fn input_mode(&self) -> TuiInputMode {
        match self.router.current() {
            TuiScreen::FilterInput { .. } => TuiInputMode::FilterText,
            _ => TuiInputMode::Navigate,
        }
    }

    pub fn ask(&mut self, selected_items: usize, selected_bytes: u64) {
        self.router.go(TuiScreen::ConfirmDelete(ConfirmParams {
            selected_items,
            selected_bytes,
        }));
    }

    pub fn filter_key(&mut self, key: Key) -> Flow {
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

    pub fn confirm_key(&mut self, key: Key) -> Flow {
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

    pub fn browse_key(&mut self, key: Key) -> Flow {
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

    pub fn view(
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

pub(super) fn header(title: &str, will: String, style: TuiStyle, rest: String) -> TuiLine {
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

pub(super) fn yes_no(lines: &mut Vec<TuiLine>, yes: &str) {
    lines.push(TuiLine::default());
    lines.push(keys_row(&[("y/⏎", yes), ("esc", "back")]));
}
