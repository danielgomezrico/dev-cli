from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True

from rust_scan import find_root, lex_rust, rs_files, split_prod_and_test  # noqa: E402

MOTHER_EXEMPT = ("mothers.rs", "tests/support/", "src/wrappers/test_support")
RAW_DOMAIN_BUILD_RE = re.compile(
    r"\b(?:Candidate\s*::\s*new|Candidate\s*\{|Thresholds\s*\{|SafetyCtx\s*\{|Volume\s*\{|Proc\s*\{|Entry\s*\{|Activity\s*\{|Session\s*\{|ExecOptions\s*\{|Outcome\s*\{)"
)
SLEEP_IN_TEST_RE = re.compile(r"\bthread\s*::\s*sleep\b|\bstd\s*::\s*thread\s*::\s*sleep\b")
RAW_SLEEP_CMD_RE = re.compile(r"""["']sleep["']""")
IGNORE_ATTR_RE = re.compile(r"#\s*\[\s*ignore\b")
TEST_ATTR_RE = re.compile(r"#\s*\[\s*test\s*\]")
ASSERT_TOKEN_RE = re.compile(
    r"\b(?:assert|assert_eq|assert_ne|prop_assert|prop_assert_eq|prop_assert_ne|assert_passes|panic|debug_assert)\s*!"
    r"|\b(?:case|check|install|expect_|assert_)\w*\s*\(|\.debug_assert\s*\("
)
RAW_DRIVER_IN_SCENARIO_RE = re.compile(
    r"\bCommand\s*::\s*new\b|\bCARGO_BIN_EXE_dev\b|\bTestBackend\b|\bKeyCode\s*::|\bKeyEvent\s*::"
)
HARDCODED_E2E_BACKEND_RE = re.compile(r"\b(?:FakeRunner|ProcessRunner)\b")
WINDOW_OR_SHARED_E2E_RE = re.compile(
    r"\benable_raw_mode\b|\bTcpListener\s*::\s*bind\s*\(\s*\"127\.0\.0\.1:(?!0\b)\d+\"|\bdirs\s*::\s*home_dir\b"
)
PRETTY_WIRE_RE = re.compile(r"\bto_string_pretty\s*\(|\bWIRE_UNBOUNDED_PRETTY_JSON\b")

PURE_RULE_FILES = (
    "src/engine/candidate.rs",
    "src/engine/tree.rs",
    "src/engine/preview.rs",
    "src/engine/safety.rs",
    "src/engine/classify.rs",
    "src/engine/disk.rs",
    "src/engine/size_fmt.rs",
    "src/engine/router.rs",
    "src/engine/install_edit.rs",
    "src/engine/worktree_rules.rs",
    "src/engine/guide.rs",
    "src/engine/output.rs",
    "src/engine/config.rs",
    "src/engine/tree_ui.rs",
    "src/engine/activity.rs",
)
EFFECTFUL_ENGINE_FILES = {
    "src/engine/mod.rs",
    "src/engine/mothers.rs",
    "src/engine/models.rs",
    "src/engine/cli_error.rs",
    "src/engine/report.rs",
    "src/engine/text_ui.rs",
    "src/engine/sessions.rs",
    "src/engine/worktree_inspect.rs",
    "src/engine/executor.rs",
    "src/engine/deletion_log.rs",
    "src/engine/trash.rs",
    "src/engine/fs_size.rs",
    "src/engine/plan_cache.rs",
    "src/engine/install_service.rs",
    "src/engine/app_detector.rs",
    "src/engine/app_bundles.rs",
    "src/engine/free_disk_space_service.rs",
    "src/engine/agent_service.rs",
    "src/engine/perf_tests.rs",
}


def _is_mother_file(rel: str) -> bool:
    return any(rel.endswith(s) or rel.startswith(s) for s in MOTHER_EXEMPT)


def check_mothers(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files, ("src", "tests")):
        if _is_mother_file(rel):
            continue
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        _, test = split_prod_and_test(stripped)
        code = stripped if rel.startswith("tests/") else test
        for idx, line in enumerate(code.splitlines(), 1):
            if m := RAW_DOMAIN_BUILD_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: builds domain object `{m[0].strip()}` by hand in test — use an Object Mother builder"
                )
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def _test_fn_bodies(code: str) -> list[tuple[str, int, str]]:
    lines = code.splitlines()
    offsets: list[int] = []
    off = 0
    for ln in lines:
        offsets.append(off)
        off += len(ln) + 1

    def line_at(pos: int) -> int:
        lo, hi = 0, len(offsets) - 1
        while lo <= hi:
            mid = (lo + hi) // 2
            if offsets[mid] <= pos:
                lo = mid + 1
            else:
                hi = mid - 1
        return max(1, lo)

    results: list[tuple[str, int, str]] = []
    for m in TEST_ATTR_RE.finditer(code):
        fn_m = re.search(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\b", code[m.end() :])
        if not fn_m:
            continue
        name = fn_m[1]
        abs_fn = m.end() + fn_m.start()
        brace = code.find("{", abs_fn)
        if brace == -1:
            continue
        depth = 1
        j = brace + 1
        while j < len(code) and depth > 0:
            if code[j] == "{":
                depth += 1
            elif code[j] == "}":
                depth -= 1
            j += 1
        results.append((name, line_at(abs_fn), code[brace:j]))
    return results


def check_subject(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files, ("src", "tests")):
        if _is_mother_file(rel):
            continue
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        prod, test = split_prod_and_test(stripped)
        code = stripped if rel.startswith("tests/") else test
        if not code.strip():
            continue
        prod_structs = set(re.findall(r"\bpub\s+struct\s+([A-Z][A-Za-z0-9_]*)\b", prod))
        for fn_name, ln, body in _test_fn_bodies(code):
            for st in sorted(prod_structs):
                if re.search(rf"\b{re.escape(st)}\s*::\s*(?:new|load|load_from|open|capture|build|default)\s*\(", body):
                    findings.append(
                        f"{rel}:{ln}: test `{fn_name}` constructs `{st}` directly — build the code under test via `subject(...)`"
                    )
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_sleeps(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files, ("src", "tests")):
        raw = (root / rel).read_text("utf-8")
        stripped, _ = lex_rust(raw)
        _, test = split_prod_and_test(stripped)
        code = stripped if rel.startswith("tests/") else test
        raw_lines = raw.splitlines()
        for idx, line in enumerate(code.splitlines(), 1):
            if not line.strip():
                continue
            orig_line = raw_lines[idx - 1] if idx - 1 < len(raw_lines) else ""
            if SLEEP_IN_TEST_RE.search(line) or RAW_SLEEP_CMD_RE.search(orig_line):
                findings.append(
                    f"{rel}:{idx}: real-time sleep in test — use simulated `Clock` instead of waiting on wall time"
                )
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_proptests(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    present_engine = [
        f
        for f in rs_files(root, files, ("src",))
        if f.startswith("src/engine/")
        and f.count("/") == 2
        and not f.endswith("_tests.rs")
        and f not in EFFECTFUL_ENGINE_FILES
    ]
    targets = sorted(set(present_engine) | ({f for f in PURE_RULE_FILES} if not files else set()))
    for rel in targets:
        path = root / rel
        if not path.is_file():
            if not files:
                findings.append(f"{rel}:1: pure rule module missing or not yet extracted with property tests")
            continue
        stripped, _ = lex_rust(path.read_text("utf-8"))
        test_code = stripped
        companion = path.with_name(path.stem + "_tests.rs")
        if companion.is_file():
            c_stripped, _ = lex_rust(companion.read_text("utf-8"))
            test_code += "\n" + c_stripped
        if "proptest!" not in test_code:
            findings.append(f"{rel}:1: pure rule module has no `proptest!` property test")
        if not TEST_ATTR_RE.search(test_code):
            findings.append(f"{rel}:1: pure rule module has no concrete `#[test]` anchor example")
    for rel in rs_files(root, files, ("src", "tests")):
        if _is_mother_file(rel):
            continue
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        for idx, line in enumerate(stripped.splitlines(), 1):
            if "prop_compose!" in line:
                findings.append(
                    f"{rel}:{idx}: `prop_compose!` generator defined outside `mothers.rs` — move generators to Object Mothers"
                )
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_regressions(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files, ("src", "tests")):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        for idx, line in enumerate(stripped.splitlines(), 1):
            if IGNORE_ATTR_RE.search(line):
                findings.append(f"{rel}:{idx}: `#[ignore]` skipped test is forbidden — keep every test active and fast")
        _, test = split_prod_and_test(stripped)
        code = stripped if rel.startswith("tests/") else test
        for fn_name, ln, body in _test_fn_bodies(code):
            if not ASSERT_TOKEN_RE.search(body) and ".unwrap()" not in body:
                findings.append(f"{rel}:{ln}: test `{fn_name}` has no assertion — assert expected behavior")
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def _e2e_files(root: Path, files: list[str] | None) -> list[str]:
    all_tests = rs_files(root, files, ("tests",))
    return [f for f in all_tests if Path(f).name.startswith("e2e_")]


def check_robots(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    if not files and not (root / "tests/e2e_cli.rs").is_file():
        findings.append("Cargo.toml:1: missing `tests/e2e_cli.rs` robot scenario suite")
    for rel in _e2e_files(root, files):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        for idx, line in enumerate(stripped.splitlines(), 1):
            if m := RAW_DRIVER_IN_SCENARIO_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: raw driver/key `{m[0]}` in e2e scenario — interact only through `CliRobot` / `TuiRobot`"
                )
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_e2e_modes(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    if not files and not (root / "tests/e2e_cli.rs").is_file():
        findings.append("Cargo.toml:1: missing dual-mode `tests/e2e_cli.rs` suite")
    for rel in _e2e_files(root, files):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        for idx, line in enumerate(stripped.splitlines(), 1):
            if m := HARDCODED_E2E_BACKEND_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: scenario references backend `{m[0]}` directly — select backend via `DEV_E2E_MODE`"
                )
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_light_e2e(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    if not files and not (root / "tests/e2e_cli.rs").is_file():
        findings.append("Cargo.toml:1: missing headless parallel `tests/e2e_cli.rs` suite")
    for rel in _e2e_files(root, files):
        raw = (root / rel).read_text("utf-8")
        for idx, line in enumerate(raw.splitlines(), 1):
            if m := WINDOW_OR_SHARED_E2E_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: non-headless or unisolated call `{m[0]}` in e2e test — run headless with isolated TempDir"
                )
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def check_wire(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files, ("src", "tests")):
        if "install" in rel or rel == "src/wrappers/json.rs":
            continue
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        for idx, line in enumerate(stripped.splitlines(), 1):
            if PRETTY_WIRE_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: pretty-printed JSON on agent wire — emit TOON for CLI reads and minified JSON for host hooks"
                )
    if not files:
        if not (root / "tests/wire_contract.rs").is_file():
            findings.append("Cargo.toml:1: missing `tests/wire_contract.rs` TOON/JSON wire contract and payload budget suite")
        else:
            res = subprocess.run(
                ["cargo", "test", "--test", "wire_contract", "-q"],
                cwd=root,
                capture_output=True,
                text=True,
                check=False,
            )
            if res.returncode != 0:
                findings.append("tests/wire_contract.rs:1: wire contract or byte-budget test failed")
    if findings:
        print("\n".join(findings))
        return 1
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(prog="check_tests")
    sub = parser.add_subparsers(dest="cmd", required=True)
    for name, fn in (
        ("mothers", check_mothers),
        ("subject", check_subject),
        ("sleeps", check_sleeps),
        ("proptests", check_proptests),
        ("regressions", check_regressions),
        ("robots", check_robots),
        ("e2e_modes", check_e2e_modes),
        ("light_e2e", check_light_e2e),
        ("wire", check_wire),
    ):
        p = sub.add_parser(name)
        p.add_argument("--files", nargs="*")
        p.set_defaults(fn=fn)
    args = parser.parse_args()
    return args.fn(find_root(), args.files)


if __name__ == "__main__":
    sys.exit(main())
