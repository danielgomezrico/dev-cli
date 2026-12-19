//! Interactive prompts for humans (stderr). The only module that knows the
//! prompt library. Agents never reach this: callers check for a TTY first.

use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, MultiSelect};

/// Indices picked, `None` when cancelled.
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
