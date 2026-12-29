from __future__ import annotations

import json
import re
import subprocess
import sys
import time

sys.dont_write_bytecode = True

from rust_scan import find_root, lex_rust, rs_files, split_prod_and_test  # noqa: E402

BUDGET_SECONDS = 5.0
FORBIDDEN_UNIT_IO_RE = re.compile(
    r"\bTcpListener\s*::\s*bind\b|\bCommand\s*::\s*new\s*\(\s*\"(?:google-chrome|chromium|emulator|xcrun|git)\""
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
    build = subprocess.run(
        ["cargo", "test", *targets, "--no-run", "--message-format=json", "-q"],
        cwd=root,
        capture_output=True,
        text=True,
        check=False,
    )
    if build.returncode != 0:
        findings.append(f"Cargo.toml:1: unit test build failed (exit {build.returncode})")
    else:
        exes = [
            msg["executable"]
            for ln in build.stdout.splitlines()
            if ln.startswith("{") and (msg := json.loads(ln)).get("executable")
        ]
        t0 = time.perf_counter()
        failed_code = 0
        for exe in dict.fromkeys(exes):
            res = subprocess.run([exe, "-q"], cwd=root, capture_output=True, text=True, check=False)
            if res.returncode != 0:
                failed_code = res.returncode
                break
        elapsed = time.perf_counter() - t0
        if failed_code != 0:
            findings.append(f"Cargo.toml:1: unit test suite failed (exit {failed_code})")
        elif elapsed > BUDGET_SECONDS:
            findings.append(f"Cargo.toml:1: unit test execution took {elapsed:.2f}s (budget {BUDGET_SECONDS:.2f}s)")

    if findings:
        print("\n".join(findings))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
