from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path

ALL_ROWS = "100000000"
SURE = 0.8
NOT_WRITTEN_IN_CODE = ("implicit", "markdown")
DISPATCH = "dispatch"
CONTROL_FILES = (".gitignore", ".gitnexusignore")
UNFINISHED = ("incrementalInProgress", "embeddingCheckpoint")
CODE = "['Function', 'Method', 'Class', 'Constructor', 'Interface', 'Struct', 'Enum', 'Trait', 'TypeAlias', 'Const', 'Variable']"
EDGES = "['IMPORTS', 'CALLS', 'EXTENDS', 'IMPLEMENTS', 'INHERITS', 'USES', 'ACCESSES', 'METHOD_IMPLEMENTS', 'METHOD_OVERRIDES']"
TRANSIENT_ERRORS = ("ladybugdb unavailable", "another process may be rebuilding", "database is locked", "std::bad_alloc")
RETRY_DELAYS = (0.2, 0.5, 1.0)


@dataclass(frozen=True)
class Edge:
    source: str
    target: str
    kind: str
    sure: bool
    dispatch: bool


@dataclass(frozen=True)
class Symbol:
    file: str
    line: int
    name: str
    callers: int


class GitNexus:
    def __init__(self, primary: Path) -> None:
        self.primary = primary
        meta = primary / ".gitnexus/meta.json"
        if not meta.is_file():
            raise SystemExit(f"NO GRAPH for {primary}. Run there: gitnexus analyze --index-only")
        facts = json.loads(meta.read_text("utf-8"))
        unfinished = [key for key in UNFINISHED if facts.get(key)]
        if unfinished:
            raise SystemExit(f"THE GRAPH IS UNFINISHED ({', '.join(unfinished)}). Run in {primary}: gitnexus analyze --index-only")
        self.commit: str = facts.get("lastCommit", "")

    def _cli_prefix(self) -> list[str]:
        if shutil.which("gitnexus"):
            return ["gitnexus"]
        local_runner = self.primary / ".gitnexus/run.cjs"
        if local_runner.is_file() and shutil.which("node"):
            return ["node", str(local_runner)]
        return ["gitnexus"]

    def _exec_cypher(self, query: str) -> tuple[int, str, str]:
        command = [*self._cli_prefix(), "cypher", "-r", str(self.primary), "-l", ALL_ROWS, query]
        for attempt in range(len(RETRY_DELAYS) + 1):
            # A pipe loses everything after 64 KB, because the CLI exits before it is drained. A file does not.
            with tempfile.TemporaryFile("w+", encoding="utf-8") as out:
                try:
                    done = subprocess.run(command, stdout=out, stderr=subprocess.PIPE, text=True, check=False)
                except FileNotFoundError:
                    raise SystemExit("gitnexus is not installed.") from None
                out.seek(0)
                printed = out.read().strip()
            combined = f"{printed}\n{done.stderr}".lower()
            if done.returncode != 0 and attempt < len(RETRY_DELAYS) and any(t in combined for t in TRANSIENT_ERRORS):
                time.sleep(RETRY_DELAYS[attempt])
                continue
            return done.returncode, printed, done.stderr
        return 1, "", ""

    def _rows(self, query: str, columns: int) -> list[list[str]]:
        code, printed, stderr = self._exec_cypher(query)
        try:
            answer = json.loads(printed)
        except ValueError:
            raise SystemExit(f"gitnexus gave no answer (exit {code}): {(printed or stderr)[:400]}") from None
        if answer == []:
            return []
        if not isinstance(answer, dict) or "markdown" not in answer:
            raise SystemExit(f"gitnexus refused the query: {str(answer)[:400]}")
        lines = answer["markdown"].split("\n")[2:]
        rows = [line.strip()[2:-2].split(" | ", columns - 1) for line in lines]
        if len(rows) != answer.get("row_count") or any(len(row) != columns for row in rows):
            raise SystemExit(f"gitnexus gave {len(rows)} readable rows of {answer.get('row_count')}. The picture would have holes.")
        return rows

    def edges(self) -> list[Edge]:
        rows = self._rows(
            f"MATCH (a)-[r:CodeRelation]->(b) WHERE r.type IN {EDGES} AND a.filePath <> b.filePath "
            "RETURN DISTINCT a.filePath AS a, b.filePath AS b, r.type AS kind, r.confidence AS sure, r.reason AS reason",
            5,
        )
        return [
            Edge(source, target, kind, float(sure or 0) >= SURE, DISPATCH in reason)
            for source, target, kind, sure, reason in rows
            if source and target and not any(word in reason for word in NOT_WRITTEN_IN_CODE)
        ]

    def code_files(self) -> set[str]:
        return {row[0] for row in self._rows(f"MATCH (s) WHERE label(s) IN {CODE} RETURN DISTINCT s.filePath AS file", 1)}

    def all_files(self) -> set[str]:
        return {row[0] for row in self._rows("MATCH (f:File) RETURN f.filePath AS file", 1)}

    def flows(self) -> dict[str, list[str]]:
        rows = self._rows(
            "MATCH (s)-[r:CodeRelation {type: 'STEP_IN_PROCESS'}]->(p:Process) "
            "RETURN p.id AS id, r.step AS step, s.filePath AS file, s.name AS name ORDER BY id, step",
            4,
        )
        found: dict[str, list[tuple[int, str]]] = {}
        for flow, step, file, name in rows:
            found.setdefault(flow, []).append((int(step), f"{file}:{name}"))
        return {flow: [text for _, text in sorted(steps)] for flow, steps in found.items()}

    def clusters(self) -> dict[str, list[str]]:
        rows = self._rows(
            "MATCH (s)-[r:CodeRelation {type: 'MEMBER_OF'}]->(c:Community) RETURN c.id AS id, s.filePath AS file", 2
        )
        found: dict[str, list[str]] = {}
        for cluster, file in rows:
            found.setdefault(cluster, []).append(file)
        return found

    def symbols(self, file: str) -> list[Symbol]:
        wanted = json.dumps(file, ensure_ascii=False)
        named = self._rows(
            f"MATCH (s) WHERE s.filePath = {wanted} AND label(s) IN {CODE} RETURN s.id AS id, s.startLine AS line, s.name AS name", 3
        )
        called = self._rows(
            f"MATCH (a)-[r:CodeRelation]->(s) WHERE s.filePath = {wanted} AND a.filePath <> {wanted} AND r.type IN {EDGES} "
            "RETURN a.filePath AS file, s.id AS id",
            2,
        )
        callers: dict[str, set[str]] = {}
        for source, symbol in called:
            callers.setdefault(symbol, set()).add(source)
        found = [Symbol(file, int(line or 0), name, len(callers.get(symbol, ()))) for symbol, line, name in named]
        return sorted(found, key=lambda symbol: (-symbol.callers, symbol.line))

    def has_the_files_of(self, root: Path) -> bool:
        built = (self.primary / ".gitnexus/meta.json").stat().st_mtime
        if any((root / name).is_file() and (root / name).stat().st_mtime > built for name in CONTROL_FILES):
            return False
        command = ["git", "diff", "--name-only", "--diff-filter=ADR", self.commit, "--"]
        done = subprocess.run(command, cwd=root, capture_output=True, text=True, check=False)
        if done.returncode != 0 or done.stdout.strip():
            return False
        try:
            self._rows("MATCH (f:File) RETURN f.filePath AS file LIMIT 1", 1)
        except SystemExit:
            return False
        return True


def main() -> int:
    parser = argparse.ArgumentParser(description="Every file that the graph has, one in a line.")
    parser.add_argument("--current", action="store_true", help="print nothing; 0 when no file came, went or was ignored since the graph")
    args = parser.parse_args()
    listed = subprocess.run(["git", "worktree", "list", "--porcelain"], capture_output=True, text=True, check=True).stdout
    root = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True).stdout.strip()
    nexus = GitNexus(Path(listed.splitlines()[0].removeprefix("worktree ")))
    if args.current:
        return 0 if nexus.has_the_files_of(Path(root)) else 1
    print("\n".join(sorted(nexus.all_files())))
    return 0


if __name__ == "__main__":
    sys.exit(main())
