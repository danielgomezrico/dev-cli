use std::time::{Duration, Instant};

pub const EASE: Duration = Duration::from_millis(180);

#[derive(Debug, Clone, Copy)]
pub struct Tween {
    from: u64,
    to: u64,
    since: Instant,
    pub dur: Duration,
}

impl Tween {
    pub fn new(value: u64, dur: Duration) -> Self {
        Self {
            from: value,
            to: value,
            since: Instant::now(),
            dur,
        }
    }

    pub fn value(&self, now: Instant) -> u64 {
        let t = self.progress(now);
        let eased = 1.0 - (1.0 - t).powi(3);
        let (a, b) = (self.from as f64, self.to as f64);
        (a + (b - a) * eased).round() as u64
    }

    pub fn progress(&self, now: Instant) -> f64 {
        if self.dur.is_zero() {
            return 1.0;
        }
        (now.saturating_duration_since(self.since).as_secs_f64() / self.dur.as_secs_f64())
            .clamp(0.0, 1.0)
    }

    pub fn retarget(&mut self, to: u64, now: Instant) {
        if to != self.to {
            self.from = self.value(now);
            self.to = to;
            self.since = now;
        }
    }

    pub fn running(&self, now: Instant) -> bool {
        self.progress(now) < 1.0
    }
}
