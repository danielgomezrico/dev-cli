from __future__ import annotations

import re
import subprocess
import sys
import time
from pathlib import Path

sys.dont_write_bytecode = True

from rust_scan import find_root, lex_rust, rs_files, split_prod_and_test  # noqa: E402

BUDGET_SECONDS = 8.0
FORBIDDEN_UNIT_IO_RE = re.compile(
    r"\bTcpListener\s*::\s*bind\b|\bCommand\s*::\s*new\s*\(\s*\"(?:google-chrome|chromium|emulator|xcrun)\""
)


def main() -> int:
    root = find_root()
    findings: list[str] = []
    for rel in rs_files(root, None, ("src",)):
        raw = (root / rel).read_text("utf-8")
        stripped, _ = lex_rust(raw)
        _, test = split_prod_and_test(stripped)
        raw_lines = raw.splitlines()
        for idx, line in enumerate(test.splitlines(), 1):
            if not line.strip():
                continue
            orig = raw_lines[idx - 1] if idx - 1 < len(raw_lines) else ""
            if FORBIDDEN_UNIT_IO_RE.search(orig):
                findings.append(f"{rel}:{idx}: unit test starts a server, browser, or emulator")

    targets = ["--lib", "--bins"] if (root / "src/lib.rs").is_file() else ["--bins"]
    subprocess.run(["cargo", "test", *targets, "--no-run", "-q"], cwd=root, capture_output=True, check=False)
    t0 = time.perf_counter()
    res = subprocess.run(["cargo", "test", *targets, "-q"], cwd=root, capture_output=True, text=True, check=False)
    elapsed = time.perf_counter() - t0
    if res.returncode != 0:
        findings.append(f"Cargo.toml:1: unit test suite failed (exit {res.returncode})")
    elif elapsed > BUDGET_SECONDS:
        findings.append(f"Cargo.toml:1: unit test execution took {elapsed:.2f}s (budget {BUDGET_SECONDS:.2f}s)")

    if findings:
        print("\n".join(findings))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
