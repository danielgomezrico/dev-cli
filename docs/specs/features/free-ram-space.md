# Memory cleanup features

## List and free the memory of unused processes

- **Id**: `free-ram-space.command`
- **What**: Print a TOON list of reclaimable processes with id, memory, kind, status and reason, and free chosen ids or every safe item after a second check.
- **State**: ready
- **Where**: `src/commands/free_ram_space/mod.rs`, `src/wiring/ram.rs`, `src/engine/ram/mod.rs`, `src/engine/ram/item.rs`, `src/engine/ram/rules.rs`, `src/engine/ram/facts.rs`, `src/engine/ram/sources.rs`, `src/engine/ram/tree.rs`, `src/engine/ram/names.rs`, `src/engine/ram/orphans.rs`, `src/engine/ram/sessions.rs`, `src/engine/ram/apps.rs`, `src/engine/ram/clean.rs`, `src/engine/ram/service.rs`, `src/engine/ram/report.rs`, `src/engine/ram/mothers.rs`, `src/engine/ram/rules_tests.rs`
- **Tests**: `tests/e2e_cli.rs` "free_ram_space_ends_a_leftover_by_id_and_keeps_what_is_protected", `src/engine/ram/rules_tests.rs` "nothing_protected_is_ever_offered"
- **Spec**: [Free without asking only what is proven unused](../free-ram-space.md#free-without-asking-only-what-is-proven-unused)

## Switch startup items off and on

- **Id**: `free-ram-space.startup`
- **What**: List what macOS starts at login and disable or enable one item by name; for a system item, print the `sudo` command.
- **State**: ready
- **Where**: `src/engine/ram/startup.rs`, `src/commands/free_ram_space/switches.rs`
- **Tests**: `src/engine/ram/startup.rs` "user_item_switches_off_and_on_and_system_item_only_prints_the_sudo_command"
- **Spec**: [Apps are asked to quit and never forced](../free-ram-space.md#apps-are-asked-to-quit-and-never-forced)

## Switch MCP servers off and on

- **Id**: `free-ram-space.mcp`
- **What**: List the global MCP servers of Claude, Codex, Gemini and opencode with their running copies, memory and calls, disable one, and enable it again globally or for one project.
- **State**: ready
- **Where**: `src/engine/ram/mcp/mod.rs`, `src/engine/ram/mcp/config.rs`, `src/engine/ram/mcp/switch.rs`, `src/engine/ram/mcp/running.rs`, `src/engine/ram/mcp/calls.rs`, `src/engine/ram/mcp/switch_tests.rs`
- **Tests**: `tests/e2e_cli.rs` "free_ram_space_switches_an_mcp_server_off_and_on_in_an_isolated_home"
- **Spec**: [Switch MCP servers with the own switch of each tool, else keep the entry in a private file](../free-ram-space.md#switch-mcp-servers-with-the-own-switch-of-each-tool-else-keep-the-entry-in-a-private-file)

## Memory history from low-memory reports

- **Id**: `free-ram-space.history`
- **What**: Summarize which programs held the most memory in the low-memory reports that macOS keeps.
- **State**: ready
- **Where**: `src/engine/ram/history.rs`
- **Tests**: `src/engine/ram/history.rs` "programs_are_summed_and_ranked_from_a_recorded_report"
- **Spec**: [Memory history comes from the reports that macOS already writes](../free-ram-space.md#memory-history-comes-from-the-reports-that-macos-already-writes)
