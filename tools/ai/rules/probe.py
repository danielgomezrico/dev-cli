from __future__ import annotations

import random
import re
import shutil
import string
import subprocess
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path

from ledger import Rule
from runner import Result, evaluate


def _content(path: Path, wanted: str | dict) -> str:
    if isinstance(wanted, str):
        return wanted
    text = wanted.get("text", "") * wanted.get("repeat", 1)
    if "append" in wanted:
        return path.read_text("utf-8") + wanted["append"] * wanted.get("repeat", 1)
    if "replace" in wanted:
        old, new = wanted["replace"]
        source = path.read_text("utf-8")
        if old not in source:
            raise ValueError(f"the probe replaces a text that is not in {path.name}")
        return source.replace(old, new)
    return text


def _renamed(files: dict[str, str | dict], root: Path, suffix: str) -> dict[str, str | dict]:
    new = [Path(file) for file in files if not (root / file).exists() and not Path(file).name.startswith(".")]
    stems = {path.name.split(".")[0] for path in new}
    pattern = re.compile(rf"\b({'|'.join(map(re.escape, sorted(stems)))})\b") if stems else None

    def rename(text: str) -> str:
        return pattern.sub(lambda match: match[1] + suffix, text) if pattern else text

    return {
        str(Path(file).with_name(rename(Path(file).name))) if Path(file) in new else file: rename(wanted)
        if isinstance(wanted, str)
        else {key: rename(value) if isinstance(value, str) else value for key, value in wanted.items()}
        for file, wanted in files.items()
    }


def _is_safe_to_change(root: Path, file: str) -> bool:
    if not (root / file).exists():
        return True
    done = subprocess.run(
        ["git", "status", "--porcelain", "--ignored", "--", file], cwd=root, capture_output=True, text=True, check=False
    )
    return done.returncode == 0 and not done.stdout.strip()


@contextmanager
def _planted(root: Path, files: dict[str, str | dict]) -> Iterator[None]:
    saved = {root / file: (root / file).read_bytes() if (root / file).exists() else None for file in files}
    contents = {root / file: _content(root / file, wanted) for file, wanted in files.items()}
    created = [folder for path in saved for folder in path.parents if not folder.exists()]
    try:
        for path, text in contents.items():
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, "utf-8")
        yield
    finally:
        for path, before in saved.items():
            if before is None:
                path.unlink(missing_ok=True)
            else:
                path.write_bytes(before)
        for folder in sorted(set(created)):
            shutil.rmtree(folder, ignore_errors=True)


def _result_with(rule: Rule, rules: list[Rule], root: Path, files: dict[str, str | dict], suffix: str) -> Result:
    with _planted(root, _renamed(files, root, suffix) if suffix else files):
        return evaluate([rule], rules, root)[0]


def _snippet(lines: list[str] | tuple[str, ...]) -> str:
    kept = [line.strip() for line in lines[:3] if line.strip()]
    return f" [{' | '.join(kept)[:240]}]" if kept else ""


def prove(rule: Rule, rules: list[Rule], root: Path, before: Result) -> str:
    probe = rule.raw["probe"]
    unsafe = [file for file in {**probe["bad"], **probe["good"]} if not _is_safe_to_change(root, file)]
    if unsafe:
        return f"the probe changes {', '.join(sorted(unsafe))}, which has uncommitted changes or is ignored by git"
    suffix = "" if probe.get("fixed_names") else "".join(random.choices(string.ascii_lowercase, k=6))
    try:
        good = _result_with(rule, rules, root, probe["good"], suffix)
        bad = _result_with(rule, rules, root, probe["bad"], suffix)
    except (ValueError, OSError) as error:
        return f"the probe can not be planted: {error}"
    broken = next((item.broken for item in (before, good, bad) if item.broken), "")
    if broken:
        return f"BROKEN: {broken}"
    if bad.count <= before.count:
        hint = "" if probe.get("fixed_names") else ". The new files got random names; set fixed_names when the name matters"
        unmatched = [line for line in bad.raw_lines if line not in before.raw_lines] or list(bad.raw_lines)
        detail = f"; exit {bad.exit_code} output did not match finding:{_snippet(unmatched)}" if unmatched else ""
        return f"DEAD: it does not see its planted violation{hint}{detail}"
    if good.count > before.count:
        added = [line for line in good.found if line not in before.found] or list(good.shown)
        return f"TOO STRICT: it refuses its correct sample{_snippet(added)}"
    return ""
