.DEFAULT_GOAL := help
SPECS := python3 tools/ai/specs
RULES := python3 tools/ai/rules
IGNORES := python3 tools/ai/ignores.py
SINCE ?=
Q ?=
FILE ?=
F ?=
FILES ?=
SPEC ?=
SET ?= default
LAST ?= 5
CMD ?= cargo run -q -- agent status

.PHONY: help setup install clean run build build_release build_install build_uninstall build_skill build_site \
	test test_unit test_e2e test_e2e_real test_mutation \
	format lint lint_fmt lint_clippy lint_skill lint_rules lint_specs lint_ignores \
	check check_quick check_change \
	release_preview release_git deps_update logs_disk logs_runs \
	secrets_check secrets_run \
	specs_ask specs_why specs_log specs_show specs_tests \
	tasks_list tasks_save tasks_load \
	rules_prove rules_due rules_render rules_tighten

help: ## list all commands
	@awk 'BEGIN {FS = ":.*## "} /^[a-z][a-z0-9_]*:.*## / {printf "  %-18s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

setup: ## configure hooks, fetch dependencies, verify secrets and tests
	@bash tools/scripts/setup.sh

install: build_install ## install dev binary locally via cargo

clean: ## remove build artifacts and local spec index
	@cargo clean
	@rm -rf .spec-index

run: ## run dev disk status
	@cargo run -q -- agent status

build: ## compile debug binary
	@cargo build

build_release: ## compile optimized release binary
	@cargo build --release

build_install: ## install dev binary locally via cargo
	@cargo install --path . --force

build_uninstall: ## uninstall local dev binary
	@cargo uninstall dev

build_skill: ## regenerate skills/dev/SKILL.md from CLI
	@cargo run -q -- agent skill > skills/dev/SKILL.md

build_site: ## build static marketing site into site/dist
	@bash site/build.sh site/dist

test: ## run unit, checker, and mocked e2e tests
	@$(MAKE) --no-print-directory test_unit
	@$(MAKE) --no-print-directory test_e2e

test_unit: ## run Rust unit tests and AI checker self-tests
	@python3 tools/ai/test_checks.py
	@if [ -f src/lib.rs ]; then cargo test --lib --bins; else cargo test --bins; fi

test_e2e: ## run headless CLI and TUI e2e scenarios against mocked backend
	@DEV_E2E_MODE=mock cargo test --tests

test_e2e_real: ## run headless CLI and TUI e2e scenarios against real OS backend
	@DEV_E2E_MODE=real cargo test --tests

test_mutation: ## run targeted regression and mutation verification
	@python3 tools/ai/test_mutation.py

format: ## format all Rust source and test files
	@cargo fmt

lint: ## run formatting, clippy, skill, ignores, specs, and AI rules checks
	@$(MAKE) --no-print-directory lint_fmt
	@$(MAKE) --no-print-directory lint_clippy
	@$(MAKE) --no-print-directory lint_skill
	@$(MAKE) --no-print-directory lint_ignores
	@$(MAKE) --no-print-directory lint_specs
	@$(MAKE) --no-print-directory lint_rules

lint_fmt: ## verify Rust formatting without modifying files
	@python3 tools/ai/check_rust.py fmt

lint_clippy: ## run strict cargo clippy across all targets
	@cargo clippy --all-targets -- -D warnings

lint_skill: ## verify skills/dev/SKILL.md matches CLI output
	@cargo run -q -- agent skill --check skills/dev/SKILL.md

lint_rules: ## check the AI rules ledger and rule limits
	@$(RULES) check

lint_specs: ## check decision specs, feature links, instruction paths, and tasks
	@$(SPECS) check

lint_ignores: ## verify git, search, and code graph visibility and secret ignores
	@$(IGNORES) check --all

check: ## run all lints, spec gate, and tests before a push
	@$(MAKE) --no-print-directory lint
	@$(MAKE) --no-print-directory check_change
	@$(MAKE) --no-print-directory test

check_quick: ## run fast rule checks and unit tests on space-separated FILES
	@if [ -n "$(FILES)" ]; then \
		$(RULES) quick $(FILES); \
		if [ -f src/lib.rs ]; then cargo test --lib --bins -q; else cargo test --bins -q; fi; \
	else \
		$(RULES) check; \
	fi

check_change: ## gate changed files against decision specs and features
	@$(SPECS) gate

release_preview: ## preview version, tag, and commits since last release
	@bash tools/scripts/release_preview.sh

release_git: ## verify checks and tag/push release on main
	@bash tools/scripts/release_git.sh

deps_update: ## update Cargo.lock dependencies and verify make check
	@bash tools/scripts/deps_update.sh

logs_disk: ## display the latest deletion log entries
	@cargo run -q -- free-disk-space --log

logs_runs: ## display the output of the last free-* runs: LAST=5
	@bash tools/scripts/logs_runs.sh "$(LAST)"

secrets_check: ## verify 1Password service account scope and proj-cli-dev variables
	@bash tools/scripts/secrets_check.sh

secrets_run: ## run CMD with managed variables from 1Password (SET=default CMD="...")
	@bash tools/scripts/secrets_run.sh "$(SET)" $(CMD)

specs_ask: ## search ranked spec sections: Q="question"
	@$(SPECS) ask "$(Q)"

specs_why: ## list decisions and features that govern FILE
	@$(SPECS) why "$(FILE)"

specs_log: ## list decisions by date: SINCE=2026-01-01
	@$(SPECS) log --since "$(SINCE)"

specs_show: ## show code and tests of one feature: F=id
	@$(SPECS) show "$(F)"

specs_tests: ## list tests of features that own FILES
	@$(SPECS) tests $(FILES)

tasks_list: ## list done and open tasks by spec: SPEC=part
	@$(SPECS) tasks "$(SPEC)"

tasks_save: ## export beads tasks to .beads/issues.jsonl
	@bd export -o .beads/issues.jsonl

tasks_load: ## import beads tasks from .beads/issues.jsonl
	@bd import .beads/issues.jsonl

rules_prove: ## plant each rule violation and verify detection
	@$(RULES) prove

rules_due: ## check for expired rules or newer tool versions
	@$(RULES) due

rules_render: ## render docs/ai/rules.md from tools/ai/rules.json
	@$(RULES) render

rules_tighten: ## lower rule limits to current violation counts
	@$(RULES) tighten
