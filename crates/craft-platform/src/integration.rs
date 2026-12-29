use craft_core::error::{CraftError, CraftResult};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Snapshot of how CrabSpace is currently installed and integrated with the host OS.
#[derive(Debug, Clone)]
pub struct SystemIntegrationStatus {
    pub is_installed: bool,
    pub install_mode_label: String,
    pub executable_path: PathBuf,
    pub context_menu_enabled: bool,
    pub startup_enabled: bool,
}

impl Default for SystemIntegrationStatus {
    fn default() -> Self {
        Self {
            is_installed: false,
            install_mode_label: "Portable".to_string(),
            executable_path: std::env::current_exe().unwrap_or_default(),
            context_menu_enabled: false,
            startup_enabled: false,
        }
    }
}

/// Detects installation mode (Installed vs Portable) and current OS integration toggles.
pub fn inspect_integration() -> SystemIntegrationStatus {
    let exe = std::env::current_exe().unwrap_or_default();
    let is_installed = is_running_installed(&exe);
    let install_mode_label = if is_installed {
        "Installed".to_string()
    } else {
        "Portable".to_string()
    };

    SystemIntegrationStatus {
        is_installed,
        install_mode_label,
        executable_path: exe,
        context_menu_enabled: is_context_menu_enabled(),
        startup_enabled: is_startup_enabled(),
    }
}

/// Returns `true` if the running binary resides in the standard system/user installation path.
pub fn is_running_installed(exe: &Path) -> bool {
    #[cfg(windows)]
    {
        if let Some(loc) = read_windows_install_location() {
            let norm_exe = exe.to_string_lossy().to_ascii_lowercase();
            let norm_loc = loc.to_string_lossy().to_ascii_lowercase();
            if norm_exe.starts_with(&norm_loc) {
                return true;
            }
        }
        let lower = exe.to_string_lossy().to_ascii_lowercase();
        lower.contains(r"\programs\crabspace\")
    }
    #[cfg(target_os = "linux")]
    {
        exe == Path::new("/usr/bin/crabspace") || exe == Path::new("/usr/local/bin/crabspace")
    }
    #[cfg(target_os = "macos")]
    {
        exe.to_string_lossy()
            .contains("/Applications/CrabSpace.app/")
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = exe;
        false
    }
}

#[cfg(windows)]
fn read_windows_install_location() -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CrabSpace")
        .ok()?;
    let loc: String = key.get_value("InstallLocation").ok()?;
    if loc.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(loc))
    }
}

/// Checks whether the Explorer right-click "Analyze with CrabSpace" entry is registered.
pub fn is_context_menu_enabled() -> bool {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        hkcu.open_subkey(r"Software\Classes\Directory\shell\CrabSpace")
            .is_ok()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Registers or removes the per-user "Analyze with CrabSpace" folder context menu on Windows.
pub fn set_context_menu_enabled(enabled: bool) -> CraftResult<()> {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let dir_key = r"Software\Classes\Directory\shell\CrabSpace";
        let bg_key = r"Software\Classes\Directory\Background\shell\CrabSpace";

        if enabled {
            let exe = std::env::current_exe().map_err(CraftError::Io)?;
            let exe_str = exe.to_string_lossy().to_string();

            let (k1, _) = hkcu.create_subkey(dir_key).map_err(CraftError::Io)?;
            k1.set_value("", &"Analyze with CrabSpace")
                .map_err(CraftError::Io)?;
            k1.set_value("Icon", &format!("\"{exe_str}\",0"))
                .map_err(CraftError::Io)?;
            let (cmd1, _) = k1.create_subkey("command").map_err(CraftError::Io)?;
            cmd1.set_value("", &format!("\"{exe_str}\" \"%1\""))
                .map_err(CraftError::Io)?;

            let (k2, _) = hkcu.create_subkey(bg_key).map_err(CraftError::Io)?;
            k2.set_value("", &"Analyze folder with CrabSpace")
                .map_err(CraftError::Io)?;
            k2.set_value("Icon", &format!("\"{exe_str}\",0"))
                .map_err(CraftError::Io)?;
            let (cmd2, _) = k2.create_subkey("command").map_err(CraftError::Io)?;
            cmd2.set_value("", &format!("\"{exe_str}\" \"%V\""))
                .map_err(CraftError::Io)?;
            Ok(())
        } else {
            let _ = hkcu.delete_subkey_all(dir_key);
            let _ = hkcu.delete_subkey_all(bg_key);
            Ok(())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err(CraftError::Unsupported(
            "Folder context menu integration is currently supported on Windows.".to_string(),
        ))
    }
}

/// Checks whether CrabSpace is configured to launch on user sign-in.
pub fn is_startup_enabled() -> bool {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
            .and_then(|k| k.get_value::<String, _>("CrabSpace"))
            .is_ok()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Enables or disables per-user sign-in startup registration (never requires admin).
pub fn set_startup_enabled(enabled: bool) -> CraftResult<()> {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (run, _) = hkcu
            .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
            .map_err(CraftError::Io)?;
        if enabled {
            let exe = std::env::current_exe().map_err(CraftError::Io)?;
            run.set_value("CrabSpace", &format!("\"{}\"", exe.display()))
                .map_err(CraftError::Io)?;
        } else {
            let _ = run.delete_value("CrabSpace");
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err(CraftError::Unsupported(
            "Automatic startup toggle is currently supported on Windows.".to_string(),
        ))
    }
}

/// Creates a desktop shortcut pointing to the currently running CrabSpace binary.
pub fn create_desktop_shortcut() -> CraftResult<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let exe = std::env::current_exe().map_err(CraftError::Io)?;
        let exe_escaped = exe.display().to_string().replace('\'', "''");
        let script = format!(
            "$ws = New-Object -ComObject WScript.Shell; \
             $lnk = $ws.CreateShortcut([Environment]::GetFolderPath('Desktop') + '\\CrabSpace.lnk'); \
             $lnk.TargetPath = '{exe_escaped}'; \
             $lnk.IconLocation = '{exe_escaped},0'; \
             $lnk.Description = 'CrabSpace - Native Storage Intelligence'; \
             $lnk.Save()"
        );
        let status = Command::new("powershell")
            .creation_flags(0x08000000)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()
            .map_err(CraftError::Io)?;
        if status.success() {
            Ok(())
        } else {
            Err(CraftError::Io(std::io::Error::other(
                "Could not create Desktop shortcut.",
            )))
        }
    }
    #[cfg(not(windows))]
    {
        Err(CraftError::Unsupported(
            "Desktop shortcut creation is provided by the OS package on this platform.".to_string(),
        ))
    }
}

/// Opens a directory directly in the OS file manager.
pub fn open_directory(path: &Path) -> CraftResult<()> {
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(path)
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(path)
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
}

/// Opens an HTTPS URL in the user's default web browser.
pub fn open_url(url: &str) -> CraftResult<()> {
    if !url.starts_with("https://") {
        return Err(CraftError::SafetyViolation(
            "Only HTTPS URLs can be opened.".to_string(),
        ));
    }
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
}
