#[path = "support/wire_robot.rs"]
mod wire_robot;

use dev::wrappers::json::JsonVal;
use wire_robot::WireRobot;

fn subject() -> WireRobot {
    WireRobot::new()
}

#[test]
fn agent_status_and_fifty_item_plan_obey_toon_schema_and_byte_budgets() {
    let robot = subject();
    let status = robot.agent_status();
    assert!(!status.trim_start().starts_with('{'), "{status}");
    assert!(status.contains("disk["), "{status}");
    assert!(status.contains("help["), "{status}");
    assert!(
        status.len() <= 600,
        "status exceeded 600 B budget: {} B",
        status.len()
    );

    robot.seed_fifty_projects();
    let plan = robot.agent_plan_fifty();
    assert!(!plan.trim_start().starts_with('{'), "{plan}");
    assert!(plan.contains("count: 50 of 50 safe/global"), "{plan}");
    assert!(
        plan.contains("items[50]{id,size,path,status}:"),
        "expected tabular TOON header in:\n{plan}"
    );
    assert!(
        plan.len() <= 6_000,
        "50-item TOON plan exceeded 6,000 B budget: {} B",
        plan.len()
    );
}

#[test]
fn claude_hooks_emit_single_line_minified_json_or_silence_within_budget() {
    let robot = subject();
    let session = robot.hook_session_start();
    assert_eq!(session.lines().count(), 1, "{session}");
    assert!(session.starts_with("disk: "), "{session}");
    assert!(
        session.len() <= 260,
        "session-start exceeded 260 B budget: {} B",
        session.len()
    );

    let healthy = robot.hook_enospc(
        r#"{"hook_event_name":"PostToolUse","tool_response":{"stdout":"ok","stderr":""}}"#,
    );
    assert!(healthy.is_empty(), "healthy hook must emit 0 B: {healthy}");

    let failure = robot.hook_enospc(
        r#"{"hook_event_name":"PostToolUseFailure","tool_name":"Bash","error":"cp: a.bin: No space left on device"}"#,
    );
    let trimmed = failure.trim_end_matches('\n');
    assert!(
        !trimmed.contains('\n'),
        "hook JSON must be single-line: {failure}"
    );
    assert!(
        !trimmed.contains("\n  "),
        "hook JSON must be minified: {failure}"
    );
    assert!(
        failure.len() <= 360,
        "enospc hook exceeded 360 B budget: {} B",
        failure.len()
    );
    let parsed = robot.parse_json(trimmed);
    let hso = parsed
        .get("hookSpecificOutput")
        .expect("hookSpecificOutput object");
    assert_eq!(
        hso.get("hookEventName").and_then(JsonVal::as_str),
        Some("PostToolUseFailure")
    );
    assert!(hso
        .get("additionalContext")
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .contains("dev agent plan"));
}

#[test]
fn free_of_fifty_items_prints_one_short_toon_table() {
    let robot = subject();
    robot.seed_fifty_projects();
    let out = robot.free_fifty();
    assert!(
        out.contains("items[20]{from,id,size,what,result}:"),
        "{out}"
    );
    assert!(out.contains("count: 50"), "{out}");
    assert!(out.contains("hidden: \"30 items, "), "{out}");
    assert!(out.contains("disk_to_confirm: \"50 items, "), "{out}");
    assert!(out.len() <= 2_400, "{} B:\n{out}", out.len());
}
