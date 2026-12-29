use crate::error::{CraftError, CraftResult};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub theme: ThemeMode,
    pub exclusions: Vec<PathBuf>,
    pub retention_days: u32,
    pub compact_after_days: u32,
    pub max_scan_threads: usize,
    pub cross_mount_points: bool,
    pub auto_scan_enabled: bool,
    pub start_with_system: bool,
    pub allow_permanent_delete: bool,
    #[serde(default)]
    pub check_updates_on_startup: bool,
    pub last_selected_volume: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 8))
            .unwrap_or(4);
        Self {
            theme: ThemeMode::Light,
            exclusions: Vec::new(),
            retention_days: 365,
            compact_after_days: 90,
            max_scan_threads: threads,
            cross_mount_points: false,
            auto_scan_enabled: false,
            start_with_system: false,
            allow_permanent_delete: false,
            check_updates_on_startup: false,
            last_selected_volume: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub db_file: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> CraftResult<Self> {
        let proj = ProjectDirs::from("io", "crab", "crab-space").ok_or_else(|| {
            CraftError::Config("Unable to determine platform config/data directories".into())
        })?;
        let config_dir = proj.config_dir().to_path_buf();
        let data_dir = proj.data_local_dir().to_path_buf();
        fs::create_dir_all(&config_dir)?;
        fs::create_dir_all(&data_dir)?;
        Ok(Self {
            config_file: config_dir.join("config.toml"),
            db_file: data_dir.join("crab-space.db"),
            config_dir,
            data_dir,
        })
    }

    pub fn from_root(root: &Path) -> CraftResult<Self> {
        let config_dir = root.join("config");
        let data_dir = root.join("data");
        fs::create_dir_all(&config_dir)?;
        fs::create_dir_all(&data_dir)?;
        Ok(Self {
            config_file: config_dir.join("config.toml"),
            db_file: data_dir.join("crab-space.db"),
            config_dir,
            data_dir,
        })
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> CraftResult<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        toml::from_str(&raw).map_err(|e| CraftError::Config(e.to_string()))
    }

    pub fn save(&self, path: &Path) -> CraftResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized =
            toml::to_string_pretty(self).map_err(|e| CraftError::Config(e.to_string()))?;
        fs::write(path, serialized)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrips_cleanly_to_toml() {
        let cfg = AppConfig {
            theme: ThemeMode::Dark,
            retention_days: 180,
            max_scan_threads: 4,
            allow_permanent_delete: false,
            ..Default::default()
        };
        let toml_str = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.theme, ThemeMode::Dark);
        assert_eq!(parsed.retention_days, 180);
        assert_eq!(parsed.max_scan_threads, 4);
        assert!(!parsed.allow_permanent_delete);
    }
}
