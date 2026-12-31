use std::sync::Arc;

use crate::engine::install_service::is_interactive_terminal;
use crate::engine::output::{self, EXIT_ERROR, EXIT_OK, EXIT_USAGE};
use crate::engine::ui::live;
pub use crate::engine::ui::live::LiveBackend;

pub fn run(backend: LiveBackend) -> i32 {
    if !is_interactive_terminal() {
        return output::error(
            "dev ui needs a terminal",
            vec![
                "Run `dev free` to free safe memory and list the safe disk items".into(),
                "Run `dev agent plan` or `dev free-ram-space` to list what can be freed".into(),
            ],
            EXIT_USAGE,
        );
    }
    if live::open(Arc::new(backend)) {
        EXIT_OK
    } else {
        EXIT_ERROR
    }
}
