use crate::migrations;
use chrono::Utc;
use craft_core::error::{CraftError, CraftResult};
use craft_core::model::{
    CategoryBreakdown, CleanupActionMode, CleanupEventRecord, DuplicateGroup, InstalledApp,
    ScanResult, StorageCategory, TrackedTarget, VolumeInfo,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct SnapshotSummary {
    pub id: i64,
    pub session_id: i64,
    pub volume_id: String,
    pub captured_at: i64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub scanned_bytes: u64,
    pub unaccounted_bytes: u64,
    pub error_count: u64,
}

pub struct StorageDb {
    conn: Connection,
}

impl StorageDb {
    pub fn open(path: &Path) -> CraftResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(|e| CraftError::Storage(e.to_string()))?;
        migrations::apply_migrations(&conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> CraftResult<Self> {
        let conn = Connection::open_in_memory().map_err(|e| CraftError::Storage(e.to_string()))?;
        migrations::apply_migrations(&conn)?;
        Ok(Self { conn })
    }

    pub fn upsert_volume(&self, vol: &VolumeInfo) -> CraftResult<()> {
        self.conn
            .execute(
                "INSERT INTO volumes (stable_id, name, mount_point, filesystem, media_kind, total_bytes, available_bytes, used_bytes, last_scanned_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(stable_id) DO UPDATE SET
                   name = excluded.name,
                   mount_point = excluded.mount_point,
                   filesystem = excluded.filesystem,
                   media_kind = excluded.media_kind,
                   total_bytes = excluded.total_bytes,
                   available_bytes = excluded.available_bytes,
                   used_bytes = excluded.used_bytes,
                   last_scanned_at = COALESCE(excluded.last_scanned_at, volumes.last_scanned_at)",
                params![
                    vol.stable_id,
                    vol.name,
                    vol.mount_point.to_string_lossy(),
                    vol.filesystem,
                    vol.media_kind.label(),
                    vol.total_bytes as i64,
                    vol.available_bytes as i64,
                    vol.used_bytes as i64,
                    vol.last_scanned_at,
                ],
            )
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn last_scanned_at(&self, volume_id: &str) -> CraftResult<Option<i64>> {
        self.conn
            .query_row(
                "SELECT MAX(captured_at) FROM storage_snapshots WHERE volume_id = ?1",
                [volume_id],
                |row| row.get(0),
            )
            .map_err(|e| CraftError::Storage(e.to_string()))
    }

    /// Persists a completed scan session, its historical snapshot aggregates,
    /// current top-file index, errors, and fast-startup latest cache in one transaction.
    pub fn record_scan_result(&mut self, scan: &ScanResult) -> CraftResult<i64> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CraftError::Storage(e.to_string()))?;

        tx.execute(
            "INSERT INTO scan_sessions (
                volume_id, root_path, started_at, finished_at,
                scanned_logical_bytes, scanned_allocated_bytes,
                os_total_bytes, os_used_bytes, os_available_bytes, unaccounted_bytes,
                file_count, dir_count, error_count, was_cancelled
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                scan.volume_id,
                scan.root_path.to_string_lossy(),
                scan.started_at,
                scan.finished_at,
                scan.scanned_logical_bytes as i64,
                scan.scanned_allocated_bytes as i64,
                scan.os_total_bytes as i64,
                scan.os_used_bytes as i64,
                scan.os_available_bytes as i64,
                scan.unaccounted_bytes as i64,
                scan.file_count as i64,
                scan.dir_count as i64,
                scan.error_count as i64,
                i64::from(scan.was_cancelled),
            ],
        )
        .map_err(|e| CraftError::Storage(e.to_string()))?;

        let session_id = tx.last_insert_rowid();

        let used = if scan.os_used_bytes > 0 {
            scan.os_used_bytes
        } else {
            scan.scanned_logical_bytes
        };

        tx.execute(
            "INSERT INTO storage_snapshots (
                session_id, volume_id, captured_at, used_bytes, available_bytes,
                scanned_bytes, unaccounted_bytes, error_count
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                session_id,
                scan.volume_id,
                scan.finished_at,
                used as i64,
                scan.os_available_bytes as i64,
                scan.scanned_logical_bytes as i64,
                scan.unaccounted_bytes as i64,
                scan.error_count as i64,
            ],
        )
        .map_err(|e| CraftError::Storage(e.to_string()))?;

        let snapshot_id = tx.last_insert_rowid();

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO category_snapshots (snapshot_id, category, size_bytes) VALUES (?1, ?2, ?3)",
                )
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            for (cat, bytes) in &scan.categories.bytes {
                stmt.execute(params![snapshot_id, cat.as_key(), *bytes as i64])
                    .map_err(|e| CraftError::Storage(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO directory_snapshots (snapshot_id, path, size_bytes) VALUES (?1, ?2, ?3)",
                )
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            for (path, size) in &scan.top_directories {
                stmt.execute(params![snapshot_id, path.to_string_lossy(), *size as i64])
                    .map_err(|e| CraftError::Storage(e.to_string()))?;
            }
        }

        // Replace current file_index for this volume (do not duplicate full index per snapshot).
        tx.execute(
            "DELETE FROM file_index WHERE volume_id = ?1",
            [&scan.volume_id],
        )
        .map_err(|e| CraftError::Storage(e.to_string()))?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO file_index (volume_id, path, size_bytes, modified_at, category)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            for file in &scan.top_files {
                stmt.execute(params![
                    scan.volume_id,
                    file.path.to_string_lossy(),
                    file.logical_size as i64,
                    file.modified_at,
                    file.category.as_key(),
                ])
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO scan_errors (session_id, path, kind, message) VALUES (?1, ?2, ?3, ?4)",
                )
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            for err in &scan.errors {
                stmt.execute(params![
                    session_id,
                    err.path.to_string_lossy(),
                    format!("{:?}", err.kind),
                    err.message,
                ])
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            }
        }

        // Persist a compact depth-bounded cache (max 5 levels) for near-instant startup
        // without bloating crab-space.db with hundreds of thousands of deep leaf nodes.
        let compact = compact_scan_for_cache(scan, 5);
        if let Ok(json) = serde_json::to_string(&compact) {
            tx.execute(
                "INSERT OR REPLACE INTO latest_scan_cache (volume_id, captured_at, payload_json)
                 VALUES (?1, ?2, ?3)",
                params![scan.volume_id, scan.finished_at, json],
            )
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        }

        tx.execute(
            "UPDATE volumes SET last_scanned_at = ?1 WHERE stable_id = ?2",
            params![scan.finished_at, scan.volume_id],
        )
        .map_err(|e| CraftError::Storage(e.to_string()))?;

        tx.commit()
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(snapshot_id)
    }

    pub fn load_latest_scan(&self, volume_id: Option<&str>) -> CraftResult<Option<ScanResult>> {
        let row: Option<String> = if let Some(vid) = volume_id {
            self.conn
                .query_row(
                    "SELECT payload_json FROM latest_scan_cache WHERE volume_id = ?1",
                    [vid],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| CraftError::Storage(e.to_string()))?
        } else {
            self.conn
                .query_row(
                    "SELECT payload_json FROM latest_scan_cache ORDER BY captured_at DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| CraftError::Storage(e.to_string()))?
        };

        match row {
            Some(json) => {
                let parsed =
                    serde_json::from_str(&json).map_err(|e| CraftError::Storage(e.to_string()))?;
                Ok(Some(parsed))
            }
            None => Ok(None),
        }
    }

    pub fn snapshot_by_id(&self, snapshot_id: i64) -> CraftResult<Option<SnapshotSummary>> {
        self.conn
            .query_row(
                "SELECT id, session_id, volume_id, captured_at, used_bytes, available_bytes, scanned_bytes, unaccounted_bytes, error_count
                 FROM storage_snapshots
                 WHERE id = ?1",
                [snapshot_id],
                |row| {
                    Ok(SnapshotSummary {
                        id: row.get(0)?,
                        session_id: row.get(1)?,
                        volume_id: row.get(2)?,
                        captured_at: row.get(3)?,
                        used_bytes: row.get::<_, i64>(4)?.max(0) as u64,
                        available_bytes: row.get::<_, i64>(5)?.max(0) as u64,
                        scanned_bytes: row.get::<_, i64>(6)?.max(0) as u64,
                        unaccounted_bytes: row.get::<_, i64>(7)?.max(0) as u64,
                        error_count: row.get::<_, i64>(8)?.max(0) as u64,
                    })
                },
            )
            .optional()
            .map_err(|e| CraftError::Storage(e.to_string()))
    }

    pub fn list_snapshots(
        &self,
        volume_id: &str,
        since_ts: Option<i64>,
    ) -> CraftResult<Vec<SnapshotSummary>> {
        let mut out = Vec::new();
        let sql = if since_ts.is_some() {
            "SELECT id, session_id, volume_id, captured_at, used_bytes, available_bytes, scanned_bytes, unaccounted_bytes, error_count
             FROM storage_snapshots
             WHERE volume_id = ?1 AND captured_at >= ?2
             ORDER BY captured_at ASC"
        } else {
            "SELECT id, session_id, volume_id, captured_at, used_bytes, available_bytes, scanned_bytes, unaccounted_bytes, error_count
             FROM storage_snapshots
             WHERE volume_id = ?1
             ORDER BY captured_at ASC"
        };

        let mut stmt = self
            .conn
            .prepare(sql)
            .map_err(|e| CraftError::Storage(e.to_string()))?;

        let mapper = |row: &rusqlite::Row<'_>| {
            Ok(SnapshotSummary {
                id: row.get(0)?,
                session_id: row.get(1)?,
                volume_id: row.get(2)?,
                captured_at: row.get(3)?,
                used_bytes: row.get::<_, i64>(4)?.max(0) as u64,
                available_bytes: row.get::<_, i64>(5)?.max(0) as u64,
                scanned_bytes: row.get::<_, i64>(6)?.max(0) as u64,
                unaccounted_bytes: row.get::<_, i64>(7)?.max(0) as u64,
                error_count: row.get::<_, i64>(8)?.max(0) as u64,
            })
        };

        let rows = if let Some(since) = since_ts {
            stmt.query_map(params![volume_id, since], mapper)
        } else {
            stmt.query_map(params![volume_id], mapper)
        }
        .map_err(|e| CraftError::Storage(e.to_string()))?;

        for row in rows {
            out.push(row.map_err(|e| CraftError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn snapshot_categories(&self, snapshot_id: i64) -> CraftResult<CategoryBreakdown> {
        let mut stmt = self
            .conn
            .prepare("SELECT category, size_bytes FROM category_snapshots WHERE snapshot_id = ?1")
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([snapshot_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?.max(0) as u64))
            })
            .map_err(|e| CraftError::Storage(e.to_string()))?;

        let mut breakdown = CategoryBreakdown::default();
        for row in rows {
            let (key, size) = row.map_err(|e| CraftError::Storage(e.to_string()))?;
            breakdown.add(StorageCategory::from_key(&key), size);
        }
        Ok(breakdown)
    }

    pub fn snapshot_directories(&self, snapshot_id: i64) -> CraftResult<BTreeMap<PathBuf, u64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT path, size_bytes FROM directory_snapshots WHERE snapshot_id = ?1")
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([snapshot_id], |r| {
                Ok((
                    PathBuf::from(r.get::<_, String>(0)?),
                    r.get::<_, i64>(1)?.max(0) as u64,
                ))
            })
            .map_err(|e| CraftError::Storage(e.to_string()))?;

        let mut map = BTreeMap::new();
        for row in rows {
            let (p, s) = row.map_err(|e| CraftError::Storage(e.to_string()))?;
            map.insert(p, s);
        }
        Ok(map)
    }

    pub fn directory_history(&self, path: &Path) -> CraftResult<Vec<(i64, u64)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT s.captured_at, d.size_bytes
                 FROM directory_snapshots d
                 JOIN storage_snapshots s ON s.id = d.snapshot_id
                 WHERE d.path = ?1
                 ORDER BY s.captured_at ASC",
            )
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([path.to_string_lossy().as_ref()], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?.max(0) as u64))
            })
            .map_err(|e| CraftError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| CraftError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn category_history(
        &self,
        volume_id: &str,
        category: StorageCategory,
    ) -> CraftResult<Vec<(i64, u64)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT s.captured_at, c.size_bytes
                 FROM category_snapshots c
                 JOIN storage_snapshots s ON s.id = c.snapshot_id
                 WHERE s.volume_id = ?1 AND c.category = ?2
                 ORDER BY s.captured_at ASC",
            )
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![volume_id, category.as_key()], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?.max(0) as u64))
            })
            .map_err(|e| CraftError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| CraftError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn record_installed_apps(&mut self, apps: &[InstalledApp]) -> CraftResult<()> {
        let now = Utc::now().timestamp();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO installed_applications
                     (name, publisher, version, install_location, declared_size_bytes, measured_size_bytes, source, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(name) DO UPDATE SET
                       publisher = excluded.publisher,
                       version = excluded.version,
                       install_location = excluded.install_location,
                       declared_size_bytes = excluded.declared_size_bytes,
                       measured_size_bytes = COALESCE(excluded.measured_size_bytes, installed_applications.measured_size_bytes),
                       source = excluded.source,
                       updated_at = excluded.updated_at",
                )
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            for app in apps {
                stmt.execute(params![
                    app.name,
                    app.publisher,
                    app.version,
                    app.install_location
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string()),
                    app.declared_size_bytes.map(|v| v as i64),
                    app.measured_size_bytes.map(|v| v as i64),
                    app.source.label(),
                    now,
                ])
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            }
        }
        tx.commit()
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn record_duplicate_groups(&mut self, groups: &[DuplicateGroup]) -> CraftResult<()> {
        let now = Utc::now().timestamp();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        tx.execute("DELETE FROM duplicate_groups", [])
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO duplicate_groups
                     (hash_blake3, file_size, copy_count, recoverable_bytes, detected_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            for g in groups {
                stmt.execute(params![
                    g.hash_blake3,
                    g.file_size as i64,
                    g.copies.len() as i64,
                    g.recoverable_bytes() as i64,
                    now,
                ])
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            }
        }
        tx.commit()
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn record_cleanup_event(&self, event: &CleanupEventRecord) -> CraftResult<()> {
        let mode = match event.mode {
            CleanupActionMode::Trash => "trash",
            CleanupActionMode::Permanent => "permanent",
        };
        self.conn
            .execute(
                "INSERT INTO cleanup_events (timestamp, path, size_bytes, mode, success, detail)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    event.timestamp,
                    event.path.to_string_lossy(),
                    event.size_bytes as i64,
                    mode,
                    i64::from(event.success),
                    event.detail,
                ],
            )
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(())
    }

    /// Inserts a batch of cleanup audit events inside a single SQLite transaction so
    /// logging hundreds of cleaned items takes milliseconds instead of seconds.
    pub fn record_cleanup_events_batch(
        &mut self,
        events: &[CleanupEventRecord],
    ) -> CraftResult<()> {
        if events.is_empty() {
            return Ok(());
        }
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO cleanup_events (timestamp, path, size_bytes, mode, success, detail)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            for event in events {
                let mode = match event.mode {
                    CleanupActionMode::Trash => "trash",
                    CleanupActionMode::Permanent => "permanent",
                };
                stmt.execute(params![
                    event.timestamp,
                    event.path.to_string_lossy(),
                    event.size_bytes as i64,
                    mode,
                    i64::from(event.success),
                    event.detail,
                ])
                .map_err(|e| CraftError::Storage(e.to_string()))?;
            }
        }
        tx.commit()
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn recent_cleanup_events(&self, limit: usize) -> CraftResult<Vec<CleanupEventRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT timestamp, path, size_bytes, mode, success, detail
                 FROM cleanup_events ORDER BY timestamp DESC LIMIT ?1",
            )
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([limit as i64], |r| {
                let mode_str: String = r.get(3)?;
                let mode = if mode_str == "permanent" {
                    CleanupActionMode::Permanent
                } else {
                    CleanupActionMode::Trash
                };
                Ok(CleanupEventRecord {
                    timestamp: r.get(0)?,
                    path: PathBuf::from(r.get::<_, String>(1)?),
                    size_bytes: r.get::<_, i64>(2)?.max(0) as u64,
                    mode,
                    success: r.get::<_, i64>(4)? != 0,
                    detail: r.get(5)?,
                })
            })
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| CraftError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn add_tracked_target(&self, kind: &str, target_key: &str, label: &str) -> CraftResult<()> {
        let now = Utc::now().timestamp();
        self.conn
            .execute(
                "INSERT OR IGNORE INTO tracked_targets (kind, target_key, label, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![kind, target_key, label, now],
            )
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn remove_tracked_target(&self, id: i64) -> CraftResult<()> {
        self.conn
            .execute("DELETE FROM tracked_targets WHERE id = ?1", [id])
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn list_tracked_targets(&self) -> CraftResult<Vec<TrackedTarget>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, kind, target_key, label, created_at FROM tracked_targets ORDER BY created_at DESC",
            )
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TrackedTarget {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    target_key: r.get(2)?,
                    label: r.get(3)?,
                    created_at: r.get(4)?,
                })
            })
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| CraftError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Applies retention policy by deleting snapshots older than `retention_days`.
    pub fn apply_retention(&self, retention_days: u32) -> CraftResult<usize> {
        let cutoff = Utc::now().timestamp() - i64::from(retention_days) * 86_400;
        let deleted = self
            .conn
            .execute("DELETE FROM scan_sessions WHERE finished_at < ?1", [cutoff])
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(deleted)
    }

    /// Clears all local historical data per privacy controls in Settings.
    pub fn clear_all_history(&self) -> CraftResult<()> {
        self.conn
            .execute_batch(
                "DELETE FROM scan_sessions;
                 DELETE FROM storage_snapshots;
                 DELETE FROM category_snapshots;
                 DELETE FROM directory_snapshots;
                 DELETE FROM file_index;
                 DELETE FROM installed_applications;
                 DELETE FROM application_snapshots;
                 DELETE FROM cleanup_events;
                 DELETE FROM duplicate_groups;
                 DELETE FROM scan_errors;
                 DELETE FROM tracked_targets;
                 DELETE FROM latest_scan_cache;
                 VACUUM;",
            )
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        Ok(())
    }
}

fn compact_scan_for_cache(scan: &ScanResult, max_depth: usize) -> ScanResult {
    let mut cloned = scan.clone();
    cloned.root_tree = prune_dir_node(&scan.root_tree, 0, max_depth);
    cloned.errors.truncate(100);
    cloned
}

fn prune_dir_node(
    node: &craft_core::model::DirNode,
    depth: usize,
    max_depth: usize,
) -> craft_core::model::DirNode {
    let children = if depth < max_depth {
        node.children
            .iter()
            .take(64)
            .map(|c| prune_dir_node(c, depth + 1, max_depth))
            .collect()
    } else {
        Vec::new()
    };
    let direct_files = if depth < max_depth {
        node.direct_files.iter().take(32).cloned().collect()
    } else {
        Vec::new()
    };
    craft_core::model::DirNode {
        name: node.name.clone(),
        path: node.path.clone(),
        logical_size: node.logical_size,
        allocated_size: node.allocated_size,
        file_count: node.file_count,
        dir_count: node.dir_count,
        modified_at: node.modified_at,
        historical_delta: node.historical_delta,
        dominant_category: node.dominant_category,
        children,
        direct_files,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_core::model::{CategoryBreakdown, DirNode, StorageCategory};

    fn sample_scan(volume_id: &str, finished_at: i64, bytes: u64) -> ScanResult {
        let mut categories = CategoryBreakdown::default();
        categories.add(StorageCategory::Documents, bytes);
        ScanResult {
            session_id: 0,
            volume_id: volume_id.to_string(),
            root_path: PathBuf::from("C:/"),
            started_at: finished_at - 10,
            finished_at,
            scanned_logical_bytes: bytes,
            scanned_allocated_bytes: bytes,
            os_total_bytes: 1_000_000,
            os_used_bytes: bytes,
            os_available_bytes: 1_000_000 - bytes,
            unaccounted_bytes: 0,
            file_count: 10,
            dir_count: 2,
            error_count: 0,
            categories,
            root_tree: DirNode::new("C:/".into(), PathBuf::from("C:/")),
            top_directories: vec![(PathBuf::from("C:/Docs"), bytes)],
            top_files: Vec::new(),
            dev_projects: Vec::new(),
            errors: Vec::new(),
            was_cancelled: false,
            size_bucket_bytes: [bytes, 0, 0, 0, 0, 0],
            age_bucket_bytes: [bytes, 0, 0, 0, 0],
        }
    }

    #[test]
    fn migrations_snapshots_retention_and_clear_work_cleanly() {
        let mut db = StorageDb::open_in_memory().unwrap();
        let now = Utc::now().timestamp();
        let old_ts = now - 400 * 86_400;

        let s1 = db
            .record_scan_result(&sample_scan("vol-1", old_ts, 10_000))
            .unwrap();
        let s2 = db
            .record_scan_result(&sample_scan("vol-1", now, 25_000))
            .unwrap();

        assert!(db.snapshot_by_id(s1).unwrap().is_some());
        assert_eq!(db.snapshot_by_id(s2).unwrap().unwrap().used_bytes, 25_000);
        assert!(db.load_latest_scan(Some("vol-1")).unwrap().is_some());

        // Tracked targets
        db.add_tracked_target("folder", "C:/Docs", "Docs").unwrap();
        assert_eq!(db.list_tracked_targets().unwrap().len(), 1);

        // Retention prunes the 400-day-old snapshot
        let pruned = db.apply_retention(365).unwrap();
        assert_eq!(pruned, 1);
        assert_eq!(db.list_snapshots("vol-1", None).unwrap().len(), 1);

        // Clear all history
        db.clear_all_history().unwrap();
        assert!(db.list_snapshots("vol-1", None).unwrap().is_empty());
        assert!(db.load_latest_scan(Some("vol-1")).unwrap().is_none());
        assert!(db.list_tracked_targets().unwrap().is_empty());
    }
}
