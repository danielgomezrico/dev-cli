#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
cd "$ROOT"

FILE_PATH="$(python3 -c '
import json, sys
raw = sys.stdin.read().strip()
if not raw:
    sys.exit(0)
try:
    d = json.loads(raw)
except Exception:
    sys.exit(0)
inp = d.get("tool_input") or {}
p = inp.get("file_path") or inp.get("path") or ""
print(p)
')"

if [[ -z "$FILE_PATH" || ! -f "$FILE_PATH" ]]; then
  exit 0
fi

if [[ ! -f "$ROOT/tools/ai/rules.json" ]]; then
  exit 0
fi

if ! OUT="$(python3 "$ROOT/tools/ai/rules" quick "$FILE_PATH" 2>&1)"; then
  echo "$OUT" >&2
  exit 2
fi
