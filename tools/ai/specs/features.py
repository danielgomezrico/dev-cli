from __future__ import annotations

import json
import re
from collections import Counter
from dataclasses import dataclass

from config import Config
from graph import Problem, is_feature, labels_of, where_paths
from sections import Section

OFF_STATES = ("planned", "noSource", "notApplicable")
ONLY = "state"
ID = re.compile(r"^[a-z][a-z0-9-]*(\.[a-z0-9][a-zA-Z0-9-]*)+$")
STATE = re.compile(r"^([a-zA-Z]+)\s*(?::\s*(.*))?$")
NAMED = re.compile(r'^`([^`]+)`\s+"([^"]+)"$')


@dataclass(frozen=True)
class State:
    word: str | None
    reason: str = ""


@dataclass(frozen=True)
class Feature:
    id: str
    heading: str
    file: str
    line: int
    states: dict[str, State]
    where: tuple[str, ...]
    tests: dict[str, str]
    problems: tuple[str, ...]

    def ready(self) -> list[str]:
        return [key for key, state in self.states.items() if state.word == "ready"]

    def facts(self) -> tuple:
        states = tuple((key, state.word, state.reason) for key, state in self.states.items())
        return self.heading, states, self.where, tuple(self.tests.items())


def variant_labels(config: Config) -> dict[str, str]:
    return config.variants or {ONLY: "State"}


def split_test_refs(raw: str) -> list[str]:
    parts: list[str] = []
    current: list[str] = []
    in_quote = False
    in_tick = False
    escaped = False
    for ch in raw:
        if escaped:
            current.append(ch)
            escaped = False
            continue
        if ch == "\\" and in_quote:
            current.append(ch)
            escaped = True
            continue
        if ch == '"' and not in_tick:
            in_quote = not in_quote
            current.append(ch)
        elif ch == "`" and not in_quote:
            in_tick = not in_tick
            current.append(ch)
        elif ch in (",", ";") and not in_quote and not in_tick:
            piece = "".join(current).strip()
            if piece:
                parts.append(piece)
            current = []
        else:
            current.append(ch)
    tail = "".join(current).strip()
    if tail:
        parts.append(tail)
    return parts


def _state_of(raw: str) -> State:
    text = raw.strip()
    if text == "ready":
        return State("ready")
    match = STATE.match(text)
    if match and match[1] in OFF_STATES:
        return State(match[1], (match[2] or "").strip())
    return State(None)


def _single_test_problem(ref: str, config: Config) -> str | None:
    if ref == "none" or ref in config.suites:
        return None
    match = NAMED.match(ref)
    if not match:
        options = ", ".join(["none", *config.suites, '`<file>` "<test name>"'])
        return f"Tests: {ref} is not one of {options}"
    source = config.read(match[1])
    if source is None:
        return f"Tests names `{match[1]}`, which does not exist"
    spellings = (match[2], json.dumps(match[2], ensure_ascii=False)[1:-1])
    if not any(spelling in source for spelling in spellings):
        return f'Tests names "{match[2]}", which is not a test of `{match[1]}`'
    return None


def _test_problems(raw_ref: str, config: Config) -> list[str]:
    refs = split_test_refs(raw_ref)
    if len(refs) > 1 and "none" in refs:
        return ['Tests: do not combine `none` with named test references']
    return [problem for ref in refs if (problem := _single_test_problem(ref, config))]


def _tests_of(raw: str, config: Config) -> tuple[dict[str, str], list[str]]:
    text = raw.strip()
    if not config.variants:
        return ({ONLY: text} if text else {}), []
    tests: dict[str, str] = {}
    problems = []
    if text == "none":
        return tests, problems
    for part in split_test_refs(text):
        key, _, ref = part.partition(" ")
        if key not in config.variants:
            problems.append(
                f'Tests: "{part}" does not start with one of {", ".join(config.variants)}'
            )
            continue
        if key in tests:
            problems.append(f"Tests: {key} is named twice")
        tests[key] = ref.strip()
    return tests, problems


def _state_problems(key: str, label: str, state: State, tests: dict[str, str]) -> list[str]:
    if state.word is None:
        return [
            f"{label} is not ready, planned: <reason>, noSource: <reason> or notApplicable: <reason>"
        ]
    problems = []
    if state.word != "ready" and not state.reason:
        problems.append(f"{label} is {state.word} with no reason")
    if state.word == "ready" and key not in tests:
        problems.append(f"Tests has no reference for {label} (write none when there is no test)")
    if state.word != "ready" and tests.get(key, "none") != "none":
        problems.append(f"Tests names {label}, which is not ready")
    return problems


def feature_of(section: Section, config: Config) -> Feature:
    labels = labels_of(section.text)
    variants = variant_labels(config)
    required = ("Id", "What", *variants.values(), "Where", "Tests", "Spec")
    feature_id = labels.get("Id", "").strip().strip("`")
    states = {key: _state_of(labels.get(label, "")) for key, label in variants.items()}
    tests, problems = _tests_of(labels.get("Tests", ""), config)
    where = tuple(where_paths(section))
    problems += [f"no {label}" for label in required if not labels.get(label, "").strip()]
    if feature_id and not ID.match(feature_id):
        problems.append(f"Id `{feature_id}` is not <area>.<feature>[.<part>] in lower case")
    for key, label in variants.items():
        problems += _state_problems(key, label, states[key], tests)
    for ref in tests.values():
        problems += _test_problems(ref, config)
    if labels.get("Where", "").strip() and not where:
        problems.append("Where names no path in backticks")
    return Feature(
        feature_id, section.heading, section.file, section.line, states, where, tests, tuple(problems)
    )


def features_of(sections: list[Section], config: Config) -> list[Feature]:
    return [
        feature_of(section, config)
        for section in sections
        if is_feature(section, config.features_prefix)
    ]


def feature_problems(features: list[Feature], config: Config) -> list[Problem]:
    counts = Counter(feature.id for feature in features)
    problems = []
    for feature in features:
        messages = list(feature.problems)
        if feature.id and counts[feature.id] > 1:
            messages.append(f"a second entry has the Id `{feature.id}`")
        problems += [Problem(feature.file, feature.line, message) for message in messages]
    return problems
