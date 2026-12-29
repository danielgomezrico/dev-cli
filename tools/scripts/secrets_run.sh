#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
VAULT="$(tr -d '[:space:]' < "$ROOT/tools/ai/vault.txt")"

if [[ $# -lt 2 ]]; then
  echo "usage: tools/scripts/secrets_run.sh <set> <command...>" >&2
  exit 2
fi

SET_NAME="$1"
shift

if [[ "$SET_NAME" == "default" ]]; then
  SET_FILE="$ROOT/.env.op"
else
  SET_FILE="$ROOT/.env.${SET_NAME}.op"
fi

if [[ ! -f "$SET_FILE" ]]; then
  echo "secrets_run: variable set file not found: $SET_FILE" >&2
  exit 1
fi

if [[ ! "$VAULT" =~ ^proj-[a-z0-9-]+$ ]]; then
  echo "secrets_run: invalid vault name in tools/ai/vault.txt: $VAULT" >&2
  exit 1
fi

while IFS= read -r line || [[ -n "$line" ]]; do
  [[ -z "${line// }" || "$line" =~ ^# ]] && continue
  if [[ ! "$line" =~ ^[A-Z][A-Z0-9_]*=op://${VAULT}/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(/[A-Za-z0-9_.-]+)?$ ]]; then
    var_name="${line%%=*}"
    echo "secrets_run: variable ${var_name} in $(basename "$SET_FILE") must reference op://${VAULT}/..." >&2
    exit 1
  fi
done < "$SET_FILE"

if [[ -z "${OP_SERVICE_ACCOUNT_TOKEN:-}" ]]; then
  if command -v security >/dev/null 2>&1; then
    TOKEN="$(security find-generic-password -s "claude-op-service-account" -w 2>/dev/null || true)"
    if [[ -n "$TOKEN" ]]; then
      export OP_SERVICE_ACCOUNT_TOKEN="$TOKEN"
    fi
  fi
fi

if [[ -z "${OP_SERVICE_ACCOUNT_TOKEN:-}" ]]; then
  echo "secrets_run: OP_SERVICE_ACCOUNT_TOKEN is missing (and not in Keychain claude-op-service-account). Refusing personal or desktop 1Password fallback." >&2
  exit 1
fi

OP_BIN="${HOME}/.local/bin/op"
if [[ ! -x "$OP_BIN" ]]; then
  OP_BIN="$(command -v op || true)"
fi
if [[ -z "$OP_BIN" ]]; then
  echo "secrets_run: 1Password CLI (op) is not installed." >&2
  exit 1
fi

exec "$OP_BIN" run --env-file="$SET_FILE" -- "$@"
