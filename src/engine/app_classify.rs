use std::path::Path;

use crate::engine::models::{NodePm, ProjectType, PyFw};
use crate::wrappers::fs;

const SCAN_BYTES: usize = 64 * 1024;

pub fn classify_dir(dir: &Path) -> ProjectType {
    if dir.join("pubspec.yaml").exists() {
        return ProjectType::Flutter;
    }
    let has_gemfile = dir.join("Gemfile").exists();
    if has_gemfile && dir.join("config").join("application.rb").exists() {
        return ProjectType::Ruby { rails: true };
    }
    if dir.join("manage.py").exists()
        && (dir.join("pyproject.toml").exists()
            || dir.join("requirements.txt").exists()
            || dir.join("Pipfile").exists())
    {
        return ProjectType::Python {
            framework: Some(PyFw::Django),
        };
    }
    let pyproject = dir.join("pyproject.toml");
    let requirements = dir.join("requirements.txt");
    let pyproject_exists = pyproject.exists();
    let requirements_exists = requirements.exists();
    if (pyproject_exists && file_head_contains_ci(&pyproject, "fastapi"))
        || (requirements_exists && file_head_contains_ci(&requirements, "fastapi"))
    {
        return ProjectType::Python {
            framework: Some(PyFw::FastAPI),
        };
    }
    if pyproject_exists
        || requirements_exists
        || dir.join("Pipfile").exists()
        || dir.join("uv.lock").exists()
        || dir.join("poetry.lock").exists()
    {
        return ProjectType::Python {
            framework: Some(PyFw::Generic),
        };
    }
    if dir.join("package.json").exists() {
        let manager = if dir.join("pnpm-lock.yaml").exists() {
            NodePm::Pnpm
        } else if dir.join("yarn.lock").exists() {
            NodePm::Yarn
        } else if dir.join("bun.lockb").exists() {
            NodePm::Bun
        } else {
            NodePm::Npm
        };
        return ProjectType::Node { manager };
    }
    if dir.join("Cargo.toml").exists() {
        return ProjectType::Rust;
    }
    if dir.join("go.mod").exists() {
        return ProjectType::Go;
    }
    if dir.join("app").join("build.gradle.kts").exists()
        || dir.join("app").join("build.gradle").exists()
    {
        return ProjectType::Android;
    }
    if dir_has_xcodeproj(dir) {
        return ProjectType::Ios;
    }
    if has_gemfile {
        return ProjectType::Ruby { rails: false };
    }
    ProjectType::Unknown
}

fn dir_has_xcodeproj(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.extension().is_some_and(|e| e == "xcodeproj") {
            return true;
        }
    }
    false
}

fn file_head_contains_ci(path: &Path, needle: &str) -> bool {
    fs::read_head_lossy(path, SCAN_BYTES).is_some_and(|text| text.to_lowercase().contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::{prop::*, TempSandbox};

    struct Marker {
        path: &'static str,
        contents: &'static str,
    }

    impl Marker {
        const fn file(path: &'static str) -> Self {
            Self { path, contents: "" }
        }
        const fn file_with(path: &'static str, contents: &'static str) -> Self {
            Self { path, contents }
        }
        const fn dir(path: &'static str) -> Self {
            Self { path, contents: "" }
        }
    }

    fn seed(tmp: &TempSandbox, markers: &[Marker]) {
        for m in markers {
            let p = tmp.path().join(m.path.trim_end_matches('/'));
            if m.path.ends_with('/') {
                fs::create_dir_all(&p).unwrap();
            } else {
                if let Some(parent) = p.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::write_string(&p, m.contents).unwrap();
            }
        }
    }

    fn case(markers: &[Marker], expected: ProjectType) {
        let tmp = TempSandbox::new();
        seed(&tmp, markers);
        assert_eq!(classify_dir(tmp.path()), expected);
    }

    #[test]
    fn classifies_mobile_node_rust_and_go() {
        case(&[Marker::file("pubspec.yaml")], ProjectType::Flutter);
        case(
            &[Marker::file("app/build.gradle.kts")],
            ProjectType::Android,
        );
        case(&[Marker::dir("Foo.xcodeproj/")], ProjectType::Ios);
        case(
            &[Marker::file("package.json"), Marker::file("pnpm-lock.yaml")],
            ProjectType::Node {
                manager: NodePm::Pnpm,
            },
        );
        case(
            &[Marker::file("package.json"), Marker::file("yarn.lock")],
            ProjectType::Node {
                manager: NodePm::Yarn,
            },
        );
        case(
            &[Marker::file("package.json"), Marker::file("bun.lockb")],
            ProjectType::Node {
                manager: NodePm::Bun,
            },
        );
        case(
            &[
                Marker::file("package.json"),
                Marker::file("package-lock.json"),
            ],
            ProjectType::Node {
                manager: NodePm::Npm,
            },
        );
        case(
            &[Marker::file("package.json")],
            ProjectType::Node {
                manager: NodePm::Npm,
            },
        );
        case(&[Marker::file("Cargo.toml")], ProjectType::Rust);
        case(&[Marker::file("go.mod")], ProjectType::Go);
    }

    #[test]
    fn classifies_ruby_python_and_fastlane_precedence() {
        case(
            &[Marker::file("Gemfile")],
            ProjectType::Ruby { rails: false },
        );
        case(
            &[
                Marker::file("Gemfile"),
                Marker::file("config/application.rb"),
            ],
            ProjectType::Ruby { rails: true },
        );
        case(
            &[Marker::file_with(
                "pyproject.toml",
                "[project]\nname = \"x\"\n",
            )],
            ProjectType::Python {
                framework: Some(PyFw::Generic),
            },
        );
        case(
            &[Marker::file_with(
                "pyproject.toml",
                "[project]\nname = \"x\"\ndependencies = [\"fastapi\"]\n",
            )],
            ProjectType::Python {
                framework: Some(PyFw::FastAPI),
            },
        );
        case(
            &[
                Marker::file("manage.py"),
                Marker::file_with("pyproject.toml", "[project]\nname = \"x\"\n"),
            ],
            ProjectType::Python {
                framework: Some(PyFw::Django),
            },
        );
        case(&[], ProjectType::Unknown);
        case(
            &[
                Marker::file("Gemfile"),
                Marker::file("app/build.gradle.kts"),
            ],
            ProjectType::Android,
        );
        case(
            &[Marker::file("Gemfile"), Marker::dir("Foo.xcodeproj/")],
            ProjectType::Ios,
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]
        #[test]
        fn pubspec_always_wins_precedence(with_package_json in any::<bool>(), with_gemfile in any::<bool>()) {
            let tmp = TempSandbox::new();
            fs::write_string(&tmp.path().join("pubspec.yaml"), "name: app\n").unwrap();
            if with_package_json {
                fs::write_string(&tmp.path().join("package.json"), "{}").unwrap();
            }
            if with_gemfile {
                fs::write_string(&tmp.path().join("Gemfile"), "").unwrap();
            }
            prop_assert_eq!(classify_dir(tmp.path()), ProjectType::Flutter);
        }
    }
}
