from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True

from rust_scan import find_root  # noqa: E402

REQUIRED_PHRASES = (
    "docs/ai/rules.md",
    "make check_quick",
    "make check",
    "make specs_ask",
    "make specs_why",
    "tools/scripts/secrets_run.sh",
    "proj-cli-dev",
    "docs/specs/tasks.md",
)

FORBIDDEN_DUPLICATE_STYLE = re.compile(
    r"(?i)\b(indent with 4 spaces|max line width 100|snake_case for functions|camelCase for structs)\b"
)


def main() -> int:
    root = find_root()
    findings: list[str] = []
    res = subprocess.run(
        [sys.executable, str(root / "tools/ai/specs"), "check"],
        cwd=root,
        capture_output=True,
        text=True,
        check=False,
    )
    for line in (res.stdout + "\n" + res.stderr).splitlines():
        if line.startswith(("CLAUDE.md:", "AGENTS.md:")):
            findings.append(line)

    for name in ("CLAUDE.md", "AGENTS.md"):
        path = root / name
        if not path.is_file():
            findings.append(f"{name}:1: missing instruction file")
            continue
        text = path.read_text("utf-8")
        for phrase in REQUIRED_PHRASES:
            if phrase not in text:
                findings.append(f"{name}:1: missing required operational instruction `{phrase}`")
        for idx, line in enumerate(text.splitlines(), 1):
            if m := FORBIDDEN_DUPLICATE_STYLE.search(line):
                findings.append(f"{name}:{idx}: restates formatter/linter rule `{m[0]}` — remove what tools already check")

    if findings:
        print("\n".join(dict.fromkeys(findings)))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
