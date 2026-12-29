from __future__ import annotations

import json
import subprocess
from dataclasses import dataclass, field
from pathlib import Path

CONFIG_FILE = "docs/specs/specs.json"
KNOWN_KEYS = {
    "sources",
    "features",
    "variants",
    "suites",
    "gated",
    "decision_required",
    "base",
    "index",
    "questions",
    "rules",
    "runners",
    "tasks",
}


@dataclass(frozen=True)
class Config:
    root: Path
    sources: tuple[str, ...] = ("docs/specs", "docs/architecture")
    features: str = "docs/specs/features"
    variants: dict[str, str] = field(default_factory=dict)
    suites: tuple[str, ...] = ()
    gated: tuple[str, ...] = ()
    decision_required: tuple[str, ...] = ()
    base: str = "origin/main"
    index: str = ".spec-index/specs.sqlite"
    questions: dict[str, str] = field(default_factory=dict)
    rules: tuple[str, ...] = ("CLAUDE.md", "AGENTS.md")
    runners: dict[str, str] = field(default_factory=dict)
    tasks: str = ".beads/issues.jsonl"

    @property
    def index_path(self) -> Path:
        return self.root / self.index

    @property
    def features_prefix(self) -> str:
        return self.features.rstrip("/") + "/"

    def exists(self, path: str) -> bool:
        return (self.root / path).exists()

    def read(self, path: str) -> str | None:
        target = self.root / path
        return target.read_text("utf-8", "replace") if target.is_file() else None


def find_root(start: Path) -> Path:
    shown = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"],
        cwd=start,
        capture_output=True,
        text=True,
        check=False,
    )
    return Path(shown.stdout.strip()) if shown.returncode == 0 else start


def load_config(root: Path) -> Config:
    path = root / CONFIG_FILE
    if not path.is_file():
        return Config(root)
    raw = json.loads(path.read_text("utf-8"))
    unknown = sorted(set(raw) - KNOWN_KEYS)
    if unknown:
        raise SystemExit(
            f"{CONFIG_FILE}: unknown keys {', '.join(unknown)}. Known: {', '.join(sorted(KNOWN_KEYS))}."
        )
    values = {key: tuple(value) if isinstance(value, list) else value for key, value in raw.items()}
    return Config(root, **values)
