from __future__ import annotations

import json
import re
import subprocess
from dataclasses import dataclass, field
from datetime import date, timedelta
from pathlib import Path

LEDGER = "tools/ai/rules.json"
REQUIREMENTS = "tools/ai/requirements.json"
KINDS = ("check", "guide")
REQUIRED = {
    "check": ("id", "requirement", "statement", "command", "probe", "sources", "reviewed", "why"),
    "guide": ("id", "requirement", "statement", "sources", "reviewed", "why", "retire_when"),
}


@dataclass(frozen=True)
class Rule:
    id: str
    kind: str
    raw: dict

    @property
    def limit(self) -> int:
        return self.raw.get("limit", 0)

    @property
    def tool(self) -> dict:
        return self.raw.get("tool", {})


@dataclass(frozen=True)
class Ledger:
    root: Path
    raw: dict
    requirements: tuple[dict, ...]
    rules: tuple[Rule, ...] = field(default_factory=tuple)

    def checks(self) -> list[Rule]:
        return [rule for rule in self.rules if rule.kind == "check"]

    def save(self) -> None:
        text = json.dumps(self.raw, indent=2, ensure_ascii=False) + "\n"
        (self.root / LEDGER).write_text(text, "utf-8")


def _git(root: Path, *args: str) -> str | None:
    done = subprocess.run(["git", *args], cwd=root, capture_output=True, text=True, check=False)
    return done.stdout if done.returncode == 0 else None


def find_root() -> Path:
    shown = _git(Path.cwd(), "rev-parse", "--show-toplevel")
    return Path(shown.strip()) if shown else Path.cwd()


def rules_in(raw: dict) -> tuple[Rule, ...]:
    return tuple(Rule(item.get("id", "?"), item.get("kind", "check"), item) for item in raw.get("rules", []))


def load(root: Path) -> Ledger:
    path = root / LEDGER
    if not path.is_file():
        raise SystemExit(f"{LEDGER} does not exist. The skill ai-architecture:make-ai-friendly writes it.")
    raw = json.loads(path.read_text("utf-8"))
    requirements = json.loads((root / REQUIREMENTS).read_text("utf-8"))
    return Ledger(root, raw, tuple(requirements), rules_in(raw))


def _bases(ledger: Ledger) -> list[str]:
    wanted = ledger.raw.get("base", "origin/main")
    head = (_git(ledger.root, "rev-parse", "HEAD") or "").strip()
    for ref in (wanted, wanted.split("/")[-1]):
        base = (_git(ledger.root, "merge-base", "HEAD", ref) or "").strip()
        if base:
            return [base, "HEAD~1"] if base == head else [base]
    return ["HEAD~1"]


@dataclass(frozen=True)
class Base:
    ledger: dict
    requirements: tuple[dict, ...]


def load_bases(ledger: Ledger) -> list[Base]:
    found = []
    for ref in _bases(ledger):
        rules, outcomes = (_git(ledger.root, "show", f"{ref}:{file}") for file in (LEDGER, REQUIREMENTS))
        if rules:
            found.append(Base(json.loads(rules), tuple(json.loads(outcomes or "[]"))))
    return found


def _is_day(text: str) -> bool:
    try:
        return date.fromisoformat(text).isoformat() == text
    except (TypeError, ValueError):
        return False


def _is_pattern(text: str) -> bool:
    try:
        return re.compile(text) is not None
    except re.error:
        return False


def _probe_problems(probe: dict) -> list[str]:
    sides = [probe.get("bad"), probe.get("good")]
    if all(isinstance(side, dict) and side for side in sides):
        return []
    return ['probe needs "bad" and "good", each {path: text or change}']


def _rule_problems(rule: Rule, known: set[str]) -> list[str]:
    if rule.kind not in KINDS:
        return [f"kind is not one of {', '.join(KINDS)}"]
    problems = [f"has no {key}" for key in REQUIRED[rule.kind] if not rule.raw.get(key)]
    if rule.raw.get("requirement") not in known:
        problems.append(f"requirement {rule.raw.get('requirement')} is not in {REQUIREMENTS}")
    if not _is_day(rule.raw.get("reviewed", "")):
        problems.append("reviewed is not YYYY-MM-DD")
    for source in rule.raw.get("sources", []):
        if not source.get("from") or not _is_day(source.get("read", "")):
            problems.append('a source needs "from" (URL, file or user) and "read" (YYYY-MM-DD)')
    problems += _probe_problems(rule.raw["probe"]) if rule.raw.get("probe") else []
    if not _is_pattern(rule.raw.get("finding", "")):
        problems.append("finding is not a valid regex")
    if rule.tool and not all(rule.tool.get(key) for key in ("name", "version", "latest")):
        problems.append("tool needs name, version and latest (a command that prints the newest version)")
    return problems


def _uncovered(ledger: Ledger) -> list[str]:
    settled = {**ledger.raw.get("exempt", {}), **ledger.raw.get("pending", {})}
    problems = []
    for item in ledger.requirements:
        kinds = {rule.kind for rule in ledger.rules if rule.raw.get("requirement") == item["id"]}
        if settled.get(item["id"]) or "check" in kinds or (kinds and not item.get("tool_only")):
            continue
        missing = "only a guide, and this outcome needs a check" if kinds else "no rule, and no reason in exempt or pending"
        problems.append(f"{item['id']}: {missing}. Outcome: {item['outcome']}")
    return problems


def _weakened(ledger: Ledger, base: Base) -> list[str]:
    now = {rule.id: rule for rule in ledger.rules}
    outcomes = {item["id"]: item for item in ledger.requirements}
    retired = ledger.raw.get("retired", {})
    problems = []
    for old in rules_in(base.ledger):
        rule = now.get(old.id)
        if rule is None and not retired.get(old.id):
            problems.append(f"{old.id}: removed with no reason in retired")
        elif rule and rule.kind == "guide" and old.kind == "check":
            problems.append(f"{old.id}: a check became a guide. Retire it with a reason and give the guide a new id")
        elif rule and rule.limit > old.limit:
            problems.append(f"{old.id}: limit went up from {old.limit} to {rule.limit}. Fix the code instead")
    for item in base.requirements:
        kept = outcomes.get(item["id"])
        if kept is None and not retired.get(item["id"]):
            problems.append(f"{item['id']}: outcome removed with no reason in retired")
        elif kept and item.get("tool_only") and not kept.get("tool_only"):
            problems.append(f"{item['id']}: tool_only was removed")
    return problems


def newly_retired(ledger: Ledger, bases: list[Base]) -> dict[str, str]:
    before = {old.id for base in bases for old in rules_in(base.ledger)}
    kept = {rule.id for rule in ledger.rules}
    return {name: reason for name, reason in ledger.raw.get("retired", {}).items() if name in before - kept}


def problems_of(ledger: Ledger, bases: list[Base]) -> list[str]:
    known = {item["id"] for item in ledger.requirements}
    ids = [rule.id for rule in ledger.rules]
    found = [
        *(f"{rule.id}: {problem}" for rule in ledger.rules for problem in _rule_problems(rule, known)),
        *(f"{name}: two rules have this id" for name in sorted({i for i in ids if ids.count(i) > 1})),
        *_uncovered(ledger),
        *(problem for base in bases for problem in _weakened(ledger, base)),
    ]
    return list(dict.fromkeys(found))


def expired(ledger: Ledger, today: date) -> list[Rule]:
    window = timedelta(days=ledger.raw.get("review_days", 90))
    return [rule for rule in ledger.rules if date.fromisoformat(rule.raw["reviewed"]) + window < today]
