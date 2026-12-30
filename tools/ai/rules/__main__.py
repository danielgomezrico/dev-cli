from __future__ import annotations

import argparse
import fcntl
import json
import re
import shlex
import signal
import subprocess
import sys
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import date
from fnmatch import fnmatch
from pathlib import Path

sys.dont_write_bytecode = True

from commands import command_problems  # noqa: E402
from ledger import LEDGER, Base, Ledger, Rule, expired, find_root, load, load_bases, newly_retired, problems_of  # noqa: E402
from probe import prove  # noqa: E402
from proofs import missing_uses, save_proofs, unproven  # noqa: E402
from runner import Run, evaluate, last_line, report, run  # noqa: E402

RENDERED = "docs/ai/rules.md"
EXAMPLE_LINES = 25


@contextmanager
def _prove_lock(root: Path) -> Iterator[None]:
    done = subprocess.run(
        ["git", "rev-parse", "--git-dir"], cwd=root, capture_output=True, text=True, check=False
    )
    git_dir = (root / done.stdout.strip()) if done.returncode == 0 and done.stdout.strip() else None
    if git_dir is None or not git_dir.is_dir():
        yield
        return
    try:
        handle = (git_dir / "ai-rules-prove.lock").open("w")
    except OSError:
        yield
        return
    try:
        fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
        yield
    finally:
        try:
            fcntl.flock(handle.fileno(), fcntl.LOCK_UN)
        finally:
            handle.close()


def _example(title: str, files: dict[str, str | dict]) -> list[str]:
    lines = []
    for file, text in files.items():
        if isinstance(text, str) and text.count("\n") <= EXAMPLE_LINES:
            lines += ["", f"  {title}, `{file}`:", "", f"  ```{Path(file).suffix[1:]}"]
            lines += [f"  {line}".rstrip() for line in text.rstrip("\n").split("\n")] + ["  ```"]
    return lines


def rendered(ledger: Ledger) -> str:
    lines = [
        "# Rules of this repository",
        "",
        f"Generated from `{LEDGER}` by `rules render`. Edit the ledger, not this file.",
    ]
    for item in ledger.requirements:
        lines += ["", f"## {item['id']}", "", item["outcome"], ""]
        for state in ("exempt", "pending"):
            reason = ledger.raw.get(state, {}).get(item["id"])
            lines += [f"- {state.capitalize()}: {reason}"] if reason else []
        for rule in (rule for rule in ledger.rules if rule.raw.get("requirement") == item["id"]):
            held = "checked by a tool" if rule.kind == "check" else "guide"
            lines.append(f"- **{rule.id}** ({held}): {rule.raw['statement']} Why: {rule.raw['why']}")
            probe = rule.raw.get("probe", {})
            lines += _example("Wrong", probe.get("bad", {})) + _example("Right", probe.get("good", {}))
            lines += [""] if probe else []
    return re.sub(r"\n{3,}", "\n\n", "\n".join(lines)).rstrip("\n") + "\n"


def _chosen(ledger: Ledger, ids: list[str]) -> list[Rule]:
    unknown = set(ids) - {rule.id for rule in ledger.checks()}
    if unknown:
        raise SystemExit(f"No check has the id {', '.join(sorted(unknown))}.")
    return [rule for rule in ledger.checks() if not ids or rule.id in ids]


def _print_notes(ledger: Ledger, bases: list[Base], lower: list[str]) -> None:
    for name, reason in ledger.raw.get("pending", {}).items():
        print(f"Pending {name}: {reason}")
    for name, reason in newly_retired(ledger, bases).items():
        print(f"Retired in this change, {name}: {reason}")
    if lower:
        print(f"Fewer than the limit: {', '.join(lower)}. Run tighten.")
    old = expired(ledger, date.today())
    if old:
        print(f"{len(old)} rules are due for review. Run the skill ai-architecture:evolve-ai-rules.")


def check(ledger: Ledger, args: argparse.Namespace) -> int:
    rules = _chosen(ledger, args.ids)
    bases = load_bases(ledger)
    problems = problems_of(ledger, bases)
    problems += [f"{rule.id}: uses {name}, which does not exist" for rule in rules for name in missing_uses(rule, ledger.root)]
    path = ledger.root / RENDERED
    if not problems and (not path.is_file() or path.read_text("utf-8") != rendered(ledger)):
        problems.append(f"{RENDERED} is old: run render")
    if problems:
        print("\n".join(problems))
        return 1
    results = evaluate(rules, ledger.checks(), ledger.root)
    failures = [line for result in results for line in report(result)]
    failures += [
        f"NOT PROVEN {rule.id}: it, its config or its scripts changed after the last proof. Run prove {rule.id}"
        for rule in unproven(ledger, rules)
    ]
    print("\n".join(failures) or f"{len(results)} rules pass.")
    _print_notes(ledger, bases, [r.rule.id for r in results if not r.broken and r.count < r.rule.limit])
    return 1 if failures else 0


def findings(ledger: Ledger, _args: argparse.Namespace) -> int:
    checks = ledger.checks()
    old = {rule.id for rule in unproven(ledger, checks)}
    results = {result.rule.id: result for result in evaluate(checks, checks, ledger.root)}
    states = [
        {
            "id": rule.id,
            "outcome": rule.raw.get("requirement", ""),
            "kind": rule.kind,
            "limit": rule.limit,
            "lines": results[rule.id].found if rule.id in results else (),
            "broken": results[rule.id].broken if rule.id in results else "",
            "proven": rule.id not in old,
        }
        for rule in ledger.rules
    ]
    answer = {
        "outcomes": [item["id"] for item in ledger.requirements],
        "rules": states,
        "exempt": ledger.raw.get("exempt", {}),
        "pending": ledger.raw.get("pending", {}),
        "problems": problems_of(ledger, load_bases(ledger)),
    }
    print(json.dumps(answer, ensure_ascii=False))
    return 0


def _files_for(rules: list[Rule], files: list[str]) -> list[str]:
    patterns = [pattern for rule in rules for pattern in rule.raw.get("files", ["*"])]
    return [file for file in files if any(fnmatch(file, pattern) for pattern in patterns)]


def _orders(rules: list[Rule], done: Run) -> list[str]:
    named = [rule for rule in rules if any(re.search(rule.raw.get("finding") or "", line) for line in done.lines)]
    return [f"{rule.id}: {rule.raw['statement']}" for rule in named or rules]


def quick(ledger: Ledger, args: argparse.Namespace) -> int:
    paths = [Path(file).resolve() for file in args.files]
    kept = [path.relative_to(ledger.root.resolve()).as_posix() for path in paths if path.is_file()]
    if len(kept) < len(paths):
        print(f"Skipped {len(paths) - len(kept)} files that do not exist.")
    failed = 0
    for command in dict.fromkeys(rule.raw["quick"] for rule in ledger.checks() if rule.raw.get("quick")):
        rules = [rule for rule in ledger.checks() if rule.raw.get("quick") == command]
        files = _files_for(rules, kept)
        if not files:
            continue
        done = run(command.replace("{files}", " ".join(map(shlex.quote, files))), ledger.root)
        if done.code:
            failed = 1
            print("\n".join([*done.lines, *_orders(rules, done)]))
    return failed


def tighten(ledger: Ledger, _args: argparse.Namespace) -> int:
    results = evaluate(ledger.checks(), ledger.checks(), ledger.root)
    broken = [line for result in results if result.broken for line in report(result)]
    if broken:
        print("\n".join([*broken, "Nothing was changed."]))
        return 1
    for result in results:
        if result.count < result.rule.limit and not result.rule.raw.get("budget"):
            print(f"{result.rule.id}: {result.rule.limit} -> {result.count}")
            result.rule.raw["limit"] = result.count
    ledger.save()
    return 0


def prove_all(ledger: Ledger, args: argparse.Namespace) -> int:
    rules = _chosen(ledger, args.ids)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    with _prove_lock(ledger.root):
        before = evaluate(rules, ledger.checks(), ledger.root)
        found = {result.rule.id: prove(result.rule, ledger.checks(), ledger.root, result) for result in before}
        problems = {name: problem for name, problem in found.items() if problem}
        save_proofs(ledger, [r for r in rules if r.id not in problems], [r for r in rules if r.id in problems])
    print("\n".join(f"{name}: {problem}" for name, problem in problems.items()) or f"{len(rules)} rules see their planted violation and accept their correct sample.")
    return 1 if problems else 0


def _age(rule: Rule, ledger: Ledger, old: set[str], newer_model: bool) -> list[str]:
    reasons = [f"reviewed {rule.raw['reviewed']}"] if rule.id in old else []
    if newer_model and rule.kind == "guide":
        reasons.append(f"written for {ledger.raw.get('model')}")
    return reasons


def _version(tool: dict, printed: dict[str, str]) -> list[str]:
    if not tool:
        return []
    newest = printed[tool["latest"]]
    reasons = [] if newest else [f"the command for the newest {tool['name']} failed"]
    if newest and newest != tool["version"]:
        reasons.append(f"{tool['name']} {tool['version']} -> {newest}")
    if tool.get("installed") and printed[tool["installed"]] != tool["version"]:
        reasons.append(f"{tool['name']} {printed[tool['installed']] or '(unknown)'} is installed, not {tool['version']}")
    return reasons


def due(ledger: Ledger, args: argparse.Namespace) -> int:
    problems = problems_of(ledger, [])
    if problems:
        print("\n".join(problems))
        return 1
    old = {rule.id for rule in expired(ledger, date.today())}
    newer_model = bool(args.model and args.model != ledger.raw.get("model"))
    commands = {rule.tool[key] for rule in ledger.rules for key in ("latest", "installed") if rule.tool.get(key)}
    printed = {command: last_line(run(command, ledger.root)) for command in commands}
    found = [f"model: {ledger.raw.get('model')} -> {args.model}. Run the trial of ai-architecture:evolve-ai-rules"] if newer_model else []
    found += [
        f"{rule.id}: {'; '.join(reasons)}"
        for rule in ledger.rules
        if (reasons := [*_age(rule, ledger, old, newer_model), *_version(rule.tool, printed)])
    ]
    print("\n".join(found) or "Nothing is due.")
    for name, reason in ledger.raw.get("pending", {}).items():
        print(f"Pending {name}: {reason}")
    return 1 if found else 0


def render(ledger: Ledger, _args: argparse.Namespace) -> int:
    path = ledger.root / RENDERED
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(rendered(ledger), "utf-8")
    return 0


def commands_of(ledger: Ledger, _args: argparse.Namespace) -> int:
    problems = command_problems(ledger.root, ledger.raw.get("commands", {}))
    print("\n".join(problems) or "Every command has the form <thing>_<mode> and a help text.")
    return 1 if problems else 0


def main() -> int:
    parser = argparse.ArgumentParser(prog="rules", description="Run, prove and review the rules of this repository.")
    commands = parser.add_subparsers(dest="command", required=True)
    for name, action, text in (
        ("check", check, "the ledger is valid, each rule is proven and at or below its limit"),
        ("findings", findings, "every finding of every rule, as JSON"),
        ("prove", prove_all, "plant the violation of each rule, see that it is found, save the proof"),
        ("tighten", tighten, "lower each limit to what is there now"),
        ("render", render, f"write {RENDERED}"),
        ("due", due, "rules that time, a new tool version or a new model made old"),
        ("quick", quick, "the fast checks on some files"),
        ("commands", commands_of, "the names and the help of the Makefile"),
    ):
        command = commands.add_parser(name, help=text)
        command.set_defaults(run=action)
        if action in (check, prove_all):
            command.add_argument("ids", nargs="*")
        if action is quick:
            command.add_argument("files", nargs="+")
        if action is due:
            command.add_argument("--model", help="the model that runs now")
    args = parser.parse_args()
    return args.run(load(find_root()), args)


sys.exit(main())
