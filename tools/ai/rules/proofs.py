from __future__ import annotations

import hashlib
import json
import subprocess
from pathlib import Path

from ledger import LEDGER, REQUIREMENTS, Ledger, Rule

PROOFS = "tools/ai/proofs.json"
TOOLS = "tools/ai"
BYTECODE = "__pycache__"
PROVEN_KEYS = ("command", "finding", "probe", "ok_codes", "uses")
DATA = {LEDGER, REQUIREMENTS, PROOFS}


def _listed(root: Path, patterns: tuple[str, ...]) -> list[str]:
    done = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "--", *patterns],
        cwd=root,
        capture_output=True,
        text=True,
        check=True,
    )
    kept = {file for file in done.stdout.splitlines() if file not in DATA and BYTECODE not in file.split("/")}
    return sorted(file for file in kept if (root / file).is_file())


def missing_uses(rule: Rule, root: Path) -> list[str]:
    return [pattern for pattern in rule.raw.get("uses", []) if not _listed(root, (pattern,))]


def fingerprint(rule: Rule, root: Path) -> str:
    digest = hashlib.sha256(json.dumps([rule.raw.get(key) for key in PROVEN_KEYS], sort_keys=True).encode())
    for file in _listed(root, (TOOLS, *rule.raw.get("uses", []))):
        digest.update(file.encode() + b"\0" + (root / file).read_bytes() + b"\0")
    return digest.hexdigest()[:16]


def read_proofs(root: Path) -> dict[str, str]:
    path = root / PROOFS
    return json.loads(path.read_text("utf-8")) if path.is_file() else {}


def unproven(ledger: Ledger, rules: list[Rule]) -> list[Rule]:
    proofs = read_proofs(ledger.root)
    return [rule for rule in rules if proofs.get(rule.id) != fingerprint(rule, ledger.root)]


def save_proofs(ledger: Ledger, passed: list[Rule], failed: list[Rule]) -> None:
    living = {rule.id for rule in ledger.checks()} - {rule.id for rule in failed}
    proofs = {name: value for name, value in read_proofs(ledger.root).items() if name in living}
    proofs |= {rule.id: fingerprint(rule, ledger.root) for rule in passed}
    (ledger.root / PROOFS).write_text(json.dumps(proofs, indent=2, sort_keys=True) + "\n", "utf-8")
