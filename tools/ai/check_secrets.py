from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True

from rust_scan import find_root, lex_rust, rs_files  # noqa: E402

ENV_CALL_RE = re.compile(
    r"""(?:\benv\s*::\s*var(?:_os)?|\benv_var|\benv_os|\benv_path|\benv!\s*|\boption_env!\s*)\s*\(\s*(?:[^,"]+,\s*)?"([A-Z][A-Z0-9_]*)"\s*\)"""
)
DEFAULT_KEY_RE = re.compile(
    r"""(?:\benv\s*::\s*var(?:_os)?|\benv_var|\benv_os)\s*\(\s*"([A-Z][A-Z0-9_]*(?:KEY|TOKEN|SECRET|PASSWORD|CREDENTIAL)[A-Z0-9_]*)"\s*\)[^\n;]{0,120}\b(?:unwrap_or|unwrap_or_else)\b"""
)
OP_REF_RE = re.compile(r"op://([A-Za-z0-9_.-]+)/[^\s\"'`]+")
OP_CALL_RE = re.compile(r"(?:^|[\s\"'`$(])(?:/Users/[^\s]+/op|/opt/homebrew/bin/op|op)\s+(run|item|vault|read|inject|signin|account|whoami)\b")
PERSONAL_OP_RE = re.compile(r"\bop\s+signin\b|--account\b|1password-mcp")

ALLOWED_OP_CALLERS = {
    "tools/scripts/secrets_run.sh",
    "tools/scripts/secrets_check.sh",
    ".claude/settings.json",
    ".claude/hooks/pre-tool-guard.sh",
}
SKIP_TEXT_PREFIXES = (
    "tools/ai/",
    "docs/ai/",
    "docs/specs/",
    "docs/architecture/",
    ".beads/",
    "Cargo.lock",
)


def _run_gitleaks(root: Path, mode: str) -> tuple[int, list[str]]:
    with tempfile.NamedTemporaryFile(suffix=".json", delete=False) as tmp:
        report_path = Path(tmp.name)
    try:
        cmd = [
            "gitleaks",
            mode,
            "--no-banner",
            "--redact=100",
            "--config",
            str(root / ".gitleaks.toml"),
            "--report-format",
            "json",
            "--report-path",
            str(report_path),
            str(root),
        ]
        res = subprocess.run(cmd, cwd=root, capture_output=True, text=True, check=False)
        if res.returncode not in (0, 1):
            return 2, [f"BROKEN gitleaks {mode}: {res.stderr.strip()}"]
        items = json.loads(report_path.read_text("utf-8")) if report_path.is_file() and report_path.stat().st_size else []
        lines = []
        for item in items:
            f = item.get("File", "unknown")
            ln = item.get("StartLine", 1)
            rule = item.get("RuleID", "secret")
            commit = item.get("Commit", "")[:8]
            where = f"{f}:{ln}" + (f" (commit {commit})" if commit else "")
            lines.append(f"{where}: potential secret detected ({rule}) — move to 1Password vault and rotate")
        return (1 if lines else 0), lines
    finally:
        report_path.unlink(missing_ok=True)


def check_leaks(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    code_dir, lines_dir = _run_gitleaks(root, "dir")
    if code_dir == 2:
        print("\n".join(lines_dir))
        return 2
    findings.extend(lines_dir)
    if not files:
        code_git, lines_git = _run_gitleaks(root, "git")
        if code_git == 2:
            print("\n".join(lines_git))
            return 2
        findings.extend(lines_git)
    deduped = list(dict.fromkeys(findings))
    if deduped:
        print("\n".join(deduped))
        return 1
    return 0


def _repo_files(root: Path) -> list[str]:
    res = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        cwd=root,
        capture_output=True,
        text=True,
        check=True,
    )
    return sorted(f for f in res.stdout.splitlines() if (root / f).is_file())


def check_vars(root: Path, files: list[str] | None) -> int:
    meta = json.loads((root / "tools/ai/variables.json").read_text("utf-8"))
    declared = (
        set(meta.get("managed", {}))
        | set(meta.get("host_environment", {}))
        | set(meta.get("compile_time", {}))
    )
    findings: list[str] = []

    for p in root.rglob(".env*"):
        if not p.is_file():
            continue
        rel = p.relative_to(root).as_posix()
        if rel.startswith((".git/", ".worktree/", ".worktrees/", "target/", ".beads/")):
            continue
        if rel != ".env.op" and not rel.endswith(".op"):
            findings.append(f"{rel}:1: plaintext .env file on disk — delete it and store references in .env.op")
            continue
        for idx, line in enumerate(p.read_text("utf-8", "replace").splitlines(), 1):
            s = line.strip()
            if not s or s.startswith("#"):
                continue
            if "=" not in s or not s.split("=", 1)[1].startswith("op://"):
                var_name = s.split("=", 1)[0]
                findings.append(f"{rel}:{idx}: `{var_name}` holds a value instead of an `op://` reference")

    for rel in rs_files(root, files):
        raw = (root / rel).read_text("utf-8")
        _, _ = lex_rust(raw)
        for idx, line in enumerate(raw.splitlines(), 1):
            for m in ENV_CALL_RE.finditer(line):
                var_name = m[1]
                if var_name not in declared:
                    findings.append(
                        f"{rel}:{idx}: undeclared environment variable `{var_name}` — register it in tools/ai/variables.json"
                    )
            if dm := DEFAULT_KEY_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: secret key `{dm[1]}` has a fallback default — fail closed when missing"
                )

    candidates = files or _repo_files(root)
    for rel in candidates:
        p = Path(rel)
        norm = p.resolve().relative_to(root.resolve()).as_posix() if p.is_absolute() else rel
        if norm in ALLOWED_OP_CALLERS or norm.startswith(SKIP_TEXT_PREFIXES) or norm in {"CLAUDE.md", "AGENTS.md", "README.md"}:
            continue
        if not (root / norm).is_file():
            continue
        text = (root / norm).read_text("utf-8", "replace")
        for idx, line in enumerate(text.splitlines(), 1):
            if OP_CALL_RE.search(line):
                findings.append(
                    f"{norm}:{idx}: direct `op` CLI call outside `{meta['door_script']}` — route all variables through the door script"
                )

    if findings:
        print("\n".join(dict.fromkeys(findings)))
        return 1
    return 0


def check_vault(root: Path, files: list[str] | None) -> int:
    vault_file = root / "tools/ai/vault.txt"
    vault = vault_file.read_text("utf-8").strip() if vault_file.is_file() else ""
    findings: list[str] = []
    if not re.match(r"^proj-[a-z0-9-]+$", vault):
        findings.append(f"tools/ai/vault.txt:1: vault `{vault}` must start with `proj-`")

    candidates = files or _repo_files(root)
    for rel in candidates:
        p = Path(rel)
        norm = p.resolve().relative_to(root.resolve()).as_posix() if p.is_absolute() else rel
        if norm.startswith(SKIP_TEXT_PREFIXES) or not (root / norm).is_file():
            continue
        text = (root / norm).read_text("utf-8", "replace")
        for idx, line in enumerate(text.splitlines(), 1):
            for m in OP_REF_RE.finditer(line):
                ref_vault = m[1]
                if ref_vault != vault:
                    findings.append(
                        f"{norm}:{idx}: vault reference `op://{ref_vault}/...` is forbidden — use only `op://{vault}/...`"
                    )
            if norm not in {".claude/settings.json", ".claude/hooks/pre-tool-guard.sh", "CLAUDE.md", "AGENTS.md"}:
                if PERSONAL_OP_RE.search(line):
                    findings.append(
                        f"{norm}:{idx}: personal 1Password account/signin usage is forbidden — use service account only"
                    )

    if findings:
        print("\n".join(dict.fromkeys(findings)))
        return 1
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(prog="check_secrets")
    sub = parser.add_subparsers(dest="cmd", required=True)
    for name, fn in (("leaks", check_leaks), ("vars", check_vars), ("vault", check_vault)):
        p = sub.add_parser(name)
        p.add_argument("--files", nargs="*")
        p.set_defaults(fn=fn)
    args = parser.parse_args()
    return args.fn(find_root(), args.files)


if __name__ == "__main__":
    sys.exit(main())
