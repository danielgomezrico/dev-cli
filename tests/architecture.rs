use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use dev::wrappers::json::{self, JsonVal};
use dev::wrappers::{env, fs};

struct LayerSpec {
    name: String,
    patterns: Vec<String>,
    may_use: Vec<String>,
    seen_by_all: bool,
    module_prefix: Option<String>,
}

fn load_layer_specs(root: &Path) -> Vec<LayerSpec> {
    let text = fs::read_to_string(&root.join("tools/ai/layers.json")).expect("read layers.json");
    let parsed = json::parse_str(&text).expect("parse layers.json");
    let items = parsed.as_array().expect("layers array");
    items
        .iter()
        .map(|entry| {
            let name = entry
                .get("name")
                .and_then(JsonVal::as_str)
                .expect("layer name")
                .to_string();
            let patterns = entry
                .get("files")
                .and_then(JsonVal::as_array)
                .expect("layer files")
                .iter()
                .filter_map(JsonVal::as_str)
                .map(str::to_string)
                .collect();
            let may_use = entry
                .get("may_use")
                .and_then(JsonVal::as_array)
                .expect("layer may_use")
                .iter()
                .filter_map(JsonVal::as_str)
                .map(str::to_string)
                .collect();
            let seen_by_all = entry
                .get("seen_by_all")
                .and_then(JsonVal::as_bool)
                .unwrap_or(false);
            let module_prefix = entry
                .get("module")
                .and_then(JsonVal::as_str)
                .map(|m| {
                    m.trim_start_matches('^')
                        .split('(')
                        .next()
                        .unwrap_or("")
                        .to_string()
                })
                .filter(|s| !s.is_empty());
            LayerSpec {
                name,
                patterns,
                may_use,
                seen_by_all,
                module_prefix,
            }
        })
        .collect()
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn collect_rs_files(root: &Path, dir_rel: &str) -> Vec<String> {
    let mut out = Vec::new();
    let start = root.join(dir_rel);
    if fs::metadata(&start).is_err() {
        return out;
    }
    let mut stack = vec![start];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                stack.push(p);
            } else if p.extension().is_some_and(|e| e == "rs") {
                if let Ok(rel) = p.strip_prefix(root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    out.sort();
    out
}

fn layer_for<'a>(rel: &str, layers: &'a [LayerSpec]) -> Option<&'a LayerSpec> {
    layers.iter().find(|l| {
        l.patterns
            .iter()
            .any(|pat| rel == pat || glob_match(pat, rel))
    })
}

fn command_module_of(rel: &str, layer: &LayerSpec) -> Option<String> {
    let prefix = layer.module_prefix.as_deref()?;
    let rest = rel.strip_prefix(prefix)?;
    let seg = rest.split(['/', '.']).next().unwrap_or("");
    (!seg.is_empty()).then(|| seg.to_string())
}

fn module_segments(rel: &str) -> Vec<String> {
    let Some(inner) = rel.strip_prefix("src/").and_then(|s| s.strip_suffix(".rs")) else {
        return Vec::new();
    };
    if inner == "lib" || inner == "main" {
        return Vec::new();
    }
    let mut parts: Vec<String> = inner.split('/').map(str::to_string).collect();
    if parts.last().map(String::as_str) == Some("mod") {
        parts.pop();
    }
    parts
}

fn raw_string_len(rest: &str) -> Option<usize> {
    let after_r = rest.strip_prefix('r')?;
    let hashes = after_r.len() - after_r.trim_start_matches('#').len();
    let body = after_r[hashes..].strip_prefix('"')?;
    let close = format!("\"{}", "#".repeat(hashes));
    let end = body.find(&close)?;
    Some(1 + hashes + 1 + end + close.len())
}

fn string_len(rest: &str) -> usize {
    let mut chars = rest.char_indices().skip(1);
    while let Some((at, ch)) = chars.next() {
        match ch {
            '\\' => {
                let _ = chars.next();
            }
            '"' => return at + 1,
            _ => {}
        }
    }
    rest.len()
}

fn strip_string_literals(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    let mut in_word = false;
    while let Some(ch) = rest.chars().next() {
        let raw = if in_word { None } else { raw_string_len(rest) };
        let quote_char = ["'\"'", "'\\\"'"].iter().find(|q| rest.starts_with(**q));
        let skipped = match (raw, quote_char) {
            (Some(len), _) => len,
            (None, Some(quote)) => quote.len(),
            _ if ch == '"' => string_len(rest),
            _ => 0,
        };
        if skipped > 0 {
            out.push(' ');
            out.extend(rest[..skipped].chars().filter(|c| *c == '\n'));
            rest = &rest[skipped..];
            in_word = false;
        } else {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
            in_word = (ch.is_alphanumeric() && ch != 'b') || ch == '_';
        }
    }
    out
}

fn find_inline_mod_spans(code: &str) -> Vec<(usize, usize, String)> {
    let mut spans = Vec::new();
    let indices: Vec<(usize, char)> = code.char_indices().collect();
    let mut idx = 0;
    while idx < indices.len() {
        let (byte_pos, _) = indices[idx];
        let prev_ok =
            idx == 0 || !(indices[idx - 1].1.is_ascii_alphanumeric() || indices[idx - 1].1 == '_');
        if prev_ok && code[byte_pos..].starts_with("mod ") {
            let rest = &code[byte_pos + 4..];
            let trimmed = rest.trim_start();
            let ident_len = trimmed
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .map(char::len_utf8)
                .sum::<usize>();
            if ident_len > 0 {
                let ident = trimmed[..ident_len].to_string();
                let after_ident = trimmed[ident_len..].trim_start();
                if after_ident.starts_with('{') {
                    let brace_offset = code.len() - after_ident.len();
                    let mut depth = 1i32;
                    let mut close_byte = code.len();
                    for (b, c) in code[brace_offset + 1..].char_indices() {
                        if c == '{' {
                            depth += 1;
                        } else if c == '}' {
                            depth -= 1;
                            if depth == 0 {
                                close_byte = brace_offset + 1 + b + 1;
                                break;
                            }
                        }
                    }
                    spans.push((brace_offset, close_byte, ident));
                }
            }
        }
        idx += 1;
    }
    spans
}

fn extra_mods_at(spans: &[(usize, usize, String)], offset: usize) -> Vec<String> {
    spans
        .iter()
        .filter(|(s, e, _)| *s < offset && offset < *e)
        .map(|(_, _, name)| name.clone())
        .collect()
}

fn expand_path_tokens(code: &str) -> Vec<(Vec<String>, Vec<String>)> {
    let spans = find_inline_mod_spans(code);
    let mut out = Vec::new();
    let mut offset = 0usize;
    for stmt in code.split(';') {
        let end_offset = offset + stmt.len();
        let extra = extra_mods_at(&spans, end_offset);
        let trimmed = stmt.trim();
        let after_vis = trimmed
            .rsplit_once("pub use ")
            .map(|(_, r)| ("use", r))
            .or_else(|| {
                trimmed
                    .rsplit_once("pub(crate) use ")
                    .map(|(_, r)| ("use", r))
            })
            .or_else(|| trimmed.rsplit_once("use ").map(|(_, r)| ("use", r)))
            .or_else(|| trimmed.rsplit_once("pub mod ").map(|(_, r)| ("mod", r)))
            .or_else(|| {
                trimmed
                    .rsplit_once("pub(crate) mod ")
                    .map(|(_, r)| ("mod", r))
            })
            .or_else(|| trimmed.rsplit_once("mod ").map(|(_, r)| ("mod", r)));
        if let Some((kind, rest)) = after_vis {
            if kind == "use" {
                for segs in expand_use_expr(rest) {
                    out.push((segs, extra.clone()));
                }
            } else {
                let ident = rest.trim();
                if !ident.is_empty() && ident.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    out.push((vec!["self".to_string(), ident.to_string()], extra));
                }
            }
        }
        offset += stmt.len() + 1;
    }
    out.extend(scan_inline_paths(code, &spans));
    out
}

fn expand_use_expr(expr: &str) -> Vec<Vec<String>> {
    let clean = expr.split(" as ").next().unwrap_or(expr).trim();
    let Some(open) = clean.find('{') else {
        let segs: Vec<String> = clean
            .split("::")
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "*")
            .map(str::to_string)
            .collect();
        return if segs.is_empty() {
            Vec::new()
        } else {
            vec![segs]
        };
    };
    let Some(close) = clean.rfind('}') else {
        return Vec::new();
    };
    let prefix: Vec<String> = clean[..open]
        .split("::")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    split_top_commas(&clean[open + 1..close])
        .into_iter()
        .flat_map(|part| {
            expand_use_expr(&part).into_iter().map(|sub| {
                if sub.len() == 1 && sub[0] == "self" {
                    prefix.clone()
                } else {
                    let mut full = prefix.clone();
                    full.extend(sub);
                    full
                }
            })
        })
        .collect()
}

fn split_top_commas(body: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    for ch in body.chars() {
        match ch {
            '{' => {
                depth += 1;
                cur.push(ch);
            }
            '}' => {
                depth -= 1;
                cur.push(ch);
            }
            ',' if depth == 0 => {
                if !cur.trim().is_empty() {
                    parts.push(cur.trim().to_string());
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        parts.push(cur.trim().to_string());
    }
    parts
}

fn scan_inline_paths(
    code: &str,
    spans: &[(usize, usize, String)],
) -> Vec<(Vec<String>, Vec<String>)> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for token in code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':')) {
        if token.contains("::") {
            let segs: Vec<String> = token
                .split("::")
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            if segs.len() >= 2 && matches!(segs[0].as_str(), "crate" | "super" | "self") {
                out.push((segs, extra_mods_at(spans, offset)));
            }
        }
        offset += token.len() + 1;
    }
    out
}

fn resolve_target(
    from_file: &str,
    segs: &[String],
    extra_mods: &[String],
    mod_index: &BTreeMap<Vec<String>, String>,
) -> Option<String> {
    let first = segs.first()?.as_str();
    let mut cur_mod = module_segments(from_file);
    cur_mod.extend_from_slice(extra_mods);
    let resolved_segs: Vec<String> = match first {
        "crate" => segs[1..].to_vec(),
        "self" => {
            cur_mod.extend_from_slice(&segs[1..]);
            cur_mod
        }
        "super" => {
            let mut idx = 0;
            while idx < segs.len() && segs[idx] == "super" {
                cur_mod.pop();
                idx += 1;
            }
            cur_mod.extend_from_slice(&segs[idx..]);
            cur_mod
        }
        _ => return None,
    };
    for len in (1..=resolved_segs.len()).rev() {
        if let Some(hit) = mod_index.get(&resolved_segs[..len]) {
            return Some(hit.clone());
        }
    }
    None
}

fn cycle_nodes(nodes: &[String], edges: &BTreeSet<(String, String)>) -> Vec<String> {
    let mut indegree: BTreeMap<&str, usize> = nodes.iter().map(|n| (n.as_str(), 0)).collect();
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (a, b) in edges {
        if indegree.contains_key(a.as_str()) && indegree.contains_key(b.as_str()) {
            adj.entry(a.as_str()).or_default().push(b.as_str());
            *indegree.get_mut(b.as_str()).unwrap() += 1;
        }
    }
    let mut queue: VecDeque<&str> = indegree
        .iter()
        .filter_map(|(k, &deg)| (deg == 0).then_some(*k))
        .collect();
    while let Some(node) = queue.pop_front() {
        if let Some(nexts) = adj.get(node) {
            for &nxt in nexts {
                let deg = indegree.get_mut(nxt).unwrap();
                *deg -= 1;
                if *deg == 0 {
                    queue.push_back(nxt);
                }
            }
        }
    }
    indegree
        .into_iter()
        .filter(|&(_, deg)| deg > 0)
        .map(|(k, _)| k.to_string())
        .collect()
}

#[test]
fn every_rust_file_belongs_to_a_layer_and_every_layer_is_populated() {
    let root: PathBuf = env::current_dir().expect("workspace root");
    let layers = load_layer_specs(&root);
    let mut all_files = collect_rs_files(&root, "src");
    all_files.extend(collect_rs_files(&root, "tests"));
    assert!(!all_files.is_empty());

    let mut counts: BTreeMap<&str, usize> = layers.iter().map(|l| (l.name.as_str(), 0)).collect();
    for rel in &all_files {
        let layer = layer_for(rel, &layers)
            .unwrap_or_else(|| panic!("{rel} belongs to no layer in tools/ai/layers.json"));
        *counts.get_mut(layer.name.as_str()).unwrap() += 1;
    }
    for (name, count) in counts {
        assert!(count > 0, "layer {name} matched zero files");
    }
}

#[test]
fn strict_layer_adjacency_command_isolation_and_acyclicity_hold() {
    let root: PathBuf = env::current_dir().expect("workspace root");
    let layers = load_layer_specs(&root);
    let src_files = collect_rs_files(&root, "src");
    let mut mod_index: BTreeMap<Vec<String>, String> = BTreeMap::new();
    for rel in &src_files {
        if rel != "src/lib.rs" && rel != "src/main.rs" {
            mod_index.insert(module_segments(rel), rel.clone());
        }
    }

    let mut edges: BTreeSet<(String, String)> = BTreeSet::new();
    for rel in &src_files {
        let raw = fs::read_to_string(&root.join(rel)).expect("read rust source");
        let clean = strip_string_literals(&raw);
        if rel.starts_with("src/engine/") {
            let has_di_ident = clean
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .any(|tok| tok == "Injector" || tok == "Container");
            assert!(
                !has_di_ident,
                "{rel} references DI container inside engine layer"
            );
        }
        for (segs, extra) in expand_path_tokens(&clean) {
            if let Some(dst) = resolve_target(rel, &segs, &extra, &mod_index) {
                if &dst != rel {
                    edges.insert((rel.clone(), dst));
                }
            }
        }
    }

    for (a, b) in &edges {
        let la = layer_for(a, &layers).expect("source layer");
        let lb = layer_for(b, &layers).expect("target layer");
        if lb.seen_by_all || la.may_use.iter().any(|m| m == "*") {
            continue;
        }
        if la.name == lb.name {
            let ma = command_module_of(a, la);
            let mb = command_module_of(b, lb);
            assert!(
                ma.is_none() || mb.is_none() || ma == mb,
                "sibling command crossing: {a} -> {b}"
            );
        } else {
            assert!(
                la.may_use.iter().any(|m| m == &lb.name),
                "forbidden layer edge: {a} ({}) -> {b} ({})",
                la.name,
                lb.name
            );
        }
    }

    let non_wiring_nodes: Vec<String> = src_files
        .into_iter()
        .filter(|f| layer_for(f, &layers).is_none_or(|l| !l.may_use.iter().any(|m| m == "*")))
        .collect();
    let remaining = cycle_nodes(&non_wiring_nodes, &edges);
    assert!(
        remaining.is_empty(),
        "dependency cycle detected in non-wiring Rust modules: {remaining:?}"
    );
}

#[test]
fn text_in_raw_strings_is_not_read_as_code_and_the_code_after_it_is() {
    let src = "let a = r#\"} use x\"y {\"#; use crate::one; let q = '\"'; use crate::two; let r = r\"\\\"; use crate::three; for\"use b\";";
    let found: Vec<String> = expand_path_tokens(&strip_string_literals(src))
        .into_iter()
        .map(|(segs, _)| segs.join("::"))
        .filter(|path| !path.is_empty())
        .collect();
    for path in ["crate::one", "crate::two", "crate::three"] {
        assert!(found.iter().any(|f| f == path), "{path} in {found:?}");
    }
    assert!(found.iter().all(|f| f.starts_with("crate::")), "{found:?}");
}
