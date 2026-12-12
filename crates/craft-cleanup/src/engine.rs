use crate::rules::{classify_candidate_risk, is_protected_path};
use chrono::Utc;
use craft_core::error::{CraftError, CraftResult};
use craft_core::model::{
    CleanupActionMode, CleanupCandidate, CleanupCategory, CleanupEventRecord, CleanupProgress,
    DirNode, DuplicateGroup, RiskLevel, ScanResult,
};
use crossbeam_channel::Sender;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone)]
pub struct CleanupPreview {
    pub selected_count: usize,
    pub total_bytes: u64,
    pub low_risk_count: usize,
    pub review_required_count: usize,
    pub blocked_protected_count: usize,
    pub mode: CleanupActionMode,
    pub items: Vec<CleanupCandidate>,
}

/// Builds cleanup candidates from a completed scan and optional duplicate groups.
/// Never auto-selects items for deletion; every item starts unselected (`selected: false`).
pub fn build_candidates(scan: &ScanResult, duplicates: &[DuplicateGroup]) -> Vec<CleanupCandidate> {
    let mut candidates = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    // 1. Regenerable developer build artifacts & caches (skipping Docker virtual paths & .git)
    for proj in &scan.dev_projects {
        for art in &proj.artifacts {
            if !art.regenerable || art.size_bytes == 0 {
                continue;
            }
            if art.path.to_string_lossy().starts_with("docker://") {
                continue;
            }
            if !seen.insert(art.path.clone()) {
                continue;
            }
            let category = if art.name.starts_with('.') {
                CleanupCategory::RegenerableCaches
            } else {
                CleanupCategory::OldBuilds
            };
            let risk = classify_candidate_risk(&art.path, category);
            if risk == RiskLevel::Protected {
                continue;
            }
            candidates.push(CleanupCandidate {
                id: format!("dev::{}", art.path.display()),
                path: art.path.clone(),
                size_bytes: art.size_bytes,
                category,
                risk,
                evidence: art
                    .caution_note
                    .clone()
                    .unwrap_or_else(|| format!("Regenerable artifact in {}", proj.name)),
                modified_at: None,
                is_dir: true,
                selected: false,
            });
        }
    }

    // 2. Temp / cache directories discovered in tree
    collect_temp_and_cache_dirs(&scan.root_tree, &mut seen, &mut candidates);

    // 3. Downloaded installers & large log files from top_files
    for file in &scan.top_files {
        if !seen.insert(file.path.clone()) {
            continue;
        }
        let lower = file.name.to_ascii_lowercase();
        let path_lower = file
            .path
            .to_string_lossy()
            .to_ascii_lowercase()
            .replace('\\', "/");

        let cat_and_evidence = if path_lower.contains("/downloads/")
            && (lower.ends_with(".exe")
                || lower.ends_with(".msi")
                || lower.ends_with(".dmg")
                || lower.ends_with(".pkg")
                || lower.ends_with(".deb")
                || lower.ends_with(".iso"))
        {
            Some((
                CleanupCategory::DownloadedInstallers,
                "Installer package inside Downloads folder.".to_string(),
            ))
        } else if lower.ends_with(".log") || lower.ends_with(".dmp") || lower.ends_with(".tmp") {
            Some((
                CleanupCategory::AppLogs,
                "Log, crash dump, or temporary file.".to_string(),
            ))
        } else {
            None
        };

        if let Some((category, evidence)) = cat_and_evidence {
            let risk = classify_candidate_risk(&file.path, category);
            if risk == RiskLevel::Protected {
                continue;
            }
            candidates.push(CleanupCandidate {
                id: format!("file::{}", file.path.display()),
                path: file.path.clone(),
                size_bytes: file.logical_size,
                category,
                risk,
                evidence,
                modified_at: file.modified_at,
                is_dir: false,
                selected: false,
            });
        }
    }

    // 4. Duplicate copies (always preserving index 0)
    for group in duplicates {
        for copy in group.copies.iter().skip(1) {
            if copy.is_hardlink_peer || !seen.insert(copy.path.clone()) {
                continue;
            }
            let risk = classify_candidate_risk(&copy.path, CleanupCategory::DuplicateFiles);
            if risk == RiskLevel::Protected {
                continue;
            }
            candidates.push(CleanupCandidate {
                id: format!("dup::{}", copy.path.display()),
                path: copy.path.clone(),
                size_bytes: group.file_size,
                category: CleanupCategory::DuplicateFiles,
                risk,
                evidence: format!(
                    "Exact BLAKE3 duplicate ({} copies; oldest copy preserved).",
                    group.copies.len()
                ),
                modified_at: copy.modified_at,
                is_dir: false,
                selected: false,
            });
        }
    }

    // 5. Hierarchical deduplication: drop any candidate whose ancestor directory is ALREADY
    // a candidate (prevents double-counting recoverable bytes and avoids redundant NotFound errors).
    candidates = deduplicate_nested_candidates(candidates);

    candidates.sort_by_key(|b| std::cmp::Reverse(b.size_bytes));
    candidates
}

/// Minimum directory size (64 KiB) for generic temp/cache folders to avoid flooding
/// Cleanup with thousands of 2 KiB `__pycache__` directories that contribute <0.01% of space.
const MIN_GENERIC_CACHE_DIR_BYTES: u64 = 64 * 1024;

fn collect_temp_and_cache_dirs(
    node: &DirNode,
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<CleanupCandidate>,
) {
    let lower = node.name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "temp"
            | "tmp"
            | "cache"
            | "caches"
            | "code cache"
            | "gpucache"
            | "dxcache"
            | "glcache"
            | "shadercache"
            | "shader cache"
            | "grshadercache"
            | "dawncache"
            | "webcache"
            | "inetcache"
            | "crashdumps"
            | "__pycache__"
    ) && node.logical_size >= MIN_GENERIC_CACHE_DIR_BYTES
        && !is_protected_path(&node.path)
        && seen.insert(node.path.clone())
    {
        let category = if lower == "temp" || lower == "tmp" || lower == "crashdumps" {
            CleanupCategory::TempFiles
        } else {
            CleanupCategory::RegenerableCaches
        };
        let risk = classify_candidate_risk(&node.path, category);
        if risk != RiskLevel::Protected {
            out.push(CleanupCandidate {
                id: format!("dir::{}", node.path.display()),
                path: node.path.clone(),
                size_bytes: node.logical_size,
                category,
                risk,
                evidence: format!(
                    "Detected {} directory ({} files).",
                    node.name, node.file_count
                ),
                modified_at: node.modified_at,
                is_dir: true,
                selected: false,
            });
        }
        return;
    }

    for child in &node.children {
        collect_temp_and_cache_dirs(child, seen, out);
    }
}

fn deduplicate_nested_candidates(mut candidates: Vec<CleanupCandidate>) -> Vec<CleanupCandidate> {
    // Sort shortest paths first so parent directories are accepted before their descendants.
    candidates.sort_by_key(|c| c.path.as_os_str().len());
    let mut accepted_dirs: Vec<PathBuf> = Vec::new();
    let mut kept = Vec::with_capacity(candidates.len());

    for cand in candidates {
        let covered_by_parent = accepted_dirs
            .iter()
            .any(|dir| cand.path != *dir && cand.path.starts_with(dir));
        if covered_by_parent {
            continue;
        }
        if cand.is_dir {
            accepted_dirs.push(cand.path.clone());
        }
        kept.push(cand);
    }
    kept
}

/// Builds a transparent preview of all currently selected candidates prior to confirmation.
pub fn preview_cleanup(candidates: &[CleanupCandidate], mode: CleanupActionMode) -> CleanupPreview {
    let mut items = Vec::new();
    let mut total_bytes = 0u64;
    let mut low_risk_count = 0usize;
    let mut review_required_count = 0usize;
    let mut blocked_protected_count = 0usize;

    for c in candidates.iter().filter(|c| c.selected) {
        if c.risk == RiskLevel::Protected || is_protected_path(&c.path) {
            blocked_protected_count += 1;
            continue;
        }
        match c.risk {
            RiskLevel::LowRisk => low_risk_count += 1,
            RiskLevel::ReviewRequired => review_required_count += 1,
            RiskLevel::Protected => {
                blocked_protected_count += 1;
                continue;
            }
        }
        total_bytes = total_bytes.saturating_add(c.size_bytes);
        items.push(c.clone());
    }

    CleanupPreview {
        selected_count: items.len(),
        total_bytes,
        low_risk_count,
        review_required_count,
        blocked_protected_count,
        mode,
        items,
    }
}

/// Executes a previously previewed cleanup plan after re-validating every target's
/// safety, existence, symlink status, and file/directory type immediately prior to removal.
pub fn execute_cleanup(
    preview: &CleanupPreview,
    allow_permanent_delete: bool,
) -> CraftResult<Vec<CleanupEventRecord>> {
    execute_cleanup_with_progress(preview, allow_permanent_delete, None, None)
}

/// Executes cleanup while streaming live progress updates and supporting cooperative cancellation.
pub fn execute_cleanup_with_progress(
    preview: &CleanupPreview,
    allow_permanent_delete: bool,
    cancel_flag: Option<&Arc<AtomicBool>>,
    progress_tx: Option<&Sender<CleanupProgress>>,
) -> CraftResult<Vec<CleanupEventRecord>> {
    if preview.mode == CleanupActionMode::Permanent && !allow_permanent_delete {
        return Err(CraftError::SafetyViolation(
            "Permanent deletion is disabled by default; enable it explicitly in Settings and confirm."
                .to_string(),
        ));
    }

    let total = preview.items.len();
    let mut events = Vec::with_capacity(total);
    let now = Utc::now().timestamp();
    let mut succeeded = 0usize;
    let mut skipped = 0usize;
    let mut freed_bytes = 0u64;
    let mut processed = 0usize;

    // Trash mode: batch consecutive standalone files (fast COM call), but process
    // directories individually so huge folders (Temp, node_modules, caches) stream
    // live progress, respect cancellation, and never stall a 25-dir batch.
    if preview.mode == CleanupActionMode::Trash {
        const FILE_BATCH_SIZE: usize = 25;
        let mut idx = 0usize;

        while idx < preview.items.len() {
            if is_cancelled(cancel_flag) {
                break;
            }

            let item = &preview.items[idx];
            if item.is_dir {
                emit_progress(
                    progress_tx,
                    processed,
                    total,
                    succeeded,
                    skipped,
                    freed_bytes,
                    item.path.clone(),
                );

                match revalidate_target(item) {
                    Ok(clean_path) => {
                        let outcome = trash_directory_with_fallback(
                            &clean_path,
                            item.size_bytes,
                            cancel_flag,
                            progress_tx,
                            processed,
                            total,
                            succeeded,
                            skipped,
                            freed_bytes,
                        );
                        processed += 1;
                        match outcome {
                            Ok((actual_bytes, detail)) => {
                                succeeded += 1;
                                freed_bytes = freed_bytes.saturating_add(actual_bytes);
                                events.push(CleanupEventRecord {
                                    timestamp: now,
                                    path: item.path.clone(),
                                    size_bytes: actual_bytes,
                                    mode: preview.mode,
                                    success: true,
                                    detail,
                                });
                            }
                            Err(err) => {
                                skipped += 1;
                                events.push(CleanupEventRecord {
                                    timestamp: now,
                                    path: item.path.clone(),
                                    size_bytes: 0,
                                    mode: preview.mode,
                                    success: false,
                                    detail: err,
                                });
                            }
                        }
                    }
                    Err(reason) => {
                        skipped += 1;
                        processed += 1;
                        events.push(CleanupEventRecord {
                            timestamp: now,
                            path: item.path.clone(),
                            size_bytes: 0,
                            mode: preview.mode,
                            success: false,
                            detail: reason,
                        });
                    }
                }
                idx += 1;
                continue;
            }

            // Collect a batch of consecutive standalone files.
            let batch_start = idx;
            while idx < preview.items.len()
                && !preview.items[idx].is_dir
                && idx - batch_start < FILE_BATCH_SIZE
            {
                idx += 1;
            }
            let chunk = &preview.items[batch_start..idx];

            emit_progress(
                progress_tx,
                processed,
                total,
                succeeded,
                skipped,
                freed_bytes,
                chunk.first().map(|i| i.path.clone()).unwrap_or_default(),
            );

            let mut valid_items: Vec<(&CleanupCandidate, PathBuf)> =
                Vec::with_capacity(chunk.len());
            for file_item in chunk {
                match revalidate_target(file_item) {
                    Ok(clean_path) => valid_items.push((file_item, clean_path)),
                    Err(reason) => {
                        skipped += 1;
                        processed += 1;
                        events.push(CleanupEventRecord {
                            timestamp: now,
                            path: file_item.path.clone(),
                            size_bytes: 0,
                            mode: preview.mode,
                            success: false,
                            detail: reason,
                        });
                    }
                }
            }

            if valid_items.is_empty() {
                continue;
            }

            let batch_paths: Vec<&std::path::Path> =
                valid_items.iter().map(|(_, p)| p.as_path()).collect();
            if trash::delete_all(&batch_paths).is_ok() {
                for (file_item, _) in valid_items {
                    succeeded += 1;
                    processed += 1;
                    freed_bytes = freed_bytes.saturating_add(file_item.size_bytes);
                    events.push(CleanupEventRecord {
                        timestamp: now,
                        path: file_item.path.clone(),
                        size_bytes: file_item.size_bytes,
                        mode: preview.mode,
                        success: true,
                        detail: "Moved to system Trash.".to_string(),
                    });
                }
            } else {
                // Batch hit a locked/in-use file: process individually so unlocked files still succeed.
                for (file_item, clean_path) in valid_items {
                    if is_cancelled(cancel_flag) {
                        break;
                    }
                    emit_progress(
                        progress_tx,
                        processed,
                        total,
                        succeeded,
                        skipped,
                        freed_bytes,
                        file_item.path.clone(),
                    );
                    processed += 1;
                    match trash::delete(&clean_path) {
                        Ok(()) => {
                            succeeded += 1;
                            freed_bytes = freed_bytes.saturating_add(file_item.size_bytes);
                            events.push(CleanupEventRecord {
                                timestamp: now,
                                path: file_item.path.clone(),
                                size_bytes: file_item.size_bytes,
                                mode: preview.mode,
                                success: true,
                                detail: "Moved to system Trash.".to_string(),
                            });
                        }
                        Err(e) => {
                            skipped += 1;
                            events.push(CleanupEventRecord {
                                timestamp: now,
                                path: file_item.path.clone(),
                                size_bytes: 0,
                                mode: preview.mode,
                                success: false,
                                detail: format!("In use or locked: {e}"),
                            });
                        }
                    }
                }
            }
        }

        emit_progress(
            progress_tx,
            events.len(),
            total,
            succeeded,
            skipped,
            freed_bytes,
            PathBuf::new(),
        );
        return Ok(events);
    }

    // Direct Permanent Deletion mode: fast, best-effort, cancelable, and immediately frees disk space.
    for item in &preview.items {
        if is_cancelled(cancel_flag) {
            break;
        }
        emit_progress(
            progress_tx,
            processed,
            total,
            succeeded,
            skipped,
            freed_bytes,
            item.path.clone(),
        );

        let clean_path = match revalidate_target(item) {
            Ok(p) => p,
            Err(reason) => {
                skipped += 1;
                processed += 1;
                events.push(CleanupEventRecord {
                    timestamp: now,
                    path: item.path.clone(),
                    size_bytes: 0,
                    mode: preview.mode,
                    success: false,
                    detail: reason,
                });
                continue;
            }
        };

        processed += 1;
        if item.is_dir {
            let stats = remove_dir_best_effort(
                &clean_path,
                cancel_flag,
                progress_tx,
                processed.saturating_sub(1),
                total,
                succeeded,
                skipped,
                freed_bytes,
            );

            if stats.fully_removed {
                let actual = stats.bytes_deleted;
                succeeded += 1;
                freed_bytes = freed_bytes.saturating_add(actual);
                events.push(CleanupEventRecord {
                    timestamp: now,
                    path: item.path.clone(),
                    size_bytes: actual,
                    mode: preview.mode,
                    success: true,
                    detail: format!("Permanently deleted ({} file(s)).", stats.files_deleted),
                });
            } else if stats.files_deleted > 0 {
                succeeded += 1;
                freed_bytes = freed_bytes.saturating_add(stats.bytes_deleted);
                events.push(CleanupEventRecord {
                    timestamp: now,
                    path: item.path.clone(),
                    size_bytes: stats.bytes_deleted,
                    mode: preview.mode,
                    success: true,
                    detail: format!(
                        "Permanently deleted {} file(s); {} in-use file(s) skipped.",
                        stats.files_deleted, stats.files_skipped
                    ),
                });
            } else {
                skipped += 1;
                events.push(CleanupEventRecord {
                    timestamp: now,
                    path: item.path.clone(),
                    size_bytes: 0,
                    mode: preview.mode,
                    success: false,
                    detail: if stats.cancelled {
                        "Cancelled by user.".to_string()
                    } else {
                        format!(
                            "Skipped: {} file(s) locked or in use by another process.",
                            stats.files_skipped.max(1)
                        )
                    },
                });
            }
        } else {
            let actual_len = fs::symlink_metadata(&clean_path)
                .map(|m| m.len())
                .unwrap_or(item.size_bytes);
            match remove_file_force_ro(&clean_path) {
                Ok(()) => {
                    succeeded += 1;
                    freed_bytes = freed_bytes.saturating_add(actual_len);
                    events.push(CleanupEventRecord {
                        timestamp: now,
                        path: item.path.clone(),
                        size_bytes: actual_len,
                        mode: preview.mode,
                        success: true,
                        detail: "Permanently deleted.".to_string(),
                    });
                }
                Err(err) => {
                    skipped += 1;
                    events.push(CleanupEventRecord {
                        timestamp: now,
                        path: item.path.clone(),
                        size_bytes: 0,
                        mode: preview.mode,
                        success: false,
                        detail: format!("In use or permission denied: {err}"),
                    });
                }
            }
        }
    }

    emit_progress(
        progress_tx,
        events.len(),
        total,
        succeeded,
        skipped,
        freed_bytes,
        PathBuf::new(),
    );

    Ok(events)
}

fn is_cancelled(cancel_flag: Option<&Arc<AtomicBool>>) -> bool {
    cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed))
}

fn emit_progress(
    progress_tx: Option<&Sender<CleanupProgress>>,
    processed: usize,
    total: usize,
    succeeded: usize,
    skipped: usize,
    freed_bytes: u64,
    current_path: PathBuf,
) {
    if let Some(tx) = progress_tx {
        let _ = tx.try_send(CleanupProgress {
            processed,
            total,
            succeeded,
            skipped,
            freed_bytes,
            current_path,
        });
    }
}

fn revalidate_target(item: &CleanupCandidate) -> Result<PathBuf, String> {
    if is_protected_path(&item.path) || item.risk == RiskLevel::Protected {
        return Err("Blocked: path is protected.".to_string());
    }
    let meta =
        fs::symlink_metadata(&item.path).map_err(|e| format!("Re-validation failed: {e}"))?;
    if meta.file_type().is_symlink() {
        return Err("Blocked: target became a symlink before execution.".to_string());
    }
    if meta.is_dir() != item.is_dir {
        return Err("Blocked: file/directory type changed since scan.".to_string());
    }
    Ok(normalize_for_trash(&item.path))
}

fn normalize_for_trash(path: &std::path::Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
        PathBuf::from(stripped.replace('/', "\\"))
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

#[allow(clippy::too_many_arguments)]
fn trash_directory_with_fallback(
    dir: &std::path::Path,
    estimated_bytes: u64,
    cancel_flag: Option<&Arc<AtomicBool>>,
    progress_tx: Option<&Sender<CleanupProgress>>,
    processed: usize,
    total: usize,
    succeeded: usize,
    skipped: usize,
    base_freed: u64,
) -> Result<(u64, String), String> {
    if trash::delete(dir).is_ok() {
        return Ok((estimated_bytes, "Moved to system Trash.".to_string()));
    }

    // Directory had at least one locked file (e.g. AppData\Local\Temp, browser Cache):
    // batch unlocked top-level children in groups of 20 so we stay fast and responsive.
    let Ok(entries) = fs::read_dir(dir) else {
        return Err("In use or permission denied.".to_string());
    };

    let mut children: Vec<(PathBuf, u64)> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if is_protected_path(&p) {
            continue;
        }
        let Ok(m) = fs::symlink_metadata(&p) else {
            continue;
        };
        if m.file_type().is_symlink() {
            continue;
        }
        let approx = if m.is_file() { m.len() } else { 0 };
        children.push((p, approx));
    }

    const CHILD_BATCH: usize = 20;
    let mut trashed = 0usize;
    let mut child_skipped = 0usize;
    let mut trashed_bytes = 0u64;

    for chunk in children.chunks(CHILD_BATCH) {
        if is_cancelled(cancel_flag) {
            break;
        }
        emit_progress(
            progress_tx,
            processed,
            total,
            succeeded,
            skipped,
            base_freed.saturating_add(trashed_bytes),
            chunk
                .first()
                .map(|(p, _)| p.clone())
                .unwrap_or_else(|| dir.to_path_buf()),
        );
        let paths: Vec<&std::path::Path> = chunk.iter().map(|(p, _)| p.as_path()).collect();
        if trash::delete_all(&paths).is_ok() {
            trashed += chunk.len();
            for (_, sz) in chunk {
                trashed_bytes = trashed_bytes.saturating_add(*sz);
            }
        } else {
            for (p, sz) in chunk {
                if is_cancelled(cancel_flag) {
                    break;
                }
                if trash::delete(p).is_ok() {
                    trashed += 1;
                    trashed_bytes = trashed_bytes.saturating_add(*sz);
                } else {
                    child_skipped += 1;
                }
            }
        }
    }

    if trashed > 0 {
        // Estimate moved bytes proportionally if subdirs didn't report flat file len.
        let reported = if trashed_bytes > 0 {
            trashed_bytes
        } else if !children.is_empty() {
            estimated_bytes.saturating_mul(trashed as u64) / (children.len() as u64)
        } else {
            0
        };
        Ok((
            reported,
            format!("Moved {trashed} unlocked item(s) to Trash ({child_skipped} in use skipped)."),
        ))
    } else {
        Err("In use or locked by running applications.".to_string())
    }
}

struct DirRemovalStats {
    bytes_deleted: u64,
    files_deleted: usize,
    files_skipped: usize,
    fully_removed: bool,
    cancelled: bool,
}

#[allow(clippy::too_many_arguments)]
fn remove_dir_best_effort(
    root: &std::path::Path,
    cancel_flag: Option<&Arc<AtomicBool>>,
    progress_tx: Option<&Sender<CleanupProgress>>,
    processed: usize,
    total: usize,
    succeeded: usize,
    skipped: usize,
    base_freed: u64,
) -> DirRemovalStats {
    let mut stats = DirRemovalStats {
        bytes_deleted: 0,
        files_deleted: 0,
        files_skipped: 0,
        fully_removed: false,
        cancelled: false,
    };
    let mut visited_entries = 0usize;

    // Iterative post-order traversal (never follows symlinks, never touches protected paths).
    let mut stack: Vec<(PathBuf, bool)> = vec![(root.to_path_buf(), false)];

    while let Some((dir_path, expanded)) = stack.pop() {
        if is_cancelled(cancel_flag) {
            stats.cancelled = true;
            return stats;
        }

        if expanded {
            let _ = remove_empty_dir_force_ro(&dir_path);
            continue;
        }

        if is_protected_path(&dir_path) {
            stats.files_skipped += 1;
            continue;
        }

        let Ok(read_dir) = fs::read_dir(&dir_path) else {
            stats.files_skipped += 1;
            continue;
        };

        stack.push((dir_path.clone(), true));

        for entry_res in read_dir {
            visited_entries += 1;
            if visited_entries.is_multiple_of(64) && is_cancelled(cancel_flag) {
                stats.cancelled = true;
                return stats;
            }
            if visited_entries.is_multiple_of(150) {
                emit_progress(
                    progress_tx,
                    processed,
                    total,
                    succeeded,
                    skipped,
                    base_freed.saturating_add(stats.bytes_deleted),
                    dir_path.clone(),
                );
            }

            let Ok(entry) = entry_res else {
                stats.files_skipped += 1;
                continue;
            };
            let path = entry.path();
            if is_protected_path(&path) {
                stats.files_skipped += 1;
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                stats.files_skipped += 1;
                continue;
            };
            let ft = meta.file_type();
            if ft.is_symlink() {
                // Never follow symlinks; skip safely.
                stats.files_skipped += 1;
                continue;
            }
            if ft.is_dir() {
                stack.push((path, false));
            } else {
                let len = meta.len();
                if remove_file_force_ro(&path).is_ok() {
                    stats.files_deleted += 1;
                    stats.bytes_deleted = stats.bytes_deleted.saturating_add(len);
                } else {
                    stats.files_skipped += 1;
                }
            }
        }
    }

    stats.fully_removed = !root.exists();
    stats
}

fn remove_file_force_ro(path: &std::path::Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            if let Ok(meta) = fs::symlink_metadata(path) {
                let mut perms = meta.permissions();
                if perms.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(path, perms);
                    return fs::remove_file(path);
                }
            }
            Err(err)
        }
        Err(err) => Err(err),
    }
}

fn remove_empty_dir_force_ro(path: &std::path::Path) -> std::io::Result<()> {
    match fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            if let Ok(meta) = fs::symlink_metadata(path) {
                let mut perms = meta.permissions();
                if perms.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(path, perms);
                    return fs::remove_dir(path);
                }
            }
            Err(err)
        }
        Err(err) => Err(err),
    }
}
