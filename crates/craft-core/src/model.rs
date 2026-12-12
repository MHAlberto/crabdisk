use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Mutually exclusive storage categories so bytes are never double-counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StorageCategory {
    System,
    Applications,
    Documents,
    Images,
    Videos,
    Audio,
    Games,
    Development,
    Downloads,
    CachesAndTemp,
    Other,
    Unaccounted,
}

impl StorageCategory {
    pub const ALL: [StorageCategory; 12] = [
        StorageCategory::System,
        StorageCategory::Applications,
        StorageCategory::Documents,
        StorageCategory::Images,
        StorageCategory::Videos,
        StorageCategory::Audio,
        StorageCategory::Games,
        StorageCategory::Development,
        StorageCategory::Downloads,
        StorageCategory::CachesAndTemp,
        StorageCategory::Other,
        StorageCategory::Unaccounted,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Applications => "Applications",
            Self::Documents => "Documents",
            Self::Images => "Images",
            Self::Videos => "Videos",
            Self::Audio => "Audio",
            Self::Games => "Games",
            Self::Development => "Development",
            Self::Downloads => "Downloads",
            Self::CachesAndTemp => "Caches & Temp",
            Self::Other => "Other",
            Self::Unaccounted => "Unaccounted",
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Applications => "applications",
            Self::Documents => "documents",
            Self::Images => "images",
            Self::Videos => "videos",
            Self::Audio => "audio",
            Self::Games => "games",
            Self::Development => "development",
            Self::Downloads => "downloads",
            Self::CachesAndTemp => "caches_and_temp",
            Self::Other => "other",
            Self::Unaccounted => "unaccounted",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "system" => Self::System,
            "applications" => Self::Applications,
            "documents" => Self::Documents,
            "images" => Self::Images,
            "videos" => Self::Videos,
            "audio" => Self::Audio,
            "games" => Self::Games,
            "development" => Self::Development,
            "downloads" => Self::Downloads,
            "caches_and_temp" => Self::CachesAndTemp,
            "unaccounted" => Self::Unaccounted,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CategoryBreakdown {
    pub bytes: BTreeMap<StorageCategory, u64>,
}

impl CategoryBreakdown {
    pub fn add(&mut self, category: StorageCategory, size: u64) {
        *self.bytes.entry(category).or_insert(0) += size;
    }

    pub fn get(&self, category: StorageCategory) -> u64 {
        self.bytes.get(&category).copied().unwrap_or(0)
    }

    pub fn total(&self) -> u64 {
        self.bytes.values().sum()
    }

    pub fn sorted_nonzero(&self) -> Vec<(StorageCategory, u64)> {
        let mut items: Vec<_> = self
            .bytes
            .iter()
            .filter(|(_, v)| **v > 0)
            .map(|(k, v)| (*k, *v))
            .collect();
        items.sort_by_key(|b| std::cmp::Reverse(b.1));
        items
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StorageMediaKind {
    Ssd,
    Hdd,
    Removable,
    Network,
    Unknown,
}

impl StorageMediaKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ssd => "SSD",
            Self::Hdd => "HDD",
            Self::Removable => "Removable",
            Self::Network => "Network",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceLayer {
    PhysicalDisk,
    Partition,
    LogicalVolume,
    Unknown,
}

impl DeviceLayer {
    pub fn label(self) -> &'static str {
        match self {
            Self::PhysicalDisk => "Physical Disk",
            Self::Partition => "Partition",
            Self::LogicalVolume => "Logical Volume",
            Self::Unknown => "Volume",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub stable_id: String,
    pub name: String,
    pub mount_point: PathBuf,
    pub filesystem: String,
    pub media_kind: StorageMediaKind,
    pub device_layer: DeviceLayer,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub is_connected: bool,
    pub is_removable: bool,
    pub last_scanned_at: Option<i64>,
}

impl VolumeInfo {
    pub fn usage_ratio(&self) -> f64 {
        if self.total_bytes == 0 {
            0.0
        } else {
            self.used_bytes as f64 / self.total_bytes as f64
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub logical_size: u64,
    pub allocated_size: Option<u64>,
    pub modified_at: Option<i64>,
    pub category: StorageCategory,
    pub file_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirNode {
    pub name: String,
    pub path: PathBuf,
    pub logical_size: u64,
    pub allocated_size: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub modified_at: Option<i64>,
    pub historical_delta: Option<i64>,
    pub dominant_category: StorageCategory,
    pub children: Vec<DirNode>,
    pub direct_files: Vec<FileEntry>,
}

impl DirNode {
    pub fn new(name: String, path: PathBuf) -> Self {
        Self {
            name,
            path,
            logical_size: 0,
            allocated_size: 0,
            file_count: 0,
            dir_count: 0,
            modified_at: None,
            historical_delta: None,
            dominant_category: StorageCategory::Other,
            children: Vec::new(),
            direct_files: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScanErrorKind {
    PermissionDenied,
    SymlinkLoop,
    NotFound,
    Io,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanErrorRecord {
    pub path: PathBuf,
    pub kind: ScanErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DevProjectKind {
    Rust,
    JavaScript,
    Python,
    Go,
    DotNet,
    JavaMaven,
    Gradle,
    FlutterDart,
    Php,
    Ruby,
    Swift,
    CMake,
    GameEngine,
    Git,
    PackageCache,
    IdeCache,
    Docker,
}

impl DevProjectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::JavaScript => "JavaScript / TypeScript",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::DotNet => "C# / .NET",
            Self::JavaMaven => "Java / Maven",
            Self::Gradle => "Gradle / Android",
            Self::FlutterDart => "Flutter / Dart",
            Self::Php => "PHP / Composer",
            Self::Ruby => "Ruby",
            Self::Swift => "Swift",
            Self::CMake => "CMake / C++",
            Self::GameEngine => "Unity / Unreal",
            Self::Git => "Git Repository",
            Self::PackageCache => "Package Cache",
            Self::IdeCache => "IDE Cache",
            Self::Docker => "Docker",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevArtifact {
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub regenerable: bool,
    pub caution_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevProject {
    pub name: String,
    pub root_path: PathBuf,
    pub kind: DevProjectKind,
    pub source_bytes: u64,
    pub artifact_bytes: u64,
    pub artifacts: Vec<DevArtifact>,
}

impl DevProject {
    pub fn total_bytes(&self) -> u64 {
        self.source_bytes.saturating_add(self.artifact_bytes)
    }

    pub fn artifact_ratio(&self) -> f64 {
        let total = self.total_bytes();
        if total == 0 {
            0.0
        } else {
            self.artifact_bytes as f64 / total as f64
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateCopy {
    pub path: PathBuf,
    pub modified_at: Option<i64>,
    pub is_hardlink_peer: bool,
    pub selected_for_removal: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub hash_blake3: String,
    pub file_size: u64,
    pub copies: Vec<DuplicateCopy>,
    pub hardlink_count: usize,
}

impl DuplicateGroup {
    /// Recoverable bytes assume at least one independent copy is always preserved.
    pub fn recoverable_bytes(&self) -> u64 {
        let independent_copies = self.copies.iter().filter(|c| !c.is_hardlink_peer).count();
        if independent_copies <= 1 {
            0
        } else {
            self.file_size
                .saturating_mul((independent_copies - 1) as u64)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppDiscoverySource {
    WindowsRegistry,
    LinuxPackageManager,
    MacOSApplicationBundle,
    Unknown,
}

impl AppDiscoverySource {
    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsRegistry => "Windows Registry",
            Self::LinuxPackageManager => "Package Manager",
            Self::MacOSApplicationBundle => "macOS Bundle",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<PathBuf>,
    pub declared_size_bytes: Option<u64>,
    pub measured_size_bytes: Option<u64>,
    pub cache_size_bytes: Option<u64>,
    pub associated_paths: Vec<PathBuf>,
    pub uninstall_command: Option<String>,
    pub source: AppDiscoverySource,
    pub historical_delta: Option<i64>,
}

impl InstalledApp {
    pub fn best_size_bytes(&self) -> u64 {
        self.measured_size_bytes
            .or(self.declared_size_bytes)
            .unwrap_or(0)
    }

    pub fn size_is_measured(&self) -> bool {
        self.measured_size_bytes.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CleanupCategory {
    TempFiles,
    RegenerableCaches,
    OldBuilds,
    DownloadedInstallers,
    DuplicateFiles,
    OldDownloads,
    AppLogs,
    LargeUnusedFiles,
}

impl CleanupCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::TempFiles => "Temporary Files",
            Self::RegenerableCaches => "Regenerable Caches",
            Self::OldBuilds => "Build Artifacts",
            Self::DownloadedInstallers => "Downloaded Installers",
            Self::DuplicateFiles => "Duplicate Files",
            Self::OldDownloads => "Old Downloads",
            Self::AppLogs => "Application Logs",
            Self::LargeUnusedFiles => "Large Unused Files",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RiskLevel {
    LowRisk,
    ReviewRequired,
    Protected,
}

impl RiskLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::LowRisk => "Low Risk",
            Self::ReviewRequired => "Review Required",
            Self::Protected => "Protected",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupCandidate {
    pub id: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub category: CleanupCategory,
    pub risk: RiskLevel,
    pub evidence: String,
    pub modified_at: Option<i64>,
    pub is_dir: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CleanupActionMode {
    Trash,
    Permanent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupEventRecord {
    pub timestamp: i64,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub mode: CleanupActionMode,
    pub success: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub scanned_files: u64,
    pub scanned_dirs: u64,
    pub scanned_bytes: u64,
    pub error_count: u64,
    pub current_path: PathBuf,
    pub paused: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupProgress {
    pub processed: usize,
    pub total: usize,
    pub succeeded: usize,
    pub skipped: usize,
    pub freed_bytes: u64,
    pub current_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub session_id: i64,
    pub volume_id: String,
    pub root_path: PathBuf,
    pub started_at: i64,
    pub finished_at: i64,
    pub scanned_logical_bytes: u64,
    pub scanned_allocated_bytes: u64,
    pub os_total_bytes: u64,
    pub os_used_bytes: u64,
    pub os_available_bytes: u64,
    pub unaccounted_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub error_count: u64,
    pub categories: CategoryBreakdown,
    pub root_tree: DirNode,
    pub top_directories: Vec<(PathBuf, u64)>,
    pub top_files: Vec<FileEntry>,
    pub dev_projects: Vec<DevProject>,
    pub errors: Vec<ScanErrorRecord>,
    pub was_cancelled: bool,
    /// Total bytes bucketed by file size: [<10KB, 10-100KB, 100KB-1MB, 1-10MB, 10-100MB, >100MB].
    #[serde(default)]
    pub size_bucket_bytes: [u64; 6],
    /// Total bytes bucketed by file modification age: [<7d, 7-30d, 30-90d, 90d-1y, >1y].
    #[serde(default)]
    pub age_bucket_bytes: [u64; 5],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedTarget {
    pub id: i64,
    pub kind: String,
    pub target_key: String,
    pub label: String,
    pub created_at: i64,
}

/// Real-time OS memory telemetry (RAM, Swap, and current Craft Space RSS footprint).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemMemoryInfo {
    pub total_ram_bytes: u64,
    pub used_ram_bytes: u64,
    pub available_ram_bytes: u64,
    pub total_swap_bytes: u64,
    pub used_swap_bytes: u64,
    pub app_rss_bytes: Option<u64>,
}

impl SystemMemoryInfo {
    pub fn ram_usage_ratio(&self) -> f64 {
        if self.total_ram_bytes == 0 {
            0.0
        } else {
            self.used_ram_bytes as f64 / self.total_ram_bytes as f64
        }
    }
}
