# Run log features

## Output of past free-* runs

- **Id**: `run-log.record`
- **What**: Keep the command, version, exit code, time and output of every `dev free`, `dev free-disk-space` and `dev free-ram-space` run in one local file, and print the last ones.
- **State**: ready
- **Where**: `src/engine/run_log.rs`
- **Tests**: `tests/e2e_cli.rs` "free_runs_keep_their_output_for_later_study", `src/engine/run_log.rs` "every_run_adds_one_line_that_holds_what_was_shown"
- **Spec**: [Keep the output of every free run](../run-log.md#keep-the-output-of-every-free-run)
