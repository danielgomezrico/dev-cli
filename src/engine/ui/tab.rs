use std::sync::Arc;
use std::time::Instant;

use super::picks::Pick;
use super::work::{Applied, Backend, Event, Job, Polled, Step};
use crate::engine::free_disk_space_service::elapsed_text;
use crate::engine::fs_size::human_size;
use crate::engine::tree_ui_confirm::keys_row;
use crate::wrappers::parallel;
use crate::wrappers::tui::{
    Flow, Key, TuiColor, TuiCursor, TuiFrameView, TuiInputMode, TuiLine, TuiSpan, TuiStyle,
    TuiTreeNode, FRAME, IDLE, SPIN,
};

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    Same,
    Applied,
    Lost,
}

pub trait Screen {
    fn title(&self) -> &'static str;
    fn show(&mut self);
    fn tick(&mut self) -> Tick;
    fn view(&mut self, width: u16, height: u16) -> (TuiFrameView, &mut TuiCursor);
    fn on_key(&mut self, key: Key) -> Flow;
    fn input_mode(&self) -> TuiInputMode;
    fn wait(&self) -> std::time::Duration;
    fn is_applying(&self) -> bool;
    fn is_busy(&self) -> bool;
    fn history(&self) -> &[Applied];
}

enum Stage<P> {
    Idle,
    Scanning(Job<Result<P, String>>),
    Picking(P),
    Applying(Job<Result<Applied, String>>),
    Done(Applied),
    Failed(String),
}

pub struct Tab<P: Pick> {
    backend: Arc<dyn Backend>,
    stage: Stage<P>,
    cursor: TuiCursor,
    scanned: Instant,
    notice: Option<String>,
    history: Vec<Applied>,
}

fn start<T: Send + 'static>(
    backend: &Arc<dyn Backend>,
    work: impl FnOnce(&dyn Backend, super::work::Say<'_>) -> T + Send + 'static,
) -> Job<T> {
    let (outbox, job) = Job::new();
    let backend = Arc::clone(backend);
    parallel::spawn(move || {
        let shared = std::sync::Mutex::new(outbox);
        let send = |event| {
            if let Ok(outbox) = shared.lock() {
                let _ = outbox.send(event);
            }
        };
        let out = work(backend.as_ref(), &|step| send(Event::Said(step)));
        send(Event::Finished(out));
    });
    job
}

impl<P: Pick> Tab<P> {
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            stage: Stage::Idle,
            cursor: TuiCursor::new(),
            scanned: Instant::now(),
            notice: None,
            history: Vec::new(),
        }
    }

    fn rescan(&mut self) {
        self.stage = Stage::Scanning(start(&self.backend, |backend, say| P::scan(backend, say)));
    }

    fn is_old(&self) -> bool {
        P::FRESH.is_some_and(|limit| self.scanned.elapsed() > limit)
    }

    fn apply(&mut self) {
        let Stage::Picking(pick) = &self.stage else {
            return;
        };
        if self.is_old() {
            self.notice = Some("The list was old, so nothing was touched: check it again.".into());
            self.rescan();
            return;
        }
        let order = pick.order();
        self.notice = None;
        self.stage = Stage::Applying(start(&self.backend, |backend, say| {
            P::apply(order, backend, say)
        }));
    }

    fn working(&self, what: &str, steps: &[Step], started: Instant) -> TuiFrameView {
        let spent = started.elapsed();
        let frame = (spent.as_millis() / SPIN.as_millis()) as usize % SPINNER.len();
        let items = steps
            .iter()
            .enumerate()
            .map(|(id, step)| node(id, step_line(step, SPINNER[frame])))
            .collect();
        plain(
            TuiLine::from_spans(vec![
                TuiSpan::styled(
                    format!(" {} ", SPINNER[frame]),
                    TuiStyle::new().fg(TuiColor::Cyan),
                ),
                TuiSpan::styled(format!("{what}… "), TuiStyle::new().bold()),
                TuiSpan::styled(format!("{} ", elapsed_text(spent)), TuiStyle::new().dim()),
            ]),
            items,
            Vec::new(),
        )
    }
}

fn node(id: usize, line: TuiLine) -> TuiTreeNode {
    TuiTreeNode {
        id,
        line,
        children: Vec::new(),
    }
}

fn plain(header: TuiLine, items: Vec<TuiTreeNode>, details: Vec<TuiLine>) -> TuiFrameView {
    TuiFrameView {
        tabs: None,
        gauges: Vec::new(),
        header,
        items,
        details,
        footer: vec![TuiLine::default(), keys_row(&[("q", "quit")])],
        modal: None,
    }
}

fn step_line(step: &Step, spinner: &str) -> TuiLine {
    let (mark, style) = if step.done {
        ("✓", TuiStyle::new().fg(TuiColor::Green))
    } else {
        (spinner, TuiStyle::new().fg(TuiColor::Cyan))
    };
    TuiLine::from_spans(vec![
        TuiSpan::styled(format!("{mark} "), style),
        TuiSpan::raw(format!("{:<18}", step.label)),
        TuiSpan::styled(step.text.clone(), TuiStyle::new().dim()),
    ])
}

pub fn summary(applied: &Applied) -> String {
    let done = applied.rows.len() - applied.failed();
    let mut text = format!("{done} done, {}", human_size(applied.bytes()));
    if applied.failed() > 0 {
        text.push_str(&format!(", {} kept", applied.failed()));
    }
    text
}

fn done_view(applied: &Applied) -> TuiFrameView {
    let mut rows: Vec<_> = applied.rows.iter().collect();
    rows.sort_by_key(|r| (r.ok, std::cmp::Reverse(r.bytes)));
    let items = rows
        .iter()
        .enumerate()
        .map(|(id, r)| {
            let (mark, color) = if r.ok {
                ("✓", TuiColor::Green)
            } else {
                ("✗", TuiColor::Red)
            };
            node(
                id,
                TuiLine::from_spans(vec![
                    TuiSpan::styled(format!("{mark} "), TuiStyle::new().fg(color)),
                    TuiSpan::styled(
                        format!("{:>10}  ", human_size(r.bytes)),
                        TuiStyle::new().fg(TuiColor::Cyan),
                    ),
                    TuiSpan::raw(r.what.clone()),
                    TuiSpan::styled(format!("  {}", r.note), TuiStyle::new().dim()),
                ]),
            )
        })
        .collect();
    let details = applied.notes.iter().map(|n| TuiLine::plain(n.clone()));
    let (mark, color) = if applied.failed() > 0 {
        ("!", TuiColor::Yellow)
    } else {
        ("✓", TuiColor::Green)
    };
    plain(
        TuiLine::styled(
            format!(" {mark} {} ", summary(applied)),
            TuiStyle::new().fg(color).bold(),
        ),
        items,
        details.collect(),
    )
}

fn message(title: &str, color: TuiColor, text: &str) -> TuiFrameView {
    plain(
        TuiLine::styled(format!(" {title} "), TuiStyle::new().fg(color).bold()),
        vec![node(0, TuiLine::plain(text))],
        vec![TuiLine::plain(text)],
    )
}

impl<P: Pick> Screen for Tab<P> {
    fn title(&self) -> &'static str {
        P::TITLE
    }

    fn show(&mut self) {
        if matches!(self.stage, Stage::Idle) {
            self.rescan();
        }
    }

    fn tick(&mut self) -> Tick {
        match &mut self.stage {
            Stage::Scanning(job) => match job.poll() {
                Polled::Running => Tick::Same,
                Polled::Lost => Tick::Lost,
                Polled::Finished(found) => {
                    self.scanned = Instant::now();
                    self.stage = found.map_or_else(Stage::Failed, Stage::Picking);
                    Tick::Same
                }
            },
            Stage::Applying(job) => match job.poll() {
                Polled::Running => Tick::Same,
                Polled::Lost => Tick::Lost,
                Polled::Finished(Ok(applied)) => {
                    self.history.push(applied.clone());
                    self.cursor = TuiCursor::new();
                    self.stage = Stage::Done(applied);
                    Tick::Applied
                }
                Polled::Finished(Err(why)) => {
                    self.stage = Stage::Failed(why);
                    Tick::Applied
                }
            },
            _ => Tick::Same,
        }
    }

    fn view(&mut self, width: u16, height: u16) -> (TuiFrameView, &mut TuiCursor) {
        let view = match &self.stage {
            Stage::Idle => message("waiting", TuiColor::Cyan, ""),
            Stage::Scanning(job) => self.working(P::SCANNING, &job.steps, job.started),
            Stage::Applying(job) => self.working(P::APPLYING, &job.steps, job.started),
            Stage::Done(applied) => done_view(applied),
            Stage::Failed(why) => message("could not finish", TuiColor::Red, why),
            Stage::Picking(pick) if pick.is_empty() => {
                message("✓ all clean", TuiColor::Green, "Nothing to show here.")
            }
            Stage::Picking(_) => {
                let notice = self.notice.clone();
                let Stage::Picking(pick) = &mut self.stage else {
                    unreachable!()
                };
                let mut view = pick.view(width, height);
                if let (Some(text), Some(first)) = (notice, view.footer.first_mut()) {
                    *first =
                        TuiLine::styled(format!(" {text}"), TuiStyle::new().fg(TuiColor::Yellow));
                }
                return (view, pick.cursor());
            }
        };
        (view, &mut self.cursor)
    }

    fn on_key(&mut self, key: Key) -> Flow {
        if let Stage::Picking(pick) = &mut self.stage {
            let typing = pick.input_mode() == TuiInputMode::FilterText;
            if !pick.is_empty() && (typing || key != Key::Char('r')) {
                self.notice = None;
                return match pick.on_key(key) {
                    Flow::Confirm => {
                        self.apply();
                        Flow::Continue
                    }
                    other => other,
                };
            }
        }
        match (&self.stage, key) {
            (_, Key::Quit) => return Flow::Abort,
            (Stage::Scanning(_) | Stage::Picking(_), Key::Esc) => return Flow::Abort,
            (Stage::Scanning(_) | Stage::Applying(_), _) => {}
            (_, Key::Char('r') | Key::Enter | Key::Esc) => self.rescan(),
            (_, Key::Up) => self.cursor.key_up(),
            (_, Key::Down) => self.cursor.key_down(),
            _ => {}
        }
        Flow::Continue
    }

    fn input_mode(&self) -> TuiInputMode {
        match &self.stage {
            Stage::Picking(pick) => pick.input_mode(),
            _ => TuiInputMode::Navigate,
        }
    }

    fn wait(&self) -> std::time::Duration {
        match &self.stage {
            Stage::Scanning(_) | Stage::Applying(_) => SPIN,
            Stage::Picking(pick) if pick.animating() => FRAME,
            _ => IDLE,
        }
    }

    fn is_applying(&self) -> bool {
        matches!(self.stage, Stage::Applying(_))
    }

    fn is_busy(&self) -> bool {
        matches!(self.stage, Stage::Scanning(_) | Stage::Applying(_))
    }

    fn history(&self) -> &[Applied] {
        &self.history
    }
}
