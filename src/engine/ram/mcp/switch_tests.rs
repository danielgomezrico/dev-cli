use super::config::{Server, Tool, TOOLS};
use super::switch::{Outcome, Row, Switchboard};
use super::{calls, running};
use crate::engine::sessions::parse_iso8601_utc;
use crate::wrappers::fs;
use crate::wrappers::process::{FakeRunner, RunResult};
use crate::wrappers::test_support::TempSandbox;
use std::collections::HashMap;

struct World {
    home: TempSandbox,
    runner: FakeRunner,
}

impl World {
    fn new(files: &[(&str, &str)]) -> Self {
        let home = TempSandbox::new();
        for (name, text) in files {
            fs::atomic_write(&home.path().join(name), "t", text).unwrap();
        }
        Self {
            home,
            runner: FakeRunner::new(),
        }
    }

    fn read(&self, name: &str) -> String {
        fs::read_optional(&self.home.path().join(name))
            .unwrap()
            .unwrap_or_default()
    }
}

fn subject(world: &World) -> Switchboard<'_> {
    Switchboard {
        runner: &world.runner,
        home: world.home.path(),
        store: world.home.path().join("store.json"),
    }
}

fn outcome(rows: &[Row]) -> Vec<Outcome> {
    rows.iter().map(|r| r.outcome).collect()
}

const GEMINI: &str = r#"{
  "theme": "dark",
  "mcpServers": {
    "docs": {
      "command": "docs-mcp",
      "env": {
        "KEY": "value"
      }
    }
  }
}
"#;

#[test]
fn gemini_server_moves_to_a_private_store_and_back_unchanged() {
    let world = World::new(&[(".gemini/settings.json", GEMINI)]);
    let board = subject(&world);
    let off = board.switch(&TOOLS, "docs", false, None);
    assert_eq!(outcome(&off), [Outcome::Changed]);
    assert!(!world.read(".gemini/settings.json").contains("docs-mcp"));
    let mode = fs::metadata(&board.store).unwrap();
    assert_eq!(fs::metadata_mode(&mode) & 0o777, 0o600);
    assert!(board.servers().0.iter().any(|s| s.name == "docs" && !s.on));
    let on = board.switch(&TOOLS, "docs", true, None);
    assert_eq!(outcome(&on), [Outcome::Changed]);
    assert_eq!(world.read(".gemini/settings.json"), GEMINI);
}

#[test]
fn codex_keeps_comments_and_opencode_flips_its_own_switch() {
    let codex = "# mine\n[mcp_servers.docs]\ncommand = \"docs-mcp\" # why\n";
    let world = World::new(&[
        (".codex/config.toml", codex),
        (
            ".config/opencode/opencode.json",
            r#"{"mcp":{"docs":{"command":["docs-mcp"]}}}"#,
        ),
    ]);
    let board = subject(&world);
    let off = board.switch(&TOOLS, "docs", false, None);
    assert_eq!(outcome(&off), [Outcome::Changed, Outcome::Changed]);
    let text = world.read(".codex/config.toml");
    assert!(text.starts_with(codex) && text.contains("enabled = false"));
    assert!(board.servers().0.iter().all(|s| !s.on));
    let again = board.switch(&TOOLS, "docs", false, None);
    assert_eq!(outcome(&again), [Outcome::Already, Outcome::Already]);
    board.switch(&TOOLS, "docs", true, None);
    assert!(board.servers().0.iter().all(|s| s.on));
}

#[test]
fn claude_entry_is_kept_when_removed_and_dropped_from_the_store_when_that_fails() {
    let world = World::new(&[(
        ".claude.json",
        r#"{"mcpServers":{"docs":{"command":"docs-mcp"}}}"#,
    )]);
    let board = subject(&world);
    let failed = board.switch(&[Tool::Claude], "docs", false, None);
    assert_eq!(outcome(&failed), [Outcome::Failed]);
    assert!(!world.read("store.json").contains("docs-mcp"));
    world.runner.on_run(
        "claude mcp remove -s user docs",
        RunResult::new(0, String::new(), String::new()),
    );
    let done = board.switch(&[Tool::Claude], "docs", false, None);
    assert_eq!(outcome(&done), [Outcome::Changed]);
    assert!(world.read("store.json").contains("docs-mcp"));

    fs::atomic_write(&world.home.path().join(".claude.json"), "t", "{}").unwrap();
    let refused = board.switch(&[Tool::Claude], "docs", true, None);
    assert_eq!(outcome(&refused), [Outcome::Failed]);
    assert!(refused[0].note.contains("outside Claude Code"));
    assert!(world.read("store.json").contains("docs-mcp"));
}

#[test]
fn private_values_never_reach_a_project_file_or_a_command_line() {
    let world = World::new(&[
        (".gemini/settings.json", GEMINI),
        (
            ".claude.json",
            r#"{"mcpServers":{"docs":{"command":"docs-mcp","env":{"KEY":"value"}}}}"#,
        ),
    ]);
    let project = world.home.path().join("app");
    fs::create_dir_all(&project).unwrap();
    let rows = subject(&world).switch(&TOOLS, "docs", true, Some(&project));
    assert!(rows.iter().all(|r| r.outcome == Outcome::Failed));
    assert!(fs::metadata(&project.join(".gemini/settings.json")).is_err());
    let calls = world.runner.recorded_calls();
    assert_eq!(calls.len(), 1);
    assert!(!calls[0].1.iter().any(|a| a.contains("value")));
}

#[test]
fn project_switch_writes_only_the_project_file() {
    let codex = "[mcp_servers.docs]\ncommand = \"docs-mcp\"\nenabled = false\n";
    let world = World::new(&[(".codex/config.toml", codex)]);
    let project = world.home.path().join("app");
    let rows = subject(&world).switch(&TOOLS, "docs", true, Some(&project));
    assert_eq!(outcome(&rows), [Outcome::Changed]);
    assert_eq!(world.read(".codex/config.toml"), codex);
    assert_eq!(
        world.read("app/.codex/config.toml"),
        "[mcp_servers.docs]\nenabled = true\n"
    );
}

#[test]
fn unknown_server_gives_no_row_and_a_broken_config_is_never_written() {
    let world = World::new(&[(".gemini/settings.json", "{ // note\n}")]);
    let board = subject(&world);
    assert!(board.switch(&[Tool::Codex], "nope", false, None).is_empty());
    let rows = board.switch(&[Tool::Gemini], "docs", false, None);
    assert_eq!(outcome(&rows), [Outcome::Failed]);
    assert_eq!(world.read(".gemini/settings.json"), "{ // note\n}");
}

#[test]
fn only_calls_in_the_time_window_are_counted_and_each_one_once() {
    let call = |id: &str, tool: &str, day: u8| {
        format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"x"}},{{"type":"tool_use","id":"{id}","name":"{tool}","input":{{}}}}]}},"timestamp":"2026-03-{day:02}T10:00:00.000Z"}}"#
        )
    };
    let definitions = r#"{"type":"api-request-shape","system":[{"type":"text","text":"\"type\":\"tool_use\""}],"tools":[{"name":"mcp__a-b__x","description":"d"}]}"#;
    let first = [
        definitions.to_string(),
        call("1", "mcp__a-b__x", 9),
        call("2", "mcp__a-b__y", 9),
        call("3", "mcp__a-b__y", 1),
        call("4", "Bash", 9),
        r#"{"type":"tool_use","name":"mcp__cut"#.to_string(),
    ];
    let world = World::new(&[
        (".claude/projects/p/one.jsonl", &first.join("\n")),
        (
            ".claude/projects/p/one/subagents/two.jsonl",
            &call("1", "mcp__a-b__x", 9),
        ),
    ]);
    let now = parse_iso8601_utc("2026-03-10T00:00:00Z").unwrap();
    let counts = calls::count(world.home.path(), now, 3);
    assert_eq!(counts, HashMap::from([("a-b".to_string(), 2)]));
    assert_eq!(calls::tool_key("a.b c"), "a_b_c");
}

#[test]
fn copies_are_counted_once_and_only_for_the_tool_that_runs_them() {
    use crate::engine::ram::mothers::{FactsMother, ProcMother};
    let tree = FactsMother::of(
        vec![
            ProcMother::old(10, 1, "claude"),
            ProcMother::old(11, 10, "npm exec @x/docs mcp"),
            ProcMother::old(12, 11, "node /cache/@x/docs mcp"),
            ProcMother::old(13, 10, "npm exec @x/other mcp"),
            ProcMother::old(20, 1, "codex"),
            ProcMother::old(21, 20, "npm exec @x/docs mcp"),
        ],
        900,
    )
    .tree;
    let server = |tool| Server {
        tool,
        name: "docs".into(),
        on: true,
        words: ["npx", "-y", "@x/docs", "mcp"].map(String::from).to_vec(),
    };
    assert_eq!(running::copies(&server(Tool::Claude), &tree), (1, 20 << 20));
    assert_eq!(running::copies(&server(Tool::Codex), &tree), (1, 10 << 20));
    assert_eq!(running::copies(&server(Tool::Gemini), &tree), (0, 0));
    let remote = Server {
        words: vec!["https://docs.example/mcp".into()],
        ..server(Tool::Claude)
    };
    assert_eq!(running::copies(&remote, &tree), (0, 0));
}
