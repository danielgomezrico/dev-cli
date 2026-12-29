use std::path::{Path, PathBuf};

use crate::engine::candidate::display_path;
use crate::engine::config;
use crate::engine::guide;
use crate::engine::install_edit as edit;
use crate::engine::install_service;
use crate::engine::output::{self, Doc, JsonVal};

const DIFF_LINES: usize = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        install_service::path_exists(&home.join(dir))
    }
}

#[derive(Debug, Clone, Default)]
pub struct InstallArgs {
    pub agent: Vec<Agent>,
    pub yes: bool,
    pub dry_run: bool,
    pub uninstall: bool,
}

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
    let home = install_service::home_dir();
    let interactive = install_service::is_interactive_terminal();
    let agents = match select_target_agents(a, &home, interactive) {
        Ok(list) => list,
        Err(code) => return code,
    };
    let (changes, notes) = match collect_planned_changes(&agents, &home, &hook_exe(), a.uninstall) {
        Ok(res) => res,
        Err(code) => return code,
    };
    if changes.is_empty() {
        return print_noop(&agents, &notes, a.uninstall);
    }
    if a.dry_run {
        return print_dry_run(&changes, &agents, &home, a.uninstall);
    }
    if let Err(code) = ensure_confirmed(a, &changes, &agents, &home, interactive) {
        return code;
    }
    for c in &changes {
        if let Err(e) = apply(c) {
            return output::error(&e, vec![], output::EXIT_ERROR);
        }
    }
    let mut d = Doc::new().set("changes", change_rows(&changes, &home));
    if !notes.is_empty() {
        d.put("notes", JsonVal::from(notes));
    }
    let help = if a.uninstall {
        vec![]
    } else {
        vec![
            "Start a new agent session to load the hook; run `dev agent status` to preview its line"
                .into(),
        ]
    };
    d.help(help).print();
    output::EXIT_OK
}

fn select_target_agents(
    a: &InstallArgs,
    home: &Path,
    interactive: bool,
) -> Result<Vec<Agent>, i32> {
    if !a.agent.is_empty() {
        return Ok(a.agent.clone());
    }
    if !interactive {
        return Err(output::error(
            "--agent is required when not running in a terminal",
            vec![format!(
                "dev install --agent claude,codex,opencode --yes{}",
                if a.uninstall { " --uninstall" } else { "" }
            )],
            output::EXIT_USAGE,
        ));
    }
    let items: Vec<String> = Agent::ALL.iter().map(|g| g.label().to_string()).collect();
    let defaults: Vec<bool> = Agent::ALL.iter().map(|g| g.detected(home)).collect();
    let verb = if a.uninstall {
        "remove dev from"
    } else {
        "set up dev for"
    };
    match install_service::select_agents_interactively(
        &format!("Which agents should I {verb}? (space toggles, enter confirms)"),
        &items,
        &defaults,
    ) {
        Some(idx) if !idx.is_empty() => Ok(idx.into_iter().map(|i| Agent::ALL[i]).collect()),
        _ => {
            Doc::new()
                .set("install", "cancelled, nothing changed")
                .print();
            Err(output::EXIT_OK)
        }
    }
}

fn collect_planned_changes(
    agents: &[Agent],
    home: &Path,
    cmd_base: &str,
    uninstall: bool,
) -> Result<(Vec<Change>, Vec<String>), i32> {
    let mut changes = Vec::new();
    let mut notes = Vec::new();
    for g in agents {
        match plan_agent(*g, home, cmd_base, uninstall) {
            Ok((c, n)) => {
                changes.extend(c);
                notes.extend(n);
            }
            Err(e) => {
                return Err(output::error(
                    &e,
                    vec!["Fix the file by hand, then re-run `dev install`".into()],
                    output::EXIT_ERROR,
                ));
            }
        }
    }
    Ok((changes, notes))
}

fn change_rows(cs: &[Change], home: &Path) -> JsonVal {
    output::table(
        cs.iter()
            .map(|c| {
                vec![
                    ("agent", JsonVal::from(c.agent.name())),
                    ("file", JsonVal::from(display_path(&c.file, home))),
                    ("action", JsonVal::from(c.action())),
                ]
            })
            .collect(),
    )
}

fn print_noop(agents: &[Agent], notes: &[String], uninstall: bool) -> i32 {
    let what = if uninstall {
        "nothing to remove"
    } else {
        "already up to date"
    };
    let mut d = Doc::new().set("install", format!("{what} for {} (no-op)", names(agents)));
    if !notes.is_empty() {
        d.put("notes", JsonVal::from(notes.to_vec()));
    }
    d.print();
    output::EXIT_OK
}

fn print_dry_run(changes: &[Change], agents: &[Agent], home: &Path, uninstall: bool) -> i32 {
    let mut diff_rows = Vec::new();
    for c in changes {
        let file = display_path(&c.file, home);
        let d = edit::short_diff(
            c.before.as_deref().unwrap_or(""),
            c.after.as_deref().unwrap_or(""),
        );
        let total = d.len();
        for line in d.into_iter().take(DIFF_LINES) {
            diff_rows.push(vec![
                ("file", JsonVal::from(file.clone())),
                ("line", JsonVal::from(line)),
            ]);
        }
        if total > DIFF_LINES {
            diff_rows.push(vec![
                ("file", JsonVal::from(file)),
                (
                    "line",
                    JsonVal::from(format!("… {} more changed lines", total - DIFF_LINES)),
                ),
            ]);
        }
    }
    Doc::new()
        .set("changes", change_rows(changes, home))
        .set("diff", output::table(diff_rows))
        .help(vec![format!(
            "Run `dev install --agent {}{} --yes` to apply",
            names(agents),
            if uninstall { " --uninstall" } else { "" }
        )])
        .print();
    output::EXIT_OK
}

fn ensure_confirmed(
    a: &InstallArgs,
    changes: &[Change],
    agents: &[Agent],
    home: &Path,
    interactive: bool,
) -> Result<(), i32> {
    if a.yes {
        return Ok(());
    }
    if !interactive {
        return Err(output::error(
            "refusing to change agent config files without --yes",
            vec![format!(
                "dev install --agent {}{} --yes",
                names(agents),
                if a.uninstall { " --uninstall" } else { "" }
            )],
            output::EXIT_USAGE,
        ));
    }
    let preview_items: Vec<(String, &'static str, Option<String>, Option<String>)> = changes
        .iter()
        .map(|c| {
            (
                c.file.display().to_string(),
                c.action(),
                c.before.clone(),
                c.after.clone(),
            )
        })
        .collect();
    if !install_service::confirm_changes_interactively(&preview_items, home) {
        Doc::new()
            .set("install", "cancelled, nothing changed")
            .print();
        return Err(output::EXIT_OK);
    }
    Ok(())
}

fn names(agents: &[Agent]) -> String {
    agents
        .iter()
        .map(|a| a.name())
        .collect::<Vec<_>>()
        .join(",")
}

pub fn hook_exe() -> String {
    install_service::hook_exe()
}

fn read(path: &Path) -> Result<Option<String>, String> {
    install_service::read_optional_file(path)
}

pub fn plan_agent(
    agent: Agent,
    home: &Path,
    exe: &str,
    uninstall: bool,
) -> Result<(Vec<Change>, Vec<String>), String> {
    let mut changes = Vec::new();
    let mut notes = Vec::new();
    let lines_owned = guide::instructions(exe);
    let lines: Vec<&str> = lines_owned.iter().map(String::as_str).collect();
    plan_instruction_target(agent, home, &lines, uninstall, &mut changes, &mut notes)?;
    plan_hook_target(agent, home, exe, uninstall, &mut changes, &mut notes)?;
    Ok((changes, notes))
}

fn plan_instruction_target(
    agent: Agent,
    home: &Path,
    lines: &[&str],
    uninstall: bool,
    changes: &mut Vec<Change>,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    let target = match agent {
        Agent::Claude => Some(home.join(".claude/CLAUDE.md")),
        Agent::Codex => Some(home.join(".codex/AGENTS.md")),
        Agent::Opencode => Some(home.join(".config/opencode/AGENTS.md")),
        Agent::Gemini => Some(home.join(".gemini/GEMINI.md")),
        Agent::Cursor | Agent::Aider | Agent::Copilot => {
            if !uninstall {
                notes.push(format!(
                    "{}: no verified global instructions file; paste into its rules/instructions: {}",
                    agent.name(),
                    lines[1..].join(" ")
                ));
            }
            None
        }
    };
    let Some(file) = target else {
        return Ok(());
    };
    let before = read(&file)?;
    let cur = before.clone().unwrap_or_default();
    let after = if uninstall {
        edit::remove_block(&cur)
    } else {
        edit::upsert_block(&cur, lines)
    };
    if after != cur {
        let after = (!(uninstall && after.trim().is_empty())).then_some(after);
        changes.push(Change {
            agent,
            file,
            before,
            after,
        });
    }
    Ok(())
}

fn plan_hook_target(
    agent: Agent,
    home: &Path,
    exe: &str,
    uninstall: bool,
    changes: &mut Vec<Change>,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    let session = format!("{exe} agent hook session-start");
    let enospc = format!("{exe} agent hook enospc");
    match agent {
        Agent::Claude => plan_json_hooks(
            agent,
            home.join(".claude/settings.json"),
            &[
                ("SessionStart", "", &session, "session-start"),
                ("PostToolUse", "Bash", &enospc, "enospc"),
                ("PostToolUseFailure", "Bash", &enospc, "enospc"),
            ],
            uninstall,
            changes,
        )?,
        Agent::Codex => plan_codex_hooks(agent, home, &session, uninstall, changes, notes)?,
        Agent::Opencode => plan_opencode_plugin(agent, home, &session, uninstall, changes)?,
        _ => {}
    }
    Ok(())
}

fn plan_json_hooks(
    agent: Agent,
    file: PathBuf,
    hooks: &[(&str, &str, &str, &str)],
    uninstall: bool,
    changes: &mut Vec<Change>,
) -> Result<(), String> {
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
}

fn plan_codex_hooks(
    agent: Agent,
    home: &Path,
    session: &str,
    uninstall: bool,
    changes: &mut Vec<Change>,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    plan_json_hooks(
        agent,
        home.join(".codex/hooks.json"),
        &[("SessionStart", "", session, "session-start")],
        uninstall,
        changes,
    )?;
    let cfg = home.join(".codex/config.toml");
    let before = read(&cfg)?;
    if uninstall {
        let ours = config::ensure_toml_bool("", "features", "hooks")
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
    } else {
        if let Some(after) =
            config::ensure_toml_bool(before.as_deref().unwrap_or(""), "features", "hooks")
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
    Ok(())
}

fn plan_opencode_plugin(
    agent: Agent,
    home: &Path,
    session: &str,
    uninstall: bool,
    changes: &mut Vec<Change>,
) -> Result<(), String> {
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
        let after = edit::opencode_plugin(session);
        if before.as_deref() != Some(after.as_str()) {
            changes.push(Change {
                agent,
                file,
                before,
                after: Some(after),
            });
        }
    }
    Ok(())
}

fn apply(c: &Change) -> Result<(), String> {
    install_service::apply_file_change(&c.file, c.after.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::install_service::{
        create_dir_all, is_symlink, make_unix_symlink, path_exists, read_text, write_text,
        TempSandbox,
    };

    fn install(home: &Path, agent: Agent, exe: &str, uninstall: bool) -> usize {
        let (changes, _) = plan_agent(agent, home, exe, uninstall).unwrap();
        for c in &changes {
            apply(c).unwrap();
        }
        changes.len()
    }

    #[test]
    fn claude_install_is_idempotent_repairs_and_uninstalls() {
        let h = TempSandbox::new();
        create_dir_all(&h.path().join(".claude")).unwrap();
        write_text(
            &h.path().join(".claude/settings.json"),
            "{\"model\": \"x\"}",
        )
        .unwrap();
        write_text(&h.path().join(".claude/CLAUDE.md"), "# Mine\n").unwrap();
        assert_eq!(install(h.path(), Agent::Claude, "dev", false), 2);
        assert_eq!(
            install(h.path(), Agent::Claude, "dev", false),
            0,
            "second run is a no-op"
        );
        let s = read_text(&h.path().join(".claude/settings.json")).unwrap();
        assert!(s.contains("\"PostToolUseFailure\""));
        assert!(s.starts_with("{\n  \"model\": \"x\""));
        assert_eq!(
            install(h.path(), Agent::Claude, "/new/dev", false),
            2,
            "path repair: hooks and the instructions block"
        );
        assert!(read_text(&h.path().join(".claude/settings.json"))
            .unwrap()
            .contains("/new/dev agent hook enospc"));
        assert_eq!(install(h.path(), Agent::Claude, "dev", true), 2);
        assert_eq!(
            read_text(&h.path().join(".claude/CLAUDE.md")).unwrap(),
            "# Mine\n"
        );
        assert_eq!(
            read_text(&h.path().join(".claude/settings.json")).unwrap(),
            "{\n  \"model\": \"x\"\n}\n"
        );
    }

    #[test]
    fn codex_enables_hooks_feature_and_notes_trust() {
        let h = TempSandbox::new();
        create_dir_all(&h.path().join(".codex")).unwrap();
        write_text(&h.path().join(".codex/config.toml"), "model = \"o\"\n").unwrap();
        let (changes, notes) = plan_agent(Agent::Codex, h.path(), "dev", false).unwrap();
        assert_eq!(changes.len(), 3);
        assert!(notes[0].contains("trust"));
        for c in &changes {
            apply(c).unwrap();
        }
        assert!(read_text(&h.path().join(".codex/config.toml"))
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
        let h = TempSandbox::new();
        install(h.path(), Agent::Codex, "dev", false);
        assert!(path_exists(&h.path().join(".codex/AGENTS.md")));
        install(h.path(), Agent::Codex, "dev", true);
        assert!(!path_exists(&h.path().join(".codex/AGENTS.md")));
        assert!(!path_exists(&h.path().join(".codex/hooks.json")));
    }

    #[test]
    fn uninstall_removes_codex_config_it_created() {
        let h = TempSandbox::new();
        install(h.path(), Agent::Codex, "dev", false);
        assert!(path_exists(&h.path().join(".codex/config.toml")));
        install(h.path(), Agent::Codex, "dev", true);
        assert!(!path_exists(&h.path().join(".codex/config.toml")));
        write_text(&h.path().join(".codex/config.toml"), "model = \"o\"\n").unwrap();
        install(h.path(), Agent::Codex, "dev", false);
        install(h.path(), Agent::Codex, "dev", true);
        assert!(
            path_exists(&h.path().join(".codex/config.toml")),
            "user config kept"
        );
    }

    #[test]
    fn opencode_plugin_created_and_removed() {
        let h = TempSandbox::new();
        assert_eq!(install(h.path(), Agent::Opencode, "dev", false), 2);
        assert!(path_exists(
            &h.path().join(".config/opencode/plugins/dev.js")
        ));
        assert_eq!(install(h.path(), Agent::Opencode, "dev", true), 2);
        assert!(!path_exists(
            &h.path().join(".config/opencode/plugins/dev.js")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn writes_through_symlinks() {
        let h = TempSandbox::new();
        let dotfiles = h.path().join("dotfiles/CLAUDE.md");
        create_dir_all(dotfiles.parent().unwrap()).unwrap();
        create_dir_all(&h.path().join(".claude")).unwrap();
        write_text(&dotfiles, "# dot\n").unwrap();
        make_unix_symlink(&dotfiles, &h.path().join(".claude/CLAUDE.md")).unwrap();
        install(h.path(), Agent::Claude, "dev", false);
        assert!(is_symlink(&h.path().join(".claude/CLAUDE.md")));
        assert!(read_text(&dotfiles).unwrap().contains("dev:begin"));
    }

    #[test]
    fn invalid_json_is_an_error_not_overwritten() {
        let h = TempSandbox::new();
        create_dir_all(&h.path().join(".claude")).unwrap();
        write_text(&h.path().join(".claude/settings.json"), "{ broken").unwrap();
        assert!(plan_agent(Agent::Claude, h.path(), "dev", false)
            .unwrap_err()
            .contains("not valid JSON"));
    }

    #[test]
    fn snippet_agents_change_no_files() {
        let h = TempSandbox::new();
        let (c, n) = plan_agent(Agent::Cursor, h.path(), "dev", false).unwrap();
        assert!(c.is_empty());
        assert!(n[0].contains("dev agent plan"));
    }
}
