use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, MultiSelect};

pub fn multi_select(prompt: &str, items: &[String], defaults: &[bool]) -> Option<Vec<usize>> {
    MultiSelect::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .items(items)
        .defaults(defaults)
        .interact_opt()
        .ok()
        .flatten()
}

pub fn confirm(prompt: &str) -> bool {
    Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .default(true)
        .interact()
        .unwrap_or(false)
}
