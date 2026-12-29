#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
cd "$ROOT"

cargo update </dev/null
make check </dev/null
echo "deps_update: ok — Cargo.lock updated and make check passed"
