use craft_core::error::{CraftError, CraftResult};
use std::fs::Metadata;
use std::path::Path;
use std::process::Command;

/// File identity used to detect hard links and avoid double counting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileIdentity {
    pub dev: u64,
    pub ino: u64,
}

/// Returns a stable `(device, inode)` pair on Unix platforms, or `None` when not
/// safely available without unsafe Win32 handles.
#[cfg(unix)]
pub fn file_identity(meta: &Metadata) -> Option<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    if meta.nlink() > 1 {
        Some(FileIdentity {
            dev: meta.dev(),
            ino: meta.ino(),
        })
    } else {
        None
    }
}

#[cfg(not(unix))]
pub fn file_identity(_meta: &Metadata) -> Option<FileIdentity> {
    None
}

/// Returns the device identifier of a path for enforcing mount-point boundaries.
#[cfg(unix)]
pub fn device_id(meta: &Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.dev())
}

#[cfg(not(unix))]
pub fn device_id(_meta: &Metadata) -> Option<u64> {
    None
}

/// Returns the physical allocated size on disk when the OS exposes it directly,
/// otherwise rounds logical size up to a standard 4 KiB cluster boundary as an approximation.
#[cfg(unix)]
pub fn allocated_size(meta: &Metadata) -> (u64, bool) {
    use std::os::unix::fs::MetadataExt;
    // st_blocks is measured in 512-byte blocks on POSIX.
    (meta.blocks().saturating_mul(512), true)
}

#[cfg(not(unix))]
pub fn allocated_size(meta: &Metadata) -> (u64, bool) {
    let len = meta.len();
    if len == 0 {
        return (0, false);
    }
    const CLUSTER: u64 = 4096;
    let rounded = len.div_ceil(CLUSTER).saturating_mul(CLUSTER);
    (rounded, false)
}

/// Opens the system file manager highlighting or displaying the given path.
pub fn reveal_in_file_manager(path: &Path) -> CraftResult<()> {
    #[cfg(windows)]
    {
        let arg = format!("/select,{}", path.display());
        Command::new("explorer")
            .arg(arg)
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
}

/// Opens the operating system's Recycle Bin / Trash folder so the user can review or empty it safely.
pub fn open_system_trash() -> CraftResult<()> {
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg("shell:RecycleBinFolder")
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let trash = std::path::PathBuf::from(home).join(".Trash");
            Command::new("open")
                .arg(trash)
                .spawn()
                .map_err(CraftError::Io)?;
        }
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg("trash:///")
            .spawn()
            .map_err(CraftError::Io)?;
        Ok(())
    }
}
