from __future__ import annotations

import argparse
import re
import subprocess
import sys
import tomllib
from pathlib import Path

sys.dont_write_bytecode = True

from rust_scan import find_root, lex_rust, rs_files, split_prod_and_test  # noqa: E402

MAX_FILE_LINES = 550
MAX_RAW_FILE_LINES = 780
MAX_FN_LINES = 80

SUPPRESSION_RE = re.compile(r"#\s*!?\s*\[\s*(allow|expect)\s*\(")
CFG_ATTR_ALLOW_RE = re.compile(r"#\s*!?\s*\[\s*cfg_attr\s*\([^]]*\b(allow|expect)\s*\(")
TODO_WORD_RE = re.compile(r"\b(TODO|FIXME|XXX|HACK)\b")
MD_CHECKBOX_RE = re.compile(r"^\s*[-*]\s+\[[ xX]\]\s+")
PRINT_MACRO_RE = re.compile(r"\b(println|eprintln|print|eprint|dbg)\s*!")
PRINT_IMPORT_RE = re.compile(r"\bstd\s*::\s*(println|eprintln|print|eprint|dbg)\b")
LOGGER_OBJ_RE = re.compile(r"\bLogger\b|\blogger\s*\.\s*(info|warn|err|error|debug|detail|success|progress|progress_bar|progress_group)\s*\(")
FN_START_RE = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\b")


def check_fmt(root: Path, files: list[str] | None) -> int:
    targets = rs_files(root, files)
    if not targets:
        return 0
    findings: list[str] = []
    for rel in targets:
        res = subprocess.run(
            ["rustfmt", "--check", "--edition", "2021", "--color", "never", str(root / rel)],
            cwd=root,
            capture_output=True,
            text=True,
            check=False,
        )
        if res.returncode != 0:
            findings.append(f"{rel}:1: file is not formatted — run `make format`")
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_comments(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files):
        source = (root / rel).read_text("utf-8")
        _, comments = lex_rust(source)
        for c in comments:
            snippet = c.text.splitlines()[0].strip()[:60]
            findings.append(f"{rel}:{c.line}: {c.kind} comment `{snippet}` — move WHY to docs/specs/ and remove comment")
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def _unused_dependencies(root: Path) -> list[str]:
    manifest = tomllib.loads((root / "Cargo.toml").read_text("utf-8"))
    all_code = []
    for rel in rs_files(root, None):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        all_code.append(stripped)
    joined = "\n".join(all_code)
    findings: list[str] = []
    for section in ("dependencies", "dev-dependencies"):
        for crate_name in sorted(manifest.get(section, {})):
            ident = crate_name.replace("-", "_")
            if not re.search(rf"\b{re.escape(ident)}\b", joined):
                findings.append(f"Cargo.toml:1: unused {section} `{crate_name}` — remove it from Cargo.toml")
    return findings


def check_suppressions(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        for idx, line in enumerate(stripped.splitlines(), 1):
            if SUPPRESSION_RE.search(line) or CFG_ATTR_ALLOW_RE.search(line):
                findings.append(f"{rel}:{idx}: lint suppression `{line.strip()}` — fix the warning instead of suppressing")
    if not files:
        findings.extend(_unused_dependencies(root))
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_todos(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files):
        raw = (root / rel).read_text("utf-8")
        for idx, line in enumerate(raw.splitlines(), 1):
            if m := TODO_WORD_RE.search(line):
                findings.append(f"{rel}:{idx}: `{m[1]}` marker found — track work in beads (`bd create --spec-id ...`)")
    md_candidates: list[Path] = []
    if files:
        for f in files:
            p = Path(f)
            rel_p = p.resolve().relative_to(root.resolve()) if p.is_absolute() else Path(f)
            if rel_p.suffix == ".md" and (root / rel_p).is_file():
                md_candidates.append(rel_p)
    else:
        for name in ("README.md", "CLAUDE.md", "AGENTS.md"):
            if (root / name).is_file():
                md_candidates.append(Path(name))
        for folder in ("docs/specs", "docs/architecture"):
            if (root / folder).is_dir():
                for p in (root / folder).rglob("*.md"):
                    md_candidates.append(p.relative_to(root))
    for rel_md in sorted(set(md_candidates)):
        if rel_md.as_posix().startswith("docs/ai/"):
            continue
        text = (root / rel_md).read_text("utf-8")
        in_fence = False
        for idx, line in enumerate(text.splitlines(), 1):
            if line.strip().startswith("```"):
                in_fence = not in_fence
                continue
            if not in_fence and MD_CHECKBOX_RE.match(line):
                findings.append(f"{rel_md.as_posix()}:{idx}: markdown task checkbox — track tasks in beads (`bd`), not markdown")
    if findings:
        print("\n".join(findings))
        return 1
    return 0


ALLOWED_PRINT_FILES = {"src/logger.rs", "src/wrappers/stdio.rs"}


def check_logger(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        prod, test = split_prod_and_test(stripped)
        for idx, line in enumerate(stripped.splitlines(), 1):
            if rel != "src/logger.rs" and LOGGER_OBJ_RE.search(line):
                findings.append(f"{rel}:{idx}: qualified logger call — call bare `d(...)`, `w(...)`, or `e(...)` from `crate::logger`")
            if rel not in ALLOWED_PRINT_FILES:
                if PRINT_MACRO_RE.search(line) or PRINT_IMPORT_RE.search(line):
                    findings.append(f"{rel}:{idx}: direct print/dbg macro — use `d(...)`/`w(...)`/`e(...)` or `wrappers::stdio`")
        _ = (prod, test)
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def _fn_spans(prod_stripped: str) -> list[tuple[str, int, int]]:
    spans: list[tuple[str, int, int]] = []
    lines = prod_stripped.splitlines()
    line_offsets: list[int] = []
    off = 0
    for ln in lines:
        line_offsets.append(off)
        off += len(ln) + 1

    def line_at(pos: int) -> int:
        lo, hi = 0, len(line_offsets) - 1
        while lo <= hi:
            mid = (lo + hi) // 2
            if line_offsets[mid] <= pos:
                lo = mid + 1
            else:
                hi = mid - 1
        return max(1, lo)

    n = len(prod_stripped)
    for m in FN_START_RE.finditer(prod_stripped):
        name = m[1]
        start_line = line_at(m.start())
        i = m.end()
        paren = 0
        body_open = -1
        while i < n:
            c = prod_stripped[i]
            if c == "(":
                paren += 1
            elif c == ")":
                paren = max(0, paren - 1)
            elif paren == 0 and c == ";":
                break
            elif paren == 0 and c == "{":
                body_open = i
                break
            i += 1
        if body_open == -1:
            continue
        depth = 1
        j = body_open + 1
        while j < n and depth > 0:
            if prod_stripped[j] == "{":
                depth += 1
            elif prod_stripped[j] == "}":
                depth -= 1
            j += 1
        end_line = line_at(j - 1)
        non_blank = sum(1 for ln in lines[start_line - 1 : end_line] if ln.strip())
        spans.append((name, start_line, non_blank))
    return spans


def check_sizes(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files):
        raw = (root / rel).read_text("utf-8")
        total_raw = len(raw.splitlines())
        if total_raw > MAX_RAW_FILE_LINES:
            findings.append(
                f"{rel}:1: file has {total_raw} total lines (read-window limit {MAX_RAW_FILE_LINES}) — split by reason to change"
            )
        stripped, _ = lex_rust(raw)
        prod, _ = split_prod_and_test(stripped)
        prod_lines = sum(1 for ln in prod.splitlines() if ln.strip())
        if prod_lines > MAX_FILE_LINES:
            findings.append(
                f"{rel}:1: file has {prod_lines} non-blank production lines (limit {MAX_FILE_LINES}) — split by reason to change"
            )
        for fn_name, start_line, body_lines in _fn_spans(prod):
            if body_lines > MAX_FN_LINES:
                findings.append(
                    f"{rel}:{start_line}: fn `{fn_name}` has {body_lines} lines (limit {MAX_FN_LINES}) — extract cohesive helper"
                )
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(prog="check_rust")
    sub = parser.add_subparsers(dest="cmd", required=True)
    for name, fn in (
        ("fmt", check_fmt),
        ("comments", check_comments),
        ("suppressions", check_suppressions),
        ("todos", check_todos),
        ("logger", check_logger),
        ("sizes", check_sizes),
    ):
        p = sub.add_parser(name)
        p.add_argument("--files", nargs="*")
        p.set_defaults(fn=fn)
    args = parser.parse_args()
    return args.fn(find_root(), args.files)


if __name__ == "__main__":
    sys.exit(main())
