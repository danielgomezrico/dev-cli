from __future__ import annotations

import re
from dataclasses import dataclass

HEADING = re.compile(r"^(#{1,6})\s+(.+?)\s*#*$")
FENCE = re.compile(r"^\s*(```|~~~)")


@dataclass(frozen=True)
class Section:
    id: str
    file: str
    heading: str
    level: int
    line: int
    trail: str
    text: str


def anchor_of(title: str) -> str:
    kept = re.sub(r"[^\w\s-]", "", title.lower())
    return re.sub(r"\s", "-", kept.strip())


def _headings(lines: list[str]) -> list[tuple[int, str, int]]:
    found = []
    fenced = False
    for number, text in enumerate(lines, start=1):
        if FENCE.match(text):
            fenced = not fenced
            continue
        match = None if fenced else HEADING.match(text)
        if match:
            found.append((len(match[1]), match[2], number))
    return found


def _unique_anchor(title: str, used: dict[str, int]) -> str:
    base = anchor_of(title)
    seen = used.get(base, 0)
    used[base] = seen + 1
    return base if seen == 0 else f"{base}-{seen}"


def parse_sections(file: str, markdown: str) -> list[Section]:
    lines = markdown.split("\n")
    headings = _headings(lines)
    used: dict[str, int] = {}
    parents: list[tuple[int, str]] = []
    sections = []
    for index, (level, title, line) in enumerate(headings):
        while parents and parents[-1][0] >= level:
            parents.pop()
        trail = " > ".join(parent for _, parent in parents)
        parents.append((level, title))
        end = headings[index + 1][2] - 1 if index + 1 < len(headings) else len(lines)
        sections.append(
            Section(
                id=f"{file}#{_unique_anchor(title, used)}",
                file=file,
                heading=title,
                level=level,
                line=line,
                trail=trail,
                text="\n".join(lines[line:end]).strip(),
            )
        )
    return sections
