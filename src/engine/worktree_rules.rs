pub const TOOL_OWNED: &[&str] = &[
    "node_modules",
    "target",
    ".dart_tool",
    "Pods",
    "DerivedData",
    ".venv",
    "venv",
    "__pycache__",
    ".gradle",
    ".next",
    ".nuxt",
    ".turbo",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    "coverage",
    "htmlcov",
    ".nyc_output",
    ".bundle",
    ".kotlin",
    ".cxx",
    ".expo",
    ".ktlint",
    ".detekt",
    ".eslintcache",
    ".stylelintcache",
    ".parcel-cache",
    ".svelte-kit",
    ".angular",
    ".astro",
    ".vercel",
    ".netlify",
    ".docusaurus",
    "storybook-static",
    ".zig-cache",
    "zig-out",
];

pub fn is_tool_owned_path(rel: &str) -> bool {
    rel.trim_end_matches('/')
        .split('/')
        .any(|seg| TOOL_OWNED.contains(&seg))
}

pub fn is_artifact_segment(seg: &str) -> bool {
    TOOL_OWNED.contains(&seg)
        || matches!(
            seg,
            "build" | "dist" | ".cache" | "vendor" | ".DS_Store" | ".idea"
        )
}

pub fn is_artifact_name(rel: &str) -> bool {
    let trimmed = rel.trim_end_matches('/');
    trimmed.split('/').any(is_artifact_segment)
        || rel.ends_with(".log")
        || rel.ends_with("/__pycache__/")
        || rel.ends_with(".pyc")
        || rel.ends_with(".tsbuildinfo")
}

pub fn stash_branch(subject: &str) -> Option<&str> {
    let rest = subject
        .strip_prefix("WIP on ")
        .or_else(|| subject.strip_prefix("On "))?;
    let b = rest.split(':').next()?.trim();
    (!b.is_empty() && b != "(no branch)").then_some(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    #[test]
    fn recognizes_monorepo_artifact_segments_and_stash_subjects() {
        assert!(is_artifact_name("web/dist/"));
        assert!(is_artifact_name("android/.gradle/"));
        assert!(is_artifact_name(".ktlint/"));
        assert!(!is_artifact_name(".env"));
        assert_eq!(stash_branch("WIP on feat: 123"), Some("feat"));
        assert_eq!(stash_branch("On main: wip"), Some("main"));
        assert_eq!(stash_branch("WIP on (no branch): x"), None);
    }

    proptest! {
        #[test]
        fn tool_owned_segments_always_count_as_artifacts(
            idx in 0usize..TOOL_OWNED.len(),
            prefix in "[a-z]{1,6}",
        ) {
            let nested = format!("{prefix}/{}/", TOOL_OWNED[idx]);
            prop_assert!(is_tool_owned_path(&nested));
            prop_assert!(is_artifact_name(&nested));
        }
    }
}
