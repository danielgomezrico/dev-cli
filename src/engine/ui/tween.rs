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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn subject(from: u64, to: u64) -> Tween {
        let mut tween = Tween::new(from, EASE);
        tween.retarget(to, tween.since);
        tween
    }

    #[test]
    fn it_starts_at_the_old_value_and_rests_on_the_new_one() {
        let tween = subject(10, 90);
        assert_eq!(tween.value(tween.since), 10);
        assert!(tween.running(tween.since));
        assert_eq!(tween.value(tween.since + EASE), 90);
        assert!(!tween.running(tween.since + EASE));
    }

    proptest! {
        #[test]
        fn it_never_leaves_the_range_between_both_values(
            from in 0u64..1 << 50,
            to in 0u64..1 << 50,
            at in 0u64..400,
        ) {
            let tween = subject(from, to);
            let value = tween.value(tween.since + Duration::from_millis(at));
            prop_assert!((from.min(to)..=from.max(to)).contains(&value));
        }
    }
}
