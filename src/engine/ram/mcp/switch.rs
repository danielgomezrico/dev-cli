use std::path::{Path, PathBuf};
use std::time::Duration;

use super::config::{self, Server, Tool, TOOLS};
use crate::wrappers::fs;
use crate::wrappers::json::{self, JsonVal};
use crate::wrappers::process::Runner;
use crate::wrappers::toml;

const CLAUDE: Duration = Duration::from_secs(30);
const PRIVATE: u32 = 0o600;
const PLAIN: u32 = 0o644;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Changed,
    Already,
    Failed,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::Already => "unchanged",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub tool: Tool,
    pub outcome: Outcome,
    pub note: String,
}

pub struct Switchboard<'a> {
    pub runner: &'a dyn Runner,
    pub home: &'a Path,
    pub store: PathBuf,
}

type Step = Result<Option<(Outcome, String)>, String>;

fn kept_note(error: &str) -> String {
    format!("{error} Nothing is lost: ask the user to run the same command in a terminal outside Claude Code")
}

fn already(note: &str) -> Step {
    Ok(Some((Outcome::Already, note.to_string())))
}

fn changed(note: impl Into<String>) -> Step {
    Ok(Some((Outcome::Changed, note.into())))
}

impl Switchboard<'_> {
    fn load(&self, tool: Tool, file: &Path) -> Result<JsonVal, String> {
        let text = fs::read_optional(file)?.unwrap_or_default();
        tool.parse(&text)
            .map_err(|e| format!("cannot read {}: {e}", file.display()))
    }

    fn save(&self, file: &Path, doc: &JsonVal, mode: u32) -> Result<(), String> {
        let text = json::to_pretty_string(doc) + "\n";
        fs::replace_contents(file, &text, mode)
    }

    fn stored(&self) -> Result<JsonVal, String> {
        let text = fs::read_optional(&self.store)?.unwrap_or_else(|| "{}".into());
        json::parse_str(&text).map_err(|e| format!("cannot read {}: {e}", self.store.display()))
    }

    fn keep(&self, tool: Tool, name: &str, entry: Option<JsonVal>) -> Result<(), String> {
        let mut store = self.stored()?;
        let kept = store.entry_or_insert(tool.as_str(), JsonVal::empty_obj());
        match entry {
            Some(entry) => kept.set_field(name, entry),
            None => {
                kept.remove_field(name);
            }
        }
        self.save(&self.store, &store, PRIVATE)
    }

    fn kept(&self, tool: Tool, name: &str) -> Result<Option<JsonVal>, String> {
        Ok(self
            .stored()?
            .get(tool.as_str())
            .and_then(|t| t.get(name))
            .cloned())
    }

    pub fn servers(&self) -> (Vec<Server>, Vec<String>) {
        let mut found: Vec<Server> = Vec::new();
        let mut errors = Vec::new();
        let store = self.stored().unwrap_or_else(|e| {
            errors.push(e);
            JsonVal::empty_obj()
        });
        for tool in TOOLS {
            let mut add = |name: &str, entry: &JsonVal, on: bool| {
                if !found.iter().any(|s| s.tool == tool && s.name == name) {
                    found.push(config::server(tool, name, entry, on));
                }
            };
            for file in tool.global_files(self.home) {
                match self.load(tool, &file) {
                    Ok(doc) => config::entries(tool, &doc)
                        .iter()
                        .for_each(|(name, e)| add(name, e, config::is_on(e))),
                    Err(e) => errors.push(e),
                }
            }
            let kept = store.get(tool.as_str()).and_then(JsonVal::as_object);
            for (name, entry) in kept.unwrap_or_default() {
                add(name, entry, false);
            }
        }
        (found, errors)
    }

    pub fn switch(&self, tools: &[Tool], name: &str, on: bool, project: Option<&Path>) -> Vec<Row> {
        tools
            .iter()
            .filter_map(|tool| {
                let step = match (project, tool.has_switch()) {
                    (None, true) => self.flip(*tool, name, on),
                    (None, false) => self.move_global(*tool, name, on),
                    (Some(p), _) => self.switch_in(*tool, name, on, p),
                };
                let (outcome, note) = step.unwrap_or_else(|e| Some((Outcome::Failed, e)))?;
                Some(Row {
                    tool: *tool,
                    outcome,
                    note,
                })
            })
            .collect()
    }

    fn flip(&self, tool: Tool, name: &str, on: bool) -> Step {
        let mut seen = false;
        let mut wrote = false;
        for file in tool.global_files(self.home) {
            let mut doc = self.load(tool, &file)?;
            let Some(entry) = config::entry(tool, &doc, name).cloned() else {
                continue;
            };
            seen = true;
            if config::is_on(&entry) == on {
                continue;
            }
            self.write_enabled(tool, &file, &mut doc, name, entry, on)?;
            wrote = true;
        }
        match (seen, wrote) {
            (false, _) => Ok(None),
            (true, false) => already("already so"),
            (true, true) => changed(""),
        }
    }

    fn write_enabled(
        &self,
        tool: Tool,
        file: &Path,
        doc: &mut JsonVal,
        name: &str,
        mut entry: JsonVal,
        on: bool,
    ) -> Result<(), String> {
        if tool == Tool::Codex {
            let text = fs::read_optional(file)?.unwrap_or_default();
            let next = toml::set_bool_in(&text, "mcp_servers", name, "enabled", on)?;
            return fs::replace_contents(file, &next, PLAIN);
        }
        entry.set_field("enabled", on);
        config::put(tool, doc, name, entry);
        self.save(file, doc, PLAIN)
    }

    fn move_global(&self, tool: Tool, name: &str, on: bool) -> Step {
        let Some(file) = tool.global_files(self.home).into_iter().next() else {
            return Ok(None);
        };
        let doc = self.load(tool, &file)?;
        let live = config::entry(tool, &doc, name).cloned();
        let kept = self.kept(tool, name)?;
        match (on, live, kept) {
            (_, None, None) => Ok(None),
            (false, None, Some(_)) => already("already off"),
            (true, Some(_), None) => already("already on"),
            (true, Some(_), Some(_)) => {
                self.keep(tool, name, None)?;
                already("already on")
            }
            (false, Some(entry), _) => {
                self.keep(tool, name, Some(entry))?;
                if let Err(e) = self.remove_global(tool, &file, doc, name) {
                    self.keep(tool, name, None)?;
                    return Err(e);
                }
                changed(if tool == Tool::Claude {
                    "open sessions keep it until they restart; turn it on again from a terminal outside Claude Code"
                } else {
                    "open sessions keep it until they restart"
                })
            }
            (true, None, Some(entry)) => {
                self.add_global(tool, &file, doc, name, entry)?;
                self.keep(tool, name, None)?;
                changed("")
            }
        }
    }

    fn remove_global(
        &self,
        tool: Tool,
        file: &Path,
        mut doc: JsonVal,
        name: &str,
    ) -> Result<(), String> {
        if tool == Tool::Claude {
            return self.claude(&["mcp", "remove", "-s", "user", name], "", None);
        }
        config::take(tool, &mut doc, name);
        self.save(file, &doc, PLAIN)
    }

    fn add_global(
        &self,
        tool: Tool,
        file: &Path,
        mut doc: JsonVal,
        name: &str,
        entry: JsonVal,
    ) -> Result<(), String> {
        if tool == Tool::Claude {
            let text = json::to_minified_string(&entry);
            return self
                .claude(&["mcp", "add-json", "-s", "user", name, "-"], &text, None)
                .map_err(|e| kept_note(&e));
        }
        config::put(tool, &mut doc, name, entry);
        self.save(file, &doc, PLAIN)
    }

    fn claude(&self, args: &[&str], input: &str, project: Option<&Path>) -> Result<(), String> {
        let dir = project.map(|p| p.to_string_lossy().into_owned());
        let out = self
            .runner
            .run_input("claude", args, dir.as_deref(), input, CLAUDE);
        if out.is_success() {
            return Ok(());
        }
        let first = [&out.stderr, &out.stdout]
            .into_iter()
            .find_map(|t| t.lines().next())
            .unwrap_or("no message");
        Err(format!("claude mcp failed: {first}"))
    }

    fn known_entry(&self, tool: Tool, name: &str) -> Result<Option<JsonVal>, String> {
        for file in tool.global_files(self.home) {
            if let Some(entry) = config::entry(tool, &self.load(tool, &file)?, name) {
                return Ok(Some(entry.clone()));
            }
        }
        self.kept(tool, name)
    }

    fn switch_in(&self, tool: Tool, name: &str, on: bool, project: &Path) -> Step {
        let known = self.known_entry(tool, name)?;
        if tool == Tool::Claude {
            return self.switch_claude_in(name, on, project, known);
        }
        let file = tool.project_file(project);
        let mut doc = self.load(tool, &file)?;
        let local = config::entry(tool, &doc, name).cloned();
        let where_to = file.display().to_string();
        match (&local, &known) {
            (None, None) => return Ok(None),
            (Some(entry), _) if tool.has_switch() && config::is_on(entry) == on => {
                return already(&where_to)
            }
            (Some(_), _) if on && !tool.has_switch() => return already(&where_to),
            _ => {}
        }
        if tool == Tool::Gemini && !on {
            if config::take(tool, &mut doc, name).is_none() {
                return Err("on for every project; run it without --project".into());
            }
            self.save(&file, &doc, PLAIN)?;
            return changed(where_to);
        }
        let entry = match (local, on, tool) {
            (Some(entry), _, _) => entry,
            (None, false, _) | (None, _, Tool::Codex) => JsonVal::empty_obj(),
            (None, true, _) => known.unwrap_or_else(JsonVal::empty_obj),
        };
        if config::holds_private_values(&entry) && config::entry(tool, &doc, name).is_none() {
            return Err("holds private values, not copied into a project file".into());
        }
        if tool == Tool::Gemini {
            config::put(tool, &mut doc, name, entry);
            self.save(&file, &doc, PLAIN)?;
        } else {
            self.write_enabled(tool, &file, &mut doc, name, entry, on)?;
        }
        changed(if tool == Tool::Codex {
            format!("{where_to}; Codex reads it only in a trusted project")
        } else {
            where_to
        })
    }

    fn switch_claude_in(
        &self,
        name: &str,
        on: bool,
        project: &Path,
        known: Option<JsonVal>,
    ) -> Step {
        let doc = self.load(Tool::Claude, &self.home.join(".claude.json"))?;
        let key = project.to_string_lossy();
        let local = doc
            .get("projects")
            .and_then(|p| p.get(&key))
            .and_then(|p| config::entry(Tool::Claude, p, name));
        match (on, local, known) {
            (_, None, None) => Ok(None),
            (true, Some(_), _) => already("already on here"),
            (true, None, Some(entry)) => {
                let text = json::to_minified_string(&entry);
                let args = ["mcp", "add-json", "-s", "local", name, "-"];
                self.claude(&args, &text, Some(project))
                    .map_err(|e| kept_note(&e))?;
                changed("private to you in this project")
            }
            (false, Some(entry), known) => {
                if known.is_none() {
                    self.keep(Tool::Claude, name, Some(entry.clone()))?;
                }
                let args = ["mcp", "remove", "-s", "local", name];
                self.claude(&args, "", Some(project))?;
                changed("")
            }
            (false, None, Some(_)) => {
                if config::entry(Tool::Claude, &doc, name).is_some() {
                    Err("on for every project; run it without --project".into())
                } else {
                    already("already off here")
                }
            }
        }
    }
}

pub fn project(path: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))
}
