use std::sync::Arc;
use std::time::{Duration, Instant};

use super::picks::{DiskPick, MemoryPick, SwitchPick};
use super::tab::{summary, Screen, Tab, Tick};
use super::tween::{Tween, EASE};
use super::work::{Backend, Event, Health, Job, Polled};
use crate::engine::disk::Level;
use crate::engine::fs_size::human_size;
use crate::engine::router::Router;
use crate::engine::tree_ui_confirm::keys_row;
use crate::wrappers::parallel;
use crate::wrappers::proc_table::Pressure;
use crate::wrappers::tui::{
    render_buffer, Flow, Key, TuiApp, TuiColor, TuiCursor, TuiFrameView, TuiGauge, TuiInputMode,
    TuiLine, TuiModal, TuiStyle, TuiTabs, FRAME,
};

const HEALTH_EVERY: Duration = Duration::from_secs(5);
const BAR: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Tabs,
    Help,
    Leaving,
}

pub struct Shell {
    backend: Arc<dyn Backend>,
    screens: Vec<Box<dyn Screen>>,
    active: usize,
    router: Router<Page>,
    health: Health,
    asked: Instant,
    job: Option<Job<Health>>,
    disk_used: Tween,
    memory_used: Tween,
    pub failure: Option<String>,
}

impl Shell {
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        let mut shell = Self {
            screens: vec![
                Box::new(Tab::<DiskPick>::new(Arc::clone(&backend))),
                Box::new(Tab::<MemoryPick>::new(Arc::clone(&backend))),
                Box::new(Tab::<SwitchPick>::new(Arc::clone(&backend))),
            ],
            backend,
            active: 0,
            router: Router::new(Page::Tabs),
            health: Health::default(),
            asked: Instant::now(),
            job: None,
            disk_used: Tween::new(0, EASE),
            memory_used: Tween::new(0, EASE),
            failure: None,
        };
        shell.ask_health();
        shell.screens[0].show();
        shell
    }

    fn ask_health(&mut self) {
        let (outbox, job) = Job::new();
        let backend = Arc::clone(&self.backend);
        parallel::spawn(move || {
            let _ = outbox.send(Event::Finished(backend.health()));
        });
        self.asked = Instant::now();
        self.job = Some(job);
    }

    fn take_health(&mut self) {
        let Some(job) = &mut self.job else {
            if self.asked.elapsed() > HEALTH_EVERY {
                self.ask_health();
            }
            return;
        };
        match job.poll() {
            Polled::Running => return,
            Polled::Lost => {}
            Polled::Finished(health) => {
                let now = Instant::now();
                let used = |total: u64, free: u64| total.saturating_sub(free);
                if let Some(v) = &health.volume {
                    self.disk_used.retarget(used(v.total, v.free), now);
                }
                let m = health.memory;
                self.memory_used.retarget(used(m.total, m.available), now);
                self.health = health;
            }
        }
        self.job = None;
    }

    fn go(&mut self, to: usize) {
        self.active = to % self.screens.len();
        self.screens[self.active].show();
    }

    fn is_applying(&self) -> bool {
        self.screens.iter().any(|s| s.is_applying())
    }

    fn leave(&mut self) -> Flow {
        if self.is_applying() {
            self.router.replace(Page::Leaving);
            return Flow::Continue;
        }
        Flow::Abort
    }

    fn gauges(&self) -> Vec<TuiGauge> {
        let now = Instant::now();
        let gauge = |name: &str, used: u64, total: u64, color: TuiColor| TuiGauge {
            ratio: used as f64 / total.max(1) as f64,
            text: format!("{name} {} free", human_size(total.saturating_sub(used))),
            color,
        };
        let mut out = Vec::new();
        if let Some(v) = &self.health.volume {
            let color = match v.level {
                Level::Ok => TuiColor::Green,
                Level::Warn => TuiColor::Yellow,
                Level::Critical => TuiColor::Red,
            };
            out.push(gauge("disk", self.disk_used.value(now), v.total, color));
        }
        let m = self.health.memory;
        if m.total > 0 {
            let color = match m.pressure {
                Pressure::Ok => TuiColor::Green,
                Pressure::Warn => TuiColor::Yellow,
                Pressure::Critical => TuiColor::Red,
            };
            out.push(gauge("memory", self.memory_used.value(now), m.total, color));
        }
        out
    }

    pub fn report(&self) -> Vec<String> {
        self.screens
            .iter()
            .flat_map(|s| s.history().iter().map(move |a| (s.title(), a)))
            .flat_map(|(title, applied)| {
                let failed = applied.rows.iter().filter(|r| !r.ok);
                std::iter::once(format!("{title}: {}", summary(applied)))
                    .chain(failed.map(|r| format!("  kept {}: {}", r.what, r.note)))
                    .chain(applied.notes.iter().map(|n| format!("  {n}")))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    pub fn render(&mut self, width: u16, height: u16) -> String {
        let (view, cursor) = self.view(width, height);
        render_buffer(cursor, width, height, view)
    }
}

fn help() -> TuiModal {
    let rows: [&[(&str, &str)]; 5] = [
        &[("⇥", "next tab"), ("1 2 3", "open a tab")],
        &[("↑↓ jk", "move"), ("←→ hl", "fold")],
        &[("␣", "toggle"), ("a", "all"), ("n", "none")],
        &[("/", "filter"), ("r", "rescan")],
        &[("⏎", "review, then y to do it"), ("q", "quit")],
    ];
    let mut lines: Vec<TuiLine> = rows.iter().map(|r| keys_row(r)).collect();
    lines.push(TuiLine::default());
    lines.push(TuiLine::styled(
        " Nothing is deleted, ended or switched before you say yes.",
        TuiStyle::new().dim(),
    ));
    TuiModal {
        title: "keys".into(),
        color: TuiColor::Cyan,
        lines,
    }
}

fn leaving() -> TuiModal {
    TuiModal {
        title: "leaving".into(),
        color: TuiColor::Yellow,
        lines: vec![TuiLine::plain(
            " Work is still running. dev closes when it is done.",
        )],
    }
}

impl TuiApp for Shell {
    fn view(&mut self, width: u16, height: u16) -> (TuiFrameView, &mut TuiCursor) {
        let tabs = TuiTabs {
            titles: self
                .screens
                .iter()
                .enumerate()
                .map(|(i, s)| format!("{} {}", i + 1, s.title()))
                .collect(),
            active: self.active,
        };
        let gauges = self.gauges();
        let page = *self.router.current();
        let (mut view, cursor) = self.screens[self.active].view(width, height.saturating_sub(BAR));
        view.tabs = Some(tabs);
        view.gauges = gauges;
        match page {
            Page::Tabs => {}
            Page::Help => view.modal = Some(help()),
            Page::Leaving => view.modal = Some(leaving()),
        }
        (view, cursor)
    }

    fn on_key(&mut self, key: Key) -> Flow {
        match self.router.current() {
            Page::Leaving => return Flow::Continue,
            Page::Help if key == Key::Quit => return self.leave(),
            Page::Help => {
                self.router.back();
                return Flow::Continue;
            }
            Page::Tabs => {}
        }
        if self.input_mode() == TuiInputMode::Navigate {
            let count = self.screens.len();
            match key {
                Key::Tab => self.go(self.active + 1),
                Key::BackTab => self.go(self.active + count - 1),
                Key::Char('?') => self.router.go(Page::Help),
                Key::Char(c @ '1'..='3') => self.go(c as usize - '1' as usize),
                _ => return self.forward(key),
            }
            return Flow::Continue;
        }
        self.forward(key)
    }

    fn on_tick(&mut self) -> Flow {
        self.take_health();
        let mut applied = false;
        for screen in &mut self.screens {
            match screen.tick() {
                Tick::Same => {}
                Tick::Applied => applied = true,
                Tick::Lost => {
                    self.failure = Some(format!("the work of the tab {} stopped", screen.title()));
                    return Flow::Abort;
                }
            }
        }
        if applied {
            self.ask_health();
        }
        if *self.router.current() == Page::Leaving && !self.is_applying() {
            return Flow::Abort;
        }
        Flow::Continue
    }

    fn input_mode(&self) -> TuiInputMode {
        self.screens[self.active].input_mode()
    }

    fn wait(&self) -> Duration {
        let now = Instant::now();
        if self.disk_used.running(now) || self.memory_used.running(now) {
            return FRAME;
        }
        self.screens[self.active].wait()
    }
}

impl Shell {
    fn forward(&mut self, key: Key) -> Flow {
        match self.screens[self.active].on_key(key) {
            Flow::Abort => self.leave(),
            other => other,
        }
    }
}
