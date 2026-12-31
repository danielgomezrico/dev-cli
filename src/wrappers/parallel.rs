use rayon::prelude::*;

use super::env::inherit_thread_env;

pub fn map<I, R, F>(items: Vec<I>, f: F) -> Vec<R>
where
    I: Send,
    R: Send,
    F: Fn(I) -> R + Sync + Send,
{
    items.into_par_iter().map(f).collect()
}

pub fn both<A, B>(first: impl FnOnce() -> A + Send, second: impl FnOnce() -> B) -> (A, B)
where
    A: Send,
{
    std::thread::scope(|scope| {
        let handle = scope.spawn(inherit_thread_env(first));
        let right = second();
        let left = handle
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        (left, right)
    })
}

pub fn spawn(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(inherit_thread_env(work));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::env::{var, with_thread_env};
    use crate::wrappers::test_support::prop::*;

    fn subject<I, R, F>(items: Vec<I>, f: F) -> Vec<R>
    where
        I: Send,
        R: Send,
        F: Fn(I) -> R + Sync + Send,
    {
        map(items, f)
    }

    #[test]
    fn map_preserves_order() {
        let got = subject((0..100).collect(), |i| i * 2);
        assert_eq!(got, (0..100).map(|i| i * 2).collect::<Vec<_>>());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn parallel_map_matches_sequential_order_and_values(
            items in collection::vec(any::<i64>(), 0..96),
            factor in -1000i64..1000i64,
            offset in -1000i64..1000i64,
        ) {
            let transform = |x: i64| x.wrapping_mul(factor).wrapping_add(offset);
            let expected: Vec<i64> = items.iter().copied().map(transform).collect();
            let actual = subject(items, transform);
            prop_assert_eq!(actual, expected);
        }
    }

    #[test]
    fn both_returns_each_result_in_its_place() {
        assert_eq!(both(|| 1, || "two"), (1, "two"));
    }

    #[test]
    fn both_sides_see_the_environment_of_the_caller() {
        let read = || var("DEV_BOTH_SIDES");
        let seen = with_thread_env(&[("DEV_BOTH_SIDES", "yes")], || both(read, read));
        assert_eq!(seen, (Some("yes".into()), Some("yes".into())));
    }
}
