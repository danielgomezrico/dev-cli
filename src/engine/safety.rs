use std::path::{Component, Path, PathBuf};

use crate::wrappers::{fs, sys};

#[derive(Debug, Clone, Default)]
pub struct SafetyCtx {
    pub home: PathBuf,
    pub scan_roots: Vec<PathBuf>,
    pub project_roots: Vec<PathBuf>,
    pub tmp_roots: Vec<PathBuf>,
    pub app_roots: Vec<PathBuf>,
}

impl SafetyCtx {
    pub fn from_home(home: &Path) -> Self {
        Self {
            home: home.to_path_buf(),
            ..Self::default()
        }
    }
}

const FORBIDDEN: &[&str] = &[
    "/",
    "/Users",
    "/home",
    "/private",
    "/var",
    "/tmp",
    "/etc",
    "/usr",
    "/bin",
    "/sbin",
    "/opt",
    "/System",
    "/Library",
    "/Applications",
    "/Volumes",
];

fn check_static_bounds(path: &Path, ctx: &SafetyCtx) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(format!("{}: not an absolute path", path.display()));
    }
    if FORBIDDEN.iter().any(|f| Path::new(f) == path) {
        return Err(format!("{}: protected system location", path.display()));
    }
    if is_volume_root(path) {
        return Err(format!("{}: volume root", path.display()));
    }
    if path == ctx.home {
        return Err(format!("{}: home directory", path.display()));
    }
    for (what, roots) in [
        ("scan root", &ctx.scan_roots),
        ("project root", &ctx.project_roots),
        ("temp root", &ctx.tmp_roots),
        ("applications root", &ctx.app_roots),
    ] {
        if roots.iter().any(|r| r == path) {
            return Err(format!("{}: is a {}", path.display(), what));
        }
    }
    Ok(())
}

pub fn is_within_allowed_roots(path: &Path, ctx: &SafetyCtx) -> Result<(), String> {
    check_static_bounds(path, ctx)?;
    let existing_anc = path
        .ancestors()
        .skip(1)
        .find(|a| fs::symlink_metadata(a).is_ok());
    let Some(anc) = existing_anc else {
        return Err(format!(
            "{}: cannot resolve parent directory",
            path.display()
        ));
    };
    let canon_anc = fs::canonicalize(anc)
        .map_err(|_| format!("{}: cannot resolve parent directory", path.display()))?;
    let rel_tail = path.strip_prefix(anc).unwrap_or(Path::new(""));
    let resolved = canon_anc.join(rel_tail);
    let under_roots = std::iter::once(&ctx.home)
        .chain(ctx.scan_roots.iter())
        .chain(ctx.tmp_roots.iter())
        .filter(|root| !root.as_os_str().is_empty())
        .any(|root| path.starts_with(root) && resolved.starts_with(fs::canonicalize_or_self(root)));
    if !under_roots {
        return Err(format!(
            "{}: outside home, scan roots and temp roots",
            path.display()
        ));
    }
    Ok(())
}

pub fn assert_deletable(path: &Path, ctx: &SafetyCtx) -> Result<(), String> {
    check_static_bounds(path, ctx)?;
    if fs::symlink_metadata(path).is_err() {
        return Err(format!("{}: does not exist", path.display()));
    }
    if sys::is_os_undeletable(path) {
        return Err(format!(
            "{}: protected by OS immutable or no-unlink flags",
            path.display()
        ));
    }
    let resolved = path
        .parent()
        .and_then(|p| fs::canonicalize(p).ok())
        .zip(path.file_name())
        .map(|(parent, name)| parent.join(name))
        .ok_or_else(|| format!("{}: cannot resolve parent directory", path.display()))?;
    let under_roots = std::iter::once(&ctx.home)
        .chain(ctx.scan_roots.iter())
        .chain(ctx.tmp_roots.iter())
        .filter(|root| !root.as_os_str().is_empty())
        .any(|root| path.starts_with(root) && resolved.starts_with(fs::canonicalize_or_self(root)));
    let under_apps = is_allowed_system_app(path, &resolved, &ctx.app_roots);
    if !under_roots && !under_apps {
        return Err(format!(
            "{}: outside home, scan roots and temp roots",
            path.display()
        ));
    }
    Ok(())
}

pub fn is_jetbrains_app_bundle(path: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("app") {
        return false;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return false;
    }
    fs::read_to_string(&path.join("Contents/Info.plist"))
        .is_ok_and(|plist| plist.contains("<string>com.jetbrains."))
}

fn is_allowed_system_app(path: &Path, resolved: &Path, app_roots: &[PathBuf]) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    app_roots
        .iter()
        .filter(|r| !r.as_os_str().is_empty())
        .any(|root| {
            parent == root
                && resolved.parent() == Some(fs::canonicalize_or_self(root).as_path())
                && is_jetbrains_app_bundle(path)
        })
}

fn is_volume_root(path: &Path) -> bool {
    let comps: Vec<Component> = path.components().collect();
    comps.len() == 3 && matches!(comps[0], Component::RootDir) && comps[1].as_os_str() == "Volumes"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::{prop::*, TempSandbox};

    type Safe = SafetyCtx;

    fn ctx(home: &Path, scan: &Path, tmp: &Path) -> Safe {
        let mut s = SafetyCtx::from_home(home);
        s.scan_roots = vec![scan.to_path_buf()];
        s.project_roots = vec![scan.join("proj")];
        s.tmp_roots = vec![tmp.to_path_buf()];
        s
    }

    #[test]
    fn refuses_protected_and_root_locations() {
        let home = TempSandbox::new();
        let scan = TempSandbox::new();
        let tmp = TempSandbox::new();
        let c = ctx(home.path(), scan.path(), tmp.path());
        for p in ["/", "/Users", "/Volumes/corsair", "/private", "/tmp"] {
            assert!(assert_deletable(Path::new(p), &c).is_err(), "{p}");
        }
        assert!(assert_deletable(home.path(), &c).is_err());
        assert!(assert_deletable(scan.path(), &c).is_err());
        assert!(assert_deletable(tmp.path(), &c).is_err());
        assert!(assert_deletable(Path::new("relative/x"), &c).is_err());
    }

    #[test]
    fn refuses_project_root_and_outside_paths() {
        let home = TempSandbox::new();
        let scan = TempSandbox::new();
        let tmp = TempSandbox::new();
        let elsewhere = TempSandbox::new();
        let c = ctx(home.path(), scan.path(), tmp.path());
        fs::create_dir_all(&scan.path().join("proj")).unwrap();
        assert!(assert_deletable(&scan.path().join("proj"), &c).is_err());
        fs::create_dir_all(&elsewhere.path().join("x")).unwrap();
        assert!(assert_deletable(&elsewhere.path().join("x"), &c).is_err());
    }

    #[test]
    fn accepts_existing_paths_under_allowed_roots() {
        let home = TempSandbox::new();
        let scan = TempSandbox::new();
        let tmp = TempSandbox::new();
        let c = ctx(home.path(), scan.path(), tmp.path());
        for p in [
            home.path().join(".npm"),
            scan.path().join("proj/node_modules"),
            tmp.path().join("old-thing"),
        ] {
            fs::create_dir_all(&p).unwrap();
            assert!(assert_deletable(&p, &c).is_ok(), "{}", p.display());
        }
        assert!(assert_deletable(&home.path().join("missing"), &c).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_paths_reached_through_a_symlinked_parent() {
        let home = TempSandbox::new();
        let scan = TempSandbox::new();
        let tmp = TempSandbox::new();
        let elsewhere = TempSandbox::new();
        let c = ctx(home.path(), scan.path(), tmp.path());
        fs::create_dir_all(&elsewhere.path().join("target")).unwrap();
        fs::unix_symlink(elsewhere.path(), &scan.path().join("link")).unwrap();
        assert!(assert_deletable(&scan.path().join("link/target"), &c).is_err());
    }

    #[test]
    fn refuses_when_parent_cannot_be_resolved() {
        let home = TempSandbox::new();
        let scan = TempSandbox::new();
        let tmp = TempSandbox::new();
        let c = ctx(home.path(), scan.path(), tmp.path());
        assert!(assert_deletable(&scan.path().join("gone/x"), &c).is_err());
    }

    #[test]
    fn allows_only_verified_jetbrains_app_bundles_in_app_roots() {
        let home = TempSandbox::new();
        let scan = TempSandbox::new();
        let tmp = TempSandbox::new();
        let apps = TempSandbox::new();
        let mut c = ctx(home.path(), scan.path(), tmp.path());
        c.app_roots = vec![apps.path().to_path_buf()];

        let idea = apps.path().join("IntelliJ IDEA.app");
        fs::create_dir_all(&idea.join("Contents")).unwrap();
        fs::write_string(
            &idea.join("Contents/Info.plist"),
            "<plist><dict><key>CFBundleIdentifier</key><string>com.jetbrains.intellij</string></dict></plist>",
        )
        .unwrap();
        assert!(assert_deletable(&idea, &c).is_ok());

        let safari = apps.path().join("Safari.app");
        fs::create_dir_all(&safari.join("Contents")).unwrap();
        fs::write_string(
            &safari.join("Contents/Info.plist"),
            "<plist><dict><key>CFBundleIdentifier</key><string>com.apple.Safari</string></dict></plist>",
        )
        .unwrap();
        assert!(assert_deletable(&safari, &c).is_err());
        assert!(assert_deletable(apps.path(), &c).is_err());
    }

    proptest! {
        #[test]
        fn relative_paths_are_always_refused(rel in "[a-z][a-z0-9/._-]{0,30}") {
            let home = TempSandbox::new();
            let scan = TempSandbox::new();
            let tmp = TempSandbox::new();
            let c = ctx(home.path(), scan.path(), tmp.path());
            prop_assert!(assert_deletable(Path::new(&rel), &c).is_err());
        }
    }
}
