use craft_core::error::{CraftError, CraftResult};
use crossbeam_channel::Sender;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};

/// Lightweight filesystem change observer backed by `notify`.
pub struct DirectoryWatcher {
    _watcher: RecommendedWatcher,
}

impl DirectoryWatcher {
    pub fn start(path: &Path, tx: Sender<PathBuf>) -> CraftResult<Self> {
        let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(event) = res {
                for p in event.paths {
                    let _ = tx.try_send(p);
                }
            }
        })
        .map_err(|e| CraftError::Io(std::io::Error::other(e.to_string())))?;

        watcher
            .watch(path, RecursiveMode::NonRecursive)
            .map_err(|e| CraftError::Io(std::io::Error::other(e.to_string())))?;

        Ok(Self { _watcher: watcher })
    }
}
