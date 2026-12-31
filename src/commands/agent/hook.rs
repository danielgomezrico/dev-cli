use crate::engine::agent_service::{
    home_dir, minify_hook_json, parse_hook_json, read_stdin_payload, watched_volumes, worst,
    write_stdout_line,
};
use crate::engine::candidate::display_path;
use crate::engine::config;
use crate::engine::disk::Level;
use crate::engine::fs_size::compact_size;
use crate::engine::output::{obj, JsonVal};
use crate::engine::ram::report::{self, MemoryState};

const PATTERNS: &[&str] = &[
    "no space left on device",
    "enospc",
    "disk quota exceeded",
    "not enough space on the disk",
    "disk full",
];

pub fn run_session_start(memory: &MemoryState) -> i32 {
    write_stdout_line(&format!(
        "{}{}",
        session_line(),
        report::memory_hint(memory)
    ));
    0
}

pub fn run_enospc() -> i32 {
    let input = read_stdin_payload();
    if let Some(out) = enospc_response(&input) {
        write_stdout_line(&out);
    }
    0
}

pub fn session_line() -> String {
    let Ok(cfg) = config::load_strict() else {
        return "dev: config file is invalid; run `dev config` to see the error".into();
    };
    let home = home_dir();
    let vols = watched_volumes(&cfg, &[]);
    let worst_lvl = worst(&vols);
    let parts: Vec<String> = vols
        .iter()
        .filter(|v| worst_lvl == Level::Ok || v.level != Level::Ok)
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
    let next = if worst_lvl == Level::Ok {
        "if a command fails with ENOSPC run `dev agent plan`"
    } else {
        "run `dev agent plan`, then `dev agent clean <id>...` (never rm -rf by hand)"
    };
    format!("disk: {}; {next}", parts.join(", "))
}

pub fn enospc_response(input: &str) -> Option<String> {
    enospc_response_with(input, &low_disk)
}

fn low_disk() -> bool {
    config::load_strict()
        .map(|cfg| worst(&watched_volumes(&cfg, &[])) > Level::Ok)
        .unwrap_or(true)
}

fn mentions_full(text: &str) -> bool {
    let t = text.to_lowercase();
    PATTERNS.iter().any(|p| t.contains(p))
}

fn json_text_value(v: &JsonVal) -> String {
    match v {
        JsonVal::Str(s) => s.clone(),
        other => minify_hook_json(other),
    }
}

pub fn enospc_response_with(input: &str, low: &dyn Fn() -> bool) -> Option<String> {
    let v = parse_hook_json(input)?;
    let event = v
        .get("hook_event_name")
        .and_then(JsonVal::as_str)
        .unwrap_or("PostToolUse");
    let hit = if event == "PostToolUseFailure" {
        let err = v.get("error").map(json_text_value).unwrap_or_default();
        mentions_full(&err)
    } else {
        let stderr = v
            .get("tool_response")
            .and_then(|tr| tr.get("stderr"))
            .and_then(JsonVal::as_str)
            .unwrap_or("");
        mentions_full(stderr) && low()
    };
    if !hit {
        return None;
    }
    let payload = obj([(
        "hookSpecificOutput",
        obj([
            ("hookEventName", JsonVal::from(event)),
            (
                "additionalContext",
                JsonVal::from(
                    "The disk is full (ENOSPC). Run `dev agent plan` to list what can be deleted safely, then `dev agent clean <id>...` (or `dev agent clean --safe`), then retry. Do not delete files by hand.",
                ),
            ),
        ]),
    )]);
    Some(minify_hook_json(&payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_event_with_enospc_answers_json() {
        let out = enospc_response(
            r#"{"hook_event_name":"PostToolUseFailure","tool_name":"Bash","error":"cp: x: No space left on device"}"#,
        )
        .unwrap();
        let v = parse_hook_json(&out).unwrap();
        let hso = v.get("hookSpecificOutput").unwrap();
        assert_eq!(
            hso.get("hookEventName").and_then(JsonVal::as_str),
            Some("PostToolUseFailure")
        );
        assert!(hso
            .get("additionalContext")
            .and_then(JsonVal::as_str)
            .unwrap()
            .contains("dev agent plan"));
    }

    #[test]
    fn post_tool_use_needs_stderr_and_low_disk() {
        let input = r#"{"hook_event_name":"PostToolUse","tool_response":{"stdout":"","stderr":"npm ERR! code ENOSPC"}}"#;
        let out = enospc_response_with(input, &|| true).unwrap();
        assert!(out.contains("\"hookEventName\":\"PostToolUse\""));
        assert!(enospc_response_with(input, &|| false).is_none());
        let grep = r#"{"hook_event_name":"PostToolUse","tool_response":{"stdout":"src/a.rs: ENOSPC","stderr":""}}"#;
        assert!(enospc_response_with(grep, &|| true).is_none());
    }

    #[test]
    fn unrelated_output_prints_nothing_and_session_is_single_line() {
        assert!(
            enospc_response(r#"{"hook_event_name":"PostToolUse","tool_response":"ok"}"#).is_none()
        );
        assert!(enospc_response("not json").is_none());
        let l = session_line();
        assert!(l.starts_with("disk: ") || l.starts_with("dev: "));
        assert!(!l.contains('\n'));
    }
}
