from __future__ import annotations

import posixpath
import re
from collections.abc import Callable, Iterable
from dataclasses import dataclass

from sections import Section

LABELS = ("What", "Why", "Who", "When", "Where", "How", "How much")
LABEL_LINE = re.compile(r"^\s*[-*]\s+\*\*([A-Za-z][A-Za-z ]*?)(?::\*\*|\*\*\s*:)\s*(.*)$")
LINK = re.compile(r"\]\(([^)\s#:]*\.md)?#([^)\s]+)\)")
FENCED = re.compile(r"^[ \t]*(```|~~~).*?^[ \t]*\1.*?$", re.M | re.S)
CODE = re.compile(r"`([^`\n]+)`")
PATH_WITH_SYMBOLS = re.compile(r"`([^`\n]+)`\s*\(([^()]*)\)")
SYMBOL = re.compile(r"^[A-Za-z_$][\w$]*$")
WHEN = re.compile(r"^\d{4}-\d{2}-\d{2}\b.*\b(accepted|proposed|recorded|replaced by)\b", re.I)
WILDCARD = re.compile(r"[*<]")
GUIDE_FILES = ("README.md", "tasks.md")


@dataclass(frozen=True)
class Edge:
    source: str
    kind: str
    target: str


@dataclass(frozen=True)
class Problem:
    file: str
    line: int
    message: str


def _is_guide_or_generated(file: str) -> bool:
    return file.startswith("docs/ai/") or posixpath.basename(file) in GUIDE_FILES


def labels_of(text: str) -> dict[str, str]:
    labels: dict[str, str] = {}
    current = ""
    for line in FENCED.sub("", text).split("\n"):
        match = LABEL_LINE.match(line)
        if match:
            current = match[1]
            labels[current] = match[2]
        elif current and line.strip():
            labels[current] = f"{labels[current]} {line.strip()}"
        else:
            current = ""
    return labels


def is_feature(section: Section, features_prefix: str) -> bool:
    return (
        not _is_guide_or_generated(section.file)
        and section.file.startswith(features_prefix)
        and section.level == 2
        and "Id" in labels_of(section.text)
    )


def is_decision(section: Section) -> bool:
    return not _is_guide_or_generated(section.file) and len(set(LABELS) & set(labels_of(section.text))) >= 3


def _unique(values: Iterable[str]) -> list[str]:
    return list(dict.fromkeys(values))


def where_paths(section: Section) -> list[str]:
    where = labels_of(section.text).get("Where", "")
    depth = 0
    paths = []
    for part in re.split(r"(`[^`\n]+`)", where):
        if part.startswith("`") and len(part) > 2:
            token = part.strip("`").strip()
            if depth == 0 or "/" in token:
                paths.append(token)
            continue
        depth = max(0, depth + part.count("(") - part.count(")"))
    return _unique(paths)


def where_symbols(section: Section) -> list[tuple[str, str]]:
    where = labels_of(section.text).get("Where", "")
    return [
        (path.strip(), symbol)
        for path, inside in PATH_WITH_SYMBOLS.findall(where)
        for symbol in CODE.findall(inside)
        if SYMBOL.match(symbol)
    ]


def _links(section: Section, text: str) -> list[str]:
    folder = posixpath.dirname(section.file)
    return _unique(
        f"{posixpath.normpath(posixpath.join(folder, file)) if file else section.file}#{anchor}"
        for file, anchor in LINK.findall(FENCED.sub("", text))
    )


def replacements_of(section: Section) -> list[str]:
    when = labels_of(section.text).get("When", "")
    return _links(section, when) if re.search("replaced by", when, re.I) else []


def edges_of(section: Section, features_prefix: str) -> list[Edge]:
    feature = is_feature(section, features_prefix)
    if not feature and not is_decision(section):
        return []
    replaced = [] if feature else replacements_of(section)
    links = [link for link in _links(section, section.text) if link not in replaced]
    return [
        *(Edge(section.id, "governs", path) for path in where_paths(section)),
        *(Edge(section.id, "replaced-by", target) for target in replaced),
        *(Edge(section.id, "links", target) for target in links),
    ]


def governs(pattern: str, file: str) -> bool:
    fixed = WILDCARD.split(pattern)[0]
    if fixed != pattern:
        return fixed != "" and file.startswith(fixed)
    return file == pattern or file.startswith(pattern.rstrip("/") + "/")


def path_problem(path: str, exists: Callable[[str], bool]) -> str | None:
    fixed = WILDCARD.split(path)[0]
    checked = path if fixed == path else posixpath.dirname(f"{fixed}x")
    return None if exists(checked) else f"Where names `{path}`, which does not exist"


def _symbol_problems(section: Section, read: Callable[[str], str | None]) -> list[str]:
    problems = []
    for path, symbol in where_symbols(section):
        source = read(path)
        if source is not None and symbol not in source:
            problems.append(f"Where names `{symbol}`, which is not in `{path}`")
    return problems


def _label_problems(section: Section) -> list[str]:
    labels = labels_of(section.text)
    missing = [label for label in LABELS if not labels.get(label, "").strip()]
    problems = [f"decision entry has no {', '.join(missing)}"] if missing else []
    when = labels.get("When", "").strip()
    if when and not WHEN.match(when):
        problems.append(
            "When is not `YYYY-MM-DD, accepted`, `… proposed`, `… recorded` or "
            "`YYYY-MM-DD, replaced by [entry](file.md#anchor)`"
        )
    return problems


def problems_of(
    sections: list[Section],
    features_prefix: str,
    exists: Callable[[str], bool],
    read: Callable[[str], str | None],
) -> list[Problem]:
    ids = {section.id for section in sections}
    seen: set[str] = set()
    problems = []
    for section in sections:
        feature = is_feature(section, features_prefix)
        if not feature and not is_decision(section):
            continue
        messages = [] if feature else _label_problems(section)
        key = f"{section.file}#{section.heading}"
        if key in seen:
            messages.append("a second entry of this file has this heading")
        seen.add(key)
        for edge in edges_of(section, features_prefix):
            if edge.kind == "governs":
                found = path_problem(edge.target, exists)
                messages += [found] if found else []
            elif edge.target not in ids:
                messages.append(f"link to {edge.target}, which is not a heading")
        messages += _symbol_problems(section, read)
        problems += [Problem(section.file, section.line, message) for message in messages]
    return problems
