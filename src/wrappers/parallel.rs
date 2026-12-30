use rayon::prelude::*;

pub fn map<I, R, F>(items: Vec<I>, f: F) -> Vec<R>
where
    I: Send,
    R: Send,
    F: Fn(I) -> R + Sync + Send,
{
    items.into_par_iter().map(f).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
