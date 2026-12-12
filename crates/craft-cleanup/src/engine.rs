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

    // Fast path for Trash mode: validate & submit batches of up to 25 items via `trash::delete_all`
    // (5x-10x faster on Windows COM Shell API), automatically falling back to per-item handling
    // if any item in a batch is locked/in use!
    if preview.mode == CleanupActionMode::Trash {
        const BATCH_SIZE: usize = 25;
        let mut processed = 0usize;

        for chunk in preview.items.chunks(BATCH_SIZE) {
            if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
                break;
            }
            if let Some(tx) = progress_tx {
                let _ = tx.try_send(CleanupProgress {
                    processed,
                    total,
                    succeeded,
                    skipped,
                    freed_bytes,
                    current_path: chunk.first().map(|i| i.path.clone()).unwrap_or_default(),
                });
            }

            let mut valid_items: Vec<(&CleanupCandidate, PathBuf)> =
                Vec::with_capacity(chunk.len());
            for item in chunk {
                match revalidate_target(item) {
                    Ok(clean_path) => valid_items.push((item, clean_path)),
                    Err(reason) => {
                        skipped += 1;
                        processed += 1;
                        events.push(CleanupEventRecord {
                            timestamp: now,
                            path: item.path.clone(),
                            size_bytes: item.size_bytes,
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
                for (item, _) in valid_items {
                    succeeded += 1;
                    processed += 1;
                    freed_bytes = freed_bytes.saturating_add(item.size_bytes);
                    events.push(CleanupEventRecord {
                        timestamp: now,
                        path: item.path.clone(),
                        size_bytes: item.size_bytes,
                        mode: preview.mode,
                        success: true,
                        detail: "Moved to system Trash.".to_string(),
                    });
                }
            } else {
                // Batch hit a locked/in-use item: process individually so unlocked items still succeed.
                for (item, clean_path) in valid_items {
                    if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        break;
                    }
                    let res: Result<String, String> = match trash::delete(&clean_path) {
                        Ok(()) => Ok("Moved to system Trash.".to_string()),
                        Err(first_err) if item.is_dir => {
                            let (trashed, sk) = trash_unlocked_children(&clean_path);
                            if trashed > 0 {
                                Ok(format!(
                                    "Moved {trashed} unlocked item(s) to Trash ({sk} in use skipped)."
                                ))
                            } else {
                                Err(format!("In use or locked: {first_err}"))
                            }
                        }
                        Err(e) => Err(e.to_string()),
                    };
                    processed += 1;
                    match res {
                        Ok(detail) => {
                            succeeded += 1;
                            freed_bytes = freed_bytes.saturating_add(item.size_bytes);
                            events.push(CleanupEventRecord {
                                timestamp: now,
                                path: item.path.clone(),
                                size_bytes: item.size_bytes,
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
                                size_bytes: item.size_bytes,
                                mode: preview.mode,
                                success: false,
                                detail: format!("Removal failed: {err}"),
                            });
                        }
                    }
                }
            }
        }

        if let Some(tx) = progress_tx {
            let _ = tx.try_send(CleanupProgress {
                processed: events.len(),
                total,
                succeeded,
                skipped,
                freed_bytes,
                current_path: PathBuf::new(),
            });
        }
        return Ok(events);
    }

    // Permanent deletion mode: always per-item with strict re-validation.
    for (idx, item) in preview.items.iter().enumerate() {
        if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
            break;
        }
        if let Some(tx) = progress_tx {
            let _ = tx.try_send(CleanupProgress {
                processed: idx,
                total,
                succeeded,
                skipped,
                freed_bytes,
                current_path: item.path.clone(),
            });
        }

        let clean_path = match revalidate_target(item) {
            Ok(p) => p,
            Err(reason) => {
                skipped += 1;
                events.push(CleanupEventRecord {
                    timestamp: now,
                    path: item.path.clone(),
                    size_bytes: item.size_bytes,
                    mode: preview.mode,
                    success: false,
                    detail: reason,
                });
                continue;
            }
        };

        let op_result: Result<String, String> = if item.is_dir {
            fs::remove_dir_all(&clean_path)
                .map(|()| "Permanently removed.".to_string())
                .map_err(|e| e.to_string())
        } else {
            fs::remove_file(&clean_path)
                .map(|()| "Permanently removed.".to_string())
                .map_err(|e| e.to_string())
        };

        match op_result {
            Ok(detail) => {
                succeeded += 1;
                freed_bytes = freed_bytes.saturating_add(item.size_bytes);
                events.push(CleanupEventRecord {
                    timestamp: now,
                    path: item.path.clone(),
                    size_bytes: item.size_bytes,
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
                    size_bytes: item.size_bytes,
                    mode: preview.mode,
                    success: false,
                    detail: format!("Removal failed: {err}"),
                });
            }
        }
    }

    if let Some(tx) = progress_tx {
        let _ = tx.try_send(CleanupProgress {
            processed: events.len(),
            total,
            succeeded,
            skipped,
            freed_bytes,
            current_path: PathBuf::new(),
        });
    }

    Ok(events)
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

fn trash_unlocked_children(dir: &std::path::Path) -> (usize, usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut trashed = 0usize;
    let mut skipped = 0usize;
    for entry in entries.flatten() {
        let p = entry.path();
        if is_protected_path(&p) {
            skipped += 1;
            continue;
        }
        if let Ok(m) = fs::symlink_metadata(&p)
            && m.file_type().is_symlink()
        {
            skipped += 1;
            continue;
        }
        if trash::delete(&p).is_ok() {
            trashed += 1;
        } else {
            skipped += 1;
        }
    }
    (trashed, skipped)
}
