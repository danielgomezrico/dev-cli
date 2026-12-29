use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub trait Clock: Send + Sync {
    fn now_system(&self) -> SystemTime;
    fn now_secs(&self) -> u64 {
        self.now_system()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

#[derive(Default, Clone, Copy)]
pub struct SystemClock;

impl SystemClock {
    pub fn new() -> Self {
        Self
    }
}

impl Clock for SystemClock {
    fn now_system(&self) -> SystemTime {
        SystemTime::now()
    }
}

pub struct FakeClock {
    millis: AtomicU64,
}

impl FakeClock {
    pub fn new(initial_secs: u64) -> Self {
        Self {
            millis: AtomicU64::new(initial_secs.saturating_mul(1000)),
        }
    }

    pub fn advance(&self, delta: Duration) {
        self.millis
            .fetch_add(delta.as_millis() as u64, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_system(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(self.millis.load(Ordering::SeqCst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject() -> FakeClock {
        FakeClock::new(1_700_000_000)
    }

    #[test]
    fn system_and_fake_clocks_advance_monotonically() {
        let fake = subject();
        assert_eq!(fake.now_secs(), 1_700_000_000);
        fake.advance(Duration::from_secs(90));
        assert_eq!(fake.now_secs(), 1_700_000_090);
        assert!(SystemClock::new().now_secs() > 1_600_000_000);
    }
}
