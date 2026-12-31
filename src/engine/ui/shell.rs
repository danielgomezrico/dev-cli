use std::sync::Arc;
use std::time::{Duration, Instant};

use super::memory_pick::MemoryPick;
use super::picks::DiskPick;
use super::switch_pick::SwitchPick;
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

    pub fn is_busy(&self) -> bool {
        self.job.is_some() || self.screens.iter().any(|s| s.is_busy())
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
            hint: keys_row(&[("⇥", "tab"), ("r", "rescan"), ("?", "help")]),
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

#[cfg(test)]
mod tests {
    use std::sync::{Condvar, Mutex};

    use super::*;
    use crate::engine::ram::item::{Kind, RamItem, Status};
    use crate::engine::ram::mothers::item_mother;
    use crate::engine::safety::SafetyCtx;
    use crate::engine::tree::SelectionTree;
    use crate::engine::ui::work::{Applied, ResultRow, Say, SwitchItem};
    use crate::wrappers::test_support::prop::*;

    #[derive(Default)]
    struct FakeBackend {
        gate: Mutex<bool>,
        opened: Condvar,
        dies: bool,
        freed: Mutex<Vec<String>>,
    }

    impl FakeBackend {
        fn open_gate(&self) {
            *self.gate.lock().unwrap() = true;
            self.opened.notify_all();
        }

        fn wait_at_gate(&self) {
            let gate = self.gate.lock().unwrap();
            drop(self.opened.wait_while(gate, |open| !*open).unwrap());
        }
    }

    impl Backend for FakeBackend {
        fn health(&self) -> Health {
            Health::default()
        }

        fn scan_disk(&self, _say: Say<'_>) -> Result<(SelectionTree, SafetyCtx), String> {
            Err("no disk here".into())
        }

        fn free_disk(
            &self,
            _tree: &SelectionTree,
            _safety: SafetyCtx,
            _say: Say<'_>,
        ) -> Result<Applied, String> {
            Err("no disk here".into())
        }

        fn scan_memory(&self) -> Result<Vec<RamItem>, String> {
            assert!(!self.dies, "the scan dies");
            Ok(vec![
                item_mother("safe", Kind::Orphan, Status::Safe),
                item_mother("ask", Kind::Orphan, Status::Ask),
                item_mother("blocked", Kind::Orphan, Status::Blocked),
            ])
        }

        fn free_memory(&self, ids: &[String]) -> Result<Applied, String> {
            self.wait_at_gate();
            self.freed.lock().unwrap().extend(ids.iter().cloned());
            let row = |id: &String| ResultRow {
                ok: id != "ask",
                what: id.clone(),
                note: "note".into(),
                bytes: 1 << 20,
            };
            Ok(Applied {
                rows: ids.iter().map(row).collect(),
                notes: Vec::new(),
            })
        }

        fn switches(&self) -> Result<Vec<SwitchItem>, String> {
            Ok(Vec::new())
        }

        fn flip(&self, _item: &SwitchItem) -> Result<Applied, String> {
            Err("nothing to switch".into())
        }
    }

    fn subject(backend: &Arc<FakeBackend>) -> Shell {
        Shell::new(backend.clone())
    }

    fn settled(backend: &Arc<FakeBackend>) -> Shell {
        let mut shell = subject(backend);
        settle(&mut shell);
        shell
    }

    fn settle(shell: &mut Shell) -> Flow {
        let started = Instant::now();
        loop {
            let flow = shell.on_tick();
            if flow == Flow::Abort || !shell.is_busy() {
                return flow;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "still busy");
            std::thread::yield_now();
        }
    }

    fn on_memory(backend: &Arc<FakeBackend>) -> Shell {
        let mut shell = settled(backend);
        shell.on_key(Key::Char('2'));
        settle(&mut shell);
        shell
    }

    #[test]
    fn leaving_waits_for_the_running_work_and_then_reports_it() {
        let backend = Arc::new(FakeBackend::default());
        let mut shell = on_memory(&backend);
        shell.on_key(Key::SelectAll);
        shell.on_key(Key::Enter);
        assert_eq!(shell.on_key(Key::Char('y')), Flow::Continue);
        assert_eq!(shell.on_key(Key::Quit), Flow::Continue);
        assert_eq!(shell.on_tick(), Flow::Continue);
        assert!(shell.render(100, 30).contains("Work is still running"));
        backend.open_gate();
        assert_eq!(settle(&mut shell), Flow::Abort);
        assert_eq!(*backend.freed.lock().unwrap(), ["safe", "ask"]);
        let report = shell.report();
        assert_eq!(report[0], "Memory: 1 done, 1.00 MB, 1 kept");
        assert_eq!(report[1], "  kept ask: note");
    }

    #[test]
    fn leaving_during_a_scan_or_from_the_help_is_immediate() {
        let mut shell = subject(&Arc::new(FakeBackend::default()));
        assert!(shell.is_busy());
        assert_eq!(shell.on_key(Key::Char('?')), Flow::Continue);
        assert_eq!(shell.on_key(Key::Quit), Flow::Abort);
        assert!(shell.report().is_empty());
    }

    #[test]
    fn a_failed_scan_is_shown_and_a_dead_worker_ends_the_screen_with_a_reason() {
        let mut shell = settled(&Arc::new(FakeBackend::default()));
        assert!(shell.render(100, 30).contains("no disk here"));
        let dying = Arc::new(FakeBackend {
            dies: true,
            ..FakeBackend::default()
        });
        let mut shell = settled(&dying);
        shell.on_key(Key::Char('2'));
        assert_eq!(settle(&mut shell), Flow::Abort);
        assert!(shell.failure.unwrap().contains("Memory"));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        #[test]
        fn no_order_of_keys_frees_a_blocked_item_or_frees_without_a_yes(
            keys in collection::vec(
                prop_sample::select(vec![
                    Key::Char('1'), Key::Char('2'), Key::Char('3'), Key::Tab, Key::BackTab,
                    Key::Char('?'), Key::Char('r'), Key::Space, Key::SelectAll, Key::SelectNone,
                    Key::Enter, Key::Esc, Key::Filter, Key::Char('y'),
                ]),
                0..30,
            ),
        ) {
            let backend = Arc::new(FakeBackend::default());
            backend.open_gate();
            let mut shell = settled(&backend);
            for key in keys {
                let before = backend.freed.lock().unwrap().len();
                let screen = shell.render(100, 30);
                let asked = screen.contains("confirm:");
                if shell.on_key(key) == Flow::Abort || settle(&mut shell) == Flow::Abort {
                    break;
                }
                let freed = backend.freed.lock().unwrap().clone();
                prop_assert!(freed.len() == before || asked);
                prop_assert!(!freed.contains(&"blocked".to_string()));
            }
        }
    }
}
