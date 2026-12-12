use craft_core::error::CraftResult;
use craft_core::model::{ScanProgress, ScanResult};
use crossbeam_channel::Sender;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ScanRequest {
    pub volume_id: String,
    pub root_path: PathBuf,
    pub os_total_bytes: u64,
    pub os_used_bytes: u64,
    pub os_available_bytes: u64,
    pub is_volume_root: bool,
    pub exclusions: Vec<PathBuf>,
    pub cross_mount_points: bool,
    pub max_threads: usize,
    pub max_direct_files_per_dir: usize,
}

impl ScanRequest {
    pub fn for_folder(path: PathBuf) -> Self {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 8))
            .unwrap_or(4);
        Self {
            volume_id: path.to_string_lossy().to_string(),
            root_path: path,
            os_total_bytes: 0,
            os_used_bytes: 0,
            os_available_bytes: 0,
            is_volume_root: false,
            exclusions: Vec::new(),
            cross_mount_points: false,
            max_threads: threads,
            max_direct_files_per_dir: 128,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScanControl {
    cancelled: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
}

impl ScanControl {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// Blocks briefly while paused, waking immediately on resume or cancellation.
    pub fn wait_if_paused(&self) -> bool {
        while self.is_paused() {
            if self.is_cancelled() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        self.is_cancelled()
    }
}

/// Pluggable scanner interface allowing future OS-specific backends (NTFS MFT/USN, FSEvents, etc.).
pub trait ScanBackend: Send + Sync {
    fn name(&self) -> &'static str;

    fn scan(
        &self,
        request: &ScanRequest,
        control: &ScanControl,
        progress_tx: Option<&Sender<ScanProgress>>,
    ) -> CraftResult<ScanResult>;
}
