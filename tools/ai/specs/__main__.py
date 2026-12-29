from __future__ import annotations

import argparse
import json
import sys
from dataclasses import asdict
from pathlib import Path

sys.dont_write_bytecode = True

from config import CONFIG_FILE, Config, find_root, load_config  # noqa: E402
from features import feature_problems, features_of  # noqa: E402
from gate import Finding, read_change, run_gate  # noqa: E402
from graph import Problem, labels_of, problems_of  # noqa: E402
from navigate import SHOW_LIMIT, features_named, owners, sources_of, tests_of, untested  # noqa: E402
from rules import rule_problems  # noqa: E402
from store import Hit, open_index, read_sections  # noqa: E402
from tasks import read_tasks, task_problems, tasks_by_spec  # noqa: E402

TEXT_LIMIT = 1400
TOP = 3


def _kind(hit: Hit) -> str:
    if not hit.decision:
        return "section"
    return "decision" if hit.live else "decision, REPLACED"


def _show(hits: list[Hit], brief: bool) -> None:
    for rank, hit in enumerate(hits, start=1):
        section = hit.section
        print(f"{rank}. {section.file}:{section.line} [{_kind(hit)}] {section.heading}")
        labels = labels_of(section.text)
        text = f"Why: {labels['Why']}" if brief and "Why" in labels else section.text
        limit = TEXT_LIMIT // 4 if brief else TEXT_LIMIT
        print(text if len(text) <= limit else f"{text[:limit]} …")
        for link in hit.linked:
            print(f"-> {link}")


def _as_json(hits: list[Hit]) -> list[dict]:
    return [
        {**asdict(hit.section), "decision": hit.decision, "live": hit.live, "linked": hit.linked}
        for hit in hits
    ]


def ask(config: Config, args: argparse.Namespace) -> int:
    index = open_index(config)
    hits = index.ask(" ".join(args.question), args.limit)
    index.close()
    if args.json:
        print(json.dumps(_as_json(hits), ensure_ascii=False))
    elif hits:
        _show(hits, args.brief)
    else:
        print("No spec section has these words. Ask with the words of the code: a file, a function, a limit.")
    return 0


def why(config: Config, args: argparse.Namespace) -> int:
    path = Path(args.file)
    file = path.relative_to(config.root).as_posix() if path.is_absolute() else path.as_posix()
    index = open_index(config)
    governing, mentions = index.why(file)
    index.close()
    if args.json:
        print(json.dumps({"governing": _as_json(governing), "mentions": _as_json(mentions)}, ensure_ascii=False))
        return 0
    print(f"Decisions and features that govern {file}: {len(governing)}")
    _show(governing, args.brief)
    for hit in mentions:
        print(f"named in {hit.section.file}:{hit.section.line} {hit.section.heading}")
    if not governing and not mentions:
        print('No spec names this file. Try: ask "<what the file does>"')
    return 0


def log(config: Config, args: argparse.Namespace) -> int:
    index = open_index(config)
    rows = sorted(
        ((labels_of(hit.section.text).get("When", ""), hit) for hit in index.decisions()),
        key=lambda row: row[0],
        reverse=True,
    )
    index.close()
    for when, hit in rows:
        if when[:10] >= args.since:
            print(f"{when[:10]} {_kind(hit)} {hit.section.file}:{hit.section.line} {hit.section.heading}")
    return 0


def _question_problems(config: Config) -> list[Problem]:
    index = open_index(config)
    problems = [
        Problem(CONFIG_FILE, 1, f'"{question}" does not find {wanted} in its first {TOP} answers')
        for question, wanted in config.questions.items()
        if wanted not in [hit.section.id for hit in index.ask(question, TOP)]
    ]
    index.close()
    return problems


def check(config: Config, _args: argparse.Namespace) -> int:
    sections = read_sections(config)
    problems = [
        *problems_of(sections, config.features_prefix, config.exists, config.read),
        *feature_problems(features_of(sections, config), config),
        *rule_problems(config),
        *task_problems(read_tasks(config), sections, config),
        *(_question_problems(config) if config.questions else []),
    ]
    for problem in problems:
        print(f"{problem.file}:{problem.line}: {problem.message}")
    if problems:
        print(f"{len(problems)} problems. The formats are in docs/specs/README.md.")
    return 1 if problems else 0


def show(config: Config, args: argparse.Namespace) -> int:
    found = features_named(args.feature, features_of(read_sections(config), config))
    if len(found) != 1:
        print(f"{len(found)} features match. " + ("Give one Id:" if found else 'Try: ask "<what it does>"'))
        print("\n".join(f"{feature.id}  {feature.heading}" for feature in found))
        return 1
    feature = found[0]
    sources = sources_of(feature, config)
    print(f"{feature.id}: {feature.heading} ({feature.file}:{feature.line})")
    print("\n".join(f"test: {ref}" for ref in tests_of([feature])) or "test: none")
    whole = sum(len(source.text) for source in sources) <= SHOW_LIMIT and not args.files
    for source in sources:
        print(f"== {source.path} ({source.text.count(chr(10))} lines)")
        if whole:
            print(source.text.rstrip("\n"))
    return 0


def tests(config: Config, args: argparse.Namespace) -> int:
    files = args.files or list(read_change(config).files)
    touched = owners(files, features_of(read_sections(config), config))
    print("\n".join(tests_of(touched)) or "No feature test covers these files.")
    if untested(touched):
        print(f"Features with no test: {', '.join(untested(touched))}. Write one before you edit.")
    return 0


def tasks(config: Config, args: argparse.Namespace) -> int:
    for spec, group in tasks_by_spec(read_tasks(config), args.spec).items():
        print(f"{spec}: {sum(task.is_done for task in group)} of {len(group)} done")
        for task in group:
            if args.all or not task.is_done:
                print(f"  {task.status} {task.id} [{task.kind}] {task.title}")
    return 0


def _print_findings(title: str, findings: list[Finding]) -> None:
    if findings:
        print(f"{title} ({len(findings)}):")
    for finding in findings:
        print(f"{finding.where}: {finding.message}\n  Fix: {finding.fix}")


def gate(config: Config, _args: argparse.Namespace) -> int:
    result = run_gate(read_change(config), config)
    _print_findings("Failures", result.failures)
    _print_findings("Warnings, the change may go on", result.warnings)
    if result.review:
        print("Decisions that name a changed file. Edit each one that the change makes wrong:")
        print("\n".join(result.review))
    print("Spec gate failed. Fix every failure above, then run it again." if result.failures else "Spec gate passed.")
    return 1 if result.failures else 0


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="specs", description="Ask, check and gate the specs of this repository.")
    commands = parser.add_subparsers(dest="command", required=True)
    output = argparse.ArgumentParser(add_help=False)
    output.add_argument("--json", action="store_true")
    output.add_argument("--brief", action="store_true", help="heading and Why only")
    asking = commands.add_parser("ask", parents=[output], help="ranked spec sections for a question")
    asking.add_argument("question", nargs="+")
    asking.add_argument("-n", "--limit", type=int, default=5)
    asking.set_defaults(run=ask)
    reason = commands.add_parser("why", parents=[output], help="decisions that govern one file")
    reason.add_argument("file")
    reason.set_defaults(run=why)
    history = commands.add_parser("log", help="decisions by date, newest first")
    history.add_argument("--since", default="")
    history.set_defaults(run=log)
    code = commands.add_parser("show", help="the code and the tests of one feature")
    code.add_argument("feature")
    code.add_argument("--files", action="store_true", help="file names only")
    code.set_defaults(run=show)
    covering = commands.add_parser("tests", help="tests of the features that own these files (default: this change)")
    covering.add_argument("files", nargs="*")
    covering.set_defaults(run=tests)
    work = commands.add_parser("tasks", help="what is done and what is missing for each spec")
    work.add_argument("spec", nargs="?", default="", help="part of a spec path or heading")
    work.add_argument("--all", action="store_true", help="closed tasks too")
    work.set_defaults(run=tasks)
    commands.add_parser("check", help="format, paths, symbols and links of every entry").set_defaults(run=check)
    commands.add_parser("gate", help="check the change against the merge base").set_defaults(run=gate)
    return parser


def main() -> int:
    args = _parser().parse_args()
    return args.run(load_config(find_root(Path.cwd())), args)


sys.exit(main())
