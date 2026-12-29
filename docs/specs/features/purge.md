# Purge features

## Interactive and non-interactive disk purge

- **Id**: `purge.command`
- **What**: Scan 12 developer artifact categories in parallel, preview or select items in a full-screen tree, delete in parallel with atomic trash journaling, and inspect the deletion log.
- **State**: ready
- **Where**: `src/main.rs`, `src/commands/mod.rs`, `src/commands/purge/mod.rs`, `src/commands/purge/candidate.rs`, `src/commands/purge/tree.rs`, `src/commands/purge/preview.rs`, `src/commands/purge/text_ui.rs`, `src/commands/purge/report.rs`, `src/commands/purge/safety.rs`, `src/commands/purge/executor.rs`, `src/commands/purge/deletion_log.rs`, `src/commands/purge/perf_tests.rs`, `src/logger.rs`, `src/trash.rs`, `src/fs_size.rs`, `src/parallel.rs`, `src/runner.rs`, `src/tui/mod.rs`, `src/tui/keys.rs`, `src/tui/tree_select.rs`
- **Tests**: `src/commands/purge/executor.rs` "deletes_exactly_the_selection"
- **Spec**: [Purge engine and scanners](../purge.md#purge-engine-and-scanners)

## Multi-stack project discovery and 12-category scanners

- **Id**: `purge.scanners`
- **What**: Detect nested Flutter, Android, iOS, Node, Rust, Go, Ruby, and Python projects and scan projects, extras, worktrees, temp dirs, logs, AI agents/editors, JetBrains IDEs, desktop/browser apps, Xcode, Android SDK, emulators, package caches, and Docker.
- **State**: ready
- **Where**: `src/app_detector.rs`, `src/models.rs`, `src/commands/purge/scan/mod.rs`, `src/commands/purge/scan/projects.rs`, `src/commands/purge/scan/extras.rs`, `src/commands/purge/scan/worktrees.rs`, `src/commands/purge/scan/temp.rs`, `src/commands/purge/scan/logs.rs`, `src/commands/purge/scan/agents.rs`, `src/commands/purge/scan/jetbrains.rs`, `src/commands/purge/scan/apps.rs`, `src/commands/purge/scan/xcode.rs`, `src/commands/purge/scan/android_sdk.rs`, `src/commands/purge/scan/emulators.rs`, `src/commands/purge/scan/package_caches.rs`, `src/commands/purge/scan/docker.rs`
- **Tests**: `src/app_detector.rs` "discover_finds_nested_projects_but_not_flutter_platform_dirs"
- **Spec**: [Defer container scan roots to nested projects and protect Flutter platform folders](../purge.md#defer-container-scan-roots-to-nested-projects-and-protect-flutter-platform-folders)
