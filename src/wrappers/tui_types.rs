#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectOutcome {
    Confirm,
    Abort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Confirm,
    Abort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Space,
    SelectAll,
    SelectNone,
    Filter,
    Enter,
    Esc,
    Quit,
    Backspace,
    Tab,
    BackTab,
    Char(char),
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiColor {
    Green,
    Yellow,
    Red,
    Blue,
    Cyan,
    Magenta,
    DarkGray,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TuiStyle {
    pub fg: Option<TuiColor>,
    pub bg: Option<TuiColor>,
    pub bold: bool,
    pub dim: bool,
}

impl TuiStyle {
    pub const fn new() -> Self {
        Self {
            fg: None,
            bg: None,
            bold: false,
            dim: false,
        }
    }

    pub const fn fg(mut self, color: TuiColor) -> Self {
        self.fg = Some(color);
        self
    }

    pub const fn bg(mut self, color: TuiColor) -> Self {
        self.bg = Some(color);
        self
    }

    pub const fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub const fn dim(mut self) -> Self {
        self.dim = true;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiSpan {
    pub text: String,
    pub style: TuiStyle,
}

impl TuiSpan {
    pub fn raw(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: TuiStyle::new(),
        }
    }

    pub fn styled(text: impl Into<String>, style: TuiStyle) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }

    pub fn char_count(&self) -> usize {
        self.text.chars().count()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TuiLine {
    pub spans: Vec<TuiSpan>,
}

impl TuiLine {
    pub fn from_spans(spans: Vec<TuiSpan>) -> Self {
        Self { spans }
    }

    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            spans: vec![TuiSpan::raw(text)],
        }
    }

    pub fn styled(text: impl Into<String>, style: TuiStyle) -> Self {
        Self {
            spans: vec![TuiSpan::styled(text, style)],
        }
    }
}

#[derive(Debug, Clone)]
pub struct TuiTreeNode {
    pub id: usize,
    pub line: TuiLine,
    pub children: Vec<TuiTreeNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiTabs {
    pub titles: Vec<String>,
    pub active: usize,
    pub hint: TuiLine,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TuiGauge {
    pub ratio: f64,
    pub text: String,
    pub color: TuiColor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiModal {
    pub title: String,
    pub color: TuiColor,
    pub lines: Vec<TuiLine>,
}

pub struct TuiFrameView {
    pub tabs: Option<TuiTabs>,
    pub gauges: Vec<TuiGauge>,
    pub header: TuiLine,
    pub items: Vec<TuiTreeNode>,
    pub details: Vec<TuiLine>,
    pub footer: Vec<TuiLine>,
    pub modal: Option<TuiModal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiInputMode {
    Navigate,
    FilterText,
}
