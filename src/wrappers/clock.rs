use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_FAKE_MILLIS: u64 = 253_402_300_799_000;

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
            millis: AtomicU64::new(initial_secs.saturating_mul(1000).min(MAX_FAKE_MILLIS)),
        }
    }

    pub fn advance(&self, delta: Duration) {
        let add = u64::try_from(delta.as_millis()).unwrap_or(MAX_FAKE_MILLIS);
        let _ = self
            .millis
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |cur| {
                Some(cur.saturating_add(add).min(MAX_FAKE_MILLIS))
            });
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
    use crate::wrappers::test_support::prop::*;

    fn subject(initial_secs: u64) -> FakeClock {
        FakeClock::new(initial_secs)
    }

    #[test]
    fn system_and_fake_clocks_advance_monotonically() {
        let fake = subject(1_700_000_000);
        assert_eq!(fake.now_secs(), 1_700_000_000);
        fake.advance(Duration::from_secs(90));
        assert_eq!(fake.now_secs(), 1_700_000_090);
        assert!(SystemClock.now_secs() > 1_600_000_000);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn fake_clock_accumulates_millis_monotonically_without_overflow(
            initial_secs in 0u64..10_000_000_000,
            deltas_ms in collection::vec(0u64..5_000_000, 0..32),
        ) {
            let clock = subject(initial_secs);
            let mut prev_sys = clock.now_system();
            let mut prev_secs = clock.now_secs();
            let mut total_ms = initial_secs * 1000;
            for delta in deltas_ms {
                clock.advance(Duration::from_millis(delta));
                total_ms += delta;
                let cur_sys = clock.now_system();
                let cur_secs = clock.now_secs();
                prop_assert!(cur_sys >= prev_sys);
                prop_assert!(cur_secs >= prev_secs);
                prev_sys = cur_sys;
                prev_secs = cur_secs;
            }
            prop_assert_eq!(clock.now_secs(), total_ms / 1000);
        }

        #[test]
        fn fake_clock_saturates_near_ceiling_instead_of_wrapping_backwards(
            initial_secs in (MAX_FAKE_MILLIS / 1000 - 1000)..=u64::MAX,
            delta_secs in 0u64..10_000,
        ) {
            let clock = subject(initial_secs);
            let before = clock.now_secs();
            clock.advance(Duration::from_secs(delta_secs));
            prop_assert!(clock.now_secs() >= before);
            prop_assert!(clock.now_secs() <= MAX_FAKE_MILLIS / 1000);
        }
    }
}
