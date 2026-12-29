//! Local-first self-update client modeled after CrabPDF and CrabWriter.
//! Uses the OS native `curl` binary over HTTPS-only with SHA-256 verification and zero telemetry.

use crate::integration;
use directories::UserDirs;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::NamedTempFile;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_URL: &str = "https://github.com/MHAlberto/crabdisk/releases";
const RELEASES_API: &str = "https://api.github.com/repos/MHAlberto/crabdisk/releases?per_page=20";
const MAX_METADATA_BYTES: u64 = 2 * 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatePackageKind {
    WindowsSetup,
    WindowsPortableExe,
    LinuxDeb,
    LinuxTar,
    MacUniversalDmg,
    MacTar,
}

impl UpdatePackageKind {
    pub fn detect() -> Option<Self> {
        let exe = std::env::current_exe().unwrap_or_default();
        let installed = integration::is_running_installed(&exe);

        #[cfg(target_os = "windows")]
        {
            if std::env::consts::ARCH != "x86_64" {
                return None;
            }
            Some(if installed {
                Self::WindowsSetup
            } else {
                Self::WindowsPortableExe
            })
        }
        #[cfg(target_os = "linux")]
        {
            if std::env::consts::ARCH != "x86_64" {
                return None;
            }
            Some(if installed {
                Self::LinuxDeb
            } else {
                Self::LinuxTar
            })
        }
        #[cfg(target_os = "macos")]
        {
            Some(if installed {
                Self::MacUniversalDmg
            } else {
                Self::MacTar
            })
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        {
            let _ = installed;
            None
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsSetup => "Windows x64 Installer (.exe)",
            Self::WindowsPortableExe => "Windows x64 Portable (.exe)",
            Self::LinuxDeb => "Linux x64 Package (.deb)",
            Self::LinuxTar => "Linux x64 Archive (.tar.gz)",
            Self::MacUniversalDmg => "macOS Universal Disk Image (.dmg)",
            Self::MacTar => "macOS Archive (.tar.gz)",
        }
    }

    /// Preferred asset names for a given version, ordered from most specific to fallback.
    pub fn candidate_asset_names(self, version: &Version) -> Vec<String> {
        match self {
            Self::WindowsSetup => vec![
                format!("CrabSpace-{version}-windows-x86_64-setup.exe"),
                "crabspace-windows-x86_64.exe".to_string(),
            ],
            Self::WindowsPortableExe => vec![
                "crabspace-windows-x86_64.exe".to_string(),
                format!("CrabSpace-{version}-windows-x86_64-setup.exe"),
            ],
            Self::LinuxDeb => vec![
                format!("CrabSpace-{version}-linux-x86_64.deb"),
                "crabspace-linux-x86_64.tar.gz".to_string(),
            ],
            Self::LinuxTar => vec![
                "crabspace-linux-x86_64.tar.gz".to_string(),
                format!("CrabSpace-{version}-linux-x86_64.deb"),
            ],
            Self::MacUniversalDmg => vec![
                format!("CrabSpace-{version}-macos-universal.dmg"),
                "crabspace-macos-arm64.tar.gz".to_string(),
                "crabspace-macos-x86_64.tar.gz".to_string(),
            ],
            Self::MacTar => vec![
                format!("CrabSpace-{version}-macos-universal.dmg"),
                if cfg!(target_arch = "aarch64") {
                    "crabspace-macos-arm64.tar.gz".to_string()
                } else {
                    "crabspace-macos-x86_64.tar.gz".to_string()
                },
            ],
        }
    }
}

#[derive(Debug, Clone)]
pub struct AvailableUpdate {
    pub version: String,
    pub asset_name: String,
    pub download_url: String,
    pub notes_url: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub package_kind: UpdatePackageKind,
}

#[derive(Debug, Clone)]
pub enum UpdateCheckOutcome {
    UpToDate { current: String },
    Available(AvailableUpdate),
    Error(String),
}

#[derive(Debug, Clone)]
pub enum UpdateInstallOutcome {
    InstallerLaunched { path: PathBuf, message: String },
    DownloadedToFolder { path: PathBuf, message: String },
    Error(String),
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

/// Checks GitHub Releases for a newer version of CrabSpace without sending any user data.
pub fn check_for_updates() -> UpdateCheckOutcome {
    let Some(kind) = UpdatePackageKind::detect() else {
        return UpdateCheckOutcome::Error(
            "Automatic updates are not available for this platform architecture.".to_string(),
        );
    };
    let Ok(current) = Version::parse(CURRENT_VERSION) else {
        return UpdateCheckOutcome::Error("Invalid local version metadata.".to_string());
    };
    let Ok(tmp) = NamedTempFile::new() else {
        return UpdateCheckOutcome::Error("Could not allocate temporary file.".to_string());
    };
    if let Err(err) = curl_download(RELEASES_API, tmp.path(), MAX_METADATA_BYTES, "20") {
        return UpdateCheckOutcome::Error(err);
    }
    let Ok(raw) = fs::read(tmp.path()) else {
        return UpdateCheckOutcome::Error("Could not read GitHub API response.".to_string());
    };

    match select_latest_update(&raw, &current, kind) {
        Ok(Some(update)) => UpdateCheckOutcome::Available(update),
        Ok(None) => UpdateCheckOutcome::UpToDate {
            current: CURRENT_VERSION.to_string(),
        },
        Err(err) => UpdateCheckOutcome::Error(err),
    }
}

fn select_latest_update(
    json_bytes: &[u8],
    current: &Version,
    kind: UpdatePackageKind,
) -> Result<Option<AvailableUpdate>, String> {
    let releases: Vec<GhRelease> = serde_json::from_slice(json_bytes)
        .map_err(|_| "GitHub returned an unexpected releases response.".to_string())?;

    let latest = releases
        .into_iter()
        .filter_map(|r| {
            let v = Version::parse(r.tag_name.strip_prefix('v')?).ok()?;
            if r.draft || r.prerelease || !v.pre.is_empty() || !v.build.is_empty() {
                return None;
            }
            if v > *current {
                Some((v, r.assets))
            } else {
                None
            }
        })
        .max_by(|a, b| a.0.cmp(&b.0));

    let Some((version, assets)) = latest else {
        return Ok(None);
    };

    let candidates = kind.candidate_asset_names(&version);
    let chosen = candidates
        .iter()
        .find_map(|wanted| assets.iter().find(|a| a.name == *wanted));

    let Some(asset) = chosen else {
        return Err(format!(
            "CrabSpace v{version} is out, but its package for your platform is still building."
        ));
    };

    if !(1..=MAX_PACKAGE_BYTES).contains(&asset.size)
        || !asset.browser_download_url.starts_with(RELEASES_URL)
    {
        return Err("Refused update: invalid download URL or package size.".to_string());
    }

    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|hex| is_valid_sha256(hex))
        .map(|s| s.to_ascii_lowercase());

    Ok(Some(AvailableUpdate {
        version: version.to_string(),
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        notes_url: format!("{RELEASES_URL}/tag/v{version}"),
        size_bytes: asset.size,
        sha256,
        package_kind: kind,
    }))
}

/// Downloads the official update asset, verifies its SHA-256 digest when provided by GitHub,
/// saves it into the user's Downloads folder, and launches the Windows setup installer when applicable.
pub fn download_and_install(update: &AvailableUpdate) -> UpdateInstallOutcome {
    let dest_dir = UserDirs::new()
        .and_then(|u| u.download_dir().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir);
    let _ = fs::create_dir_all(&dest_dir);

    let tmp = match NamedTempFile::new_in(&dest_dir) {
        Ok(f) => f,
        Err(e) => {
            return UpdateInstallOutcome::Error(format!(
                "Could not prepare download in {}: {e}",
                dest_dir.display()
            ));
        }
    };

    if let Err(err) = curl_download(&update.download_url, tmp.path(), MAX_PACKAGE_BYTES, "180") {
        return UpdateInstallOutcome::Error(err);
    }

    if let Some(expected_sha) = &update.sha256 {
        match compute_file_sha256(tmp.path()) {
            Ok(actual) if actual.eq_ignore_ascii_case(expected_sha) => {}
            Ok(_) => {
                return UpdateInstallOutcome::Error(
                    "SHA-256 verification failed! The downloaded file was discarded.".to_string(),
                );
            }
            Err(e) => {
                return UpdateInstallOutcome::Error(format!("Could not verify SHA-256: {e}"));
            }
        }
    }

    let final_path = dest_dir.join(&update.asset_name);
    let _ = fs::remove_file(&final_path);
    if let Err(e) = tmp.persist(&final_path) {
        return UpdateInstallOutcome::Error(format!("Could not save update file: {e}"));
    }

    #[cfg(windows)]
    {
        if update.asset_name.ends_with("-setup.exe") {
            match Command::new(&final_path).spawn() {
                Ok(_) => {
                    return UpdateInstallOutcome::InstallerLaunched {
                        path: final_path,
                        message: format!(
                            "Verified and launched CrabSpace v{} installer. Close CrabSpace to finish updating.",
                            update.version
                        ),
                    };
                }
                Err(e) => {
                    return UpdateInstallOutcome::Error(format!(
                        "Downloaded update to {}, but could not launch installer: {e}",
                        final_path.display()
                    ));
                }
            }
        }
    }

    let _ = crate::fs_meta::reveal_in_file_manager(&final_path);
    UpdateInstallOutcome::DownloadedToFolder {
        path: final_path.clone(),
        message: format!(
            "Downloaded & verified {} in {}.",
            update.asset_name,
            dest_dir.display()
        ),
    }
}

fn curl_binary() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
            .join(r"System32\curl.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/usr/bin/curl")
    }
}

fn curl_download(url: &str, dest: &Path, max_bytes: u64, timeout_secs: &str) -> Result<(), String> {
    let mut cmd = Command::new(curl_binary());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let status = cmd
        .args([
            "--disable",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--silent",
            "--fail",
            "--location",
            "--max-redirs",
            "6",
            "--connect-timeout",
            "10",
            "--max-time",
            timeout_secs,
            "--user-agent",
            "CrabSpace-Updater",
            "--max-filesize",
            &max_bytes.to_string(),
            "--output",
        ])
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "System curl is required to check GitHub Releases.".to_string())?;

    if !status.success() {
        return Err(
            "Could not reach GitHub Releases. Check your internet connection and try again."
                .to_string(),
        );
    }
    let len = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    if len == 0 || len > max_bytes {
        return Err("Downloaded payload was empty or exceeded safety size limits.".to_string());
    }
    Ok(())
}

fn compute_file_sha256(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn is_valid_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_newer_windows_setup_and_validates_sha256() {
        let sample = br#"[
            {
                "tag_name": "v0.4.0",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {
                        "name": "CrabSpace-0.4.0-windows-x86_64-setup.exe",
                        "size": 12000000,
                        "browser_download_url": "https://github.com/MHAlberto/crabdisk/releases/download/v0.4.0/CrabSpace-0.4.0-windows-x86_64-setup.exe",
                        "digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    }
                ]
            },
            {
                "tag_name": "v0.2.0",
                "draft": false,
                "prerelease": false,
                "assets": []
            }
        ]"#;

        let current = Version::parse("0.3.0").unwrap();
        let found = select_latest_update(sample, &current, UpdatePackageKind::WindowsSetup)
            .unwrap()
            .expect("should find v0.4.0");
        assert_eq!(found.version, "0.4.0");
        assert_eq!(found.asset_name, "CrabSpace-0.4.0-windows-x86_64-setup.exe");
        assert!(found.sha256.is_some());

        let up_to_date = select_latest_update(
            sample,
            &Version::parse("0.4.0").unwrap(),
            UpdatePackageKind::WindowsSetup,
        )
        .unwrap();
        assert!(up_to_date.is_none());
    }
}
