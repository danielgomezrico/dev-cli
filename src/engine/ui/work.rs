use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::Instant;

use crate::engine::disk::Volume;
use crate::engine::ram::item::RamItem;
use crate::engine::ram::mcp::config::Tool;
use crate::engine::safety::SafetyCtx;
use crate::engine::tree::SelectionTree;
use crate::wrappers::proc_table::MemoryState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub label: String,
    pub text: String,
    pub done: bool,
}

impl Step {
    pub fn new(label: impl Into<String>, text: impl Into<String>, done: bool) -> Self {
        Self {
            label: label.into(),
            text: text.into(),
            done,
        }
    }
}

pub type Say<'a> = &'a (dyn Fn(Step) + Sync);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultRow {
    pub ok: bool,
    pub what: String,
    pub note: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    pub rows: Vec<ResultRow>,
    pub notes: Vec<String>,
}

impl Applied {
    pub fn bytes(&self) -> u64 {
        self.rows
            .iter()
            .filter(|r| r.ok)
            .fold(0, |sum, r| sum.saturating_add(r.bytes))
    }

    pub fn failed(&self) -> usize {
        self.rows.iter().filter(|r| !r.ok).count()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Health {
    pub volume: Option<Volume>,
    pub memory: MemoryState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchKind {
    Startup { sudo: Option<String> },
    Mcp { tool: Tool, copies: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchItem {
    pub name: String,
    pub kind: SwitchKind,
    pub on: bool,
    pub bytes: Option<u64>,
}

pub trait Backend: Send + Sync {
    fn health(&self) -> Health;
    fn scan_disk(&self, say: Say<'_>) -> Result<(SelectionTree, SafetyCtx), String>;
    fn free_disk(
        &self,
        tree: &SelectionTree,
        safety: SafetyCtx,
        say: Say<'_>,
    ) -> Result<Applied, String>;
    fn scan_memory(&self) -> Result<Vec<RamItem>, String>;
    fn free_memory(&self, ids: &[String]) -> Result<Applied, String>;
    fn switches(&self) -> Result<Vec<SwitchItem>, String>;
    fn flip(&self, item: &SwitchItem) -> Result<Applied, String>;
}

pub enum Event<T> {
    Said(Step),
    Finished(T),
}

pub enum Polled<T> {
    Running,
    Finished(T),
    Lost,
}

pub struct Job<T> {
    inbox: Receiver<Event<T>>,
    pub steps: Vec<Step>,
    pub started: Instant,
}

impl<T> Job<T> {
    pub fn new() -> (Sender<Event<T>>, Self) {
        let (outbox, inbox) = std::sync::mpsc::channel();
        let job = Self {
            inbox,
            steps: Vec::new(),
            started: Instant::now(),
        };
        (outbox, job)
    }

    fn note(&mut self, step: Step) {
        match self.steps.iter_mut().find(|s| s.label == step.label) {
            Some(known) => *known = step,
            None => self.steps.push(step),
        }
    }

    pub fn poll(&mut self) -> Polled<T> {
        loop {
            match self.inbox.try_recv() {
                Ok(Event::Said(step)) => self.note(step),
                Ok(Event::Finished(out)) => return Polled::Finished(out),
                Err(TryRecvError::Empty) => return Polled::Running,
                Err(TryRecvError::Disconnected) => return Polled::Lost,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn subject() -> (Sender<Event<u8>>, Job<u8>) {
        Job::new()
    }

    fn said_step(label: &str, text: &str, done: bool) -> Event<u8> {
        Event::Said(Step::new(label, text, done))
    }

    #[test]
    fn a_worker_that_dies_is_lost_and_not_running_for_ever() {
        let (outbox, mut job) = subject();
        assert!(matches!(job.poll(), Polled::Running));
        outbox.send(Event::Finished(7)).unwrap();
        assert!(matches!(job.poll(), Polled::Finished(7)));
        drop(outbox);
        assert!(matches!(job.poll(), Polled::Lost));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        #[test]
        fn each_label_keeps_one_line_with_its_last_text(
            said in collection::vec(("[a-d]", "[a-z]{1,6}", any::<bool>()), 0..40),
        ) {
            let (outbox, mut job) = subject();
            for (label, text, done) in &said {
                outbox.send(said_step(label, text, *done)).unwrap();
            }
            prop_assert!(matches!(job.poll(), Polled::Running));
            for step in &job.steps {
                prop_assert_eq!(job.steps.iter().filter(|s| s.label == step.label).count(), 1);
                let last = said.iter().rev().find(|(l, _, _)| *l == step.label).unwrap();
                prop_assert_eq!(&step.text, &last.1);
            }
        }
    }
}
