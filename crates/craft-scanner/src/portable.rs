use crate::backend::{ScanBackend, ScanControl, ScanRequest};
use crate::dev_detector;
use chrono::Utc;
use craft_core::classifier::classify_file;
use craft_core::error::{CraftError, CraftResult};
use craft_core::model::{
    CategoryBreakdown, DirNode, FileEntry, ScanErrorKind, ScanErrorRecord, ScanProgress,
    ScanResult, StorageCategory,
};
use craft_platform::fs_meta::{self, FileIdentity};
use crossbeam_channel::Sender;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

const MAX_RECORDED_ERRORS: usize = 500;
const TOP_FILES_LIMIT: usize = 200;
const TOP_DIRS_LIMIT: usize = 200;

/// Portable parallel filesystem scanner with controlled concurrency, hard-link
/// deduplication, symlink loop protection, mount-point boundaries, and cancellation.
#[derive(Debug, Default)]
pub struct PortableScanner;

struct SharedCounters<'a> {
    files: AtomicU64,
    dirs: AtomicU64,
    bytes: AtomicU64,
    errors: AtomicU64,
    seen_hardlinks: Mutex<HashSet<FileIdentity>>,
    recorded_errors: Mutex<Vec<ScanErrorRecord>>,
    progress_tx: Option<&'a Sender<ScanProgress>>,
}

impl<'a> SharedCounters<'a> {
    fn new(progress_tx: Option<&'a Sender<ScanProgress>>) -> Self {
        Self {
            files: AtomicU64::new(0),
            dirs: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            seen_hardlinks: Mutex::new(HashSet::new()),
            recorded_errors: Mutex::new(Vec::new()),
            progress_tx,
        }
    }

    fn record_error(&self, path: PathBuf, kind: ScanErrorKind, message: String) {
        self.errors.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut list) = self.recorded_errors.lock()
            && list.len() < MAX_RECORDED_ERRORS
        {
            list.push(ScanErrorRecord {
                path,
                kind,
                message,
            });
        }
    }

    fn maybe_emit_progress(&self, current_path: &Path, paused: bool) {
        let Some(tx) = self.progress_tx else {
            return;
        };
        let dirs = self.dirs.load(Ordering::Relaxed);
        let files = self.files.load(Ordering::Relaxed);
        if (dirs + files).is_multiple_of(250) {
            let _ = tx.try_send(ScanProgress {
                scanned_files: files,
                scanned_dirs: dirs,
                scanned_bytes: self.bytes.load(Ordering::Relaxed),
                error_count: self.errors.load(Ordering::Relaxed),
                current_path: current_path.to_path_buf(),
                paused,
            });
        }
    }
}

struct SubtreeOutput {
    node: DirNode,
    categories: CategoryBreakdown,
    top_files: Vec<FileEntry>,
    size_buckets: [u64; 6],
    age_buckets: [u64; 5],
}

impl ScanBackend for PortableScanner {
    fn name(&self) -> &'static str {
        "PortableScanner"
    }

    fn scan(
        &self,
        request: &ScanRequest,
        control: &ScanControl,
        progress_tx: Option<&Sender<ScanProgress>>,
    ) -> CraftResult<ScanResult> {
        let started_at = Utc::now().timestamp();
        let root_meta = fs::symlink_metadata(&request.root_path)?;
        let root_dev = fs_meta::device_id(&root_meta);

        let exclusions: Vec<PathBuf> = request
            .exclusions
            .iter()
            .map(|p| normalize_path(p))
            .collect();

        let counters = SharedCounters::new(progress_tx);
        let threads = request.max_threads.clamp(1, 16);

        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .map_err(|e| CraftError::Io(std::io::Error::other(e.to_string())))?;

        let mut output = pool.install(|| {
            scan_dir_recursive(
                &request.root_path,
                root_dev,
                request,
                &exclusions,
                control,
                &counters,
                started_at,
                0,
            )
        });

        let finished_at = Utc::now().timestamp();
        let was_cancelled = control.is_cancelled();

        let scanned_logical = output.node.logical_size;
        let scanned_allocated = output.node.allocated_size;

        // Explicitly account for the gap between OS-reported used bytes and scanned bytes.
        let unaccounted_bytes = if request.is_volume_root && request.os_used_bytes > 0 {
            request.os_used_bytes.saturating_sub(scanned_allocated)
        } else {
            0
        };
        if unaccounted_bytes > 0 {
            output
                .categories
                .add(StorageCategory::Unaccounted, unaccounted_bytes);
        }

        // Collect top directories for historical snapshot diffing.
        let mut top_directories = Vec::new();
        collect_directories(&output.node, &mut top_directories, 0, 4);
        top_directories.sort_by_key(|b| std::cmp::Reverse(b.1));
        top_directories.truncate(TOP_DIRS_LIMIT);

        output
            .top_files
            .sort_by_key(|b| std::cmp::Reverse(b.logical_size));
        output.top_files.truncate(TOP_FILES_LIMIT);

        let dev_projects = dev_detector::detect_dev_projects(&output.node);
        let errors = counters.recorded_errors.into_inner().unwrap_or_default();

        if let Some(tx) = progress_tx {
            let _ = tx.try_send(ScanProgress {
                scanned_files: counters.files.load(Ordering::Relaxed),
                scanned_dirs: counters.dirs.load(Ordering::Relaxed),
                scanned_bytes: scanned_logical,
                error_count: counters.errors.load(Ordering::Relaxed),
                current_path: request.root_path.clone(),
                paused: false,
            });
        }

        Ok(ScanResult {
            session_id: 0,
            volume_id: request.volume_id.clone(),
            root_path: request.root_path.clone(),
            started_at,
            finished_at,
            scanned_logical_bytes: scanned_logical,
            scanned_allocated_bytes: scanned_allocated,
            os_total_bytes: request.os_total_bytes,
            os_used_bytes: request.os_used_bytes,
            os_available_bytes: request.os_available_bytes,
            unaccounted_bytes,
            file_count: counters.files.load(Ordering::Relaxed),
            dir_count: counters.dirs.load(Ordering::Relaxed),
            error_count: counters.errors.load(Ordering::Relaxed),
            categories: output.categories,
            root_tree: output.node,
            top_directories,
            top_files: output.top_files,
            dev_projects,
            errors,
            was_cancelled,
            size_bucket_bytes: output.size_buckets,
            age_bucket_bytes: output.age_buckets,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_dir_recursive(
    dir_path: &Path,
    root_dev: Option<u64>,
    request: &ScanRequest,
    exclusions: &[PathBuf],
    control: &ScanControl,
    counters: &SharedCounters<'_>,
    now_ts: i64,
    depth: usize,
) -> SubtreeOutput {
    let name = dir_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| dir_path.to_string_lossy().to_string());

    let mut node = DirNode::new(name, dir_path.to_path_buf());
    let mut categories = CategoryBreakdown::default();
    let mut top_files = Vec::new();
    let mut size_buckets = [0u64; 6];
    let mut age_buckets = [0u64; 5];

    if control.wait_if_paused() {
        return SubtreeOutput {
            node,
            categories,
            top_files,
            size_buckets,
            age_buckets,
        };
    }

    counters.dirs.fetch_add(1, Ordering::Relaxed);
    counters.maybe_emit_progress(dir_path, control.is_paused());

    if let Ok(meta) = fs::symlink_metadata(dir_path) {
        node.modified_at = modified_timestamp(&meta);
    }

    let read_dir = match fs::read_dir(dir_path) {
        Ok(rd) => rd,
        Err(err) => {
            counters.record_error(
                dir_path.to_path_buf(),
                classify_io_err(&err),
                err.to_string(),
            );
            return SubtreeOutput {
                node,
                categories,
                top_files,
                size_buckets,
                age_buckets,
            };
        }
    };

    let mut subdirs = Vec::new();
    let mut cat_tally: BTreeMap<StorageCategory, u64> = BTreeMap::new();

    for entry_res in read_dir {
        if control.is_cancelled() {
            break;
        }
        let entry = match entry_res {
            Ok(e) => e,
            Err(err) => {
                counters.record_error(
                    dir_path.to_path_buf(),
                    classify_io_err(&err),
                    err.to_string(),
                );
                continue;
            }
        };

        let path = entry.path();
        if is_excluded(&path, exclusions) {
            continue;
        }

        // Use DirEntry::file_type() first: on Windows this reuses FindNextFileW data
        // without an extra syscall, and it never follows symlinks.
        let ftype = match entry.file_type() {
            Ok(ft) => ft,
            Err(err) => {
                counters.record_error(path, classify_io_err(&err), err.to_string());
                continue;
            }
        };

        if ftype.is_symlink() {
            // Do not follow symlinks; avoids cycles and cross-tree double counting.
            continue;
        }

        if ftype.is_dir() {
            if !request.cross_mount_points
                && root_dev.is_some()
                && let Ok(meta) = fs::symlink_metadata(&path)
                && let (Some(rdev), Some(cdev)) = (root_dev, fs_meta::device_id(&meta))
                && rdev != cdev
            {
                continue;
            }
            subdirs.push(path);
        } else if ftype.is_file() {
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(err) => {
                    counters.record_error(path, classify_io_err(&err), err.to_string());
                    continue;
                }
            };
            // Deduplicate hard links on platforms that expose file identity.
            if let Some(id) = fs_meta::file_identity(&meta)
                && let Ok(mut seen) = counters.seen_hardlinks.lock()
                && !seen.insert(id)
            {
                continue;
            }

            let logical = meta.len();
            let (allocated, _) = fs_meta::allocated_size(&meta);
            let classify_target = if request.is_volume_root {
                path.as_path()
            } else {
                path.strip_prefix(&request.root_path)
                    .unwrap_or(path.as_path())
            };
            let category = classify_file(classify_target);

            counters.files.fetch_add(1, Ordering::Relaxed);
            counters.bytes.fetch_add(logical, Ordering::Relaxed);

            node.logical_size = node.logical_size.saturating_add(logical);
            node.allocated_size = node.allocated_size.saturating_add(allocated);
            node.file_count += 1;
            categories.add(category, logical);
            *cat_tally.entry(category).or_insert(0) += logical;

            let sb = size_bucket_index(logical);
            size_buckets[sb] = size_buckets[sb].saturating_add(logical);
            if let Some(mtime) = modified_timestamp(&meta) {
                let ab = age_bucket_index(now_ts.saturating_sub(mtime));
                age_buckets[ab] = age_buckets[ab].saturating_add(logical);
            }

            let needs_direct = node.direct_files.len() < request.max_direct_files_per_dir
                || node.direct_files.iter().any(|f| logical > f.logical_size);
            let needs_top = logical >= 1_000_000 || top_files.len() < 32;

            if needs_direct || needs_top {
                let modified_at = modified_timestamp(&meta);
                let file_name = entry.file_name().to_string_lossy().to_string();
                let file_entry = FileEntry {
                    name: file_name,
                    path,
                    logical_size: logical,
                    allocated_size: Some(allocated),
                    modified_at,
                    category,
                    file_id: None,
                };

                if needs_top && needs_direct {
                    top_files.push(file_entry.clone());
                    insert_direct_file(
                        &mut node.direct_files,
                        file_entry,
                        request.max_direct_files_per_dir,
                    );
                } else if needs_top {
                    top_files.push(file_entry);
                } else {
                    insert_direct_file(
                        &mut node.direct_files,
                        file_entry,
                        request.max_direct_files_per_dir,
                    );
                }
            }
        }
    }

    // Parallelize subdirectories down to depth 5 to saturate fast NVMe/SSD I/O.
    let child_outputs: Vec<SubtreeOutput> = if depth < 5 && subdirs.len() > 1 {
        subdirs
            .par_iter()
            .map(|sub| {
                scan_dir_recursive(
                    sub,
                    root_dev,
                    request,
                    exclusions,
                    control,
                    counters,
                    now_ts,
                    depth + 1,
                )
            })
            .collect()
    } else {
        subdirs
            .iter()
            .map(|sub| {
                scan_dir_recursive(
                    sub,
                    root_dev,
                    request,
                    exclusions,
                    control,
                    counters,
                    now_ts,
                    depth + 1,
                )
            })
            .collect()
    };

    for child in child_outputs {
        node.logical_size = node.logical_size.saturating_add(child.node.logical_size);
        node.allocated_size = node
            .allocated_size
            .saturating_add(child.node.allocated_size);
        node.file_count += child.node.file_count;
        node.dir_count += 1 + child.node.dir_count;

        for (cat, bytes) in child.categories.bytes {
            categories.add(cat, bytes);
            *cat_tally.entry(cat).or_insert(0) += bytes;
        }
        for (dst, src) in size_buckets.iter_mut().zip(child.size_buckets) {
            *dst = dst.saturating_add(src);
        }
        for (dst, src) in age_buckets.iter_mut().zip(child.age_buckets) {
            *dst = dst.saturating_add(src);
        }
        top_files.extend(child.top_files);
        node.children.push(child.node);
    }

    node.children
        .sort_by_key(|b| std::cmp::Reverse(b.logical_size));
    node.direct_files
        .sort_by_key(|b| std::cmp::Reverse(b.logical_size));

    if let Some((dom, _)) = cat_tally.into_iter().max_by_key(|(_, v)| *v) {
        node.dominant_category = dom;
    }

    if top_files.len() > TOP_FILES_LIMIT * 2 {
        top_files.sort_by_key(|b| std::cmp::Reverse(b.logical_size));
        top_files.truncate(TOP_FILES_LIMIT);
    }

    SubtreeOutput {
        node,
        categories,
        top_files,
        size_buckets,
        age_buckets,
    }
}

fn size_bucket_index(bytes: u64) -> usize {
    if bytes < 10_000 {
        0
    } else if bytes < 100_000 {
        1
    } else if bytes < 1_000_000 {
        2
    } else if bytes < 10_000_000 {
        3
    } else if bytes < 100_000_000 {
        4
    } else {
        5
    }
}

fn age_bucket_index(age_secs: i64) -> usize {
    const DAY: i64 = 86_400;
    if age_secs < 7 * DAY {
        0
    } else if age_secs < 30 * DAY {
        1
    } else if age_secs < 90 * DAY {
        2
    } else if age_secs < 365 * DAY {
        3
    } else {
        4
    }
}

fn insert_direct_file(direct_files: &mut Vec<FileEntry>, entry: FileEntry, limit: usize) {
    if direct_files.len() < limit {
        direct_files.push(entry);
    } else if let Some(min_idx) = direct_files
        .iter()
        .enumerate()
        .min_by_key(|(_, f)| f.logical_size)
        .map(|(i, _)| i)
        && entry.logical_size > direct_files[min_idx].logical_size
    {
        direct_files[min_idx] = entry;
    }
}

fn collect_directories(
    node: &DirNode,
    out: &mut Vec<(PathBuf, u64)>,
    depth: usize,
    max_depth: usize,
) {
    if depth > 0 && node.logical_size > 0 {
        out.push((node.path.clone(), node.logical_size));
    }
    if depth >= max_depth {
        return;
    }
    for child in &node.children {
        collect_directories(child, out, depth + 1, max_depth);
    }
}

fn modified_timestamp(meta: &fs::Metadata) -> Option<i64> {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
}

fn classify_io_err(err: &std::io::Error) -> ScanErrorKind {
    match err.kind() {
        ErrorKind::PermissionDenied => ScanErrorKind::PermissionDenied,
        ErrorKind::NotFound => ScanErrorKind::NotFound,
        _ => ScanErrorKind::Io,
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    PathBuf::from(
        path.to_string_lossy()
            .to_ascii_lowercase()
            .replace('\\', "/"),
    )
}

fn is_excluded(path: &Path, exclusions: &[PathBuf]) -> bool {
    if exclusions.is_empty() {
        return false;
    }
    let norm = normalize_path(path);
    exclusions.iter().any(|ex| norm.starts_with(ex))
}
