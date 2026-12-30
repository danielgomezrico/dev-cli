use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, MultiSelect};

pub fn normalized_defaults(item_count: usize, defaults: &[bool]) -> Vec<bool> {
    (0..item_count)
        .map(|idx| defaults.get(idx).copied().unwrap_or(false))
        .collect()
}

pub trait Prompter: Send + Sync {
    fn multi_select(&self, prompt: &str, items: &[String], defaults: &[bool])
        -> Option<Vec<usize>>;
    fn confirm(&self, prompt: &str) -> bool;
}

#[derive(Default, Clone, Copy)]
pub struct DialoguerPrompter;

impl Prompter for DialoguerPrompter {
    fn multi_select(
        &self,
        prompt: &str,
        items: &[String],
        defaults: &[bool],
    ) -> Option<Vec<usize>> {
        let aligned = normalized_defaults(items.len(), defaults);
        MultiSelect::with_theme(&ColorfulTheme::default())
            .with_prompt(prompt)
            .items(items)
            .defaults(&aligned)
            .interact_opt()
            .ok()
            .flatten()
    }

    fn confirm(&self, prompt: &str) -> bool {
        Confirm::with_theme(&ColorfulTheme::default())
            .with_prompt(prompt)
            .default(true)
            .interact()
            .unwrap_or(false)
    }
}

pub struct FakePrompter {
    chosen: Option<Vec<usize>>,
    confirmed: bool,
}

impl FakePrompter {
    pub fn new(chosen: Option<Vec<usize>>, confirmed: bool) -> Self {
        Self { chosen, confirmed }
    }
}

impl Prompter for FakePrompter {
    fn multi_select(
        &self,
        _prompt: &str,
        items: &[String],
        defaults: &[bool],
    ) -> Option<Vec<usize>> {
        let aligned = normalized_defaults(items.len(), defaults);
        match &self.chosen {
            Some(indices) if !indices.is_empty() => {
                let mut valid: Vec<usize> = indices
                    .iter()
                    .copied()
                    .filter(|&i| i < items.len())
                    .collect();
                valid.sort_unstable();
                valid.dedup();
                Some(valid)
            }
            Some(_) => Some(
                aligned
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, on)| on.then_some(i))
                    .collect(),
            ),
            None => None,
        }
    }

    fn confirm(&self, _prompt: &str) -> bool {
        self.confirmed
    }
}

pub fn multi_select(prompt: &str, items: &[String], defaults: &[bool]) -> Option<Vec<usize>> {
    DialoguerPrompter.multi_select(prompt, items, defaults)
}

pub fn confirm(prompt: &str) -> bool {
    DialoguerPrompter.confirm(prompt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    fn subject(chosen: Option<Vec<usize>>, confirmed: bool) -> FakePrompter {
        FakePrompter::new(chosen, confirmed)
    }

    #[test]
    fn normalized_defaults_aligns_length_and_fake_prompter_bounds_indices() {
        assert_eq!(
            normalized_defaults(4, &[true, false]),
            vec![true, false, false, false]
        );
        assert_eq!(
            normalized_defaults(2, &[true, false, true]),
            vec![true, false]
        );

        let items = vec!["claude".to_string(), "codex".to_string()];
        let prompter = subject(Some(vec![1, 9, 1]), true);
        assert_eq!(
            prompter.multi_select("Pick", &items, &[true]),
            Some(vec![1])
        );
        assert!(prompter.confirm("Apply?"));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn defaults_align_to_item_count_and_fake_selections_stay_in_bounds_sorted_unique(
            items in collection::vec("[a-z]{2,10}", 0..16),
            defaults in collection::vec(any::<bool>(), 0..24),
            chosen in prop_option::of(collection::vec(0usize..24, 0..16)),
            confirmed in any::<bool>(),
        ) {
            let aligned = normalized_defaults(items.len(), &defaults);
            prop_assert_eq!(aligned.len(), items.len());
            for (idx, val) in aligned.iter().copied().enumerate() {
                let expected = defaults.get(idx).copied().unwrap_or(false);
                prop_assert_eq!(val, expected);
            }

            let prompter = subject(chosen.clone(), confirmed);
            prop_assert_eq!(prompter.confirm("Apply?"), confirmed);
            let result = prompter.multi_select("Agents", &items, &defaults);
            match chosen {
                None => prop_assert_eq!(result, None),
                Some(_) => {
                    let indices = result.unwrap();
                    prop_assert!(indices.iter().all(|&i| i < items.len()));
                    prop_assert!(indices.windows(2).all(|w| w[0] < w[1]));
                }
            }
        }
    }
}
