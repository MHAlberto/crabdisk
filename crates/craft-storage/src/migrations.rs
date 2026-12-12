use craft_core::error::{CraftError, CraftResult};
use rusqlite::Connection;

const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS volumes (
    stable_id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    mount_point TEXT NOT NULL,
    filesystem TEXT NOT NULL,
    media_kind TEXT NOT NULL,
    total_bytes INTEGER NOT NULL,
    available_bytes INTEGER NOT NULL,
    used_bytes INTEGER NOT NULL,
    last_scanned_at INTEGER
);

CREATE TABLE IF NOT EXISTS scan_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    volume_id TEXT NOT NULL,
    root_path TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER NOT NULL,
    scanned_logical_bytes INTEGER NOT NULL,
    scanned_allocated_bytes INTEGER NOT NULL,
    os_total_bytes INTEGER NOT NULL,
    os_used_bytes INTEGER NOT NULL,
    os_available_bytes INTEGER NOT NULL,
    unaccounted_bytes INTEGER NOT NULL,
    file_count INTEGER NOT NULL,
    dir_count INTEGER NOT NULL,
    error_count INTEGER NOT NULL,
    was_cancelled INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS storage_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES scan_sessions(id) ON DELETE CASCADE,
    volume_id TEXT NOT NULL,
    captured_at INTEGER NOT NULL,
    used_bytes INTEGER NOT NULL,
    available_bytes INTEGER NOT NULL,
    scanned_bytes INTEGER NOT NULL,
    unaccounted_bytes INTEGER NOT NULL,
    error_count INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_storage_snapshots_vol_time
    ON storage_snapshots(volume_id, captured_at);

CREATE TABLE IF NOT EXISTS category_snapshots (
    snapshot_id INTEGER NOT NULL REFERENCES storage_snapshots(id) ON DELETE CASCADE,
    category TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    PRIMARY KEY (snapshot_id, category)
);

CREATE TABLE IF NOT EXISTS directory_snapshots (
    snapshot_id INTEGER NOT NULL REFERENCES storage_snapshots(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    PRIMARY KEY (snapshot_id, path)
);

CREATE INDEX IF NOT EXISTS idx_directory_snapshots_path
    ON directory_snapshots(path);

CREATE TABLE IF NOT EXISTS file_index (
    volume_id TEXT NOT NULL,
    path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    modified_at INTEGER,
    category TEXT NOT NULL,
    PRIMARY KEY (volume_id, path)
);

CREATE TABLE IF NOT EXISTS installed_applications (
    name TEXT PRIMARY KEY,
    publisher TEXT,
    version TEXT,
    install_location TEXT,
    declared_size_bytes INTEGER,
    measured_size_bytes INTEGER,
    source TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS application_snapshots (
    snapshot_id INTEGER NOT NULL REFERENCES storage_snapshots(id) ON DELETE CASCADE,
    app_name TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    is_measured INTEGER NOT NULL,
    PRIMARY KEY (snapshot_id, app_name)
);

CREATE TABLE IF NOT EXISTS cleanup_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp INTEGER NOT NULL,
    path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    mode TEXT NOT NULL,
    success INTEGER NOT NULL,
    detail TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS duplicate_groups (
    hash_blake3 TEXT PRIMARY KEY,
    file_size INTEGER NOT NULL,
    copy_count INTEGER NOT NULL,
    recoverable_bytes INTEGER NOT NULL,
    detected_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS scan_errors (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES scan_sessions(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    kind TEXT NOT NULL,
    message TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tracked_targets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    target_key TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS latest_scan_cache (
    volume_id TEXT PRIMARY KEY,
    captured_at INTEGER NOT NULL,
    payload_json TEXT NOT NULL
);
"#;

pub fn apply_migrations(conn: &Connection) -> CraftResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;",
    )
    .map_err(|e| CraftError::Storage(e.to_string()))?;

    let current_version: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM sqlite_master WHERE type='table' AND name='schema_migrations'",
            [],
            |_| Ok(0),
        )
        .unwrap_or(0);

    let applied_v1: bool = conn
        .prepare("SELECT 1 FROM schema_migrations WHERE version = 1")
        .and_then(|mut stmt| stmt.exists([]))
        .unwrap_or(false);

    if current_version == 0 || !applied_v1 {
        conn.execute_batch(MIGRATION_V1)
            .map_err(|e| CraftError::Storage(e.to_string()))?;
        let now = chrono::Utc::now().timestamp();
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES (1, ?1)",
            [now],
        )
        .map_err(|e| CraftError::Storage(e.to_string()))?;
    }

    Ok(())
}
