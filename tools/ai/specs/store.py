from __future__ import annotations

import hashlib
import json
import os
import re
import sqlite3
from dataclasses import asdict, dataclass
from pathlib import Path

from config import Config
from graph import edges_of, governs, is_decision, replacements_of
from sections import Section, parse_sections

SCHEMA = """
CREATE TABLE meta (fingerprint TEXT NOT NULL);
CREATE TABLE sections (id TEXT PRIMARY KEY, decision INTEGER NOT NULL, live INTEGER NOT NULL, data TEXT NOT NULL);
CREATE TABLE edges (source TEXT NOT NULL, kind TEXT NOT NULL, target TEXT NOT NULL);
CREATE VIRTUAL TABLE search USING fts5(id UNINDEXED, heading, trail, body, terms, path, tokenize = 'porter unicode61');
"""
STOP_WORDS = frozenset(
    "a an and are as at be by can do does for from has have how i in is it its of on or so than "
    "that the then there this to was we what when where which who why will with not no".split()
)
NAME = re.compile(r"[A-Za-z][A-Za-z0-9]*(?:[A-Z_.-][A-Za-z0-9]+)+")
WORD = re.compile(r"[^\W_]+")
STEM = 5
CANDIDATES = 10


@dataclass(frozen=True)
class Hit:
    section: Section
    decision: bool
    live: bool
    linked: tuple[str, ...]


def split_terms(text: str) -> str:
    parts = [
        part.lower()
        for name in NAME.findall(text)
        for part in re.split(r"[\s_.-]+", re.sub(r"([a-z0-9])([A-Z])", r"\1 \2", name))
    ]
    return " ".join(dict.fromkeys(parts))


def query_words(question: str) -> list[str]:
    words = WORD.findall(f"{question} {split_terms(question)}".lower())
    return list(dict.fromkeys(w for w in words if len(w) > 1 and w not in STOP_WORDS))


def _covered(question: str, text: str) -> int:
    stems = {word[:STEM] for word in WORD.findall(f"{text} {split_terms(text)}".lower())}
    return sum(word[:STEM] in stems for word in query_words(question))


def _score(question: str, hit: Hit) -> int:
    section = hit.section
    title = f"{section.file} {section.heading}"
    return _covered(question, f"{title} {section.trail} {section.text}") + _covered(question, title)


def spec_files(config: Config) -> list[Path]:
    return sorted(path for source in config.sources for path in (config.root / source).rglob("*.md"))


def read_sections(config: Config) -> list[Section]:
    return [
        section
        for path in spec_files(config)
        for section in parse_sections(path.relative_to(config.root).as_posix(), path.read_text("utf-8"))
    ]


def _fingerprint(config: Config) -> str:
    digest = hashlib.sha256(repr(config).encode())
    for path in spec_files(config):
        stat = path.stat()
        digest.update(f"{path}|{stat.st_mtime_ns}|{stat.st_size}\n".encode())
    return digest.hexdigest()


class SpecIndex:
    def __init__(self, connection: sqlite3.Connection) -> None:
        self._db = connection
        self._edges = connection.execute("SELECT source, kind, target FROM edges").fetchall()

    def _hit(self, data: str, decision: int, live: int) -> Hit:
        section = Section(**json.loads(data))
        linked = [
            f"{kind} {target}" if source == section.id else f"{kind} (from) {source}"
            for source, kind, target in self._edges
            if kind != "governs" and section.id in (source, target)
        ]
        return Hit(section, bool(decision), bool(live), tuple(linked))

    def ask(self, question: str, limit: int) -> list[Hit]:
        words = query_words(question)
        if not words:
            return []
        rows = self._db.execute(
            "SELECT s.data, s.decision, s.live FROM search JOIN sections s ON s.id = search.id "
            "WHERE search MATCH ? AND length(search.body) > 0 "
            "ORDER BY bm25(search, 0, 6, 2, 1, 1, 3) - s.decision * 0.5 LIMIT ?",
            (" OR ".join(f'"{word}"' for word in words), limit * CANDIDATES),
        )
        hits = [self._hit(*row) for row in rows]
        return sorted(hits, key=lambda hit: (not hit.live, -_score(question, hit)))[:limit]

    def why(self, file: str) -> tuple[list[Hit], list[Hit]]:
        sources = dict.fromkeys(
            source for source, kind, target in self._edges if kind == "governs" and governs(target, file)
        )
        governing = [
            self._hit(*row)
            for source in sources
            for row in self._db.execute(
                "SELECT data, decision, live FROM sections WHERE id = ?", (source,)
            )
        ]
        mentions = [
            self._hit(*row)
            for row in self._db.execute(
                "SELECT data, decision, live FROM sections "
                "WHERE instr(data, ?) > 0 AND decision = 0 ORDER BY id LIMIT 12",
                (file,),
            )
        ]
        return sorted(governing, key=lambda hit: not hit.live), mentions

    def decisions(self) -> list[Hit]:
        rows = self._db.execute("SELECT data, decision, live FROM sections WHERE decision = 1")
        return [self._hit(*row) for row in rows]

    def close(self) -> None:
        self._db.close()


def _fill(db: sqlite3.Connection, config: Config, fingerprint: str) -> None:
    db.executescript(SCHEMA)
    db.execute("INSERT INTO meta VALUES (?)", (fingerprint,))
    for section in read_sections(config):
        live = not replacements_of(section)
        terms = split_terms(f"{section.heading} {section.text}")
        db.execute(
            "INSERT INTO sections VALUES (?, ?, ?, ?)",
            (section.id, is_decision(section), live, json.dumps(asdict(section), ensure_ascii=False)),
        )
        db.execute(
            "INSERT INTO search VALUES (?, ?, ?, ?, ?, ?)",
            (section.id, section.heading, section.trail, section.text, terms, section.file),
        )
        db.executemany(
            "INSERT INTO edges VALUES (?, ?, ?)",
            [(edge.source, edge.kind, edge.target) for edge in edges_of(section, config.features_prefix)],
        )
    db.commit()


def _is_fresh(path: Path, fingerprint: str) -> bool:
    if not path.is_file():
        return False
    db = sqlite3.connect(path)
    try:
        return db.execute("SELECT fingerprint FROM meta").fetchone() == (fingerprint,)
    except sqlite3.DatabaseError:
        return False
    finally:
        db.close()


def open_index(config: Config) -> SpecIndex:
    path = config.index_path
    fingerprint = _fingerprint(config)
    if not _is_fresh(path, fingerprint):
        path.parent.mkdir(parents=True, exist_ok=True)
        draft = path.with_name(f"{path.name}.{os.getpid()}")
        draft.unlink(missing_ok=True)
        db = sqlite3.connect(draft)
        _fill(db, config, fingerprint)
        db.close()
        os.replace(draft, path)
    return SpecIndex(sqlite3.connect(path))
