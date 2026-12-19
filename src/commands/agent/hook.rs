//! Hook entry points. `session-start` prints one plain line (stdout becomes
//! context); `enospc` answers Claude Code PostToolUse/PostToolUseFailure
//! with the JSON `additionalContext` form, or prints nothing.

use std::io::Read;

use clap::{Args, ValueEnum};
use serde_json::{json, Value};

use crate::commands::purge::candidate::display_path;
use crate::disk::Level;
use crate::fs_size::compact_size;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum HookKind {
    SessionStart,
    Enospc,
}

#[derive(Args, Debug)]
pub struct HookArgs {
    pub kind: HookKind,
}

pub fn run(a: &HookArgs) -> i32 {
    match a.kind {
        HookKind::SessionStart => {
            println!("{}", session_line());
            0
        }
        HookKind::Enospc => {
            let mut input = String::new();
            let _ = std::io::stdin().read_to_string(&mut input);
            if let Some(out) = enospc_response(&input) {
                println!("{out}");
            }
            0
        }
    }
}

/// One short line, always (AXI: definitive state, minimal tokens).
pub fn session_line() -> String {
    let Ok(cfg) = crate::config::Config::load() else {
        return "dev: config file is invalid; run `dev config` to see the error".into();
    };
    let home = dirs::home_dir().unwrap_or_default();
    let vols = super::watched_volumes(&cfg, &[]);
    let worst = super::worst(&vols);
    let parts: Vec<String> = vols
        .iter()
        .filter(|v| worst == Level::Ok || v.level != Level::Ok)
        .map(|v| {
            format!(
                "{} {} free on {} ({}%)",
                v.level.as_str(),
                compact_size(v.free),
                display_path(&v.mount, &home),
                v.pct_free()
            )
        })
        .collect();
    let next = if worst == Level::Ok {
        "if a command fails with ENOSPC run `dev agent plan`"
    } else {
        "run `dev agent plan`, then `dev agent clean <id>...` (never rm -rf by hand)"
    };
    format!("disk: {}; {next}", parts.join(", "))
}

const PATTERNS: &[&str] = &[
    "no space left on device",
    "enospc",
    "disk quota exceeded",
    "not enough space on the disk",
    "disk full",
];

/// JSON hook answer when the tool output shows a full disk.
/// PostToolUseFailure: the `error` text. PostToolUse (command exited 0):
/// only its stderr, and only when a watched volume really is low — so
/// `grep ENOSPC src/` never cries wolf.
pub fn enospc_response(input: &str) -> Option<String> {
    enospc_response_with(input, &low_disk)
}

fn low_disk() -> bool {
    crate::config::Config::load()
        .map(|cfg| super::worst(&super::watched_volumes(&cfg, &[])) > Level::Ok)
        .unwrap_or(true)
}

fn mentions_full(text: &str) -> bool {
    let t = text.to_lowercase();
    PATTERNS.iter().any(|p| t.contains(p))
}

pub fn enospc_response_with(input: &str, low: &dyn Fn() -> bool) -> Option<String> {
    let v: Value = serde_json::from_str(input).ok()?;
    let event = v
        .get("hook_event_name")
        .and_then(Value::as_str)
        .unwrap_or("PostToolUse");
    let hit = if event == "PostToolUseFailure" {
        let err = match v.get("error") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
        mentions_full(&err)
    } else {
        let stderr = match v.get("tool_response") {
            Some(Value::Object(m)) => m
                .get("stderr")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        };
        mentions_full(&stderr) && low()
    };
    if !hit {
        return None;
    }
    Some(
        json!({
            "hookSpecificOutput": {
                "hookEventName": event,
                "additionalContext": "The disk is full (ENOSPC). Run `dev agent plan` to list what can be deleted safely, then `dev agent clean <id>...` (or `dev agent clean --safe`), then retry. Do not delete files by hand."
            }
        })
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_event_with_enospc_answers_json() {
        let out = enospc_response(r#"{"hook_event_name":"PostToolUseFailure","tool_name":"Bash","error":"cp: x: No space left on device"}"#).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            v["hookSpecificOutput"]["hookEventName"],
            "PostToolUseFailure"
        );
        assert!(v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("dev agent plan"));
    }

    #[test]
    fn post_tool_use_needs_stderr_and_low_disk() {
        let input = r#"{"hook_event_name":"PostToolUse","tool_response":{"stdout":"","stderr":"npm ERR! code ENOSPC"}}"#;
        let out = enospc_response_with(input, &|| true).unwrap();
        assert!(out.contains("\"hookEventName\":\"PostToolUse\""));
        assert!(
            enospc_response_with(input, &|| false).is_none(),
            "disk fine: no false alarm"
        );
        let grep = r#"{"hook_event_name":"PostToolUse","tool_response":{"stdout":"src/a.rs: ENOSPC","stderr":""}}"#;
        assert!(
            enospc_response_with(grep, &|| true).is_none(),
            "stdout matches are ignored"
        );
    }

    #[test]
    fn unrelated_output_prints_nothing() {
        assert!(
            enospc_response(r#"{"hook_event_name":"PostToolUse","tool_response":"ok"}"#).is_none()
        );
        assert!(enospc_response("not json").is_none());
    }

    #[test]
    fn session_line_is_one_line() {
        let l = session_line();
        assert!(l.starts_with("disk: ") || l.starts_with("dev: "), "{l}");
        assert!(!l.contains('\n'));
    }
}
