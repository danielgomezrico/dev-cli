from __future__ import annotations

import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True

from rust_scan import find_root  # noqa: E402

MUTATIONS = [
    ("Level::Critical", "Level::Ok"),
    ("Check::Checked", "Check::Unchecked"),
    ("Status::Safe", "Status::Global"),
]


def main() -> int:
    root = find_root()
    candidates = [
        p
        for p in sorted((root / "src").rglob("*.rs"))
        if p.name in {"disk.rs", "tree.rs", "classify.rs"}
    ]
    applied = 0
    killed = 0
    survivors: list[str] = []

    for path in candidates:
        original = path.read_text("utf-8")
        for old, new in MUTATIONS:
            if old not in original:
                continue
            mutated = original.replace(old, new, 1)
            if mutated == original:
                continue
            applied += 1
            try:
                path.write_text(mutated, "utf-8")
                targets = ["--lib", "--bins"] if (root / "src/lib.rs").is_file() else ["--bins"]
                res = subprocess.run(
                    ["cargo", "test", *targets, "-q"],
                    cwd=root,
                    capture_output=True,
                    text=True,
                    check=False,
                )
                if res.returncode != 0:
                    killed += 1
                else:
                    rel = path.relative_to(root).as_posix()
                    survivors.append(f"{rel}: mutation `{old} -> {new}` survived with all unit tests green")
            finally:
                path.write_text(original, "utf-8")
            break

    if applied == 0:
        print("test_mutation: no target domain rules matched for mutation check", file=sys.stderr)
        return 1
    if survivors:
        print("\n".join(survivors))
        return 1
    print(f"test_mutation: ok — {killed}/{applied} planted domain mutations killed by unit tests")
    return 0


if __name__ == "__main__":
    sys.exit(main())
