use std::path::{Path, PathBuf};

use crate::wrappers::json::{self, JsonVal};
use crate::wrappers::toml;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    Claude,
    Codex,
    Gemini,
    Opencode,
}

pub const TOOLS: [Tool; 4] = [Tool::Claude, Tool::Codex, Tool::Gemini, Tool::Opencode];

impl Tool {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
            Self::Opencode => "opencode",
        }
    }

    pub fn has_switch(self) -> bool {
        matches!(self, Self::Codex | Self::Opencode)
    }

    pub fn global_files(self, home: &Path) -> Vec<PathBuf> {
        let names: &[&str] = match self {
            Self::Claude => &[".claude.json"],
            Self::Codex => &[".codex/config.toml"],
            Self::Gemini => &[".gemini/settings.json"],
            Self::Opencode => &[
                ".config/opencode/opencode.json",
                ".config/opencode/opencode.jsonc",
                ".config/opencode/config.json",
            ],
        };
        names.iter().map(|n| home.join(n)).collect()
    }

    pub fn project_file(self, project: &Path) -> PathBuf {
        project.join(match self {
            Self::Claude => ".mcp.json",
            Self::Codex => ".codex/config.toml",
            Self::Gemini => ".gemini/settings.json",
            Self::Opencode => "opencode.json",
        })
    }

    pub fn parse(self, text: &str) -> Result<JsonVal, String> {
        if text.trim().is_empty() {
            return Ok(JsonVal::empty_obj());
        }
        if self == Self::Codex {
            toml::to_json(text)
        } else {
            json::parse_str(text)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub tool: Tool,
    pub name: String,
    pub on: bool,
    pub words: Vec<String>,
}

fn is_server(entry: &JsonVal) -> bool {
    ["command", "type", "url", "enabled"]
        .iter()
        .any(|k| entry.get(k).is_some())
}

fn path_to_servers(tool: Tool, doc: &JsonVal) -> Vec<&'static str> {
    match tool {
        Tool::Claude | Tool::Gemini => vec!["mcpServers"],
        Tool::Codex => vec!["mcp_servers"],
        Tool::Opencode => {
            let nested = doc.get("mcp").and_then(|m| m.get("servers"));
            if nested.is_some_and(|s| s.is_object() && !is_server(s)) {
                vec!["mcp", "servers"]
            } else {
                vec!["mcp"]
            }
        }
    }
}

pub fn entries(tool: Tool, doc: &JsonVal) -> &[(String, JsonVal)] {
    path_to_servers(tool, doc)
        .into_iter()
        .try_fold(doc, |at, key| at.get(key))
        .and_then(JsonVal::as_object)
        .unwrap_or_default()
}

pub fn entry<'a>(tool: Tool, doc: &'a JsonVal, name: &str) -> Option<&'a JsonVal> {
    entries(tool, doc)
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, e)| e)
}

pub fn put(tool: Tool, doc: &mut JsonVal, name: &str, value: JsonVal) {
    let path = path_to_servers(tool, doc);
    let mut at = doc;
    for key in path {
        at = at.entry_or_insert(key, JsonVal::empty_obj());
    }
    at.set_field(name, value);
}

pub fn take(tool: Tool, doc: &mut JsonVal, name: &str) -> Option<JsonVal> {
    let path = path_to_servers(tool, doc);
    path.into_iter()
        .try_fold(doc, |at, key| at.get_mut(key))?
        .remove_field(name)
}

pub fn is_on(entry: &JsonVal) -> bool {
    entry.get("enabled").and_then(JsonVal::as_bool) != Some(false)
}

fn words(entry: &JsonVal) -> Vec<String> {
    ["command", "args", "url"]
        .iter()
        .filter_map(|k| entry.get(k))
        .flat_map(|v| match v.as_array() {
            Some(list) => list.iter().filter_map(JsonVal::as_str).collect(),
            None => v.as_str().into_iter().collect::<Vec<_>>(),
        })
        .map(str::to_string)
        .collect()
}

pub fn server(tool: Tool, name: &str, entry: &JsonVal, on: bool) -> Server {
    Server {
        tool,
        name: name.to_string(),
        on,
        words: words(entry),
    }
}

pub fn holds_private_values(entry: &JsonVal) -> bool {
    [
        "env",
        "headers",
        "environment",
        "http_headers",
        "bearer_token",
    ]
    .iter()
    .filter_map(|k| entry.get(k))
    .any(|v| v.as_object().is_none_or(|fields| !fields.is_empty()))
}
