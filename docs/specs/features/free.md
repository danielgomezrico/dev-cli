# Free features

## Free memory and disk in one run

- **Id**: `free.command`
- **What**: Free safe memory at once, ask on a full-screen checklist before any disk item is deleted, or show both with `--dry-run`, and print one TOON table with what was freed, what needs a yes and where the logs are.
- **State**: ready
- **Where**: `src/commands/free/mod.rs`, `src/engine/free.rs`
- **Tests**: `tests/e2e_cli.rs` "free_command_deletes_only_the_disk_items_that_a_person_confirms", `tests/e2e_cli.rs` "free_command_with_nobody_to_ask_frees_memory_and_only_lists_the_disk", `tests/wire_contract.rs` "free_of_fifty_items_prints_one_short_toon_table"
- **Spec**: [Free memory and disk at the same time and only what is safe](../free.md#free-memory-and-disk-at-the-same-time-and-only-what-is-safe)
