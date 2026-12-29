//! Docker reclaimable space (`docker system df` + prune commands), plus
//! Docker Desktop installer caches and the stopped VM disk image (`Docker.raw`).

use std::path::{Path, PathBuf};

use crate::engine::fs_size::{dir_size, human_size};

use super::super::candidate::{display_path, Candidate, Category, Freed, Size, Target, Tier};
use crate::engine::scan_types::{
    existing, process_running, tier_unless_busy, ScanContext, Scanner,
};

pub struct DockerScanner;

const DOCKER_INSTALL_PROCESS: &str =
    "[c]om\\.docker\\.(install|backend|virtualization|vmnetd|vpnkit)|[D]ocker\\.app";
const DOCKER_VM_PROCESS: &str =
    "[c]om\\.docker\\.(backend|virtualization|vmnetd|vpnkit)|[D]ocker\\.app";

impl Scanner for DockerScanner {
    fn category(&self) -> Category {
        Category::Docker
    }

    fn scan(&self, ctx: &ScanContext) -> Vec<Candidate> {
        let mut out = desktop_caches(ctx);

        if ctx.runner.which("docker").is_none() {
            maybe_push_stopped_disk_image(ctx, &mut out);
            return out;
        }
        ctx.note("docker system df");
        let df = ctx
            .runner
            .run("docker", &["system", "df", "--format", "{{json .}}"], None);
        if !df.is_success() {
            ctx.warn(daemon_down_message(&ctx.home, ctx.size_mode));
            maybe_push_stopped_disk_image(ctx, &mut out);
            return out;
        }
        let usage = parse_system_df(&df.stdout);
        // Stopped containers may hold state (e.g. a dev DB): never by default.
        out.extend(
            [
                (
                    usage.build_cache,
                    "build cache",
                    &["builder", "prune", "-f"][..],
                    Tier::Local,
                ),
                (
                    usage.containers,
                    "stopped containers",
                    &["container", "prune", "-f"],
                    Tier::Global,
                ),
                (
                    usage.images,
                    "all unused images",
                    &["image", "prune", "-af"],
                    Tier::Global,
                ),
            ]
            .into_iter()
            .filter(|(bytes, ..)| *bytes > 0)
            .map(|(bytes, label, args, tier)| {
                Candidate::new(
                    Category::Docker,
                    "docker",
                    label,
                    Target::action("docker", args, None, Freed::Reported),
                    Size::Bytes(bytes),
                    tier,
                )
            }),
        );
        out
    }
}

/// Docker Desktop update/installer caches (`com.docker.install`, `Caches/com.docker.docker`).
fn desktop_caches(ctx: &ScanContext) -> Vec<Candidate> {
    let home = &ctx.home;
    let paths = existing(vec![
        home.join("Library/Application Support/com.docker.install"),
        home.join("Library/Caches/com.docker.docker"),
    ]);
    if paths.is_empty() {
        return Vec::new();
    }
    let tier = tier_unless_busy(process_running(ctx, DOCKER_INSTALL_PROCESS));
    paths
        .into_iter()
        .map(|p| {
            Candidate::new(
                Category::Docker,
                "Docker Desktop",
                display_path(&p, home),
                Target::dir(p),
                Size::Unknown,
                tier,
            )
        })
        .collect()
}

/// When the daemon is down and `pgrep` confirms no Docker Desktop VM process
/// is running, offer `Docker.raw` as a held opt-in wipe.
fn maybe_push_stopped_disk_image(ctx: &ScanContext, out: &mut Vec<Candidate>) {
    let raw = desktop_disk_image(&ctx.home);
    if std::fs::symlink_metadata(&raw).is_ok_and(|m| m.is_file())
        && !process_running(ctx, DOCKER_VM_PROCESS)
    {
        out.push(
            Candidate::new(
                Category::Docker,
                "Docker Desktop",
                format!(
                    "{} (stopped VM disk: all images, containers & volumes)",
                    display_path(&raw, &ctx.home)
                ),
                Target::file(raw),
                Size::Unknown,
                Tier::Global,
            )
            .with_hold("wipes all Docker images, containers and volumes"),
        );
    }
}

/// Docker Desktop's VM disk image on macOS.
fn desktop_disk_image(home: &Path) -> PathBuf {
    home.join("Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw")
}

/// Why nothing is listed, and how big the VM disk image is when it exists.
pub fn daemon_down_message(home: &Path, mode: crate::engine::fs_size::SizeMode) -> String {
    let base = "daemon not reachable, images and build cache not measured; start Docker and re-run";
    let raw = desktop_disk_image(home);
    match dir_size(&raw, mode) {
        0 => base.to_string(),
        bytes => format!(
            "{base} ({} holds {} on disk)",
            display_path(&raw, home),
            human_size(bytes)
        ),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct DockerUsage {
    pub images: u64,
    pub containers: u64,
    pub build_cache: u64,
}

/// One JSON object per line, e.g. `{"Type":"Images","Reclaimable":"1.2GB (40%)",...}`.
pub fn parse_system_df(out: &str) -> DockerUsage {
    let mut u = DockerUsage::default();
    for line in out.lines() {
        let v: serde_json::Value = match serde_json::from_str(line.trim()) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let kind = v.get("Type").and_then(|t| t.as_str()).unwrap_or("");
        let reclaimable = v
            .get("Reclaimable")
            .and_then(|r| r.as_str())
            .map(parse_docker_size)
            .unwrap_or(0);
        match kind {
            "Images" => u.images = reclaimable,
            "Containers" => u.containers = reclaimable,
            "Build Cache" => u.build_cache = reclaimable,
            _ => {}
        }
    }
    u
}

/// Bytes in the `Total reclaimed space: 1.2GB` line printed by `docker … prune`.
pub fn reclaimed(out: &str) -> Option<u64> {
    out.lines()
        .find_map(|l| l.trim().strip_prefix("Total reclaimed space:"))
        .map(parse_docker_size)
}

/// `"1.2GB (40%)"` / `"512MiB"` → bytes. Decimal (`kB`, `MB`…) and binary
/// (`KiB`, `MiB`…) units.
pub fn parse_docker_size(s: &str) -> u64 {
    let head = s.split_whitespace().next().unwrap_or("");
    let num_end = head
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(head.len());
    let num: f64 = head[..num_end].parse().unwrap_or(0.0);
    let unit = head[num_end..].to_ascii_lowercase();
    let (prefix, base) = match unit.strip_suffix("ib") {
        Some(p) => (p, 1024f64),
        None => (unit.strip_suffix('b').unwrap_or(&unit), 1000f64),
    };
    let exp = match prefix {
        "k" => 1,
        "m" => 2,
        "g" => 3,
        "t" => 4,
        _ => 0,
    };
    (num * base.powi(exp)) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::scan_types::test_support::{ctx, FakeRunner};
    use crate::wrappers::process::RunResult;
    use std::path::PathBuf;
    use tempfile::TempDir;

    const DF: &str = r#"{"Type":"Images","TotalCount":"5","Active":"2","Size":"3GB","Reclaimable":"1.5GB (50%)"}
{"Type":"Containers","TotalCount":"3","Active":"1","Size":"100MB","Reclaimable":"80MB (80%)"}
{"Type":"Local Volumes","TotalCount":"2","Active":"2","Size":"1GB","Reclaimable":"0B (0%)"}
{"Type":"Build Cache","TotalCount":"10","Active":"0","Size":"500MB","Reclaimable":"500MB"}"#;

    #[test]
    fn parses_sizes_and_df_lines() {
        assert_eq!(parse_docker_size("1.5GB (50%)"), 1_500_000_000);
        assert_eq!(parse_docker_size("80MB (80%)"), 80_000_000);
        assert_eq!(parse_docker_size("0B (0%)"), 0);
        assert_eq!(parse_docker_size("12kB"), 12_000);
        assert_eq!(parse_docker_size("2KiB"), 2048);
        assert_eq!(parse_docker_size("1.5MiB"), 1_572_864);
        assert_eq!(parse_docker_size("2GiB"), 2 * 1024 * 1024 * 1024);
        assert_eq!(parse_docker_size("1TiB"), 1 << 40);
        assert_eq!(parse_docker_size("17B"), 17);
        let u = parse_system_df(DF);
        assert_eq!(
            u,
            DockerUsage {
                images: 1_500_000_000,
                containers: 80_000_000,
                build_cache: 500_000_000
            }
        );
    }

    #[test]
    fn parses_total_reclaimed_space() {
        let out = "ID\tRECLAIMABLE\tSIZE\nabc\ttrue\t1MB\nTotal reclaimed space: 1.5GB";
        assert_eq!(reclaimed(out), Some(1_500_000_000));
        assert_eq!(reclaimed("Total:\t2.1GiB"), None);
        assert_eq!(reclaimed("Total reclaimed space: 0B"), Some(0));
        assert_eq!(reclaimed(""), None);
    }

    #[test]
    fn only_build_cache_is_local_containers_and_images_global() {
        let tmp = TempDir::new().unwrap();
        let runner = FakeRunner::new(&["docker"]).respond("docker", RunResult::success(DF.into()));
        let roots: Vec<PathBuf> = vec![];
        let c = ctx(&roots, &[], tmp.path(), vec![], &runner);
        let found = DockerScanner.scan(&c);
        let got: Vec<(String, Tier, Size)> = found
            .iter()
            .map(|c| (c.target.command_line().unwrap(), c.tier, c.size))
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    "$ docker builder prune -f".into(),
                    Tier::Local,
                    Size::Bytes(500_000_000)
                ),
                (
                    "$ docker container prune -f".into(),
                    Tier::Global,
                    Size::Bytes(80_000_000)
                ),
                (
                    "$ docker image prune -af".into(),
                    Tier::Global,
                    Size::Bytes(1_500_000_000)
                ),
            ]
        );
    }

    #[test]
    fn dead_daemon_warns_with_disk_image_size() {
        let tmp = TempDir::new().unwrap();
        let raw = desktop_disk_image(tmp.path());
        std::fs::create_dir_all(raw.parent().unwrap()).unwrap();
        std::fs::write(&raw, vec![0u8; 2048]).unwrap();
        let dead = FakeRunner::new(&["docker"])
            .respond("docker", RunResult::failure(1, "Cannot connect".into()));
        let roots: Vec<PathBuf> = vec![];
        let warned = std::sync::Mutex::new(Vec::new());
        let sink = |m: &str| warned.lock().unwrap().push(m.to_string());
        let mut c = ctx(&roots, &[], tmp.path(), vec![], &dead);
        c.warnings = &sink;
        assert!(DockerScanner.scan(&c).is_empty());
        let w = warned.into_inner().unwrap();
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("daemon not reachable"), "{w:?}");
        assert!(w[0].contains("Docker.raw holds 2.0 KB"), "{w:?}");
    }

    #[test]
    fn no_docker_or_dead_daemon_means_nothing() {
        let tmp = TempDir::new().unwrap();
        let roots: Vec<PathBuf> = vec![];
        let none = FakeRunner::new(&[]);
        assert!(DockerScanner
            .scan(&ctx(&roots, &[], tmp.path(), vec![], &none))
            .is_empty());
        let dead = FakeRunner::new(&["docker"])
            .respond("docker", RunResult::failure(1, "Cannot connect".into()));
        assert!(DockerScanner
            .scan(&ctx(&roots, &[], tmp.path(), vec![], &dead))
            .is_empty());
    }

    #[test]
    fn scans_docker_installer_cache_and_offers_stopped_disk_image_when_idle() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path();
        let installer = home.join("Library/Application Support/com.docker.install");
        std::fs::create_dir_all(&installer).unwrap();
        let raw = desktop_disk_image(home);
        std::fs::create_dir_all(raw.parent().unwrap()).unwrap();
        std::fs::write(&raw, vec![0u8; 4096]).unwrap();

        let idle_dead = FakeRunner::new(&["docker", "pgrep"])
            .respond("docker", RunResult::failure(1, "Cannot connect".into()))
            .respond("pgrep", RunResult::failure(1, String::new()));
        let roots: Vec<PathBuf> = vec![];
        let found = DockerScanner.scan(&ctx(&roots, &[], home, vec![], &idle_dead));
        assert_eq!(found.len(), 2, "{found:?}");
        let inst = found
            .iter()
            .find(|c| c.label.contains("com.docker.install"))
            .unwrap();
        assert_eq!(inst.tier, Tier::Local);
        let vm = found
            .iter()
            .find(|c| c.label.contains("Docker.raw"))
            .unwrap();
        assert_eq!(vm.tier, Tier::Global);
        assert!(vm.hold.is_some());
    }
}
