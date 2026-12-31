# Configuration and disk thresholds

`config` and `disk` resolve user disk-space thresholds and plan settings across CLI flags, environment overrides (`DEV_*`), `~/.config/dev/config.toml` (`$XDG_CONFIG_HOME/dev/config.toml`), and defaults, while preserving user comments and formatting in `config.toml`.

## Decisions

### Cap percentage disk warnings on large volumes

- **What**: A volume enters `Warn` when `free < warn_free` (20 GB) OR (`pct < warn_pct` [15%] AND `free < warn_cap` [100 GB]), and `Critical` when `free < critical_free` (5 GB) OR (`pct < critical_pct` [5%] AND `free < critical_cap` [25 GB]), with cross-key validation forbidding `critical > warn`.
- **Why**: On a 4 TB external SSD, a bare 15% threshold warns permanently with 500+ GB still free, training users and agents to ignore warnings, while small 64 GB volumes need percentage triggers before hitting a fixed 20 GB floor.
- **Who**: `disk::level`, `dev`, `dev agent status`, `dev agent plan`, `dev agent clean`, and `dev config`.
- **When**: 2026-12-19, recorded.
- **Where**: `src/engine/disk.rs` (`Thresholds`, `level`, `volumes`), `src/engine/config.rs` (`Config`, `KEYS`), `src/commands/config.rs` (`run`).
- **How**: `disk::level` evaluates `free < abs || (pct < p && free < cap)` for critical then warn; `Config::load` fails closed on invalid TOML, bad `DEV_*` env vars, or `critical > warn`, while `Config::load_lenient` lets `dev config set/unset` repair an inconsistent file and `toml_edit` preserves unrelated TOML comments/keys.
- **How much**: 13 typed config keys; atomic `.toml.tmp` rename on save.

### Lists of names are one comma-separated string

- **What**: `ram.apps` and `ram.protect` hold names as one string with commas, in `NAME_KEYS` next to the number keys.
- **Why**: This repository is public, so the app and program names of one user belong in the local config; the same text works in `DEV_RAM_PROTECT` and in the file, and no number key had to change its type.
- **Who**: `dev config` and `dev free-ram-space`.
- **When**: 2026-12-31, recorded.
- **Where**: `src/engine/config.rs` (`NAME_KEYS`, `split_names`, `resolve_names`), `src/commands/config.rs` (`write_names`).
- **How**: Empty parts are dropped; environment wins over the file; `unset` empties the list.
- **How much**: 2 keys. A name with a comma cannot be written.
