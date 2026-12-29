# Configuration features

## Disk pressure thresholds and persistent TOML settings

- **Id**: `config.settings`
- **What**: Evaluate `ok`/`warn`/`critical` free-space levels per mounted volume with large-disk percentage caps and list, get, set, or unset settings across flags, `DEV_*` env vars, and `config.toml`.
- **State**: ready
- **Where**: `src/config.rs`, `src/disk.rs`, `src/sys.rs`, `src/commands/config_cmd.rs`
- **Tests**: `src/config.rs` "precedence_flag_env_file_default"
- **Spec**: [Cap percentage disk warnings on large volumes](../config.md#cap-percentage-disk-warnings-on-large-volumes)
