# Memory cleanup features

## List and free the memory of unused processes

- **Id**: `free-ram-space.command`
- **What**: Print a TOON list of reclaimable processes with id, memory, kind, status and reason, and free chosen ids or every safe item after a second check.
- **State**: planned: dev-bcp.2 builds it
- **Where**: `src/wrappers/cli.rs`
- **Tests**: none
- **Spec**: [Memory cleanup](../free-ram-space.md#memory-cleanup)

## Switch startup items off and on

- **Id**: `free-ram-space.startup`
- **What**: List what macOS starts at login and disable or enable one item by name.
- **State**: planned: dev-bcp.2 builds it
- **Where**: `src/wrappers/cli.rs`
- **Tests**: none
- **Spec**: [Memory cleanup](../free-ram-space.md#memory-cleanup)

## Switch MCP servers off and on

- **Id**: `free-ram-space.mcp`
- **What**: List the global MCP servers of each agent tool with their use, disable one, and enable it again globally or for one project.
- **State**: planned: dev-bcp.2 builds it
- **Where**: `src/wrappers/cli.rs`
- **Tests**: none
- **Spec**: [Memory cleanup](../free-ram-space.md#memory-cleanup)

## Memory history from low-memory reports

- **Id**: `free-ram-space.history`
- **What**: Summarize which programs held the most memory in the low-memory reports that macOS keeps.
- **State**: planned: dev-bcp.2 builds it
- **Where**: `src/wrappers/cli.rs`
- **Tests**: none
- **Spec**: [Memory cleanup](../free-ram-space.md#memory-cleanup)
