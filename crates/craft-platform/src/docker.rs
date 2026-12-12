use craft_core::model::{DevArtifact, DevProject, DevProjectKind};
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Deserialize)]
struct DockerDfRow {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "TotalCount")]
    total_count: Option<String>,
    #[serde(rename = "Size")]
    size: String,
    #[serde(rename = "Reclaimable")]
    reclaimable: Option<String>,
}

/// Queries Docker disk usage strictly through the official `docker system df` CLI.
/// Returns `None` if Docker is not installed or the daemon is not running.
pub fn inspect_docker_usage() -> Option<DevProject> {
    let output = Command::new("docker")
        .args(["system", "df", "--format", "{{json .}}"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut artifacts = Vec::new();
    let mut total_bytes = 0u64;

    for line in stdout.lines().filter(|l| !l.trim().is_empty()) {
        if let Ok(row) = serde_json::from_str::<DockerDfRow>(line) {
            let bytes = parse_docker_size(&row.size);
            total_bytes = total_bytes.saturating_add(bytes);
            let count = row.total_count.unwrap_or_default();
            let reclaim = row.reclaimable.unwrap_or_default();
            artifacts.push(DevArtifact {
                name: format!("Docker {} ({})", row.kind, count),
                path: PathBuf::from(format!("docker://{}", row.kind.to_ascii_lowercase())),
                size_bytes: bytes,
                regenerable: row.kind.eq_ignore_ascii_case("Build Cache"),
                caution_note: Some(format!(
                    "Managed by Docker CLI (Reclaimable: {reclaim}). Never delete Docker internal files directly."
                )),
            });
        }
    }

    if artifacts.is_empty() {
        return None;
    }

    Some(DevProject {
        name: "Docker Engine".to_string(),
        root_path: PathBuf::from("docker://engine"),
        kind: DevProjectKind::Docker,
        source_bytes: 0,
        artifact_bytes: total_bytes,
        artifacts,
    })
}

fn parse_docker_size(raw: &str) -> u64 {
    let s = raw.trim().to_ascii_uppercase();
    let units: &[(&str, f64)] = &[
        ("TB", 1e12),
        ("GB", 1e9),
        ("MB", 1e6),
        ("KB", 1e3),
        ("B", 1.0),
    ];
    for (suffix, mult) in units {
        if let Some(num) = s.strip_suffix(suffix)
            && let Ok(val) = num.trim().parse::<f64>()
        {
            return (val * mult) as u64;
        }
    }
    0
}
