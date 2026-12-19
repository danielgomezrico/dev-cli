//! `dev install` — opt-in agent integration: session hooks + a tiny
//! instructions block. Idempotent, repairs a moved binary path, reversible.

pub mod edit;

/// Changed lines shown per file in `--dry-run`.
const DIFF_LINES: usize = 25;

use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use serde_json::json;

use crate::commands::agent::guide;
use crate::commands::purge::candidate::display_path;
use crate::output::{self, Doc};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Agent {
    Claude,
    Codex,
    Opencode,
    Gemini,
    Cursor,
    Aider,
    Copilot,
}

impl Agent {
    pub const ALL: [Agent; 7] = [
        Agent::Claude,
        Agent::Codex,
        Agent::Opencode,
        Agent::Gemini,
        Agent::Cursor,
        Agent::Aider,
        Agent::Copilot,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Opencode => "opencode",
            Agent::Gemini => "gemini",
            Agent::Cursor => "cursor",
            Agent::Aider => "aider",
            Agent::Copilot => "copilot",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code (hooks + CLAUDE.md)",
            Agent::Codex => "Codex (hooks + AGENTS.md)",
            Agent::Opencode => "OpenCode (plugin + AGENTS.md)",
            Agent::Gemini => "Gemini CLI (GEMINI.md)",
            Agent::Cursor => "Cursor (prints a snippet to paste)",
            Agent::Aider => "Aider (prints a snippet to paste)",
            Agent::Copilot => "GitHub Copilot (prints a snippet to paste)",
        }
    }

    fn detected(self, home: &Path) -> bool {
        let dir = match self {
            Agent::Claude => ".claude",
            Agent::Codex => ".codex",
            Agent::Opencode => ".config/opencode",
            Agent::Gemini => ".gemini",
            Agent::Cursor => ".cursor",
            Agent::Aider => ".aider.conf.yml",
            Agent::Copilot => ".copilot",
        };
        home.join(dir).exists()
    }
}

#[derive(Args, Debug)]
#[command(
    after_help = "Examples:\n  dev install                                   # pick agents interactively\n  dev install --agent claude,codex,opencode --yes\n  dev install --agent claude --dry-run\n  dev install --uninstall --agent claude,codex,opencode --yes"
)]
pub struct InstallArgs {
    /// Agents to set up (comma separated). Required without a terminal.
    #[arg(long, value_enum, value_delimiter = ',')]
    pub agent: Vec<Agent>,
    /// Apply without asking
    #[arg(short = 'y', long)]
    pub yes: bool,
    /// Show what would change, write nothing
    #[arg(short = 'n', long)]
    pub dry_run: bool,
    /// Remove dev's hooks, plugin and instructions block
    #[arg(long)]
    pub uninstall: bool,
}

/// One file to write (`after: None` = delete it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub agent: Agent,
    pub file: PathBuf,
    pub before: Option<String>,
    pub after: Option<String>,
}

impl Change {
    fn action(&self) -> &'static str {
        match (&self.before, &self.after) {
            (None, Some(_)) => "create",
            (Some(_), None) => "delete",
            _ => "update",
        }
    }
}

pub fn run(a: &InstallArgs) -> i32 {
    let home = dirs::home_dir().unwrap_or_default();
    let interactive = crate::sys::stdin_is_tty() && crate::tui::stdout_is_tty();
    let agents: Vec<Agent> = if !a.agent.is_empty() {
        a.agent.clone()
    } else if interactive {
        let items: Vec<String> = Agent::ALL.iter().map(|g| g.label().to_string()).collect();
        let defaults: Vec<bool> = Agent::ALL.iter().map(|g| g.detected(&home)).collect();
        let verb = if a.uninstall {
            "remove dev from"
        } else {
            "set up dev for"
        };
        match crate::tui::prompt::multi_select(
            &format!("Which agents should I {verb}? (space toggles, enter confirms)"),
            &items,
            &defaults,
        ) {
            Some(idx) if !idx.is_empty() => idx.into_iter().map(|i| Agent::ALL[i]).collect(),
            _ => {
                Doc::new()
                    .set("install", "cancelled, nothing changed")
                    .print();
                return output::EXIT_OK;
            }
        }
    } else {
        return output::error(
            "--agent is required when not running in a terminal",
            vec![format!(
                "dev install --agent claude,codex,opencode --yes{}",
                if a.uninstall { " --uninstall" } else { "" }
            )],
            output::EXIT_USAGE,
        );
    };

    let cmd_base = hook_exe();
    let mut changes = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    for g in &agents {
        match plan_agent(*g, &home, &cmd_base, a.uninstall) {
            Ok((c, n)) => {
                changes.extend(c);
                notes.extend(n);
            }
            Err(e) => {
                return output::error(
                    &e,
                    vec!["Fix the file by hand, then re-run `dev install`".into()],
                    output::EXIT_ERROR,
                )
            }
        }
    }

    let rows = |cs: &[Change]| {
        output::table(
            cs.iter()
                .map(|c| {
                    vec![
                        ("agent", json!(c.agent.name())),
                        ("file", json!(display_path(&c.file, &home))),
                        ("action", json!(c.action())),
                    ]
                })
                .collect(),
        )
    };
    if changes.is_empty() {
        let what = if a.uninstall {
            "nothing to remove"
        } else {
            "already up to date"
        };
        let mut d = Doc::new().set("install", format!("{what} for {} (no-op)", names(&agents)));
        if !notes.is_empty() {
            d.put("notes", json!(notes));
        }
        d.print();
        return output::EXIT_OK;
    }
    if a.dry_run {
        let mut diff_rows = Vec::new();
        for c in &changes {
            let file = display_path(&c.file, &home);
            let d = edit::short_diff(
                c.before.as_deref().unwrap_or(""),
                c.after.as_deref().unwrap_or(""),
            );
            let total = d.len();
            for line in d.into_iter().take(DIFF_LINES) {
                diff_rows.push(vec![("file", json!(file)), ("line", json!(line))]);
            }
            if total > DIFF_LINES {
                diff_rows.push(vec![
                    ("file", json!(file)),
                    (
                        "line",
                        json!(format!("… {} more changed lines", total - DIFF_LINES)),
                    ),
                ]);
            }
        }
        Doc::new()
            .set("changes", rows(&changes))
            .set("diff", output::table(diff_rows))
            .help(vec![format!(
                "Run `dev install --agent {}{} --yes` to apply",
                names(&agents),
                if a.uninstall { " --uninstall" } else { "" }
            )])
            .print();
        return output::EXIT_OK;
    }
    if !a.yes {
        if !interactive {
            return output::error(
                "refusing to change agent config files without --yes",
                vec![format!(
                    "dev install --agent {}{} --yes",
                    names(&agents),
                    if a.uninstall { " --uninstall" } else { "" }
                )],
                output::EXIT_USAGE,
            );
        }
        for c in &changes {
            eprintln!("\n{} ({})", display_path(&c.file, &home), c.action());
            for l in edit::short_diff(
                c.before.as_deref().unwrap_or(""),
                c.after.as_deref().unwrap_or(""),
            ) {
                eprintln!("  {l}");
            }
        }
        if !crate::tui::prompt::confirm("Apply these changes?") {
            Doc::new()
                .set("install", "cancelled, nothing changed")
                .print();
            return output::EXIT_OK;
        }
    }
    for c in &changes {
        if let Err(e) = apply(c) {
            return output::error(&e, vec![], output::EXIT_ERROR);
        }
    }
    let mut d = Doc::new().set("changes", rows(&changes));
    if !notes.is_empty() {
        d.put("notes", json!(notes));
    }
    d.help(if a.uninstall { vec![] } else { vec!["Start a new agent session to load the hook; run `dev agent status` to preview its line".into()] })
        .print();
    output::EXIT_OK
}

fn names(agents: &[Agent]) -> String {
    agents
        .iter()
        .map(|a| a.name())
        .collect::<Vec<_>>()
        .join(",")
}

/// `dev` when PATH resolves to this binary, else its absolute path.
pub fn hook_exe() -> String {
    let me = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok());
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join("dev"))
            .find(|p| p.is_file())
            .and_then(|p| std::fs::canonicalize(p).ok())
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

fn read(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Changes for one agent (computed, not written) plus notes for the user.
pub fn plan_agent(
    agent: Agent,
    home: &Path,
    exe: &str,
    uninstall: bool,
) -> Result<(Vec<Change>, Vec<String>), String> {
    let mut changes = Vec::new();
    let mut notes = Vec::new();
    let session = format!("{exe} agent hook session-start");
    let enospc = format!("{exe} agent hook enospc");
    let lines_owned = guide::instructions(exe);
    let lines: Vec<&str> = lines_owned.iter().map(String::as_str).collect();

    let mut text_file = |file: PathBuf| -> Result<(), String> {
        let before = read(&file)?;
        let cur = before.clone().unwrap_or_default();
        let after = if uninstall {
            edit::remove_block(&cur)
        } else {
            edit::upsert_block(&cur, &lines)
        };
        if after != cur {
            // A file that held only our block goes away on uninstall.
            let after = (!(uninstall && after.trim().is_empty())).then_some(after);
            changes.push(Change {
                agent,
                file,
                before,
                after,
            });
        }
        Ok(())
    };
    match agent {
        Agent::Claude => text_file(home.join(".claude/CLAUDE.md"))?,
        Agent::Codex => text_file(home.join(".codex/AGENTS.md"))?,
        Agent::Opencode => text_file(home.join(".config/opencode/AGENTS.md"))?,
        Agent::Gemini => text_file(home.join(".gemini/GEMINI.md"))?,
        Agent::Cursor | Agent::Aider | Agent::Copilot => {
            if !uninstall {
                notes.push(format!(
                    "{}: no verified global instructions file; paste into its rules/instructions: {}",
                    agent.name(),
                    lines[1..].join(" ")
                ));
            }
        }
    }

    let mut json_file = |file: PathBuf, hooks: &[(&str, &str, &str, &str)]| -> Result<(), String> {
        let before = read(&file)?;
        let mut v = edit::parse_json(before.as_deref().unwrap_or(""))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        let changed = if uninstall {
            edit::remove_hooks(&mut v)
        } else {
            hooks
                .iter()
                .fold(false, |acc, (event, matcher, cmd, kind)| {
                    edit::ensure_hook(&mut v, event, matcher, cmd, kind) | acc
                })
        };
        if changed {
            // hooks.json that held only dev hooks goes away on uninstall.
            let empty_hooks_file = uninstall
                && file.file_name().is_some_and(|n| n == "hooks.json")
                && v.as_object().is_some_and(|o| o.is_empty());
            let after = (!empty_hooks_file).then(|| edit::to_json(&v));
            changes.push(Change {
                agent,
                file,
                before,
                after,
            });
        }
        Ok(())
    };
    match agent {
        Agent::Claude => json_file(
            home.join(".claude/settings.json"),
            &[
                ("SessionStart", "", &session, "session-start"),
                ("PostToolUse", "Bash", &enospc, "enospc"),
                ("PostToolUseFailure", "Bash", &enospc, "enospc"),
            ],
        )?,
        Agent::Codex => {
            json_file(
                home.join(".codex/hooks.json"),
                &[("SessionStart", "", &session, "session-start")],
            )?;
            if uninstall {
                // Remove config.toml only when it holds nothing but what dev
                // wrote into a fresh file.
                let cfg = home.join(".codex/config.toml");
                let before = read(&cfg)?;
                let ours = crate::config::ensure_toml_bool("", "features", "hooks")
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                if before.as_deref().is_some_and(|b| b.trim() == ours.trim()) {
                    changes.push(Change {
                        agent,
                        file: cfg,
                        before,
                        after: None,
                    });
                }
            }
            if !uninstall {
                let cfg = home.join(".codex/config.toml");
                let before = read(&cfg)?;
                if let Some(after) = crate::config::ensure_toml_bool(
                    before.as_deref().unwrap_or(""),
                    "features",
                    "hooks",
                )
                .map_err(|e| format!("{}: {e}", cfg.display()))?
                {
                    changes.push(Change {
                        agent,
                        file: cfg,
                        before,
                        after: Some(after),
                    });
                }
                notes.push("codex: new hooks run only after you trust them; start Codex and approve the dev hook when asked".into());
            }
        }
        Agent::Opencode => {
            let file = home.join(".config/opencode/plugins/dev.js");
            let before = read(&file)?;
            if uninstall {
                if before
                    .as_deref()
                    .is_some_and(|t| t.starts_with("// dev managed opencode plugin"))
                {
                    changes.push(Change {
                        agent,
                        file,
                        before,
                        after: None,
                    });
                }
            } else {
                let after = edit::opencode_plugin(&session);
                if before.as_deref() != Some(after.as_str()) {
                    changes.push(Change {
                        agent,
                        file,
                        before,
                        after: Some(after),
                    });
                }
            }
        }
        _ => {}
    }
    Ok((changes, notes))
}

/// Write through symlinks (dotfile setups): resolve, then atomic replace.
fn apply(c: &Change) -> Result<(), String> {
    let target = std::fs::canonicalize(&c.file).unwrap_or_else(|_| c.file.clone());
    match &c.after {
        None => std::fs::remove_file(&target)
            .map_err(|e| format!("cannot delete {}: {e}", target.display())),
        Some(text) => {
            if let Some(dir) = target.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
            }
            let tmp = target.with_extension("dev-tmp");
            std::fs::write(&tmp, text)
                .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
            std::fs::rename(&tmp, &target)
                .map_err(|e| format!("cannot write {}: {e}", target.display()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn install(home: &Path, agent: Agent, exe: &str, uninstall: bool) -> usize {
        let (changes, _) = plan_agent(agent, home, exe, uninstall).unwrap();
        for c in &changes {
            apply(c).unwrap();
        }
        changes.len()
    }

    #[test]
    fn claude_install_is_idempotent_repairs_and_uninstalls() {
        let h = TempDir::new().unwrap();
        std::fs::create_dir_all(h.path().join(".claude")).unwrap();
        std::fs::write(h.path().join(".claude/settings.json"), "{\"model\": \"x\"}").unwrap();
        std::fs::write(h.path().join(".claude/CLAUDE.md"), "# Mine\n").unwrap();
        assert_eq!(install(h.path(), Agent::Claude, "dev", false), 2);
        assert_eq!(
            install(h.path(), Agent::Claude, "dev", false),
            0,
            "second run is a no-op"
        );
        let s = std::fs::read_to_string(h.path().join(".claude/settings.json")).unwrap();
        assert!(s.contains("\"PostToolUseFailure\""));
        assert!(s.starts_with("{\n  \"model\": \"x\""));
        assert_eq!(
            install(h.path(), Agent::Claude, "/new/dev", false),
            2,
            "path repair: hooks and the instructions block"
        );
        assert!(
            std::fs::read_to_string(h.path().join(".claude/settings.json"))
                .unwrap()
                .contains("/new/dev agent hook enospc")
        );
        assert_eq!(install(h.path(), Agent::Claude, "dev", true), 2);
        assert_eq!(
            std::fs::read_to_string(h.path().join(".claude/CLAUDE.md")).unwrap(),
            "# Mine\n"
        );
        assert_eq!(
            std::fs::read_to_string(h.path().join(".claude/settings.json")).unwrap(),
            "{\n  \"model\": \"x\"\n}\n"
        );
    }

    #[test]
    fn codex_enables_hooks_feature_and_notes_trust() {
        let h = TempDir::new().unwrap();
        std::fs::create_dir_all(h.path().join(".codex")).unwrap();
        std::fs::write(h.path().join(".codex/config.toml"), "model = \"o\"\n").unwrap();
        let (changes, notes) = plan_agent(Agent::Codex, h.path(), "dev", false).unwrap();
        assert_eq!(changes.len(), 3);
        assert!(notes[0].contains("trust"));
        for c in &changes {
            apply(c).unwrap();
        }
        assert!(std::fs::read_to_string(h.path().join(".codex/config.toml"))
            .unwrap()
            .contains("[features]\nhooks = true"));
        assert_eq!(
            plan_agent(Agent::Codex, h.path(), "dev", false)
                .unwrap()
                .0
                .len(),
            0
        );
    }

    #[test]
    fn uninstall_deletes_files_that_held_only_dev() {
        let h = TempDir::new().unwrap();
        install(h.path(), Agent::Codex, "dev", false);
        assert!(h.path().join(".codex/AGENTS.md").exists());
        install(h.path(), Agent::Codex, "dev", true);
        assert!(!h.path().join(".codex/AGENTS.md").exists());
        assert!(!h.path().join(".codex/hooks.json").exists());
    }

    #[test]
    fn uninstall_removes_codex_config_it_created() {
        let h = TempDir::new().unwrap();
        install(h.path(), Agent::Codex, "dev", false);
        assert!(h.path().join(".codex/config.toml").exists());
        install(h.path(), Agent::Codex, "dev", true);
        assert!(!h.path().join(".codex/config.toml").exists());
        std::fs::write(h.path().join(".codex/config.toml"), "model = \"o\"\n").unwrap();
        install(h.path(), Agent::Codex, "dev", false);
        install(h.path(), Agent::Codex, "dev", true);
        assert!(
            h.path().join(".codex/config.toml").exists(),
            "user config kept"
        );
    }

    #[test]
    fn opencode_plugin_created_and_removed() {
        let h = TempDir::new().unwrap();
        assert_eq!(install(h.path(), Agent::Opencode, "dev", false), 2);
        assert!(h.path().join(".config/opencode/plugins/dev.js").exists());
        assert_eq!(install(h.path(), Agent::Opencode, "dev", true), 2);
        assert!(!h.path().join(".config/opencode/plugins/dev.js").exists());
    }

    #[test]
    fn writes_through_symlinks() {
        let h = TempDir::new().unwrap();
        let dotfiles = h.path().join("dotfiles/CLAUDE.md");
        std::fs::create_dir_all(dotfiles.parent().unwrap()).unwrap();
        std::fs::create_dir_all(h.path().join(".claude")).unwrap();
        std::fs::write(&dotfiles, "# dot\n").unwrap();
        std::os::unix::fs::symlink(&dotfiles, h.path().join(".claude/CLAUDE.md")).unwrap();
        install(h.path(), Agent::Claude, "dev", false);
        assert!(
            std::fs::symlink_metadata(h.path().join(".claude/CLAUDE.md"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(std::fs::read_to_string(&dotfiles)
            .unwrap()
            .contains("dev:begin"));
    }

    #[test]
    fn invalid_json_is_an_error_not_overwritten() {
        let h = TempDir::new().unwrap();
        std::fs::create_dir_all(h.path().join(".claude")).unwrap();
        std::fs::write(h.path().join(".claude/settings.json"), "{ broken").unwrap();
        assert!(plan_agent(Agent::Claude, h.path(), "dev", false)
            .unwrap_err()
            .contains("not valid JSON"));
    }

    #[test]
    fn snippet_agents_change_no_files() {
        let h = TempDir::new().unwrap();
        let (c, n) = plan_agent(Agent::Cursor, h.path(), "dev", false).unwrap();
        assert!(c.is_empty());
        assert!(n[0].contains("dev agent plan"));
    }
}
