use std::time::Duration;

use super::work::{Applied, Backend, Say};
use crate::engine::safety::SafetyCtx;
use crate::engine::tree::SelectionTree;
use crate::engine::tree_ui::{self, App};
use crate::wrappers::tui::{Flow, Key, TuiApp, TuiCursor, TuiFrameView, TuiInputMode};

pub trait Pick: Send + Sized + 'static {
    const TITLE: &'static str;
    const SCANNING: &'static str;
    const APPLYING: &'static str;
    const FRESH: Option<Duration> = None;
    type Order: Send + 'static;
    fn scan(backend: &dyn Backend, say: Say<'_>) -> Result<Self, String>;
    fn order(&self) -> Self::Order;
    fn apply(order: Self::Order, backend: &dyn Backend, say: Say<'_>) -> Result<Applied, String>;
    fn is_empty(&self) -> bool;
    fn view(&mut self, width: u16, height: u16) -> TuiFrameView;
    fn cursor(&mut self) -> &mut TuiCursor;
    fn on_key(&mut self, key: Key) -> Flow;
    fn input_mode(&self) -> TuiInputMode;
    fn animating(&self) -> bool {
        false
    }
}

pub struct DiskPick {
    app: App,
    safety: SafetyCtx,
}

impl Pick for DiskPick {
    const TITLE: &'static str = "Disk";
    const SCANNING: &'static str = "looking for what can be deleted";
    const APPLYING: &'static str = "deleting";
    const FRESH: Option<Duration> = Some(Duration::from_secs(600));
    type Order = (SelectionTree, SafetyCtx);

    fn scan(backend: &dyn Backend, say: Say<'_>) -> Result<Self, String> {
        backend.scan_disk(say).map(|(tree, safety)| Self {
            app: App::new(tree, "disk").animated(),
            safety,
        })
    }

    fn order(&self) -> Self::Order {
        (self.app.tree.clone(), self.safety.clone())
    }

    fn apply(order: Self::Order, backend: &dyn Backend, say: Say<'_>) -> Result<Applied, String> {
        let (tree, safety) = order;
        backend.free_disk(&tree, safety, say)
    }

    fn is_empty(&self) -> bool {
        self.app.tree.is_empty()
    }

    fn view(&mut self, width: u16, height: u16) -> TuiFrameView {
        self.app.build_view(width, height)
    }

    fn cursor(&mut self) -> &mut TuiCursor {
        &mut self.app.cursor
    }

    fn on_key(&mut self, key: Key) -> Flow {
        tree_ui::handle(&mut self.app, key)
    }

    fn input_mode(&self) -> TuiInputMode {
        self.app.input_mode()
    }

    fn animating(&self) -> bool {
        self.app.animating()
    }
}
