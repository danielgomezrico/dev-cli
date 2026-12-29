use std::path::Path;

use crate::engine::candidate::display_path;
use crate::engine::install_edit;
use crate::wrappers::env;
use crate::wrappers::fs;
use crate::wrappers::prompt;
use crate::wrappers::stdio::eprintln_out;
use crate::wrappers::sys;
use crate::wrappers::tui;

pub fn is_interactive_terminal() -> bool {
    sys::stdin_is_tty() && tui::stdout_is_tty()
}

pub fn home_dir() -> std::path::PathBuf {
    fs::home_dir()
}

pub fn path_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub fn select_agents_interactively(
    prompt_text: &str,
    items: &[String],
    defaults: &[bool],
) -> Option<Vec<usize>> {
    prompt::multi_select(prompt_text, items, defaults)
}

pub fn confirm_changes_interactively(
    changes: &[(String, &'static str, Option<String>, Option<String>)],
    home: &Path,
) -> bool {
    for (file_str, action, before, after) in changes {
        let p = Path::new(file_str);
        eprintln_out(&format!("\n{} ({action})", display_path(p, home)));
        for line in install_edit::short_diff(
            before.as_deref().unwrap_or(""),
            after.as_deref().unwrap_or(""),
        ) {
            eprintln_out(&format!("  {line}"));
        }
    }
    prompt::confirm("Apply these changes?")
}

pub fn hook_exe() -> String {
    let me = env::current_exe().and_then(|p| fs::canonicalize(&p).ok());
    let on_path = env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths)
            .into_iter()
            .map(|d| d.join("dev"))
            .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file()))
            .and_then(|p| fs::canonicalize(&p).ok())
    });
    match (me, on_path) {
        (Some(me), Some(found)) if me == found => "dev".to_string(),
        (Some(me), _) => {
            let s = me.display().to_string();
            if s.contains(' ') {
                format!("'{s}'")
            } else {
                s
            }
        }
        (None, _) => "dev".to_string(),
    }
}

pub fn read_optional_file(path: &Path) -> Result<Option<String>, String> {
    fs::read_optional(path)
}

pub fn apply_file_change(file: &Path, after: Option<&str>) -> Result<(), String> {
    let target = fs::canonicalize_or_self(file);
    match after {
        None => {
            fs::remove_file(&target).map_err(|e| format!("cannot delete {}: {e}", target.display()))
        }
        Some(text) => fs::atomic_write(&target, "dev-tmp", text),
    }
}
