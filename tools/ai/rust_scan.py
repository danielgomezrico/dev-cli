from __future__ import annotations

import re
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Comment:
    line: int
    kind: str
    text: str


def find_root() -> Path:
    cur = Path(__file__).resolve().parent
    while cur != cur.parent:
        if (cur / "Cargo.toml").is_file():
            return cur
        cur = cur.parent
    return Path.cwd()


def rs_files(root: Path, given: list[str] | None = None, dirs: tuple[str, ...] = ("src", "tests")) -> list[str]:
    if given:
        out = []
        for item in given:
            p = Path(item)
            rel = p.resolve().relative_to(root.resolve()).as_posix() if p.is_absolute() else item
            if rel.endswith(".rs") and (root / rel).is_file() and rel.split("/")[0] in dirs:
                out.append(rel)
        return sorted(set(out))
    found: list[str] = []
    for folder in dirs:
        base = root / folder
        if base.is_dir():
            for path in base.rglob("*.rs"):
                if path.is_file():
                    found.append(path.relative_to(root).as_posix())
    return sorted(found)


def _raw_string_end(source: str, start: int) -> int | None:
    n = len(source)
    i = start
    if i < n and source[i] in ("b", "c"):
        if i + 1 < n and source[i + 1] == "r":
            i += 1
        else:
            return None
    if i >= n or source[i] != "r":
        return None
    i += 1
    hashes = 0
    while i < n and source[i] == "#":
        hashes += 1
        i += 1
    if i >= n or source[i] != '"':
        return None
    i += 1
    closing = '"' + ("#" * hashes)
    end = source.find(closing, i)
    return n if end == -1 else end + len(closing)


def _is_char_literal(source: str, at: int) -> int | None:
    n = len(source)
    if at + 2 >= n or source[at] != "'":
        return None
    if source[at + 1] == "\\":
        end = source.find("'", at + 2)
        if end != -1 and end - at <= 12 and "\n" not in source[at:end]:
            return end + 1
        return None
    if source[at + 2] == "'" and source[at + 1] != "\n":
        return at + 3
    return None


def lex_rust(source: str) -> tuple[str, list[Comment]]:
    n = len(source)
    i = 0
    line = 1
    out: list[str] = []
    comments: list[Comment] = []

    while i < n:
        ch = source[i]
        if ch == "\n":
            out.append("\n")
            line += 1
            i += 1
            continue

        if ch in ("r", "b", "c"):
            prev = source[i - 1] if i > 0 else " "
            if not (prev.isalnum() or prev == "_"):
                raw_end = _raw_string_end(source, i)
                if raw_end is not None:
                    seg = source[i:raw_end]
                    newlines = seg.count("\n")
                    out.append('""' + ("\n" * newlines))
                    line += newlines
                    i = raw_end
                    continue

        if ch == "b" and i + 1 < n and source[i + 1] == '"':
            i += 1
            ch = '"'

        if ch == '"':
            start_line = line
            i += 1
            while i < n:
                c = source[i]
                if c == "\\":
                    if i + 1 < n and source[i + 1] == "\n":
                        line += 1
                    i += 2
                    continue
                if c == "\n":
                    line += 1
                if c == '"':
                    i += 1
                    break
                i += 1
            out.append('""' + ("\n" * (line - start_line)))
            continue

        if ch == "'":
            char_end = _is_char_literal(source, i)
            if char_end is not None:
                out.append("'x'")
                i = char_end
                continue

        if ch == "/" and i + 1 < n and source[i + 1] == "/":
            end = source.find("\n", i)
            if end == -1:
                end = n
            raw = source[i:end]
            kind = "doc" if raw.startswith(("///", "//!")) else "line"
            comments.append(Comment(line, kind, raw))
            out.append(" " * len(raw))
            i = end
            continue

        if ch == "/" and i + 1 < n and source[i + 1] == "*":
            start = i
            start_line = line
            depth = 1
            i += 2
            while i < n and depth > 0:
                if source[i : i + 2] == "/*":
                    depth += 1
                    i += 2
                elif source[i : i + 2] == "*/":
                    depth -= 1
                    i += 2
                else:
                    if source[i] == "\n":
                        line += 1
                    i += 1
            raw = source[start:i]
            kind = "doc" if raw.startswith(("/**", "/*!")) and not raw.startswith("/**/") else "block"
            comments.append(Comment(start_line, kind, raw))
            out.append("\n" * (line - start_line) if line > start_line else " ")
            continue

        out.append(ch)
        i += 1

    return "".join(out), comments


_CFG_TEST = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")


def split_prod_and_test(stripped: str) -> tuple[str, str]:
    prod = list(stripped)
    test = ["\n" if c == "\n" else " " for c in stripped]
    n = len(stripped)
    pos = 0
    while True:
        m = _CFG_TEST.search(stripped, pos)
        if not m:
            break
        start = m.start()
        i = m.end()
        while i < n and stripped[i].isspace():
            i += 1
        while i < n and stripped[i] == "#":
            if i + 1 < n and stripped[i + 1] == "[":
                depth = 1
                i += 2
                while i < n and depth > 0:
                    if stripped[i] == "[":
                        depth += 1
                    elif stripped[i] == "]":
                        depth -= 1
                    i += 1
                while i < n and stripped[i].isspace():
                    i += 1
            else:
                break
        depth = 0
        end = i
        saw_brace = False
        while end < n:
            ch = stripped[end]
            if ch == "{":
                depth += 1
                saw_brace = True
            elif ch == "}":
                depth -= 1
                if saw_brace and depth == 0:
                    end += 1
                    break
            elif ch == ";" and not saw_brace:
                end += 1
                break
            end += 1
        for k in range(start, min(end, n)):
            if stripped[k] != "\n":
                test[k] = stripped[k]
                prod[k] = " "
        pos = end
    return "".join(prod), "".join(test)
