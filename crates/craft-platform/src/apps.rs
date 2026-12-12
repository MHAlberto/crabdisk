use craft_core::error::{CraftError, CraftResult};
use craft_core::model::InstalledApp;

/// Discovers installed applications using OS-appropriate mechanisms.
pub fn discover_installed_apps() -> Vec<InstalledApp> {
    #[cfg(windows)]
    {
        windows_impl::discover()
    }
    #[cfg(target_os = "linux")]
    {
        linux_impl::discover()
    }
    #[cfg(target_os = "macos")]
    {
        macos_impl::discover()
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Vec::new()
    }
}

/// Delegates application removal to the OS's official uninstaller command.
/// Never deletes installation folders manually.
pub fn launch_official_uninstaller(app: &InstalledApp) -> CraftResult<()> {
    let Some(cmd) = &app.uninstall_command else {
        return Err(CraftError::Unsupported(format!(
            "No official uninstaller command registered for {}",
            app.name
        )));
    };
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return Err(CraftError::Unsupported(
            "Empty uninstaller command".to_string(),
        ));
    }

    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err(CraftError::Unsupported(format!(
            "Automatic uninstaller execution is not enabled on this platform; run: {trimmed}"
        )))
    }
}

#[cfg(windows)]
mod windows_impl {
    use craft_core::model::{AppDiscoverySource, InstalledApp};
    use std::collections::HashSet;
    use std::path::PathBuf;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

    const UNINSTALL_PATHS: &[(winreg::HKEY, &str)] = &[
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];

    pub fn discover() -> Vec<InstalledApp> {
        let mut apps = Vec::new();
        let mut seen = HashSet::new();

        for &(hive, subkey) in UNINSTALL_PATHS {
            let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(subkey, KEY_READ) else {
                continue;
            };
            for key_name in root.enum_keys().flatten() {
                let Ok(entry) = root.open_subkey_with_flags(&key_name, KEY_READ) else {
                    continue;
                };
                let Ok(display_name) = entry.get_value::<String, _>("DisplayName") else {
                    continue;
                };
                let name = display_name.trim().to_string();
                if name.is_empty() || !seen.insert(name.to_ascii_lowercase()) {
                    continue;
                }
                let publisher = entry
                    .get_value::<String, _>("Publisher")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let version = entry
                    .get_value::<String, _>("DisplayVersion")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let install_location = entry
                    .get_value::<String, _>("InstallLocation")
                    .ok()
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from);
                // Windows Registry EstimatedSize is stored in KiB (DWORD).
                let declared_size_bytes = entry
                    .get_value::<u32, _>("EstimatedSize")
                    .ok()
                    .filter(|&kb| kb > 0)
                    .map(|kb| u64::from(kb).saturating_mul(1024));
                let uninstall_command = entry
                    .get_value::<String, _>("UninstallString")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());

                apps.push(InstalledApp {
                    name,
                    publisher,
                    version,
                    install_location,
                    declared_size_bytes,
                    measured_size_bytes: None,
                    cache_size_bytes: None,
                    associated_paths: Vec::new(),
                    uninstall_command,
                    source: AppDiscoverySource::WindowsRegistry,
                    historical_delta: None,
                });
            }
        }

        apps.sort_by(|a, b| {
            b.best_size_bytes()
                .cmp(&a.best_size_bytes())
                .then_with(|| a.name.cmp(&b.name))
        });
        apps
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use craft_core::model::{AppDiscoverySource, InstalledApp};
    use std::process::Command;

    pub fn discover() -> Vec<InstalledApp> {
        let mut apps = Vec::new();
        if let Ok(output) = Command::new("dpkg-query")
            .args([
                "-W",
                "-f=${Package}\t${Installed-Size}\t${Version}\t${Maintainer}\n",
            ])
            .output()
            && output.status.success()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let parts: Vec<_> = line.split('\t').collect();
                if parts.len() >= 2 {
                    let name = parts[0].trim().to_string();
                    let kb = parts[1].trim().parse::<u64>().ok();
                    let version = parts.get(2).map(|s| s.trim().to_string());
                    let publisher = parts.get(3).map(|s| s.trim().to_string());
                    apps.push(InstalledApp {
                        name,
                        publisher,
                        version,
                        install_location: None,
                        declared_size_bytes: kb.map(|k| k.saturating_mul(1024)),
                        measured_size_bytes: None,
                        cache_size_bytes: None,
                        associated_paths: Vec::new(),
                        uninstall_command: None,
                        source: AppDiscoverySource::LinuxPackageManager,
                        historical_delta: None,
                    });
                }
            }
        }
        apps.sort_by(|a, b| b.best_size_bytes().cmp(&a.best_size_bytes()));
        apps
    }
}

#[cfg(target_os = "macos")]
mod macos_impl {
    use craft_core::model::{AppDiscoverySource, InstalledApp};
    use std::fs;
    use std::path::PathBuf;

    pub fn discover() -> Vec<InstalledApp> {
        let mut apps = Vec::new();
        let dirs = [PathBuf::from("/Applications")];
        for dir in dirs {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("app") {
                    let name = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    apps.push(InstalledApp {
                        name,
                        publisher: None,
                        version: None,
                        install_location: Some(path),
                        declared_size_bytes: None,
                        measured_size_bytes: None,
                        cache_size_bytes: None,
                        associated_paths: Vec::new(),
                        uninstall_command: None,
                        source: AppDiscoverySource::MacOSApplicationBundle,
                        historical_delta: None,
                    });
                }
            }
        }
        apps.sort_by(|a, b| a.name.cmp(&b.name));
        apps
    }
}
