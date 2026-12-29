# Configuration features

## Disk pressure thresholds and persistent TOML settings

- **Id**: `config.settings`
- **What**: Evaluate `ok`/`warn`/`critical` free-space levels per mounted volume with large-disk percentage caps and list, get, set, or unset settings across flags, `DEV_*` env vars, and `config.toml`.
- **State**: ready
- **Where**: `src/engine/config.rs`, `src/engine/disk.rs`, `src/wrappers/sys.rs`, `src/commands/config.rs`
- **Tests**: `src/engine/config.rs` "precedence_flag_env_file_default"
- **Spec**: [Cap percentage disk warnings on large volumes](../config.md#cap-percentage-disk-warnings-on-large-volumes)
