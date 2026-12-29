#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
VAULT="$(tr -d '[:space:]' < "$ROOT/tools/ai/vault.txt")"

if [[ ! "$VAULT" =~ ^proj-[a-z0-9-]+$ ]]; then
  echo "secrets_check: vault name must start with proj- (got $VAULT)" >&2
  exit 1
fi

if [[ -z "${OP_SERVICE_ACCOUNT_TOKEN:-}" ]] && command -v security >/dev/null 2>&1; then
  TOKEN="$(security find-generic-password -s "claude-op-service-account" -w 2>/dev/null || true)"
  if [[ -n "$TOKEN" ]]; then
    export OP_SERVICE_ACCOUNT_TOKEN="$TOKEN"
  fi
fi

if [[ -z "${OP_SERVICE_ACCOUNT_TOKEN:-}" ]]; then
  echo "secrets_check: OP_SERVICE_ACCOUNT_TOKEN is missing. Service account required." >&2
  exit 1
fi

OP_BIN="${HOME}/.local/bin/op"
if [[ ! -x "$OP_BIN" ]]; then
  OP_BIN="$(command -v op || true)"
fi
if [[ -z "$OP_BIN" ]]; then
  echo "secrets_check: op CLI is not installed." >&2
  exit 1
fi

"$OP_BIN" vault list --format json </dev/null | python3 -c '
import json, sys
vault_wanted = sys.argv[1]
vaults = json.load(sys.stdin)
bad = [v for v in vaults if not str(v.get("name", "")).startswith("proj-")]
if bad:
    print(f"secrets_check: FAIL — service account can see {len(bad)} vault(s) without prefix proj-", file=sys.stderr)
    sys.exit(1)
if not any(v.get("name") == vault_wanted for v in vaults):
    print(f"secrets_check: FAIL — project vault {vault_wanted} is not accessible", file=sys.stderr)
    sys.exit(1)
print(f"secrets_check: service account scoped strictly to proj-* vaults; {vault_wanted} accessible")
' "$VAULT"

python3 - "$ROOT" "$VAULT" "$OP_BIN" <<'PY'
import json, subprocess, sys
from pathlib import Path

root, vault, op_bin = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
meta = json.loads((root / "tools/ai/variables.json").read_text("utf-8"))
managed = meta.get("managed", {})
env_lines = [
    line.strip()
    for line in (root / ".env.op").read_text("utf-8").splitlines()
    if line.strip() and not line.strip().startswith("#")
]
env_map = dict(line.split("=", 1) for line in env_lines)
if set(env_map) != set(managed):
    missing = sorted(set(managed) - set(env_map))
    extra = sorted(set(env_map) - set(managed))
    print(f"secrets_check: .env.op mismatch (missing={missing}, extra={extra})", file=sys.stderr)
    sys.exit(1)

items_cache = {}
for var_name, ref in sorted(env_map.items()):
    prefix = f"op://{vault}/"
    if not ref.startswith(prefix):
        print(f"secrets_check: {var_name} does not reference {prefix}", file=sys.stderr)
        sys.exit(1)
    parts = ref[len(prefix):].split("/")
    item_name, field_name = parts[0], parts[-1]
    if item_name not in items_cache:
        res = subprocess.run(
            [op_bin, "item", "get", item_name, "--vault", vault, "--format", "json"],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            check=False,
        )
        if res.returncode != 0:
            print(f"secrets_check: missing item {item_name} in {vault} for {var_name}", file=sys.stderr)
            sys.exit(1)
        doc = json.loads(res.stdout)
        items_cache[item_name] = {f.get("label") or f.get("id") for f in doc.get("fields", [])}
    if field_name not in items_cache[item_name]:
        print(f"secrets_check: missing field {field_name} on {item_name} for {var_name}", file=sys.stderr)
        sys.exit(1)

print(f"secrets_check: verified {len(env_map)} managed variables in {vault} (names only)")
PY
