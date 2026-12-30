from __future__ import annotations

import re
from dataclasses import dataclass
from pathlib import Path

MAKEFILE = "Makefile"
THINGS = {
    "help", "setup", "install", "run", "build", "test", "format", "lint", "check", "deploy", "release",
    "db", "deps", "logs", "secrets", "specs", "tasks", "rules", "clean",
}  # fmt: skip
NEEDED = (
    "help", "setup", "run", "build", "test_unit", "test_e2e", "format", "lint", "check", "check_quick", "deploy",
    "secrets_check",
)  # fmt: skip
IN_PARTS = {"run", "build", "deploy"}
NOT_A_PLACE = {"deploy_preview", "deploy_rollback", "deploy_status"}
NEVER_BARE = {
    "deploy": 'name the place: deploy_staging, deploy_production (or set commands.allow_bare: ["deploy"] alongside a deploy_<place> target)'
}
TARGET = re.compile(r"^([A-Za-z0-9_][\w ./%-]*?)\s*::?(?![:=])([^#]*)(?:##\s*(\S.*))?")
INCLUDE = re.compile(r"^-?include\s+([^$*]+)$")
NAME = re.compile(r"^[a-z]+(_[a-z0-9]+)*$")


@dataclass(frozen=True)
class Target:
    name: str
    help: str
    file: str
    line: int


def read_targets(root: Path, file: str = MAKEFILE) -> list[Target]:
    path = root / file
    if not path.is_file():
        return []
    found = []
    for number, line in enumerate(path.read_text("utf-8").splitlines(), start=1):
        if included := INCLUDE.match(line):
            found += [target for name in included[1].split() for target in read_targets(root, name)]
        elif match := TARGET.match(line):
            names = [name for name in match[1].split() if not re.search(r"[./%]", name)]
            found += [Target(name, match[3] or "", file, number) for name in names]
    return found


def _name_problem(name: str, things: set[str], allow_bare: set[str]) -> str:
    thing = name.split("_")[0]
    if name in NEVER_BARE and name not in allow_bare:
        return NEVER_BARE[name]
    if not NAME.match(name):
        return "write it as <thing>_<mode>, in small letters with _"
    if thing not in things:
        return f"it starts with {thing}, which is not a thing. Write <thing>_<mode>, such as test_unit. Things: {', '.join(sorted(things))}"
    return ""


def _is_there(needed: str, names: set[str]) -> bool:
    parts = {name for name in names - NOT_A_PLACE if name.startswith(f"{needed}_")}
    if needed in NEVER_BARE:
        return bool(parts)
    return needed in names or (needed in IN_PARTS and bool(parts))


def command_problems(root: Path, settings: dict) -> list[str]:
    targets = read_targets(root)
    things = THINGS | set(settings.get("things", []))
    allow_bare = set(settings.get("allow_bare", []))
    names = {target.name for target in targets}
    helped = {target.name for target in targets if target.help}
    first = {target.name: target for target in reversed(targets)}
    problems = [
        f"{target.file}:{target.line}: make {target.name}: {problem}"
        for target in first.values()
        if (problem := _name_problem(target.name, things, allow_bare))
    ]
    problems += [
        f"{target.file}:{target.line}: make {target.name}: has no help. Write `{target.name}: ## what it does`"
        for target in first.values()
        if target.name not in helped
    ]
    skipped = settings.get("skip", {})
    problems += [
        f"{MAKEFILE}:1: make {needed}: is missing. Add it, or its reason to commands.skip in the ledger"
        for needed in NEEDED
        if not _is_there(needed, names) and not skipped.get(needed)
    ]
    return sorted(problems)
