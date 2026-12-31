use crate::engine::fs_size::human_size;
use crate::engine::text_ui::truncate;
use crate::wrappers::tui::{Key, TuiColor, TuiCursor, TuiLine, TuiSpan, TuiStyle, TuiTreeNode};

const PAGE: usize = 10;
const SIZE_COL: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    On,
    Off,
    Locked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub key: String,
    pub label: String,
    pub note: String,
    pub bytes: Option<u64>,
    pub mark: Mark,
    pub details: Vec<TuiLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub title: String,
    pub entries: Vec<Choice>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sum {
    pub entries: usize,
    pub bytes: u64,
}

impl Sum {
    fn of<'a>(entries: impl Iterator<Item = &'a Choice>) -> Self {
        entries.fold(Self::default(), |sum, e| Self {
            entries: sum.entries + 1,
            bytes: sum.bytes.saturating_add(e.bytes.unwrap_or(0)),
        })
    }
}

#[derive(Default)]
pub struct Checklist {
    sections: Vec<Section>,
    pub cursor: TuiCursor,
    pub filter: String,
}

impl Checklist {
    pub fn new(sections: Vec<Section>) -> Self {
        let sections: Vec<Section> = sections
            .into_iter()
            .filter(|s| !s.entries.is_empty())
            .collect();
        let mut cursor = TuiCursor::new();
        for id in 0..sections.len() {
            cursor.open(vec![id]);
        }
        if !sections.is_empty() {
            cursor.select(vec![0]);
        }
        Self {
            sections,
            cursor,
            filter: String::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    fn entries(&self) -> impl Iterator<Item = &Choice> {
        self.sections.iter().flat_map(|s| s.entries.iter())
    }

    pub fn chosen(&self) -> Vec<&Choice> {
        self.entries().filter(|e| e.mark == Mark::On).collect()
    }

    pub fn chosen_sum(&self) -> Sum {
        Sum::of(self.chosen().into_iter())
    }

    pub fn total(&self) -> Sum {
        Sum::of(self.entries())
    }

    fn focused_id(&self) -> Option<usize> {
        self.cursor.selected_leaf()
    }

    fn focused_section(&self) -> Option<&Section> {
        self.sections.get(self.focused_id()?)
    }

    pub fn focused(&self) -> Option<&Choice> {
        let at = self.focused_id()?.checked_sub(self.sections.len())?;
        self.entries().nth(at)
    }

    pub fn toggle_focused(&mut self) {
        let Some(id) = self.focused_id() else {
            return;
        };
        let count = self.sections.len();
        if let Some(section) = self.sections.get_mut(id) {
            let on = section.entries.iter().any(|e| e.mark == Mark::Off);
            mark_all(section.entries.iter_mut(), on);
        } else if let Some(entry) = self
            .sections
            .iter_mut()
            .flat_map(|s| s.entries.iter_mut())
            .nth(id - count)
        {
            let on = entry.mark == Mark::Off;
            mark_all(std::iter::once(entry), on);
        }
    }

    pub fn set_all(&mut self, on: bool) {
        mark_all(
            self.sections.iter_mut().flat_map(|s| s.entries.iter_mut()),
            on,
        );
    }

    pub fn navigate(&mut self, key: Key) {
        match key {
            Key::Up => self.cursor.key_up(),
            Key::Down => self.cursor.key_down(),
            Key::Left => self.cursor.key_left(),
            Key::Right => self.cursor.key_right(),
            Key::PageUp => (0..PAGE).for_each(|_| self.cursor.key_up()),
            Key::PageDown => (0..PAGE).for_each(|_| self.cursor.key_down()),
            Key::Home => self.cursor.select_first(),
            Key::End => self.cursor.select_last(),
            _ => {}
        }
    }

    pub fn details(&self) -> Vec<TuiLine> {
        if let Some(entry) = self.focused() {
            return entry.details.clone();
        }
        let Some(section) = self.focused_section() else {
            return vec![TuiLine::styled("nothing focused", TuiStyle::new().dim())];
        };
        let all = Sum::of(section.entries.iter());
        vec![
            TuiLine::styled(section.title.clone(), TuiStyle::new().bold()),
            TuiLine::plain(size_of(all)),
        ]
    }

    pub fn nodes(&self, width: usize) -> Vec<TuiTreeNode> {
        let wanted = self.filter.to_lowercase();
        let mut next = self.sections.len();
        let mut out = Vec::new();
        for (id, section) in self.sections.iter().enumerate() {
            let mut children = Vec::new();
            for entry in &section.entries {
                if matches(section, entry, &wanted) {
                    children.push(TuiTreeNode {
                        id: next,
                        line: entry_line(entry, width),
                        children: Vec::new(),
                    });
                }
                next += 1;
            }
            if !children.is_empty() {
                out.push(TuiTreeNode {
                    id,
                    line: section_line(section, width),
                    children,
                });
            }
        }
        out
    }
}

fn size_of(sum: Sum) -> String {
    let entries = count(sum.entries, "entry", "entries");
    if sum.bytes == 0 {
        return entries;
    }
    format!("{entries}, {}", human_size(sum.bytes))
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn mark_all<'a>(entries: impl Iterator<Item = &'a mut Choice>, on: bool) {
    let mark = if on { Mark::On } else { Mark::Off };
    entries
        .filter(|e| e.mark != Mark::Locked)
        .for_each(|e| e.mark = mark);
}

fn matches(section: &Section, entry: &Choice, wanted: &str) -> bool {
    wanted.is_empty()
        || [&section.title, &entry.label, &entry.note]
            .iter()
            .any(|text| text.to_lowercase().contains(wanted))
}

fn section_line(section: &Section, width: usize) -> TuiLine {
    let open: Vec<&Choice> = section
        .entries
        .iter()
        .filter(|e| e.mark != Mark::Locked)
        .collect();
    let on = open.iter().filter(|e| e.mark == Mark::On).count();
    let (mark, style) = match on {
        0 if open.is_empty() => ("[-]", TuiStyle::new().dim()),
        0 => ("[ ]", TuiStyle::new().dim()),
        n if n == open.len() => ("[x]", TuiStyle::new().fg(TuiColor::Green)),
        _ => ("[~]", TuiStyle::new().fg(TuiColor::Yellow)),
    };
    let sum = Sum::of(section.entries.iter());
    row(
        TuiSpan::styled(mark, style),
        TuiSpan::styled(section.title.clone(), TuiStyle::new().bold()),
        &format!("{on} of {}", section.entries.len()),
        &if sum.bytes == 0 {
            String::new()
        } else {
            human_size(sum.bytes)
        },
        width.saturating_sub(4),
    )
}

fn entry_line(entry: &Choice, width: usize) -> TuiLine {
    let (mark, style, text) = match entry.mark {
        Mark::On => ("[x]", TuiStyle::new().fg(TuiColor::Green), TuiStyle::new()),
        Mark::Off => ("[ ]", TuiStyle::new().dim(), TuiStyle::new()),
        Mark::Locked => (
            "[-]",
            TuiStyle::new().fg(TuiColor::Red).dim(),
            TuiStyle::new().dim(),
        ),
    };
    row(
        TuiSpan::styled(mark, style),
        TuiSpan::styled(entry.label.clone(), text),
        &entry.note,
        &entry.bytes.map_or_else(String::new, human_size),
        width.saturating_sub(6),
    )
}

fn row(mark: TuiSpan, label: TuiSpan, note: &str, size: &str, width: usize) -> TuiLine {
    let room = width.saturating_sub(mark.char_count() + SIZE_COL + 4);
    let name = truncate(&label.text, (room * 3 / 5).max(8));
    let note = truncate(note, room.saturating_sub(name.chars().count() + 2).max(1));
    let used = name.chars().count() + note.chars().count() + 2;
    TuiLine::from_spans(vec![
        mark,
        TuiSpan::raw(" "),
        TuiSpan::styled(name, label.style),
        TuiSpan::raw("  "),
        TuiSpan::styled(note, TuiStyle::new().dim()),
        TuiSpan::raw(" ".repeat(room.saturating_sub(used) + 1)),
        TuiSpan::styled(
            format!("{size:>SIZE_COL$}"),
            TuiStyle::new().fg(TuiColor::Cyan),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn entry(key: &str, mark: Mark, bytes: u64) -> Choice {
        Choice {
            key: key.into(),
            label: format!("program {key}"),
            note: "idle for 5h".into(),
            bytes: Some(bytes),
            mark,
            details: vec![TuiLine::plain(format!("about {key}"))],
        }
    }

    fn subject(marks: &[Vec<Mark>]) -> Checklist {
        let sections = marks
            .iter()
            .enumerate()
            .map(|(s, marks)| Section {
                title: format!("kind {s}"),
                entries: marks
                    .iter()
                    .enumerate()
                    .map(|(e, mark)| entry(&format!("{s}-{e}"), *mark, 1024))
                    .collect(),
            })
            .collect();
        Checklist::new(sections)
    }

    fn text(list: &Checklist) -> String {
        let line = |l: &TuiLine| l.spans.iter().map(|s| s.text.as_str()).collect::<String>();
        list.nodes(80)
            .iter()
            .flat_map(|n| {
                std::iter::once(line(&n.line)).chain(n.children.iter().map(|c| line(&c.line)))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn keys(list: &Checklist) -> Vec<String> {
        list.chosen().iter().map(|e| e.key.clone()).collect()
    }

    #[test]
    fn toggles_one_entry_or_a_whole_section_and_never_a_locked_one() {
        let mut list = subject(&[vec![Mark::On, Mark::Locked], vec![], vec![Mark::Off]]);
        assert_eq!(keys(&list), ["0-0"]);
        list.cursor.select(vec![0, 3]);
        assert_eq!(list.focused().unwrap().key, "0-1");
        list.toggle_focused();
        assert_eq!(keys(&list), ["0-0"]);
        list.cursor.select(vec![1]);
        list.toggle_focused();
        assert_eq!(keys(&list), ["0-0", "2-0"]);
        assert_eq!(list.chosen_sum().bytes, 2048);
        assert!(text(&list).contains("[-] program 0-1"), "{}", text(&list));
        list.filter = "2-0".into();
        assert!(!text(&list).contains("program 0-0"), "{}", text(&list));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn a_locked_entry_is_never_chosen_by_any_order_of_keys(
            marks in collection::vec(
                collection::vec(
                    prop_sample::select(vec![Mark::On, Mark::Off, Mark::Locked]),
                    0..5,
                ),
                0..4,
            ),
            steps in collection::vec((0usize..4, 0usize..24), 0..30),
        ) {
            let mut list = subject(&marks);
            let locked: Vec<String> = list
                .entries()
                .filter(|e| e.mark == Mark::Locked)
                .map(|e| e.key.clone())
                .collect();
            let count = list.total().entries;
            for (step, id) in steps {
                match step {
                    0 => list.set_all(true),
                    1 => list.set_all(false),
                    2 => list.cursor.select(vec![id]),
                    _ => list.toggle_focused(),
                }
                prop_assert!(keys(&list).iter().all(|k| !locked.contains(k)));
                prop_assert_eq!(list.total().entries, count);
            }
        }
    }
}
