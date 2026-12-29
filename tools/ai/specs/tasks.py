from __future__ import annotations

import json
from dataclasses import dataclass

from config import Config
from graph import Problem
from sections import Section

DONE = "closed"
FREE_TYPES = {"chore", "spike"}


@dataclass(frozen=True)
class Task:
    id: str
    title: str
    kind: str
    status: str
    spec: str
    line: int

    @property
    def is_done(self) -> bool:
        return self.status == DONE


def read_tasks(config: Config) -> list[Task]:
    rows = enumerate((config.read(config.tasks) or "").splitlines(), start=1)
    issues = [(line, json.loads(row)) for line, row in rows if row.strip()]
    return [
        Task(
            issue["id"],
            issue["title"],
            issue.get("issue_type", "task"),
            issue.get("status", "open"),
            issue.get("spec_id", ""),
            line,
        )
        for line, issue in issues
        if issue.get("_type", "issue") == "issue"
    ]


def task_problems(tasks: list[Task], sections: list[Section], config: Config) -> list[Problem]:
    known = {section.id for section in sections} | {section.file for section in sections}
    problems = []
    for task in tasks:
        if task.is_done or (not task.spec and task.kind in FREE_TYPES):
            continue
        if not task.spec:
            problems.append(Problem(config.tasks, task.line, f"{task.id} names no spec. Set its spec id to <file.md>#<heading>"))
        elif task.spec not in known:
            problems.append(Problem(config.tasks, task.line, f"{task.id} names the spec {task.spec}, which does not exist"))
    return problems


def tasks_by_spec(tasks: list[Task], wanted: str) -> dict[str, list[Task]]:
    groups: dict[str, list[Task]] = {}
    for task in sorted(tasks, key=lambda item: (item.spec, item.is_done, item.id)):
        if wanted in task.spec:
            groups.setdefault(task.spec or "no spec", []).append(task)
    return groups
