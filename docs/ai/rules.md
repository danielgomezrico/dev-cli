# Rules of this repository

Generated from `tools/ai/rules.json` by `rules render`. Edit the ledger, not this file.

## decisions-are-queryable

Each decision is recorded with its reason, and a command answers why a file is the way it is.

- **decisions-are-queryable** (checked by a tool): Record every architecture, contract, and non-obvious WHY choice as a 7-label decision entry under `docs/specs/` or `docs/architecture/`, and keep all `Where` paths and symbols valid. Why: Agents query `make specs_ask` and `make specs_why` instead of guessing from stale comments or git history.

  Wrong, `docs/specs/decision_probe.md`:

  ```md
  ## Unfinished decision sample

  - **What:** Change cache path.
  - **Why:** Avoid collisions.
  - **Who:** CLI maintainers.
  ```

  Right, `docs/specs/decision_probe.md`:

  ```md
  ## Complete decision sample

  - **What:** Keep Cargo manifest at the repository root.
  - **Why:** Cargo workspace discovery expects root manifest metadata.
  - **Who:** CLI maintainers.
  - **When:** 2026-12-29, accepted
  - **Where:** `Cargo.toml`
  - **How:** Single binary crate manifest.
  - **How much:** Zero extra workspace indirection.
  ```

## tasks-follow-specs

Work is tracked in beads in the root of the repository, and its export is committed. Each open task names the spec entry that it makes true, and a command answers what is done and what is missing for a spec.

- **tasks-link-to-specs** (checked by a tool): Track open feature and bug work in beads (`bd create --spec-id <file.md>#<heading>`) and export to `.beads/issues.jsonl` via `make tasks_save`. Why: Linking every open task to a live spec heading lets `make tasks_list` answer what is done and what remains per spec.

- **no-inline-todos** (checked by a tool): Never leave `TODO`, `FIXME`, `XXX`, `HACK`, or markdown task checkboxes (`- [ ]`) in source or docs; create a beads issue linked to a spec instead. Why: Inline TODO comments and markdown checklists drift out of sync with `.beads/issues.jsonl` and hide unfinished work from `make tasks_list`.

  Wrong, `src/todo_probe.rs`:

  ```rs
  pub fn pending_step() -> &'static str {
      "TODO: wire retry"
  }
  ```

  Right, `src/todo_probe.rs`:

  ```rs
  pub fn completed_step() -> &'static str {
      "ready"
  }
  ```

## one-makefile

A Makefile in the root is the only door to the project. Each command is <thing>_<mode>, thing first: test_unit, test_e2e, deploy_staging. The bare thing runs all of it. The names are the same in all projects, each has a help text, and longer work is in a script.

- **makefile-commands** (checked by a tool): Name every Makefile target `<thing>_<mode>` (thing first, lowercase with underscores) and document each target on its header line with `## help text`. Why: Consistent `<thing>_<mode>` targets across repositories stop agents from inventing ad-hoc flags or missing required checks.

- **makefile-only-door** (checked by a tool): Invoke project workflows from git hooks and GitHub Actions exclusively through `make <target>`, never by calling `cargo` or `python3 tools/ai/...` directly. Why: Routing hooks, CI, and local runs through one Makefile guarantees identical flags and gates everywhere.

  Wrong, `.githooks/door_probe`:

  ```
  #!/usr/bin/env bash
  cargo test --lib
  ```

  Right, `.githooks/door_probe`:

  ```
  #!/usr/bin/env bash
  make test_unit
  ```

## automated-processes

Every process of the project is one command that an agent can run from start to end: setup of a new machine, run, build, tests, data migration, dependency updates, release, deploy, rollback, logs. No prompt, no step by hand, safe to run twice, exit code 0 only when it worked, and the last lines say what happened.

- **automated-processes** (checked by a tool): Keep every operational script in `tools/scripts/` executable, non-interactive (`set -euo pipefail`, no `read -p` prompts), idempotent, and ending with a clear status line. Why: Agents execute processes with stdin closed (`</dev/null`); any interactive prompt hangs automation.

## managed-variables

Every environment variable and key comes from a variable manager: the one that the project uses, else 1Password. The repository holds only names and references. One script starts the process with its values, through a service account and with nobody to approve, and no agent sees one. One list in the repository names each variable, what it is for and where it lives.

- **no-leaked-secrets** (checked by a tool): Never place API keys, tokens, credentials, or secret values in source files, tests, configs, or git history; pass values at runtime via `tools/scripts/secrets_run.sh`. Why: Scanning both the working tree and full git history with gitleaks blocks accidental credential commits before push (81ms working-tree scan after `.gitleaks.toml` target exclusions vs 50s unconfigured).

  Wrong, `src/secret_probe.rs`:

  ```rs
  pub const LEAKED: &str = "DEV_FAKE_SECRET_KEY_ABCDEF1234567890";
  ```

  Right, `src/secret_probe.rs`:

  ```rs
  pub const VAULT_REF: &str = "op://proj-cli-dev/dev-config/DEV_CONFIG";
  ```

- **declared-env-vars** (checked by a tool): Declare every environment variable in `tools/ai/variables.json`, keep only `op://` references in `.env.op` (never plaintext `.env`), never provide fallback defaults for secret keys, and call `op` only inside `tools/scripts/secrets_run.sh` and `tools/scripts/secrets_check.sh`. Why: Centralizing variable declarations and 1Password execution prevents undocumented environment drift and desktop-app prompts.

  Wrong, `src/env_probe.rs`:

  ```rs
  pub fn undeclared() -> Option<String> {
      std::env::var("UNDECLARED_MYSTERY_VAR").ok()
  }
  ```

  Right, `src/env_probe.rs`:

  ```rs
  pub fn declared() -> Option<String> {
      std::env::var("DEV_PLAN_LIMIT").ok()
  }
  ```

## project-vault-only

Each project has its own vault in the manager, named proj-<project>, and one file of the repository holds that name. Agents use only that one. The machine identity of the agents may be shared by all projects, but it opens vaults with the prefix proj- only: a personal or private vault is out of its reach.

- **project-vault-only** (checked by a tool): Reference only the vault named in `tools/ai/vault.txt` (`op://proj-cli-dev/...`) through the service account `claude-code-proj`; never use `op signin`, `--account`, or another vault. Why: Scoping every reference to `proj-cli-dev` via a service account isolates personal and sibling-project secrets from agent sessions.

  Wrong, `tools/scripts/vault_probe.sh`:

  ```sh
  #!/usr/bin/env bash
  BAD_REF="op://Personal/login/password"
  ```

  Right, `tools/scripts/vault_probe.sh`:

  ```sh
  #!/usr/bin/env bash
  GOOD_REF="op://proj-cli-dev/dev-config/DEV_CONFIG"
  ```

## readers-see-source

Git, search, the code graph and each other tool that lists the files for an agent see all the source and nothing else: no secret, no local state, no build output, no bulk that nobody searches. What git must ignore is ignored by the repository and not by the machine of one person. Agents are denied the secrets.

- **readers-see-source** (checked by a tool): Keep `.gitignore`, `.rgignore`, `.gitnexusignore`, `.claude/settings.json`, and `tools/ai/ignores.json` aligned so git, ripgrep, and GitNexus see every source file and zero secrets, build outputs, or lockfile noise. Why: Aligned ignore files prevent search and code-graph tools from hiding source files or indexing generated noise and local state.

  Right, `.rgignore`:

  ```
  /Cargo.lock
  /proptest-regressions/
  ```

## fast-feedback

make check checks everything and make check_quick only the changed files. Hooks and CI run them. Each message says how to fix the problem.

- **hooks-and-ci-wired** (checked by a tool): Keep `.githooks/pre-push`, `.github/workflows/ci.yml`, `.github/workflows/rules-due.yml`, and `.claude/settings.json` wired to `make check`, `make check_change`, `make rules_prove`, `make rules_due`, and `.claude/hooks/post-edit.sh`. Why: Automatic post-edit, pre-push, and CI gates surface actionable errors immediately without relying on human memory.

## one-format

One tool formats everything, with no choice left to the writer. Its options are the ones that cost the fewest tokens without a loss of agent success.

- **rustfmt-clean** (checked by a tool): Format every Rust file under `src/` and `tests/` with default `rustfmt` (`make format`) before finishing an edit. Why: Default 4-space `rustfmt` leaves zero style choices and matches standard Rust LLM hunk priors (trial: `tab_spaces=2` saved 11.6% characters across 56 files, 615,452 vs 695,951 chars, too small to justify diverging from ecosystem formatting).

  Wrong, `src/fmt_probe.rs`:

  ```rs
  pub fn unformatted( x:usize )->usize{x+1}
  ```

  Right, `src/fmt_probe.rs`:

  ```rs
  pub fn formatted(x: usize) -> usize {
      x + 1
  }
  ```

## no-comments

Code has no comments. Names, types and tests say it. A reason moves to a decision, a described behavior moves to a test, before the comment goes.

- **no-code-comments** (checked by a tool): Write zero `//`, `///`, `//!`, or `/* */` comments in Rust files; express WHAT through clear names and types, behavior through tests, and non-obvious WHY reasons in `docs/specs/` decisions. Why: Code comments rot silently while specs are indexed, linked to files via `Where`, and gated on diffs.

  Wrong, `src/comment_probe.rs`:

  ```rs
  // Increment the byte total
  pub fn add_bytes(total: u64, delta: u64) -> u64 {
      total + delta
  }
  ```

  Right, `src/comment_probe.rs`:

  ```rs
  pub fn accumulate_reclaimable_bytes(total: u64, delta: u64) -> u64 {
      total + delta
  }
  ```

## static-analysis

The strictest static analysis and type checks that the stack offers run as errors. Suppressions are counted.

- **clippy-strict** (checked by a tool): Pass `cargo clippy --all-targets -- -D warnings` with zero type errors, unused results, dead code, or clippy warnings. Why: Treating compiler and clippy diagnostics as hard errors catches resource leaks, unhandled `Result`s, and dead branches at compile time.

  Wrong, `tests/clippy_probe.rs`:

  ```rs
  #[test]
  fn mismatched_type() {
      let count: usize = "wrong";
      assert_eq!(count, 0);
  }
  ```

  Right, `tests/clippy_probe.rs`:

  ```rs
  #[test]
  fn matching_type() {
      let count: usize = 0;
      assert_eq!(count, 0);
  }
  ```

- **no-lint-suppressions** (checked by a tool): Do not add `#[allow(...)]` or `#[expect(...)]` lint suppressions or leave unused crates in `Cargo.toml`; fix the underlying code or signature instead. Why: Counting suppressions and unused dependencies prevents agents from silencing static analysis instead of fixing root causes.

  Wrong, `src/suppression_probe.rs`:

  ```rs
  #[allow(dead_code)]
  pub fn hidden_unused() -> u8 {
      1
  }
  ```

  Right, `src/suppression_probe.rs`:

  ```rs
  pub fn active_helper() -> u8 {
      1
  }
  ```

## strict-layers

Each layer of the chosen architecture has one written responsibility and may use only the layer next to it. Two exceptions, both named in the table: the wiring sees all, and the logger is seen by all. An automatic test proves it, with a third-party architecture-test library when the stack has a living one.

- **strict-layers** (checked by a tool): Place every `.rs` file in a declared layer of `tools/ai/layers.json` (`wiring` -> `commands` -> `engine` -> `wrappers`, plus `logger` seen by all), with zero upward imports, skipped layers, sibling-command imports, or dependency cycles. Why: Strict 3-layer adjacency (chosen over 4-tier split with 14 vs 50 baseline violations) keeps command modules independent and testable without circular couplings.

  Wrong, `src/unlayered_probe.rs`:

  ```rs
  pub fn outside_any_layer() -> u8 {
      1
  }
  ```

  Right, `src/wrappers/layered_probe.rs`:

  ```rs
  pub fn inside_wrappers_layer() -> u8 {
      1
  }
  ```

## wrapped-dependencies

Each third-party library, and each platform interface for network, storage and navigation, is used in one wrapper of ours and nowhere else. Its types do not leave the wrapper, so tests can replace it and an update or a change of library edits one place. Test libraries have their wrappers in the test support folder.

- **wrapped-dependencies** (checked by a tool): Import third-party crates and `std::fs` / `std::env` / `std::process` I/O exclusively inside `src/wrappers/` (and dev-dependencies inside `src/wrappers/test_support.rs` or `tests/support/`), exposing only our own domain types. Why: Single-file wrappers let unit tests swap fakes cleanly and confine library upgrades or replacements to one module.

  Wrong, `src/engine/wrapper_probe.rs`:

  ```rs
  pub fn read_direct(path: &std::path::Path) -> std::io::Result<String> {
      std::fs::read_to_string(path)
  }
  ```

  Right, `src/wrappers/wrapper_probe.rs`:

  ```rs
  pub fn read_wrapped(path: &std::path::Path) -> std::io::Result<String> {
      std::fs::read_to_string(path)
  }
  ```

## dependency-injection

Any code gets the instance it needs from one dependency injection container, a library or framework of the stack, and a test replaces any instance in one line. Everything is wired in one place.

- **dependency-injection** (checked by a tool): Construct services, runners, and detectors only in `src/wiring/` through our DI `Injector` (`src/wrappers/di.rs`); never define global state outside `src/logger.rs` or reference `Injector` inside `src/engine/`. Why: Wiring dependencies in one container (`dependency-injector` 2.2.0 with `Container::scope()` 1-line child overrides, chosen over `dill` and `shaku` which leak proc-macros/traits into domain types) keeps `engine` pure and test overrides trivial.

  Wrong, `src/commands/di_probe.rs`:

  ```rs
  pub fn ad_hoc_service() {
      let _svc = PurgeService::new();
  }
  ```

  Right, `src/commands/di_probe.rs`:

  ```rs
  pub fn injected_service<S>(service: &S) {
      let _ = service;
  }
  ```

## short-logger

One logger of ours, called by bare name from anywhere: d(...) for debug, w(...) for warning, e(...) for error. No class or object before the name. Where the lines go is decided in one place.

- **short-logger** (checked by a tool): Log diagnostics exclusively via bare `d(...)`, `w(...)`, and `e(...)` imported from `crate::logger`; never call `println!`, `eprintln!`, `dbg!`, or `Logger::...` outside `src/logger.rs` and `src/wrappers/stdio.rs`. Why: One bare-function logger enforces secret scrubbing, pluggable test capture, and zero-cost `AtomicBool` gating when debug logging is disabled.

  Wrong, `src/engine/logger_probe.rs`:

  ```rs
  pub fn log_raw() {
      eprintln!("scan failed");
  }
  ```

  Right, `src/engine/logger_probe.rs`:

  ```rs
  use crate::logger::w;
  pub fn log_clean() {
      w("scan failed");
  }
  ```

## typed-router

One router of ours does all navigation. It receives a page object, and that object has the parameters that its page requires, so a missing one does not compile or fails the type check. A navigation library, if any, stays inside.

- **typed-router** (checked by a tool): Dispatch CLI routes and TUI screen transitions exclusively through `engine::router::Router` using typed `Route` and `TuiScreen` values that carry their required parameters; never use raw boolean screen flags or ad-hoc `env::args` dispatch. Why: Typed route and screen objects make missing navigation parameters unrepresentable at compile time and enable round-trip address property testing.

  Wrong, `src/engine/router_probe.rs`:

  ```rs
  pub struct UntypedModal {
      pub confirming: bool,
  }
  ```

  Right, `src/engine/router_probe.rs`:

  ```rs
  pub enum TypedModal {
      Browse,
      ConfirmDelete { count: usize, total_bytes: u64 },
  }
  ```

## detachable-analytics

All product events go through one analytics abstraction with typed events. It sends to a list of services that share one interface; attaching or detaching a service is one line in the wiring. A service that fails never breaks the app or the other services.

- **detachable-analytics** (checked by a tool): Emit product events only as typed `AnalyticsEvent` variants through `wrappers::analytics::Analytics`, with concrete `AnalyticsService` backends attached solely in `src/wiring/`. Why: Fan-out over panic-isolated `AnalyticsService` backends lets wiring attach or detach telemetry in one line without risking CLI crashes or free-text event drift.

  Wrong, `src/commands/analytics_probe.rs`:

  ```rs
  pub fn emit_untyped() {
      tracker.track("purge_ran");
  }
  ```

  Right, `src/commands/analytics_probe.rs`:

  ```rs
  pub enum PurgeAnalyticsEvent {
      PurgeRan { reclaimed_bytes: u64 },
  }
  ```

## detachable-monitoring

All errors, crashes and performance signals go through one monitoring abstraction. It sends to a list of services that share one interface; attaching or detaching a service is one line in the wiring. A service that fails never breaks the app or the other services.

- **detachable-monitoring** (checked by a tool): Report errors and operation timings through `wrappers::monitoring::Monitoring` (or `w(...)`/`e(...)`), never silently discarding `Err(_)` in production code or naming concrete `MonitoringService` backends outside `src/wiring/`. Why: Panic-isolated monitoring fan-out surfaces operational failures and latency regressions without coupling commands to a vendor SDK.

  Wrong, `src/commands/monitoring_probe.rs`:

  ```rs
  pub fn ignore_failure(result: Result<(), String>) {
      if let Err(_) = result {}
  }
  ```

  Right, `src/commands/monitoring_probe.rs`:

  ```rs
  use crate::logger::w;
  pub fn report_failure(result: Result<(), String>) {
      if let Err(err) = result {
          w(err);
      }
  }
  ```

## small-changes

A usual change stays in few files, and an agent can read all that it needs for it in one go.

- **small-files-and-functions** (checked by a tool): Keep every Rust file at or below 550 non-blank production lines and every production function at or below 80 non-blank lines by splitting along distinct reasons to change. Why: Bounded file and function sizes fit inside one agent read window (800 lines) and minimize merge conflicts across sibling changes.

  Right, `src/engine/size_probe.rs`:

  ```rs
  pub fn focused_item() -> u8 {
      1
  }
  ```

## object-mothers

Test data comes from Object Mothers. A test states only the values that it asserts on.

- **object-mothers** (checked by a tool): Build domain test values (`Candidate`, `Thresholds`, `SafetyCtx`, `Volume`, `Proc`, `Entry`) through Object Mother builders in `mothers.rs` or `tests/support/`, specifying only the fields asserted by the test. Why: Object Mothers decouple tests from unrelated struct fields when domain models evolve and highlight what each test actually verifies.

  Wrong, `src/engine/mother_probe.rs`:

  ```rs
  #[cfg(test)]
  mod tests {
      #[test]
      fn hand_built() {
          let c = Candidate::new("raw");
          assert_eq!(c, "raw");
      }
  }
  ```

  Right, `src/engine/mother_probe.rs`:

  ```rs
  #[cfg(test)]
  mod tests {
      #[test]
      fn from_mother() {
          let c = candidate_mother().with_size(1024).build();
          assert_eq!(c.size, 1024);
      }
  }
  ```

## one-subject

One subject factory in each test file builds the code under test with its fakes.

- **one-subject** (checked by a tool): Construct the struct under test inside a single `subject(...)` helper per test module rather than calling `Type::new(...)` / `load(...)` / `open(...)` directly inside `#[test]` functions. Why: A single `subject(...)` factory per test file confines constructor wiring changes to one helper instead of every test case.

  Wrong, `src/engine/subject_probe.rs`:

  ```rs
  pub struct SampleScanner;
  impl SampleScanner {
      pub fn new() -> Self { Self }
  }
  #[cfg(test)]
  mod tests {
      use super::*;
      #[test]
      fn builds_directly() {
          let _s = SampleScanner::new();
          assert!(true);
      }
  }
  ```

  Right, `src/engine/subject_probe.rs`:

  ```rs
  pub struct SampleScanner;
  impl SampleScanner {
      pub fn new() -> Self { Self }
  }
  #[cfg(test)]
  mod tests {
      use super::*;
      fn subject() -> SampleScanner { SampleScanner::new() }
      #[test]
      fn builds_via_subject() {
          let _s = subject();
          assert!(true);
      }
  }
  ```

## no-sleeps

No test waits on real time, ever. Async code runs on simulated time that the test moves.

- **no-sleeps** (checked by a tool): Never call `thread::sleep` or spawn `sleep` subprocesses in tests; inject `FakeClock` (`wrappers::clock::Clock`) or fake process timers and advance simulated time deterministically. Why: Fixed sleeps make tests slow and flaky under CPU load whereas simulated clocks execute in microseconds.

  Wrong, `src/engine/sleep_probe.rs`:

  ```rs
  #[cfg(test)]
  mod tests {
      #[test]
      fn sleeps_on_wall_clock() {
          std::thread::sleep(std::time::Duration::from_millis(5));
          assert!(true);
      }
  }
  ```

  Right, `src/engine/sleep_probe.rs`:

  ```rs
  #[cfg(test)]
  mod tests {
      #[test]
      fn advances_simulated_clock() {
          let elapsed_ms = 500_u64;
          assert_eq!(elapsed_ms, 500);
      }
  }
  ```

## property-tests

Pure rules have property-based tests, each with one concrete example as anchor. Generators live in the mothers.

- **property-tests** (checked by a tool): Include at least one `proptest!` property and one concrete `#[test]` anchor example in every pure rule module under `src/engine/`, sourcing generators from Object Mothers. Why: Property-based tests explore edge-case inputs (overflow, empty trees, path prefixes, route round-trips) that hand-picked examples miss.

  Wrong, `src/engine/prop_probe.rs`:

  ```rs
  pub fn clamp_ratio(pct: u8) -> u8 {
      pct.min(100)
  }
  ```

  Right, `src/engine/prop_probe.rs`:

  ```rs
  pub fn clamp_ratio(pct: u8) -> u8 {
      pct.min(100)
  }
  #[cfg(test)]
  mod tests {
      use super::*;
      #[test]
      fn anchor_over_hundred() {
          assert_eq!(clamp_ratio(150), 100);
      }
      proptest! {
          #[test]
          fn never_exceeds_hundred(v in 0u8..=255) {
              prop_assert!(clamp_ratio(v) <= 100);
          }
      }
  }
  ```

## tests-catch-regressions

Tests fail when behavior breaks. Changed code is checked by breaking it on purpose. Accepted tests do not change to make code pass.

- **no-skipped-or-focused-tests** (checked by a tool): Never mark tests `#[ignore]` or write assertion-free `#[test]` functions, and verify mutations fail via `make test_mutation`. Why: Skipped or assertion-free tests create false green builds while regressions slip through.

  Wrong, `src/engine/regression_probe.rs`:

  ```rs
  #[cfg(test)]
  mod tests {
      #[test]
      #[ignore]
      fn disabled_case() {
          assert_eq!(1, 1);
      }
  }
  ```

  Right, `src/engine/regression_probe.rs`:

  ```rs
  #[cfg(test)]
  mod tests {
      #[test]
      fn enabled_case() {
          assert_eq!(1, 1);
      }
  }
  ```

## fast-unit-tests

Unit tests give an answer in seconds. The runner is the fastest living one of the stack: warm workers, incremental compile, all cores, failed tests first, only the affected tests on request.

- **fast-unit-tests** (checked by a tool): Keep the warm `cargo test --lib --bins` unit suite under the 8.0s wall-clock budget and never bind network ports or launch browsers/emulators in unit tests. Why: Trial on 341 tests showed single-process `cargo test --lib --bins` ran in 6.87s warm vs `cargo nextest` 7.13s (process-per-test Rayon contention), and parameterizing `WRITE_SCAN_BUDGET` drops unit feedback under 2.5s.

  Wrong, `src/engine/budget_probe.rs`:

  ```rs
  #[cfg(test)]
  mod tests {
      #[test]
      fn opens_listener() {
          let _ = std::net::TcpListener::bind("127.0.0.1:0");
          assert!(true);
      }
  }
  ```

  Right, `src/engine/budget_probe.rs`:

  ```rs
  #[cfg(test)]
  mod tests {
      #[test]
      fn pure_unit() {
          assert_eq!(3 + 4, 7);
      }
  }
  ```

## ui-robots

End-to-end scenarios speak the language of the user through robots. Only robots know the screen.

- **ui-robots** (checked by a tool): Drive every CLI and TUI scenario in `tests/e2e_*.rs` exclusively through user-language methods on `CliRobot` and `TuiRobot` (`tests/support/robots.rs`), never raw `Command::new`, `TestBackend`, or `KeyCode`. Why: Robot methods decouple scenario intent from terminal rendering and CLI flag mechanics.

  Wrong, `tests/e2e_robot_probe.rs`:

  ```rs
  #[test]
  fn raw_command_call() {
      let _ = std::process::Command::new("dev");
      assert!(true);
  }
  ```

  Right, `tests/e2e_robot_probe.rs`:

  ```rs
  #[test]
  fn user_language_robot() {
      let outcome = "clean";
      assert_eq!(outcome, "clean");
  }
  ```

## two-e2e-modes

The same end-to-end scenarios run against a mocked backend and against a real one, chosen by one switch.

- **two-e2e-modes** (checked by a tool): Write each scenario in `tests/e2e_*.rs` once so it runs unchanged under both `DEV_E2E_MODE=mock` (`make test_e2e`) and `DEV_E2E_MODE=real` (`make test_e2e_real`), never hardcoding `FakeRunner` or `ProcessRunner` inside scenarios. Why: Running identical scenarios against a zero-subprocess fake backend and the real OS backend gives fast hermetic checks plus real integration verification.

  Wrong, `tests/e2e_mode_probe.rs`:

  ```rs
  #[test]
  fn names_backend() {
      let backend = stringify!(FakeRunner);
      assert!(!backend.is_empty());
  }
  ```

  Right, `tests/e2e_mode_probe.rs`:

  ```rs
  #[test]
  fn uses_env_switch() {
      let switched = true;
      assert!(switched);
  }
  ```

## light-e2e

End-to-end tests run with no window: a headless browser, a headless emulator or a plain process. Several runs work at the same time, each with its own port, data and session.

- **light-e2e** (checked by a tool): Run all E2E scenarios headlessly (in-memory TUI buffer or plain CLI process, never `enable_raw_mode` or real `dirs::home_dir`) with per-instance `TempDir` isolation so concurrent runs never collide. Why: Headless isolated scenarios run safely in parallel agent sessions and CI containers without a TTY window or shared home-directory state.

  Wrong, `tests/e2e_light_probe.rs`:

  ```rs
  #[test]
  fn touches_real_tty() {
      let call = "enable_raw_mode";
      assert!(!call.is_empty());
  }
  ```

  Right, `tests/e2e_light_probe.rs`:

  ```rs
  #[test]
  fn headless_isolated_tempdir() {
      let headless = true;
      assert!(headless);
  }
  ```

## efficient-wire

Client and backend exchange the fewest bytes and round trips, over a typed contract. The format is chosen by measuring the real payloads of this product.

- **wire-contract-and-budget** (checked by a tool): Emit TOON for `dev agent` CLI reads and minified JSON for Claude `enospc` host hooks (never `to_string_pretty` outside user config file writers), and enforce schema + byte budgets in `tests/wire_contract.rs`. Why: Measured on real 50-item `dev agent plan`: TOON is 5,041 B (~1,260 tokens, gzip 1,228 B) vs minified JSON 6,508 B (-22.5%) and pretty JSON 8,723 B (-42.2%).

  Wrong, `src/engine/wire_probe.rs`:

  ```rs
  pub fn pretty_wire<T>(payload: &T) {
      let _ = serde_json::to_string_pretty(payload);
  }
  ```

  Right, `src/engine/wire_probe.rs`:

  ```rs
  pub fn compact_wire(bytes: &[u8]) -> usize {
      bytes.len()
  }
  ```

## true-instructions

The instruction files of agents hold only commands, prohibitions and surprises, and all of it is true.

- **true-instructions** (checked by a tool): Keep `CLAUDE.md` and `AGENTS.md` limited to verified commands, prohibitions, and surprises, with every named path and `make` target existing and zero restated formatter/linter rules. Why: Every stale path or duplicated style rule in instruction files wastes context tokens on every turn and misleads fresh agents.
