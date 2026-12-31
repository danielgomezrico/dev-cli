#!/usr/bin/env bash
set -euo pipefail

python3 - "${1:-5}" "${XDG_CACHE_HOME:-$HOME/.cache}/dev/free-runs.log" <<'PY'
import json
import pathlib
import sys

last, current = int(sys.argv[1]), sys.argv[2]
lines = []
for path in (pathlib.Path(current + ".1"), pathlib.Path(current)):
    if path.exists():
        lines += path.read_text(encoding="utf-8").splitlines()
shown = lines[-last:] if last > 0 else []
for line in shown:
    run = json.loads(line)
    print(f"=== {run['ts']} dev {' '.join(run['args'])}")
    print(f"    v{run['version']}, exit {run['exit']}, {run['elapsed_ms']} ms, in {run['cwd']}")
    print(run["output"])
print(f"{len(shown)} of {len(lines)} recorded runs shown from {current}")
PY
