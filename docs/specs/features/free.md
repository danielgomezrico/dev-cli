# Free features

## Free memory and disk in one run

- **Id**: `free.command`
- **What**: Free every safe memory and disk item at the same time with no prompts, or show them with `--dry-run`, and print one TOON table with what was freed, what needs a yes and where the logs are.
- **State**: ready
- **Where**: `src/commands/free/mod.rs`, `src/engine/free.rs`
- **Tests**: `tests/e2e_cli.rs` "free_command_frees_memory_and_disk_in_one_run", `tests/wire_contract.rs` "free_of_fifty_items_prints_one_short_toon_table"
- **Spec**: [Free memory and disk at the same time and only what is safe](../free.md#free-memory-and-disk-at-the-same-time-and-only-what-is-safe)
