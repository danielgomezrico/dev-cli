use std::io::IsTerminal;
use std::time::Duration;

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, LineGauge, Paragraph, Tabs, Wrap};
use ratatui::{Frame, Terminal};
use tui_tree_widget::{Tree, TreeItem, TreeState};

pub use super::tui_types::{
    Flow, Key, SelectOutcome, TuiColor, TuiFrameView, TuiGauge, TuiInputMode, TuiLine, TuiModal,
    TuiSpan, TuiStyle, TuiTabs, TuiTreeNode,
};

const WIDE: u16 = 110;
const SIDE_PANE: u16 = 46;
const BOTTOM_PANE: u16 = 8;

pub const FRAME: Duration = Duration::from_millis(16);
pub const SPIN: Duration = Duration::from_millis(80);
pub const IDLE: Duration = Duration::from_millis(250);

pub trait TuiApp {
    fn view(&mut self, width: u16, height: u16) -> (TuiFrameView, &mut TuiCursor);
    fn on_key(&mut self, key: Key) -> Flow;
    fn on_tick(&mut self) -> Flow {
        Flow::Continue
    }
    fn input_mode(&self) -> TuiInputMode;
    fn wait(&self) -> Duration;
}

#[derive(Default)]
pub struct TuiCursor {
    state: TreeState<usize>,
}

impl TuiCursor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&mut self, path: Vec<usize>) {
        self.state.open(path);
    }

    pub fn select(&mut self, path: Vec<usize>) {
        self.state.select(path);
    }

    pub fn selected_leaf(&self) -> Option<usize> {
        self.state.selected().last().copied()
    }

    pub fn key_up(&mut self) {
        self.state.key_up();
    }

    pub fn key_down(&mut self) {
        self.state.key_down();
    }

    pub fn key_left(&mut self) {
        self.state.key_left();
    }

    pub fn key_right(&mut self) {
        self.state.key_right();
    }

    pub fn select_first(&mut self) {
        self.state.select_first();
    }

    pub fn select_last(&mut self) {
        self.state.select_last();
    }
}

pub fn tree_width_for(area_width: u16, _area_height: u16) -> u16 {
    if area_width >= WIDE {
        area_width.saturating_sub(SIDE_PANE).max(40)
    } else {
        area_width
    }
}

pub fn confirm_inner_width_for(area_width: u16) -> usize {
    area_width.saturating_sub(4).clamp(30, 96).saturating_sub(2) as usize
}

fn to_color(c: TuiColor) -> Color {
    match c {
        TuiColor::Green => Color::Green,
        TuiColor::Yellow => Color::Yellow,
        TuiColor::Red => Color::Red,
        TuiColor::Blue => Color::Blue,
        TuiColor::Cyan => Color::Cyan,
        TuiColor::Magenta => Color::Magenta,
        TuiColor::DarkGray => Color::DarkGray,
    }
}

fn to_style(s: TuiStyle) -> Style {
    let mut out = Style::new();
    if let Some(fg) = s.fg {
        out = out.fg(to_color(fg));
    }
    if let Some(bg) = s.bg {
        out = out.bg(to_color(bg));
    }
    if s.bold {
        out = out.add_modifier(Modifier::BOLD);
    }
    if s.dim {
        out = out.add_modifier(Modifier::DIM);
    }
    out
}

fn to_line(line: TuiLine) -> Line<'static> {
    Line::from(
        line.spans
            .into_iter()
            .map(|sp| Span::styled(sp.text, to_style(sp.style)))
            .collect::<Vec<_>>(),
    )
}

fn to_tree_item(node: TuiTreeNode) -> Option<TreeItem<'static, usize>> {
    let line = to_line(node.line);
    if node.children.is_empty() {
        return Some(TreeItem::new_leaf(node.id, line));
    }
    let kids: Vec<TreeItem<'static, usize>> =
        node.children.into_iter().filter_map(to_tree_item).collect();
    TreeItem::new(node.id, line, kids).ok()
}

fn draw_bar(tabs: TuiTabs, gauges: Vec<TuiGauge>, frame: &mut Frame, area: Rect) {
    let [tabs_area, gauges_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
    let widget = Tabs::new(tabs.titles)
        .select(tabs.active)
        .style(Style::new().add_modifier(Modifier::DIM))
        .highlight_style(
            Style::new()
                .fg(Color::Cyan)
                .remove_modifier(Modifier::DIM)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED),
        );
    frame.render_widget(widget, tabs_area);
    let hint = to_line(tabs.hint).right_aligned();
    let room = Rect {
        x: tabs_area.right().saturating_sub(hint.width() as u16),
        width: (hint.width() as u16).min(tabs_area.width),
        ..tabs_area
    };
    frame.render_widget(hint, room);
    let cells = Layout::horizontal(gauges.iter().map(|_| Constraint::Fill(1)))
        .spacing(2)
        .split(gauges_area);
    for (gauge, cell) in gauges.into_iter().zip(cells.iter()) {
        let widget = LineGauge::default()
            .ratio(gauge.ratio.clamp(0.0, 1.0))
            .label(gauge.text)
            .filled_style(Style::new().fg(to_color(gauge.color)))
            .unfilled_style(Style::new().fg(Color::DarkGray));
        frame.render_widget(widget, *cell);
    }
}

fn draw_frame(view: TuiFrameView, cursor: &mut TuiCursor, frame: &mut Frame) {
    let bar = if view.tabs.is_some() { 2 } else { 0 };
    let [bar_area, area] =
        Layout::vertical([Constraint::Length(bar), Constraint::Min(0)]).areas(frame.area());
    if let Some(tabs) = view.tabs {
        draw_bar(tabs, view.gauges, frame, bar_area);
    }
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

    let block = Block::bordered().title(to_line(view.header));
    let items: Vec<TreeItem<'static, usize>> =
        view.items.into_iter().filter_map(to_tree_item).collect();
    match Tree::new(&items) {
        Ok(tree_widget) => {
            let widget = tree_widget
                .block(block)
                .node_closed_symbol("▸ ")
                .node_open_symbol("▾ ")
                .node_no_children_symbol("  ")
                .highlight_style(
                    Style::new()
                        .bg(Color::DarkGray)
                        .add_modifier(Modifier::BOLD),
                );
            frame.render_stateful_widget(widget, tree_area, &mut cursor.state);
        }
        Err(err) => {
            crate::logger::d(|| format!("tree widget fallback: {err}"));
            frame.render_widget(block, tree_area);
        }
    }

    if let Some(d_area) = details_area {
        let detail_lines: Vec<Line<'static>> = view.details.into_iter().map(to_line).collect();
        let d_block = Block::bordered()
            .title(Span::styled(
                " details ",
                Style::new().add_modifier(Modifier::DIM),
            ))
            .border_style(Style::new().add_modifier(Modifier::DIM));
        frame.render_widget(
            Paragraph::new(detail_lines)
                .block(d_block)
                .wrap(Wrap { trim: false }),
            d_area,
        );
    }

    let footer_lines: Vec<Line<'static>> = view.footer.into_iter().map(to_line).collect();
    frame.render_widget(Paragraph::new(footer_lines), footer_area);

    if let Some(modal) = view.modal {
        draw_modal(modal, frame, main_area);
    }
}

fn draw_modal(modal: TuiModal, frame: &mut Frame, area: Rect) {
    let width = area.width.saturating_sub(4).clamp(30, 96);
    let lines: Vec<Line<'static>> = modal.lines.into_iter().map(to_line).collect();
    let height = (lines.len() as u16 + 2).min(area.height);
    let [v] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(area);
    let [rect] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(v);
    let block = Block::bordered()
        .title(Span::styled(
            format!(" {} ", modal.title),
            Style::new()
                .fg(to_color(modal.color))
                .add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::new().fg(to_color(modal.color)));
    frame.render_widget(Clear, rect);
    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

fn key_from_event(ev: &KeyEvent, input_mode: TuiInputMode) -> Key {
    if ev.modifiers.contains(KeyModifiers::CONTROL) && ev.code == KeyCode::Char('c') {
        return Key::Quit;
    }
    match ev.code {
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Tab => Key::Tab,
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Char(c) if input_mode == TuiInputMode::FilterText => Key::Char(c),
        KeyCode::Char(' ') => Key::Space,
        KeyCode::Char('a') => Key::SelectAll,
        KeyCode::Char('n') => Key::SelectNone,
        KeyCode::Char('/') => Key::Filter,
        KeyCode::Char('q') => Key::Quit,
        KeyCode::Char('k') => Key::Up,
        KeyCode::Char('j') => Key::Down,
        KeyCode::Char('h') => Key::Left,
        KeyCode::Char('l') => Key::Right,
        KeyCode::Char(c) => Key::Char(c),
        _ => Key::Other,
    }
}

pub fn render_buffer(
    cursor: &mut TuiCursor,
    width: u16,
    height: u16,
    view: TuiFrameView,
) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test backend");
    let mut slot = Some(view);
    terminal
        .draw(|frame| {
            if let Some(v) = slot.take() {
                draw_frame(v, cursor, frame);
            }
        })
        .expect("draw test frame");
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

fn restoring<R>(
    restore: impl FnOnce(),
    run: impl FnOnce() -> std::io::Result<R>,
) -> std::io::Result<R> {
    let out = run();
    restore();
    out
}

fn next_key(wait: Duration, input_mode: TuiInputMode) -> std::io::Result<Option<Key>> {
    if !event::poll(wait)? {
        return Ok(None);
    }
    Ok(match event::read()? {
        Event::Key(ev) if ev.kind == KeyEventKind::Press => Some(key_from_event(&ev, input_mode)),
        _ => None,
    })
}

pub fn run_app(app: &mut impl TuiApp) -> std::io::Result<SelectOutcome> {
    let mut terminal = ratatui::init();
    restoring(ratatui::restore, || loop {
        if app.on_tick() == Flow::Abort {
            return Ok(SelectOutcome::Abort);
        }
        terminal.draw(|frame| {
            let area = frame.area();
            let (view, cursor) = app.view(area.width, area.height);
            draw_frame(view, cursor, frame);
        })?;
        let Some(key) = next_key(app.wait(), app.input_mode())? else {
            continue;
        };
        match app.on_key(key) {
            Flow::Continue => {}
            Flow::Confirm => return Ok(SelectOutcome::Confirm),
            Flow::Abort => return Ok(SelectOutcome::Abort),
        }
    })
}

pub fn stdout_is_tty() -> bool {
    std::io::stdout().is_terminal()
}

pub fn terminal_width() -> Option<usize> {
    ratatui::crossterm::terminal::size()
        .ok()
        .map(|(w, _)| w as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn subject() -> TuiCursor {
        TuiCursor::new()
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn arb_tui_style() -> impl Strategy<Value = TuiStyle> {
        let colors = prop_sample::select(vec![
            TuiColor::Green,
            TuiColor::Yellow,
            TuiColor::Red,
            TuiColor::Blue,
            TuiColor::Cyan,
            TuiColor::Magenta,
            TuiColor::DarkGray,
        ]);
        (
            prop_option::of(colors.clone()),
            prop_option::of(colors),
            any::<bool>(),
            any::<bool>(),
        )
            .prop_map(|(fg, bg, bold, dim)| TuiStyle { fg, bg, bold, dim })
    }

    fn arb_tui_line() -> impl Strategy<Value = TuiLine> {
        let span = ("[A-Za-z0-9_✓▸▾/ .-]{0,20}", arb_tui_style())
            .prop_map(|(text, style)| TuiSpan::styled(text, style));
        collection::vec(span, 0..5).prop_map(TuiLine::from_spans)
    }

    #[test]
    fn shortcuts_outside_filter_mode_and_text_in_filter_mode() {
        assert_eq!(
            key_from_event(&press(KeyCode::Char(' ')), TuiInputMode::Navigate),
            Key::Space
        );
        assert_eq!(
            key_from_event(&press(KeyCode::Char('a')), TuiInputMode::Navigate),
            Key::SelectAll
        );
        assert_eq!(
            key_from_event(&press(KeyCode::Char('n')), TuiInputMode::Navigate),
            Key::SelectNone
        );
        assert_eq!(
            key_from_event(&press(KeyCode::Char('/')), TuiInputMode::Navigate),
            Key::Filter
        );
        assert_eq!(
            key_from_event(&press(KeyCode::Char('q')), TuiInputMode::Navigate),
            Key::Quit
        );
        assert_eq!(
            key_from_event(&press(KeyCode::Char('j')), TuiInputMode::Navigate),
            Key::Down
        );
        assert_eq!(
            key_from_event(&press(KeyCode::Enter), TuiInputMode::Navigate),
            Key::Enter
        );
        assert_eq!(
            key_from_event(&press(KeyCode::Char('a')), TuiInputMode::FilterText),
            Key::Char('a')
        );
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(key_from_event(&ctrl_c, TuiInputMode::FilterText), Key::Quit);
    }

    #[test]
    fn terminal_is_restored_once_after_a_result_and_after_an_error() {
        for failing in [false, true] {
            let restored = std::cell::Cell::new(0);
            let out = restoring(
                || restored.set(restored.get() + 1),
                || {
                    if failing {
                        Err(std::io::Error::other("terminal went away"))
                    } else {
                        Ok(SelectOutcome::Abort)
                    }
                },
            );
            assert_eq!(out.is_err(), failing);
            assert_eq!(restored.get(), 1, "failing: {failing}");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]

        #[test]
        fn layout_widths_respect_pane_thresholds_and_monotonic_modal_clamps(
            w1 in 0u16..400,
            w2 in 0u16..400,
            h in 0u16..200,
        ) {
            let tw = tree_width_for(w1, h);
            if w1 >= WIDE {
                prop_assert!(tw >= 40 && tw <= w1);
                prop_assert_eq!(tw, (w1 - SIDE_PANE).max(40));
            } else {
                prop_assert_eq!(tw, w1);
            }
            let c1 = confirm_inner_width_for(w1);
            let c2 = confirm_inner_width_for(w2);
            prop_assert!((28..=94).contains(&c1));
            if w1 <= w2 {
                prop_assert!(c1 <= c2);
            }
        }

        #[test]
        fn filter_mode_passes_every_printable_char_while_ctrl_c_always_quits(
            ch in any::<char>(),
            nav_mode in any::<bool>(),
        ) {
            let mode = if nav_mode {
                TuiInputMode::Navigate
            } else {
                TuiInputMode::FilterText
            };
            let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
            prop_assert_eq!(key_from_event(&ctrl_c, mode), Key::Quit);

            let plain = press(KeyCode::Char(ch));
            prop_assert_eq!(
                key_from_event(&plain, TuiInputMode::FilterText),
                Key::Char(ch)
            );
            if !matches!(ch, ' ' | 'a' | 'n' | '/' | 'q' | 'h' | 'j' | 'k' | 'l') {
                prop_assert_eq!(
                    key_from_event(&plain, TuiInputMode::Navigate),
                    Key::Char(ch)
                );
            }
        }

        #[test]
        fn span_char_counts_and_headless_frame_buffer_dimensions_hold(
            header in arb_tui_line(),
            leaf_lines in collection::vec(arb_tui_line(), 0..5),
            confirm in prop_option::of(collection::vec(arb_tui_line(), 1..3)),
            ratio in prop_option::of(-1.0f64..3.0),
            width in 40u16..96,
            height in 10u16..24,
        ) {
            for sp in &header.spans {
                prop_assert_eq!(sp.char_count(), sp.text.chars().count());
            }
            let items: Vec<TuiTreeNode> = leaf_lines
                .into_iter()
                .enumerate()
                .map(|(id, line)| TuiTreeNode {
                    id,
                    line,
                    children: Vec::new(),
                })
                .collect();
            let tabs = ratio.map(|_| TuiTabs {
                titles: vec!["Disk".into(), "Memory".into()],
                active: 1,
                hint: TuiLine::plain("? help"),
            });
            let gauges = ratio
                .map(|ratio| TuiGauge {
                    ratio,
                    text: "free 12GB".into(),
                    color: TuiColor::Green,
                })
                .into_iter()
                .collect();
            let view = TuiFrameView {
                tabs,
                gauges,
                header,
                items,
                details: vec![TuiLine::plain("detail")],
                footer: vec![TuiLine::plain("footer")],
                modal: confirm.map(|lines| TuiModal {
                    title: "confirm".into(),
                    color: TuiColor::Red,
                    lines,
                }),
            };
            let mut cursor = subject();
            let rendered = render_buffer(&mut cursor, width, height, view);
            let rows: Vec<&str> = rendered.split('\n').collect();
            prop_assert_eq!(rows.len(), height as usize);
            prop_assert_eq!(rows[0].contains("Memory"), ratio.is_some());
            prop_assert_eq!(rows[1].contains("free 12GB"), ratio.is_some());
        }
    }
}
