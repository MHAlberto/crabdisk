use craft_core::model::{CleanupCategory, RiskLevel};
use std::path::Path;

/// Pure-function safety guard that can be tested without touching the real filesystem.
/// Returns `true` for OS roots, VCS repositories, keys, credentials, and personal document roots.
pub fn is_protected_path(path: &Path) -> bool {
    let raw = path
        .to_string_lossy()
        .to_ascii_lowercase()
        .replace('\\', "/");
    let trimmed = raw.trim_end_matches('/');

    // Root paths
    if trimmed.is_empty() || trimmed == "/" || (trimmed.len() == 2 && trimmed.ends_with(':')) {
        return true;
    }

    // Critical OS directories
    const SYSTEM_PREFIXES: &[&str] = &[
        "c:/windows",
        "c:/program files",
        "c:/program files (x86)",
        "c:/system volume information",
        "/system",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/lib",
        "/lib64",
        "/boot",
        "/dev",
        "/proc",
        "/sys",
    ];
    if SYSTEM_PREFIXES
        .iter()
        .any(|p| trimmed == *p || trimmed.starts_with(&format!("{p}/")))
    {
        return true;
    }

    // VCS, SSH/GPG keys, credentials, Docker internals
    const PROTECTED_SEGMENTS: &[&str] = &[
        "/.git",
        "/.ssh",
        "/.gnupg",
        "/.aws",
        "/.kube",
        "/docker/overlay2",
        "/docker/volumes",
    ];
    if PROTECTED_SEGMENTS
        .iter()
        .any(|seg| trimmed.ends_with(seg) || trimmed.contains(&format!("{seg}/")))
    {
        return true;
    }

    // Sensitive file names / extensions
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            ".env" | "id_rsa" | "id_ed25519" | "authorized_keys" | "known_hosts" | "credentials"
        ) || lower.ends_with(".pem")
            || lower.ends_with(".key")
            || lower.ends_with(".p12")
            || lower.ends_with(".kdbx")
        {
            return true;
        }
    }

    false
}

/// Classifies the safety risk of a candidate based on path and cleanup category.
/// Age alone never downgrades a file to `LowRisk`.
pub fn classify_candidate_risk(path: &Path, category: CleanupCategory) -> RiskLevel {
    if is_protected_path(path) {
        return RiskLevel::Protected;
    }

    match category {
        CleanupCategory::TempFiles
        | CleanupCategory::RegenerableCaches
        | CleanupCategory::AppLogs => RiskLevel::LowRisk,
        CleanupCategory::OldBuilds => {
            let norm = path
                .to_string_lossy()
                .to_ascii_lowercase()
                .replace('\\', "/");
            if norm.ends_with("/target")
                || norm.ends_with("/node_modules")
                || norm.ends_with("/__pycache__")
                || norm.ends_with("/.pytest_cache")
            {
                RiskLevel::LowRisk
            } else {
                RiskLevel::ReviewRequired
            }
        }
        CleanupCategory::DownloadedInstallers
        | CleanupCategory::DuplicateFiles
        | CleanupCategory::OldDownloads
        | CleanupCategory::LargeUnusedFiles => RiskLevel::ReviewRequired,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn protects_system_git_and_secret_files() {
        assert!(is_protected_path(&PathBuf::from("C:/Windows/System32")));
        assert!(is_protected_path(&PathBuf::from("/etc/passwd")));
        assert!(is_protected_path(&PathBuf::from("C:/Projects/app/.git")));
        assert!(is_protected_path(&PathBuf::from(
            "C:/Users/me/.ssh/id_ed25519"
        )));
        assert!(is_protected_path(&PathBuf::from("C:/Projects/app/.env")));
        assert!(is_protected_path(&PathBuf::from("C:/")));
        assert!(!is_protected_path(&PathBuf::from("C:/Projects/app/target")));
    }

    #[test]
    fn never_marks_protected_as_low_risk() {
        assert_eq!(
            classify_candidate_risk(
                &PathBuf::from("C:/Projects/app/.git"),
                CleanupCategory::TempFiles
            ),
            RiskLevel::Protected
        );
        assert_eq!(
            classify_candidate_risk(
                &PathBuf::from("C:/Users/me/Downloads/archive.zip"),
                CleanupCategory::OldDownloads
            ),
            RiskLevel::ReviewRequired
        );
    }
}
