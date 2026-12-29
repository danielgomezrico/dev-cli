#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
cd "$ROOT"

if ! command -v cargo >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable </dev/null
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi

rustup component add rustfmt clippy </dev/null >/dev/null 2>&1 || true
git config core.hooksPath .githooks
cargo fetch --locked </dev/null

if command -v bd >/dev/null 2>&1 && [[ -f "$ROOT/.beads/issues.jsonl" ]]; then
  if bd where </dev/null >/dev/null 2>&1; then
    bd import "$ROOT/.beads/issues.jsonl" </dev/null >/dev/null 2>&1 || true
  fi
fi

if [[ -n "${OP_SERVICE_ACCOUNT_TOKEN:-}" ]] || { command -v security >/dev/null 2>&1 && security find-generic-password -s "claude-op-service-account" -w >/dev/null 2>&1; }; then
  bash "$ROOT/tools/scripts/secrets_check.sh" </dev/null
fi

cargo test --locked </dev/null
echo "setup: ok — toolchain $(rustc --version), hooks wired to .githooks, tests green"
