from __future__ import annotations

import argparse
import json
import os
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True

from rust_scan import find_root  # noqa: E402

RAW_TOOL_IN_HOOK_OR_CI = re.compile(
    r"^\s*(?:run:\s*)?(?:cargo\s+(?:test|clippy|fmt|build|run)|python3\s+tools/ai/)"
)
INTERACTIVE_READ_RE = re.compile(r"\bread\s+-p\b|\bselect\s+\w+\s+in\b")

REQUIRED_SCRIPTS = (
    "tools/scripts/setup.sh",
    "tools/scripts/secrets_run.sh",
    "tools/scripts/secrets_check.sh",
    "tools/scripts/deps_update.sh",
    "tools/scripts/release_preview.sh",
    "tools/scripts/release_git.sh",
)


def check_door(root: Path) -> int:
    findings: list[str] = []
    targets_to_scan: list[Path] = []
    for folder in (".github/workflows", ".githooks"):
        base = root / folder
        if base.is_dir():
            targets_to_scan.extend(sorted(p for p in base.iterdir() if p.is_file()))
    for path in targets_to_scan:
        rel = path.relative_to(root).as_posix()
        text = path.read_text("utf-8")
        if "make " not in text:
            findings.append(f"{rel}:1: does not invoke `make` — Makefile must be the only door")
        for idx, line in enumerate(text.splitlines(), 1):
            if RAW_TOOL_IN_HOOK_OR_CI.search(line):
                findings.append(f"{rel}:{idx}: bypasses Makefile (`{line.strip()}`) — call a `make <thing>_<mode>` target")
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_processes(root: Path) -> int:
    findings: list[str] = []
    for rel in REQUIRED_SCRIPTS:
        path = root / rel
        if not path.is_file():
            findings.append(f"{rel}:1: missing automation script")
            continue
        if not os.access(path, os.X_OK):
            findings.append(f"{rel}:1: script is not executable (`chmod +x {rel}`)")
        text = path.read_text("utf-8")
        if "set -euo pipefail" not in text:
            findings.append(f"{rel}:1: missing `set -euo pipefail` strict error handling")
        for idx, line in enumerate(text.splitlines(), 1):
            s = line.strip()
            if s.startswith("#"):
                continue
            if INTERACTIVE_READ_RE.search(s):
                findings.append(f"{rel}:{idx}: waits on interactive prompt (`{s}`) — processes must run unattended")
        if rel != "tools/scripts/secrets_run.sh" and "echo " not in text and "print(" not in text:
            findings.append(f"{rel}:1: does not print a final status summary line")
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_feedback(root: Path) -> int:
    findings: list[str] = []
    hook = root / ".githooks/pre-push"
    if not hook.is_file() or not os.access(hook, os.X_OK):
        findings.append(".githooks/pre-push:1: missing or non-executable pre-push hook")
    else:
        htext = hook.read_text("utf-8")
        for cmd in ("make check", "make check_change"):
            if cmd not in htext:
                findings.append(f".githooks/pre-push:1: pre-push hook must run `{cmd}`")

    ci = root / ".github/workflows/ci.yml"
    if not ci.is_file():
        findings.append(".github/workflows/ci.yml:1: missing CI workflow")
    else:
        ctext = ci.read_text("utf-8")
        for required in ("fetch-depth: 0", "make check", "make check_change", "make rules_prove"):
            if required not in ctext:
                findings.append(f".github/workflows/ci.yml:1: CI workflow must contain `{required}`")

    due = root / ".github/workflows/rules-due.yml"
    if not due.is_file():
        findings.append(".github/workflows/rules-due.yml:1: missing scheduled `rules_due` workflow")
    else:
        dtext = due.read_text("utf-8")
        for required in ("schedule:", "cron:", "make rules_due"):
            if required not in dtext:
                findings.append(f".github/workflows/rules-due.yml:1: scheduled workflow must contain `{required}`")

    claude = root / ".claude/settings.json"
    if not claude.is_file():
        findings.append(".claude/settings.json:1: missing shared Claude hook/permission settings")
    else:
        data = json.loads(claude.read_text("utf-8"))
        deny = data.get("permissions", {}).get("deny", [])
        if not any(".env" in d for d in deny):
            findings.append(".claude/settings.json:1: permissions.deny must block `.env` files")
        post = json.dumps(data.get("hooks", {}).get("PostToolUse", []))
        if "post-edit.sh" not in post:
            findings.append(".claude/settings.json:1: PostToolUse hook must run `.claude/hooks/post-edit.sh` (`rules quick`)")

    if findings:
        print("\n".join(findings))
        return 1
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(prog="check_processes")
    sub = parser.add_subparsers(dest="cmd", required=True)
    sub.add_parser("door").set_defaults(fn=check_door)
    sub.add_parser("check").set_defaults(fn=check_processes)
    sub.add_parser("feedback").set_defaults(fn=check_feedback)
    args = parser.parse_args()
    return args.fn(find_root())


if __name__ == "__main__":
    sys.exit(main())
