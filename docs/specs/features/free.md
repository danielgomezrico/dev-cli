# Free features

## Free memory and disk in one run

- **Id**: `free.command`
- **What**: Free safe memory at once, ask on a full-screen checklist before any disk item is deleted, or show both with `--dry-run`, and print one TOON table with what was freed, what needs a yes and where the logs are.
- **State**: ready
- **Where**: `src/commands/free/mod.rs`, `src/engine/free.rs`
- **Tests**: `tests/e2e_cli.rs` "free_command_deletes_only_the_disk_items_that_a_person_confirms", `tests/e2e_cli.rs` "free_command_with_nobody_to_ask_frees_memory_and_only_lists_the_disk", `tests/wire_contract.rs` "free_of_fifty_items_prints_one_short_toon_table"
- **Spec**: [Free memory and disk at the same time and only what is safe](../free.md#free-memory-and-disk-at-the-same-time-and-only-what-is-safe)

## One screen to see and free disk and memory

- **Id**: `free.ui`
- **What**: `dev ui` opens a full-screen app with the tabs Disk, Memory and Startup & MCP, live gauges of free disk and memory, scans in the background, a help page, and a report after it closes.
- **State**: ready
- **Where**: `src/commands/ui/mod.rs`, `src/engine/ui/mod.rs`, `src/engine/ui/shell.rs`, `src/engine/ui/tab.rs`, `src/engine/ui/work.rs`, `src/engine/ui/tween.rs`, `src/engine/ui/live.rs`, `tests/support/ui_robot.rs`
- **Tests**: `src/engine/ui/shell.rs` "leaving_waits_for_the_running_work_and_then_reports_it"
- **Spec**: [One screen for people under its own command](../free.md#one-screen-for-people-under-its-own-command)

## Scan, choose and delete disk items on the screen

- **Id**: `free.ui.disk`
- **What**: The Disk tab shows the tree of `dev free-disk-space`, deletes the checked items after a yes, shows the result and scans again with `r`.
- **State**: ready
- **Where**: `src/engine/ui/picks.rs`
- **Tests**: `tests/e2e_tui.rs` "dev_ui_deletes_only_the_checked_artifact_and_scans_again"
- **Spec**: [The screen frees only what was shown and confirmed](../free.md#the-screen-frees-only-what-was-shown-and-confirmed)

## Choose and end unused processes on the screen

- **Id**: `free.ui.memory`
- **What**: The Memory tab groups processes by kind with their size and reason, frees the checked ones after a yes, and shows blocked ones locked.
- **State**: ready
- **Where**: `src/engine/ui/memory_pick.rs`, `src/engine/ui/checklist.rs`, `src/engine/ui/listing.rs`
- **Tests**: `tests/e2e_tui.rs` "dev_ui_frees_the_leftover_and_never_the_protected_process"
- **Spec**: [The screen frees only what was shown and confirmed](../free.md#the-screen-frees-only-what-was-shown-and-confirmed)

## Switch startup items and MCP servers on the screen

- **Id**: `free.ui.switches`
- **What**: The Startup & MCP tab lists login items, MCP servers and system items with their state, and switches one after a yes; a system item shows its `sudo` command.
- **State**: ready
- **Where**: `src/engine/ui/switch_pick.rs`
- **Tests**: `tests/e2e_tui.rs` "dev_ui_switches_an_mcp_server_off_and_on_again"
- **Spec**: [The screen frees only what was shown and confirmed](../free.md#the-screen-frees-only-what-was-shown-and-confirmed)
