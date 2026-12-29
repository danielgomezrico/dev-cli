#!/usr/bin/env bash
set -euo pipefail

exec python3 -c '
import json, os, re, sys

raw = sys.stdin.read().strip()
if not raw:
    sys.exit(0)
try:
    payload = json.loads(raw)
except json.JSONDecodeError:
    sys.exit(0)

tool = payload.get("tool_name", "")
inp = payload.get("tool_input") or {}

SECRET_FILE = re.compile(
    r"(^|/)(\.env(\.(?!op$)[^/\s]+)?|.*\.(pem|key|p12|pfx|jks|keystore)|.*(credentials|service-account).*\.json|secrets?\.(json|toml|ya?ml))$",
    re.I,
)

if tool in {"Read", "Edit", "Write"}:
    path = str(inp.get("file_path") or inp.get("path") or "")
    norm = path.replace("\\", "/")
    if SECRET_FILE.search(norm):
        print(
            f"Blocked {tool} on secret file `{os.path.basename(norm)}`. Use `tools/scripts/secrets_run.sh` with `proj-cli-dev`; never open `.env` or key files.",
            file=sys.stderr,
        )
        sys.exit(2)

if tool == "Bash":
    cmd = str(inp.get("command") or "")
    if re.search(r"\bop\s+signin\b|/opt/homebrew/bin/op\b", cmd):
        print(
            "Blocked personal 1Password sign-in or raw Homebrew `op`. Use `tools/scripts/secrets_run.sh` (service account only, vault `proj-cli-dev`).",
            file=sys.stderr,
        )
        sys.exit(2)
    if re.search(r"\b(cat|head|tail|less|more|bat|sed|awk|grep|rg)\b[^\n|;&]*(^|[\s/])\.env(\.(?!op\b)[A-Za-z0-9_.-]+)?(\s|$)", cmd):
        print(
            "Blocked shell read of `.env` file. Variables come only from `tools/scripts/secrets_run.sh` and `.env.op`.",
            file=sys.stderr,
        )
        sys.exit(2)
'
