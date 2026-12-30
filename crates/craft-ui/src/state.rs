use craft_cleanup::CleanupPreview;
use craft_core::config::AppConfig;
use craft_core::model::{
    CleanupActionMode, CleanupCandidate, CleanupEventRecord, CleanupProgress, DuplicateGroup,
    InstalledApp, RiskLevel, ScanProgress, ScanResult, StorageCategory, SystemMemoryInfo,
    TrackedTarget, VolumeInfo,
};
use craft_history::{HistoryRange, SnapshotDiff};
use craft_platform::integration::SystemIntegrationStatus;
use craft_platform::updates::AvailableUpdate;
use craft_stats::StorageAnalytics;
use craft_storage::SnapshotSummary;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    Overview,
    Disks,
    Explorer,
    History,
    Applications,
    Development,
    Duplicates,
    Cleanup,
    Settings,
}

impl NavSection {
    pub const ALL: [NavSection; 9] = [
        NavSection::Overview,
        NavSection::Disks,
        NavSection::Explorer,
        NavSection::History,
        NavSection::Applications,
        NavSection::Development,
        NavSection::Duplicates,
        NavSection::Cleanup,
        NavSection::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Disks => "Disks",
            Self::Explorer => "Explorer",
            Self::History => "History",
            Self::Applications => "Applications",
            Self::Development => "Development",
            Self::Duplicates => "Duplicates",
            Self::Cleanup => "Cleanup",
            Self::Settings => "Settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerMode {
    TreeView,
    Treemap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerSort {
    SizeDesc,
    NameAsc,
    FilesDesc,
    ModifiedDesc,
}

/// Cached Explorer row (avoids rebuilding & sorting rows every frame).
#[derive(Debug, Clone)]
pub struct ExplorerRow {
    pub name: String,
    pub path: PathBuf,
    pub logical_size: u64,
    pub allocated_size: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub modified_at: Option<i64>,
    pub historical_delta: Option<i64>,
    pub category: StorageCategory,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerCacheKey {
    pub generation: u64,
    pub path: Vec<String>,
    pub search: String,
    pub sort: ExplorerSort,
    pub category: Option<StorageCategory>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupFilterKey {
    pub generation: u64,
    pub candidate_len: usize,
    pub risk: Option<RiskLevel>,
    pub category: Option<craft_core::model::CleanupCategory>,
    pub search: String,
}

/// Actions emitted by the pure UI layer to be executed asynchronously by `craft-app`.
#[derive(Debug, Clone)]
pub enum UiAction {
    RefreshVolumes,
    RefreshMemory,
    ScanVolume(String),
    ScanFolder(PathBuf),
    PauseScan(bool),
    CancelScan,
    RefreshHistory {
        volume_id: String,
        range: HistoryRange,
    },
    CompareSnapshots {
        older_id: i64,
        newer_id: i64,
    },
    RefreshApps,
    LaunchUninstaller(InstalledApp),
    RefreshDocker,
    RunDuplicateScan(PathBuf),
    ExecuteCleanup {
        preview: CleanupPreview,
    },
    CancelCleanup,
    OpenSystemTrash,
    ExportReport(PathBuf),
    RevealInFileManager(PathBuf),
    TrackTarget {
        kind: String,
        target_key: String,
        label: String,
    },
    UntrackTarget(i64),
    LoadTrackedSeries(TrackedTarget),
    SaveConfig(AppConfig),
    ClearAllHistory,
    CheckForUpdates,
    InstallUpdate(AvailableUpdate),
    SetContextMenu(bool),
    SetStartup(bool),
    CreateDesktopShortcut,
    OpenDataFolder,
    OpenUrl(String),
}

pub struct UiState {
    pub nav: NavSection,
    pub sidebar_collapsed: bool,
    pub config: AppConfig,
    pub logo_texture: Option<egui::TextureHandle>,

    // Volumes & active scan
    pub volumes: Vec<VolumeInfo>,
    pub system_memory: SystemMemoryInfo,
    pub selected_volume_id: Option<String>,
    pub active_scan: Option<ScanResult>,
    pub scanning: bool,
    pub scan_paused: bool,
    pub scan_progress: Option<ScanProgress>,
    pub status_message: String,

    // Explorer state
    pub explorer_mode: ExplorerMode,
    pub explorer_path: Vec<String>,
    pub explorer_search: String,
    pub explorer_sort: ExplorerSort,
    pub explorer_category_filter: Option<StorageCategory>,
    pub selected_detail_path: Option<PathBuf>,

    // History & stats
    pub history_range: HistoryRange,
    pub snapshots: Vec<SnapshotSummary>,
    pub analytics: StorageAnalytics,
    pub growth_24h: Option<i64>,
    pub growth_7d: Option<i64>,
    pub growth_30d: Option<i64>,
    pub compare_older_idx: Option<usize>,
    pub compare_newer_idx: Option<usize>,
    pub snapshot_diff: Option<SnapshotDiff>,
    pub tracked_targets: Vec<TrackedTarget>,
    pub active_tracked_series: Option<(TrackedTarget, Vec<(i64, u64)>)>,

    // Applications
    pub installed_apps: Vec<InstalledApp>,
    pub apps_loading: bool,
    pub apps_search: String,

    // Development
    pub docker_project: Option<craft_core::model::DevProject>,
    pub docker_checked: bool,

    // Duplicates
    pub duplicate_groups: Vec<DuplicateGroup>,
    pub duplicates_scanning: bool,
    pub duplicate_min_kb: u64,

    // Cleanup
    pub cleanup_candidates: Vec<CleanupCandidate>,
    pub cleanup_risk_filter: Option<RiskLevel>,
    pub cleanup_category_filter: Option<craft_core::model::CleanupCategory>,
    pub cleanup_search: String,
    pub cleanup_mode: CleanupActionMode,
    pub cleanup_preview: Option<CleanupPreview>,
    pub cleanup_confirm_permanent: bool,
    pub cleanup_events: Vec<CleanupEventRecord>,
    pub cleaning: bool,
    pub cleaning_label: String,
    pub cleanup_progress: Option<CleanupProgress>,
    pub last_cleanup_banner: Option<(bool, String)>,

    // Overview Category Inspector (clicking "Other", "Applications", etc.)
    pub inspected_category: Option<StorageCategory>,

    // Precomputed Overview & view caches (rebuilt only when inputs change for 60+ FPS)
    pub data_generation: u64,
    pub cached_segments: Vec<(StorageCategory, u64)>,
    pub cached_top_extensions: Vec<(String, u64, StorageCategory)>,
    pub cached_recoverable_bytes: u64,
    pub explorer_cache_key: Option<ExplorerCacheKey>,
    pub cached_explorer_rows: Vec<ExplorerRow>,
    pub cleanup_cache_key: Option<CleanupFilterKey>,
    pub cached_cleanup_indices: Vec<usize>,

    // Settings metadata & confirmations
    pub db_path: Option<PathBuf>,
    pub db_size_bytes: u64,
    pub confirm_clear_history: bool,

    // Self-management: OS integration & auto-updates
    pub integration: SystemIntegrationStatus,
    pub update_checking: bool,
    pub update_installing: bool,
    pub available_update: Option<AvailableUpdate>,
    pub update_status_msg: Option<(bool, String)>,
    pub update_banner_dismissed: bool,

    // Quick Command Palette (Ctrl+K)
    pub command_palette_open: bool,
    pub command_palette_query: String,
}

impl UiState {
    pub fn new(config: AppConfig) -> Self {
        Self {
            nav: NavSection::Overview,
            sidebar_collapsed: false,
            selected_volume_id: config.last_selected_volume.clone(),
            config,
            logo_texture: None,
            volumes: Vec::new(),
            system_memory: SystemMemoryInfo::default(),
            active_scan: None,
            scanning: false,
            scan_paused: false,
            scan_progress: None,
            status_message: "Ready".to_string(),
            explorer_mode: ExplorerMode::TreeView,
            explorer_path: Vec::new(),
            explorer_search: String::new(),
            explorer_sort: ExplorerSort::SizeDesc,
            explorer_category_filter: None,
            selected_detail_path: None,
            history_range: HistoryRange::Days30,
            snapshots: Vec::new(),
            analytics: StorageAnalytics::default(),
            growth_24h: None,
            growth_7d: None,
            growth_30d: None,
            compare_older_idx: None,
            compare_newer_idx: None,
            snapshot_diff: None,
            tracked_targets: Vec::new(),
            active_tracked_series: None,
            installed_apps: Vec::new(),
            apps_loading: false,
            apps_search: String::new(),
            docker_project: None,
            docker_checked: false,
            duplicate_groups: Vec::new(),
            duplicates_scanning: false,
            duplicate_min_kb: 64,
            cleanup_candidates: Vec::new(),
            cleanup_risk_filter: None,
            cleanup_category_filter: None,
            cleanup_search: String::new(),
            cleanup_mode: CleanupActionMode::Trash,
            cleanup_preview: None,
            cleanup_confirm_permanent: false,
            cleanup_events: Vec::new(),
            cleaning: false,
            cleaning_label: String::new(),
            cleanup_progress: None,
            last_cleanup_banner: None,
            inspected_category: None,
            data_generation: 0,
            cached_segments: Vec::new(),
            cached_top_extensions: Vec::new(),
            cached_recoverable_bytes: 0,
            explorer_cache_key: None,
            cached_explorer_rows: Vec::new(),
            cleanup_cache_key: None,
            cached_cleanup_indices: Vec::new(),
            db_path: None,
            db_size_bytes: 0,
            confirm_clear_history: false,
            integration: SystemIntegrationStatus::default(),
            update_checking: false,
            update_installing: false,
            available_update: None,
            update_status_msg: None,
            update_banner_dismissed: false,
            command_palette_open: false,
            command_palette_query: String::new(),
        }
    }

    pub fn selected_volume(&self) -> Option<&VolumeInfo> {
        if let Some(id) = &self.selected_volume_id
            && let Some(v) = self.volumes.iter().find(|v| &v.stable_id == id)
        {
            return Some(v);
        }
        self.volumes.first()
    }

    pub fn potentially_recoverable_bytes(&self) -> u64 {
        self.cached_recoverable_bytes
    }

    /// Recomputes lightweight Overview display caches once after a scan or cleanup completes,
    /// eliminating per-frame sorting, hashing, and tree cloning.
    pub fn recompute_overview_caches(&mut self) {
        self.data_generation = self.data_generation.wrapping_add(1);
        self.explorer_cache_key = None;
        self.cleanup_cache_key = None;
        self.cached_recoverable_bytes = self.cleanup_candidates.iter().map(|c| c.size_bytes).sum();

        if let Some(scan) = &self.active_scan {
            self.cached_segments = scan.categories.sorted_nonzero();

            let mut by_ext: std::collections::BTreeMap<String, (u64, StorageCategory)> =
                std::collections::BTreeMap::new();
            for f in &scan.top_files {
                let ext = f
                    .path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| format!(".{}", s.to_ascii_lowercase()))
                    .unwrap_or_else(|| "(no ext)".to_string());
                let entry = by_ext.entry(ext).or_insert((0, f.category));
                entry.0 = entry.0.saturating_add(f.logical_size);
            }
            let mut ranked: Vec<(String, u64, StorageCategory)> = by_ext
                .into_iter()
                .map(|(ext, (bytes, cat))| (ext, bytes, cat))
                .collect();
            ranked.sort_by_key(|b| std::cmp::Reverse(b.1));
            ranked.truncate(6);
            self.cached_top_extensions = ranked;
        } else {
            self.cached_segments.clear();
            self.cached_top_extensions.clear();
        }
    }
}
