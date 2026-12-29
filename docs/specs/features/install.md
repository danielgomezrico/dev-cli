# Installer features

## Idempotent coding-agent hook and instruction installer

- **Id**: `install.agents`
- **What**: Install, repair, preview, or uninstall `dev` hooks, plugins, and marked instruction blocks across Claude Code, Codex, OpenCode, Gemini CLI, Cursor, Aider, and Copilot.
- **State**: ready
- **Where**: `src/commands/install/mod.rs`, `src/commands/install/edit.rs`, `src/tui/prompt.rs`
- **Tests**: `src/commands/install/mod.rs` "claude_install_is_idempotent_repairs_and_uninstalls"
- **Spec**: [Resolve dotfile symlinks before atomic replace and clean empty dev-only files on uninstall](../install.md#resolve-dotfile-symlinks-before-atomic-replace-and-clean-empty-dev-only-files-on-uninstall)
