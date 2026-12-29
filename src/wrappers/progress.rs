use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use std::time::Duration;

const TICKS: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏", "✓"];

#[derive(Clone)]
pub struct Progress {
    inner: ProgressBar,
}

impl Progress {
    pub fn hidden() -> Self {
        Self {
            inner: ProgressBar::hidden(),
        }
    }

    pub fn set_message(&self, msg: String) {
        self.inner.set_message(msg);
    }

    pub fn set_position(&self, pos: u64) {
        self.inner.set_position(pos);
    }

    pub fn set_length(&self, len: u64) {
        self.inner.set_length(len);
    }

    pub fn inc(&self, delta: u64) {
        self.inner.inc(delta);
    }

    pub fn suspend<R>(&self, f: impl FnOnce() -> R) -> R {
        self.inner.suspend(f)
    }

    pub fn finish_and_clear(&self) {
        self.inner.finish_and_clear();
    }

    pub fn finish_with_message(&self, msg: String) {
        self.inner.finish_with_message(msg);
    }
}

pub struct ProgressGroup {
    inner: MultiProgress,
}

impl ProgressGroup {
    pub fn spinner(&self, prefix: &str, msg: &str) -> Progress {
        let pb = self.inner.add(ProgressBar::new_spinner());
        pb.set_style(
            ProgressStyle::with_template("{spinner:.cyan} {prefix:<15.bold} {wide_msg}")
                .unwrap()
                .tick_strings(TICKS),
        );
        pb.set_prefix(prefix.to_string());
        pb.set_message(msg.to_string());
        pb.enable_steady_tick(Duration::from_millis(80));
        Progress { inner: pb }
    }

    pub fn bar(&self, total: u64, msg: &str) -> Progress {
        let pb = self.inner.add(ProgressBar::new(total));
        pb.set_style(
            ProgressStyle::with_template(
                "{spinner:.cyan} [{bar:24.cyan/blue}] {pos}/{len} {wide_msg}",
            )
            .unwrap()
            .progress_chars("█▓░")
            .tick_strings(TICKS),
        );
        pb.set_message(msg.to_string());
        pb.enable_steady_tick(Duration::from_millis(80));
        Progress { inner: pb }
    }

    pub fn clear(&self) {
        let _ = self.inner.clear();
    }
}

pub fn spinner(msg: &str) -> Progress {
    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::with_template("{spinner:.cyan} {msg}")
            .unwrap()
            .tick_strings(TICKS),
    );
    pb.set_message(msg.to_string());
    pb.enable_steady_tick(Duration::from_millis(80));
    Progress { inner: pb }
}

pub fn progress_bar(total: u64, msg: &str) -> Progress {
    let pb = ProgressBar::new(total);
    pb.set_style(
        ProgressStyle::with_template("{spinner:.cyan} [{bar:24.cyan/blue}] {pos}/{len} {msg}")
            .unwrap()
            .progress_chars("█▓░")
            .tick_strings(TICKS),
    );
    pb.set_message(msg.to_string());
    pb.enable_steady_tick(Duration::from_millis(80));
    Progress { inner: pb }
}

pub fn progress_group() -> ProgressGroup {
    ProgressGroup {
        inner: MultiProgress::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject() -> Progress {
        Progress::hidden()
    }

    #[test]
    fn hidden_progress_tracks_updates_without_tty() {
        let bar = subject();
        bar.set_length(10);
        bar.inc(3);
        bar.set_message("scanning".to_string());
        let val = bar.suspend(|| 42);
        bar.finish_and_clear();
        assert_eq!(val, 42);
    }
}
