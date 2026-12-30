from __future__ import annotations

import subprocess
from dataclasses import dataclass

from config import Config
from features import Feature, split_test_refs
from graph import governs

SHOW_LIMIT = 80_000


@dataclass(frozen=True)
class Source:
    path: str
    text: str


def tracked_files(config: Config) -> list[str]:
    done = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        cwd=config.root,
        capture_output=True,
        text=True,
        check=True,
    )
    return done.stdout.splitlines()


def features_named(name: str, features: list[Feature]) -> list[Feature]:
    exact = [feature for feature in features if feature.id == name]
    wanted = name.lower()
    return exact or [
        feature for feature in features if wanted in feature.id.lower() or wanted in feature.heading.lower()
    ]


def owners(files: list[str], features: list[Feature]) -> list[Feature]:
    return [
        feature
        for feature in features
        if any(governs(path, file) for path in feature.where for file in files)
    ]


def sources_of(feature: Feature, config: Config) -> list[Source]:
    files = [file for file in tracked_files(config) if any(governs(path, file) for path in feature.where)]
    return [Source(file, text) for file in files if (text := config.read(file)) is not None]


def tests_of(features: list[Feature]) -> list[str]:
    return sorted(
        {
            item
            for feature in features
            for raw in feature.tests.values()
            for item in split_test_refs(raw)
            if item != "none"
        }
    )


def untested(features: list[Feature]) -> list[str]:
    return [feature.id for feature in features if "none" in feature.tests.values()]
