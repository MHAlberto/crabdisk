use chrono::Utc;
use craft_core::error::CraftResult;
use craft_core::model::StorageCategory;
use craft_storage::{SnapshotSummary, StorageDb};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryRange {
    Hours24,
    Days7,
    Days30,
    Days90,
    Year1,
    All,
}

impl HistoryRange {
    pub const ALL: [HistoryRange; 6] = [
        HistoryRange::Hours24,
        HistoryRange::Days7,
        HistoryRange::Days30,
        HistoryRange::Days90,
        HistoryRange::Year1,
        HistoryRange::All,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hours24 => "24h",
            Self::Days7 => "7d",
            Self::Days30 => "30d",
            Self::Days90 => "90d",
            Self::Year1 => "1y",
            Self::All => "All",
        }
    }

    pub fn since_timestamp(self) -> Option<i64> {
        let now = Utc::now().timestamp();
        match self {
            Self::Hours24 => Some(now - 86_400),
            Self::Days7 => Some(now - 7 * 86_400),
            Self::Days30 => Some(now - 30 * 86_400),
            Self::Days90 => Some(now - 90 * 86_400),
            Self::Year1 => Some(now - 365 * 86_400),
            Self::All => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FolderDelta {
    pub path: PathBuf,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub delta_bytes: i64,
    pub observed_in_both: bool,
}

#[derive(Debug, Clone)]
pub struct CategoryDelta {
    pub category: StorageCategory,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub delta_bytes: i64,
}

#[derive(Debug, Clone)]
pub struct SnapshotDiff {
    pub older: SnapshotSummary,
    pub newer: SnapshotSummary,
    pub net_delta_bytes: i64,
    pub observed_added_bytes: u64,
    pub observed_removed_bytes: u64,
    pub growing_folders: Vec<FolderDelta>,
    pub shrinking_folders: Vec<FolderDelta>,
    pub category_deltas: Vec<CategoryDelta>,
    pub comparability_note: String,
}

/// Compares two persisted snapshots and distinguishes directly observed changes
/// from gaps caused by scan errors or differing coverage.
pub fn compare_snapshots(
    db: &StorageDb,
    older: &SnapshotSummary,
    newer: &SnapshotSummary,
) -> CraftResult<SnapshotDiff> {
    let older_cats = db.snapshot_categories(older.id)?;
    let newer_cats = db.snapshot_categories(newer.id)?;
    let older_dirs = db.snapshot_directories(older.id)?;
    let newer_dirs = db.snapshot_directories(newer.id)?;

    let net_delta_bytes = newer.used_bytes as i64 - older.used_bytes as i64;

    let mut category_deltas = Vec::new();
    for cat in StorageCategory::ALL {
        let before = older_cats.get(cat);
        let after = newer_cats.get(cat);
        if before != 0 || after != 0 {
            category_deltas.push(CategoryDelta {
                category: cat,
                before_bytes: before,
                after_bytes: after,
                delta_bytes: after as i64 - before as i64,
            });
        }
    }
    category_deltas.sort_by_key(|b| std::cmp::Reverse(b.delta_bytes.abs()));

    let mut all_paths: Vec<PathBuf> = older_dirs
        .keys()
        .chain(newer_dirs.keys())
        .cloned()
        .collect();
    all_paths.sort();
    all_paths.dedup();

    let mut observed_added_bytes = 0u64;
    let mut observed_removed_bytes = 0u64;
    let mut growing_folders = Vec::new();
    let mut shrinking_folders = Vec::new();

    for path in all_paths {
        let before_opt = older_dirs.get(&path).copied();
        let after_opt = newer_dirs.get(&path).copied();
        let observed_in_both = before_opt.is_some() && after_opt.is_some();
        let before = before_opt.unwrap_or(0);
        let after = after_opt.unwrap_or(0);
        let delta = after as i64 - before as i64;

        if delta > 0 {
            observed_added_bytes = observed_added_bytes.saturating_add(delta as u64);
            growing_folders.push(FolderDelta {
                path,
                before_bytes: before,
                after_bytes: after,
                delta_bytes: delta,
                observed_in_both,
            });
        } else if delta < 0 {
            observed_removed_bytes = observed_removed_bytes.saturating_add(delta.unsigned_abs());
            shrinking_folders.push(FolderDelta {
                path,
                before_bytes: before,
                after_bytes: after,
                delta_bytes: delta,
                observed_in_both,
            });
        }
    }

    growing_folders.sort_by_key(|b| std::cmp::Reverse(b.delta_bytes));
    shrinking_folders.sort_by_key(|a| a.delta_bytes);

    let comparability_note = if older.error_count > 0 || newer.error_count > 0 {
        format!(
            "Partial visibility: older snapshot had {} read errors, newer had {}. Unaccessible folders cannot be compared.",
            older.error_count, newer.error_count
        )
    } else {
        "Both snapshots completed with zero recorded read errors.".to_string()
    };

    Ok(SnapshotDiff {
        older: older.clone(),
        newer: newer.clone(),
        net_delta_bytes,
        observed_added_bytes,
        observed_removed_bytes,
        growing_folders,
        shrinking_folders,
        category_deltas,
        comparability_note,
    })
}

/// Computes the observed growth delta over the requested lookback window in seconds,
/// returning `None` if fewer than 2 snapshots exist in that range.
pub fn growth_over_window(snapshots: &[SnapshotSummary], window_secs: i64) -> Option<i64> {
    let latest = snapshots.last()?;
    let cutoff = latest.captured_at - window_secs;
    let baseline = snapshots
        .iter()
        .find(|s| s.captured_at >= cutoff && s.id != latest.id)?;
    Some(latest.used_bytes as i64 - baseline.used_bytes as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(id: i64, ts: i64, used: u64, errors: u64) -> SnapshotSummary {
        SnapshotSummary {
            id,
            session_id: id,
            volume_id: "vol".into(),
            captured_at: ts,
            used_bytes: used,
            available_bytes: 1_000_000 - used,
            scanned_bytes: used,
            unaccounted_bytes: 0,
            error_count: errors,
        }
    }

    #[test]
    fn growth_over_window_computes_delta_within_lookback() {
        let day = 86_400;
        let snaps = vec![
            snap(1, 0, 100_000, 0),
            snap(2, 5 * day, 150_000, 0),
            snap(3, 6 * day, 180_000, 0),
        ];
        // 24h window sees snap 2 -> snap 3 (+30,000)
        assert_eq!(growth_over_window(&snaps, day), Some(30_000));
        // 7d window sees snap 1 -> snap 3 (+80,000)
        assert_eq!(growth_over_window(&snaps, 7 * day), Some(80_000));
        // Single snapshot cannot compute growth
        assert_eq!(growth_over_window(&snaps[..1], day), None);
    }
}
