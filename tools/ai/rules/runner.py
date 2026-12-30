from __future__ import annotations

import re
import subprocess
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

from ledger import Rule

WORKERS = 4
SHOWN = 20
NOT_RUN = {126, 127}


@dataclass(frozen=True)
class Run:
    code: int
    lines: tuple[str, ...]


@dataclass(frozen=True)
class Result:
    rule: Rule
    count: int
    shown: tuple[str, ...]
    found: tuple[str, ...] = ()
    broken: str = ""
    raw_lines: tuple[str, ...] = ()
    exit_code: int = 0


def run(command: str, root: Path) -> Run:
    done = subprocess.run(command, shell=True, cwd=root, capture_output=True, text=True, check=False)
    return Run(done.returncode, tuple(line for line in (done.stdout + done.stderr).splitlines() if line.strip()))


def last_line(done: Run) -> str:
    return done.lines[-1].strip() if done.code == 0 and done.lines else ""


def _matches(rule: Rule, done: Run) -> list[int]:
    pattern = rule.raw.get("finding")
    return [at for at, line in enumerate(done.lines) if re.search(pattern, line)] if pattern else []


def _breakage(done: Run, sharing: list[Rule]) -> str:
    if done.code < 0 or (done.code in NOT_RUN and not any(_matches(rule, done) for rule in sharing)):
        return f"the command did not run (exit {done.code})"
    healthy = {code for rule in sharing for code in rule.raw.get("ok_codes", [])}
    if healthy:
        return "" if done.code in healthy else f"exit {done.code} is not one of ok_codes"
    if done.code == 0 or any(not rule.raw.get("finding") or _matches(rule, done) for rule in sharing):
        return ""
    return f"exit {done.code}, and no rule of this command recognizes a line of its output"


def result_of(rule: Rule, done: Run, sharing: list[Rule]) -> Result:
    broken = _breakage(done, sharing)
    if broken:
        return Result(rule, 0, done.lines[-SHOWN:], broken=broken, raw_lines=done.lines[-SHOWN:], exit_code=done.code)
    if not rule.raw.get("finding"):
        failed = (f"exit {done.code}: {' / '.join(done.lines[-SHOWN:])}",) if done.code else ()
        return Result(
            rule,
            len(failed),
            done.lines[-SHOWN:] if done.code else (),
            failed,
            raw_lines=done.lines[-SHOWN:],
            exit_code=done.code,
        )
    found = _matches(rule, done)
    context = rule.raw.get("context", 0)
    shown = dict.fromkeys(at for start in found[:SHOWN] for at in range(start, min(start + context + 1, len(done.lines))))
    return Result(
        rule,
        len(found),
        tuple(done.lines[at] for at in shown),
        tuple(done.lines[at] for at in found),
        raw_lines=done.lines[-SHOWN:],
        exit_code=done.code,
    )


def evaluate(wanted: list[Rule], checks: list[Rule], root: Path) -> list[Result]:
    commands = list(dict.fromkeys(rule.raw["command"] for rule in wanted))
    with ThreadPoolExecutor(WORKERS) as pool:
        done = dict(zip(commands, pool.map(lambda command: run(command, root), commands)))
    return [
        result_of(rule, done[rule.raw["command"]], [other for other in checks if other.raw["command"] == rule.raw["command"]])
        for rule in wanted
    ]


def report(result: Result) -> list[str]:
    if result.broken:
        return [f"BROKEN {result.rule.id}: {result.broken}", *(f"  {line}" for line in result.shown)]
    if result.count <= result.rule.limit:
        return []
    return [
        f"FAIL {result.rule.id}: {result.count} found, the limit is {result.rule.limit}. {result.rule.raw['statement']}",
        *(f"  {line}" for line in result.shown),
    ]
