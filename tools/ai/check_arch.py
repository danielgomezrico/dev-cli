from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from fnmatch import fnmatchcase
from pathlib import Path

sys.dont_write_bytecode = True

from rust_scan import find_root, lex_rust, rs_files, split_prod_and_test  # noqa: E402

WRAPPERS_PREFIX = "src/wrappers/"
WIRING_FILES = {"src/main.rs", "src/lib.rs"}
WIRING_PREFIX = "src/wiring/"
TEST_SUPPORT_PREFIXES = ("tests/support/", "src/wrappers/test_support", "tests/architecture.rs")

USE_STMT_RE = re.compile(r"\b(?:pub(?:\s*\([^)]*\))?\s+)?use\s+([^;]+);")
PUB_USE_RE = re.compile(r"\bpub(?:\s*\([^)]*\))?\s+use\s+([^;]+);")
EXTERN_CRATE_RE = re.compile(r"\bextern\s+crate\s+([A-Za-z_][A-Za-z0-9_]*)")
INLINE_PATH_RE = re.compile(r"(?:::|\b)(crate|super|self|[A-Za-z_][A-Za-z0-9_]*)\s*::\s*([A-Za-z_][A-Za-z0-9_]*(?:\s*::\s*[A-Za-z_][A-Za-z0-9_]*)*)")
DERIVE_SERDE_CLAP_RE = re.compile(r"#\s*\[\s*(?:derive\s*\([^]]*\b(?:Parser|Subcommand|Args|ValueEnum|Serialize|Deserialize)\b|command\b|arg\b|serde\b)")
STATIC_MUT_GLOBAL_RE = re.compile(r"\bstatic\s+(?:mut\s+)?[A-Za-z_][A-Za-z0-9_]*\s*:\s*(?:[^\n=;]*\b(?:Mutex|RwLock|OnceLock|LazyLock|AtomicBool|AtomicUsize|AtomicU64)\b)")
SERVICE_NEW_RE = re.compile(
    r"\b([A-Z][A-Za-z0-9_]*(?:Service|Runner|Detector|Container|Injector))\s*::\s*new\s*\("
    r"|\b(Config\s*::\s*load(?:_lenient)?|DeletionLog\s*::\s*open|Activity\s*::\s*capture)\s*\("
)
INJECTOR_RE = re.compile(r"\b(?:Injector|Container)\b")
FREE_TEXT_TRACK_RE = re.compile(r"""\.\s*track(?:_event)?\s*\(\s*["']""")
MOD_DECL_RE = re.compile(r"\b(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;")
SILENT_ERR_RE = re.compile(
    r"\bif\s+let\s+Err\s*\(\s*_\s*\)\s*=|\bErr\s*\(\s*_\s*\)\s*=>\s*\{\s*\}"
    r"|\bOk\s*\([^)]*\)\s*\|\s*Err\s*\(\s*_\s*\)\s*=>"
)
RAW_BOOL_CONFIRM_RE = re.compile(r"\b(?:confirming|filter_mode)\s*:\s*bool\b")
RAW_CLI_DISPATCH_RE = re.compile(
    r"\bstd\s*::\s*env\s*::\s*args\b|\b(?:Commands|AgentCmd|ConfigCmd|HookKind)\s*::"
)


def matches(file: str, patterns: list[str] | tuple[str, ...]) -> bool:
    return any(file == p or fnmatchcase(file, p.replace("[", "[[]")) for p in patterns)


def _load_layers(root: Path) -> list[dict]:
    return json.loads((root / "tools/ai/layers.json").read_text("utf-8"))


def _layer_of(file: str, layers: list[dict]) -> dict | None:
    return next((layer for layer in layers if matches(file, layer["files"])), None)


def _module_of(file: str, layer: dict) -> str:
    pat = layer.get("module", "")
    if not pat:
        return ""
    m = re.search(pat, file)
    return m.group(1) if m else ""


def _crossing(a: str, b: str, layers: list[dict]) -> str:
    la, lb = _layer_of(a, layers), _layer_of(b, layers)
    if la is None or lb is None or lb.get("seen_by_all") or "*" in la.get("may_use", []):
        return ""
    if la["name"] == lb["name"]:
        ma, mb = _module_of(a, la), _module_of(b, la)
        return f"{la['name']}: {ma} -> {mb}" if ma and mb and ma != mb else ""
    return "" if lb["name"] in la.get("may_use", []) else f"{la['name']} -> {lb['name']}"


def _module_path_of_file(rel: str) -> list[str]:
    if not rel.startswith("src/"):
        return []
    inner = rel.removeprefix("src/").removesuffix(".rs")
    if inner in ("main", "lib"):
        return []
    parts = inner.split("/")
    if parts[-1] == "mod":
        parts = parts[:-1]
    return parts


def _expand_use_tree(expr: str) -> list[list[str]]:
    expr = re.sub(r"\s+as\s+[A-Za-z_][A-Za-z0-9_]*", "", expr.strip())
    if "{" not in expr:
        return [[seg.strip() for seg in expr.split("::") if seg.strip() and seg.strip() != "*"]]
    brace_start = expr.index("{")
    prefix = [seg.strip() for seg in expr[:brace_start].split("::") if seg.strip()]
    depth = 0
    end = brace_start
    for idx in range(brace_start, len(expr)):
        if expr[idx] == "{":
            depth += 1
        elif expr[idx] == "}":
            depth -= 1
            if depth == 0:
                end = idx
                break
    body = expr[brace_start + 1 : end]
    parts: list[str] = []
    cur: list[str] = []
    d = 0
    for ch in body:
        if ch == "{":
            d += 1
            cur.append(ch)
        elif ch == "}":
            d -= 1
            cur.append(ch)
        elif ch == "," and d == 0:
            if "".join(cur).strip():
                parts.append("".join(cur).strip())
            cur = []
        else:
            cur.append(ch)
    if "".join(cur).strip():
        parts.append("".join(cur).strip())
    results: list[list[str]] = []
    for p in parts:
        for sub in _expand_use_tree(p):
            if sub == ["self"]:
                results.append(prefix)
            else:
                results.append(prefix + sub)
    return results


def _resolve_crate_segments(segs: list[str], mod_index: dict[tuple[str, ...], str]) -> str | None:
    for length in range(len(segs), 0, -1):
        cand = tuple(segs[:length])
        if cand in mod_index:
            return mod_index[cand]
    return None


INLINE_MOD_RE = re.compile(r"\b(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{")


def _inline_mod_spans(stripped: str) -> list[tuple[int, int, str]]:
    spans: list[tuple[int, int, str]] = []
    n = len(stripped)
    for m in INLINE_MOD_RE.finditer(stripped):
        open_idx = m.end() - 1
        depth = 1
        i = open_idx + 1
        while i < n and depth > 0:
            if stripped[i] == "{":
                depth += 1
            elif stripped[i] == "}":
                depth -= 1
            i += 1
        spans.append((open_idx, i, m[1]))
    return spans


def _resolve_path_from(
    rel: str,
    segs: list[str],
    mod_index: dict[tuple[str, ...], str],
    extra_mods: list[str] | None = None,
) -> str | None:
    if not segs:
        return None
    cur_mod = _module_path_of_file(rel) + (extra_mods or [])
    if segs[0] == "crate":
        target = _resolve_crate_segments(segs[1:], mod_index)
        if target:
            return target
        return "src/lib.rs" if (tuple(),) and () in mod_index else mod_index.get((), None)
    if segs[0] == "self":
        target = _resolve_crate_segments(cur_mod + segs[1:], mod_index)
        return target or mod_index.get(tuple(_module_path_of_file(rel)))
    if segs[0] == "super":
        up = list(cur_mod)
        idx = 0
        while idx < len(segs) and segs[idx] == "super":
            if up:
                up.pop()
            idx += 1
        target = _resolve_crate_segments(up + segs[idx:], mod_index)
        if target:
            return target
        if not up:
            return mod_index.get((), None)
    return None


def _collect_edges(root: Path, all_src: list[str]) -> list[tuple[str, str, int]]:
    mod_index: dict[tuple[str, ...], str] = {}
    for f in all_src:
        if f in ("src/lib.rs", "src/main.rs"):
            mod_index.setdefault((), f)
        else:
            mod_index[tuple(_module_path_of_file(f))] = f

    edges: list[tuple[str, str, int]] = []
    for rel in all_src:
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        lines = stripped.splitlines()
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

        aliases: dict[str, list[str]] = {}
        cur_mod = _module_path_of_file(rel)
        inline_spans = _inline_mod_spans(stripped)

        def extra_at(pos: int) -> list[str]:
            return [name for s, e, name in inline_spans if s < pos < e]

        for m in MOD_DECL_RE.finditer(stripped):
            child = m[1]
            ln = line_at(m.start())
            target = mod_index.get(tuple(cur_mod + extra_at(m.start()) + [child]))
            if target and target != rel:
                edges.append((rel, target, ln))
                aliases[child] = ["self", child]
        for m in USE_STMT_RE.finditer(stripped):
            ln = line_at(m.start())
            raw_expr = m[1]
            extra = extra_at(m.start())
            for alias_m in re.finditer(r"([A-Za-z0-9_:]+)\s+as\s+([A-Za-z_][A-Za-z0-9_]*)", raw_expr):
                src_segs = [s.strip() for s in alias_m[1].split("::") if s.strip()]
                if src_segs and src_segs[0] in ("crate", "super", "self"):
                    aliases[alias_m[2]] = src_segs
            for segs in _expand_use_tree(raw_expr):
                target = _resolve_path_from(rel, segs, mod_index, extra)
                if target and target != rel:
                    edges.append((rel, target, ln))

        for m in INLINE_PATH_RE.finditer(stripped):
            if re.match(r"\s*::\s*\{", stripped[m.end() :]):
                continue
            ln = line_at(m.start())
            extra = extra_at(m.start())
            head = m[1]
            rest = [s.strip() for s in m[2].split("::") if s.strip()]
            if head in ("crate", "super", "self"):
                segs = [head, *rest]
            elif head in aliases:
                segs = [*aliases[head], *rest]
            else:
                continue
            target = _resolve_path_from(rel, segs, mod_index, extra)
            if target and target != rel:
                edges.append((rel, target, ln))
    return edges


def _cycles(pairs: set[tuple[str, str]]) -> list[list[str]]:
    neighbors: dict[str, list[str]] = {}
    backward: dict[str, list[str]] = {}
    for a, b in sorted(pairs):
        if a != b:
            neighbors.setdefault(a, []).append(b)
            backward.setdefault(b, []).append(a)
    order: list[str] = []
    seen: set[str] = set()
    for start in sorted(neighbors):
        if start in seen:
            continue
        seen.add(start)
        stack = [(start, iter(neighbors.get(start, ())))]
        while stack:
            node, rest = stack[-1]
            nxt = next((t for t in rest if t not in seen), None)
            if nxt is None:
                order.append(node)
                stack.pop()
            else:
                seen.add(nxt)
                stack.append((nxt, iter(neighbors.get(nxt, ()))))
    taken: set[str] = set()
    found: list[list[str]] = []
    for start in reversed(order):
        if start in taken:
            continue
        group, waiting = {start}, [start]
        while waiting:
            new = [n for n in backward.get(waiting.pop(), ()) if n not in taken and n not in group]
            group.update(new)
            waiting.extend(new)
        taken |= group
        if len(group) > 1:
            found.append(sorted(group))
    return sorted(found, key=lambda g: (-len(g), g))


def check_layers(root: Path, files: list[str] | None) -> int:
    layers = _load_layers(root)
    all_rs = rs_files(root, None, ("src", "tests"))
    wanted = set(rs_files(root, files, ("src", "tests"))) if files else set(all_rs)
    findings: list[str] = []

    for rel in sorted(wanted):
        if _layer_of(rel, layers) is None:
            findings.append(f"{rel}:1: file belongs to no layer in tools/ai/layers.json")

    src_only = [f for f in all_rs if f.startswith("src/")]
    raw_edges = _collect_edges(root, src_only)
    seen_pairs: set[tuple[str, str]] = set()
    for a, b, ln in raw_edges:
        if (a, b) in seen_pairs:
            continue
        seen_pairs.add((a, b))
        if a in wanted or not files:
            if reason := _crossing(a, b, layers):
                findings.append(f"{a}:{ln}: layer violation `{a} -> {b}` ({reason})")

    wiring = {f for f in src_only if (layer := _layer_of(f, layers)) and "*" in layer.get("may_use", [])}
    non_wiring_pairs = {(a, b) for a, b in seen_pairs if a not in wiring}
    for ring in _cycles(non_wiring_pairs):
        if not files or any(f in wanted for f in ring):
            findings.append(f"{ring[0]}:1: dependency cycle `{' <-> '.join(ring)}`")

    if findings:
        print("\n".join(dict.fromkeys(findings)))
        return 1
    return 0


def check_wrappers(root: Path, files: list[str] | None) -> int:
    manifest = tomllib.loads((root / "Cargo.toml").read_text("utf-8"))
    ext_crates = {k.replace("-", "_") for k in manifest.get("dependencies", {})}
    dev_crates = {k.replace("-", "_") for k in manifest.get("dev-dependencies", {})}
    std_io_mods = {"fs", "env", "process"}
    findings: list[str] = []

    crate_owners: dict[str, list[str]] = {}
    for rel in rs_files(root, files, ("src", "tests")):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        prod, test = split_prod_and_test(stripped)
        is_wrapper = rel.startswith(WRAPPERS_PREFIX)
        is_test_file = rel.startswith("tests/")
        is_test_support = rel.startswith(TEST_SUPPORT_PREFIXES)

        if not is_wrapper and not is_test_file:
            for idx, line in enumerate(stripped.splitlines(), 1):
                for crate_ident in sorted(ext_crates):
                    if re.search(rf"(?:::|\b){re.escape(crate_ident)}\s*::|\buse\s+{re.escape(crate_ident)}\b|\bextern\s+crate\s+{re.escape(crate_ident)}\b", line):
                        findings.append(
                            f"{rel}:{idx}: third-party crate `{crate_ident}` used outside `src/wrappers/` — wrap it in `src/wrappers/`"
                        )
                if DERIVE_SERDE_CLAP_RE.search(line):
                    findings.append(
                        f"{rel}:{idx}: third-party derive/attribute macro outside `src/wrappers/` — keep clap/serde DTOs in `src/wrappers/`"
                    )
                for mod_name in sorted(std_io_mods):
                    if re.search(rf"\bstd\s*::\s*{mod_name}\b|\bstd\s*::\s*\{{[^}}]*\b{mod_name}\b|\benv!\s*\(|\boption_env!\s*\(", line):
                        findings.append(
                            f"{rel}:{idx}: direct `std::{mod_name}` / env macro outside `src/wrappers/` — use our wrapper in `src/wrappers/`"
                        )
                if re.search(r"\bstd\s*::\s*io\s*::\s*stdin\b", line):
                    findings.append(
                        f"{rel}:{idx}: direct `std::io::stdin` outside `src/wrappers/` — use `wrappers::stdio`"
                    )

        if is_wrapper and not rel.startswith("src/wrappers/test_support"):
            for crate_ident in sorted(ext_crates):
                if re.search(rf"(?:::|\b){re.escape(crate_ident)}\s*::|\buse\s+{re.escape(crate_ident)}\b", prod):
                    crate_owners.setdefault(crate_ident, []).append(rel)

        test_section = stripped if is_test_file else test
        if not is_test_support and not is_wrapper:
            for idx, line in enumerate(test_section.splitlines(), 1):
                for dc in sorted(dev_crates):
                    if re.search(rf"(?:::|\b){re.escape(dc)}\s*::|\buse\s+{re.escape(dc)}\b", line):
                        findings.append(
                            f"{rel}:{idx}: test library `{dc}` used outside test-support wrapper — wrap it in `src/wrappers/test_support.rs` or `tests/support/`"
                        )

        if is_wrapper and not rel.startswith("src/wrappers/test_support"):
            imported_ext_types: set[str] = set()
            for m in USE_STMT_RE.finditer(prod):
                for segs in _expand_use_tree(m[1]):
                    if segs and segs[0] in ext_crates and len(segs) >= 2:
                        last = segs[-1]
                        if last and last[0].isupper():
                            imported_ext_types.add(last)

            for idx, line in enumerate(prod.splitlines(), 1):
                if pm := PUB_USE_RE.search(line):
                    for segs in _expand_use_tree(pm[1]):
                        if segs and segs[0] in ext_crates:
                            findings.append(
                                f"{rel}:{idx}: wrapper re-exports third-party crate `{segs[0]}` (`pub use`) — expose our own types only"
                            )
                if re.search(r"\bpub(?!\s*\()\s+(?:fn|struct|enum|type|trait|const|static)\b|\bpub(?!\s*\()\s+[a-z_][a-z0-9_]*\s*:", line):
                    if re.search(r"\bstd\s*::\s*fs\s*::\s*File\b|&\s*File\b", line) and rel != "src/wrappers/fs.rs":
                        findings.append(
                            f"{rel}:{idx}: public wrapper signature leaks raw `std::fs::File`"
                        )
                    for crate_ident in sorted(ext_crates):
                        if re.search(rf"\b{re.escape(crate_ident)}\s*::", line):
                            findings.append(
                                f"{rel}:{idx}: public wrapper signature exposes third-party type from `{crate_ident}`"
                            )
                    for ext_ty in sorted(imported_ext_types):
                        if re.search(rf"(?::|->|<|\()\s*&?\s*(?:mut\s+)?{re.escape(ext_ty)}\b", line):
                            findings.append(
                                f"{rel}:{idx}: public wrapper signature exposes imported third-party type `{ext_ty}`"
                            )

    if not files:
        for crate_ident, owners in sorted(crate_owners.items()):
            if len(owners) > 1:
                findings.append(
                    f"{owners[1]}:1: third-party crate `{crate_ident}` is imported in multiple wrappers ({', '.join(owners)}) — keep one wrapper per crate"
                )

    if findings:
        print("\n".join(dict.fromkeys(findings)))
        return 1
    return 0


def check_di(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files, ("src",)):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        prod, _ = split_prod_and_test(stripped)
        is_wiring = rel in WIRING_FILES or rel.startswith(WIRING_PREFIX)
        for idx, line in enumerate(prod.splitlines(), 1):
            if rel != "src/logger.rs" and STATIC_MUT_GLOBAL_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: global state outside `src/logger.rs` — manage shared instances via the DI container in `src/wiring/`"
                )
            if not is_wiring and not rel.startswith(WRAPPERS_PREFIX) and not rel.startswith("src/engine/"):
                if sm := SERVICE_NEW_RE.search(line):
                    who = sm[1] or sm[2]
                    findings.append(
                        f"{rel}:{idx}: constructs `{who}` outside `src/wiring/` / `src/engine/` — inject via the DI container"
                    )
            if rel.startswith("src/engine/") and INJECTOR_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: DI container referenced inside `src/engine/` — pass dependencies explicitly from `src/wiring/`"
                )
    if findings:
        print("\n".join(dict.fromkeys(findings)))
        return 1
    return 0


def check_router(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    allowed_cli = {"src/wrappers/cli.rs", "src/engine/router.rs"} | WIRING_FILES
    for rel in rs_files(root, files, ("src",)):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        prod, _ = split_prod_and_test(stripped)
        for idx, line in enumerate(prod.splitlines(), 1):
            if RAW_BOOL_CONFIRM_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: raw boolean screen flag `confirming: bool` — navigate via typed `Router` and `TuiScreen` objects"
                )
            if rel not in allowed_cli and not rel.startswith(WIRING_PREFIX):
                if RAW_CLI_DISPATCH_RE.search(line):
                    findings.append(
                        f"{rel}:{idx}: raw CLI route dispatch outside router — route through `engine::router::Router`"
                    )
    if not files and not (root / "src/engine/router.rs").is_file():
        findings.append("src/main.rs:1: missing typed router `src/engine/router.rs`")
    if findings:
        print("\n".join(dict.fromkeys(findings)))
        return 1
    return 0


def check_analytics(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files, ("src",)):
        raw = (root / rel).read_text("utf-8")
        stripped, _ = lex_rust(raw)
        prod, _ = split_prod_and_test(stripped)
        for idx, line in enumerate(raw.splitlines(), 1):
            if FREE_TEXT_TRACK_RE.search(line):
                findings.append(
                    f"{rel}:{idx}: free-text analytics event — pass a typed `AnalyticsEvent` variant"
                )
        if not (rel in WIRING_FILES or rel.startswith(WIRING_PREFIX) or rel == "src/wrappers/analytics.rs"):
            for idx, line in enumerate(prod.splitlines(), 1):
                if re.search(r"\bLoggerAnalyticsService\b", line):
                    findings.append(
                        f"{rel}:{idx}: concrete analytics service named outside `src/wiring/`"
                    )
    if not files and not (root / "src/wrappers/analytics.rs").is_file():
        findings.append("src/main.rs:1: missing detachable analytics abstraction `src/wrappers/analytics.rs`")
    if findings:
        print("\n".join(dict.fromkeys(findings)))
        return 1
    return 0


def check_monitoring(root: Path, files: list[str] | None) -> int:
    findings: list[str] = []
    for rel in rs_files(root, files, ("src",)):
        stripped, _ = lex_rust((root / rel).read_text("utf-8"))
        prod, _ = split_prod_and_test(stripped)
        if not rel.startswith(WRAPPERS_PREFIX) and rel != "src/logger.rs":
            for idx, line in enumerate(prod.splitlines(), 1):
                if SILENT_ERR_RE.search(line):
                    findings.append(
                        f"{rel}:{idx}: caught error is silently discarded — report through monitoring or logger"
                    )
        if not (rel in WIRING_FILES or rel.startswith(WIRING_PREFIX) or rel == "src/wrappers/monitoring.rs"):
            for idx, line in enumerate(prod.splitlines(), 1):
                if re.search(r"\bLoggerMonitoringService\b", line):
                    findings.append(
                        f"{rel}:{idx}: concrete monitoring service named outside `src/wiring/`"
                    )
    if not files and not (root / "src/wrappers/monitoring.rs").is_file():
        findings.append("src/main.rs:1: missing detachable monitoring abstraction `src/wrappers/monitoring.rs`")
    if findings:
        print("\n".join(dict.fromkeys(findings)))
        return 1
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(prog="check_arch")
    sub = parser.add_subparsers(dest="cmd", required=True)
    for name, fn in (
        ("layers", check_layers),
        ("wrappers", check_wrappers),
        ("di", check_di),
        ("router", check_router),
        ("analytics", check_analytics),
        ("monitoring", check_monitoring),
    ):
        p = sub.add_parser(name)
        p.add_argument("--files", nargs="*")
        p.set_defaults(fn=fn)
    args = parser.parse_args()
    return args.fn(find_root(), args.files)


if __name__ == "__main__":
    sys.exit(main())
