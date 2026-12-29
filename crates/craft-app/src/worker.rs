use craft_cleanup::{CleanupPreview, build_candidates, execute_cleanup_with_progress};
use craft_core::config::{AppConfig, AppPaths};
use craft_core::model::{
    CleanupCandidate, CleanupEventRecord, CleanupProgress, DevProject, DuplicateGroup,
    InstalledApp, ScanProgress, ScanResult, StorageCategory, SystemMemoryInfo, TrackedTarget,
    VolumeInfo,
};
use craft_history::{HistoryRange, SnapshotDiff, compare_snapshots, growth_over_window};
use craft_platform::integration::{self, SystemIntegrationStatus};
use craft_platform::updates::{self, AvailableUpdate, UpdateCheckOutcome, UpdateInstallOutcome};
use craft_platform::{apps, docker, fs_meta, memory, volumes};
use craft_scanner::{
    DuplicateConfig, PortableScanner, ScanBackend, ScanControl, ScanRequest, find_duplicates,
};
use craft_stats::{StorageAnalytics, TimePoint, analyze_series};
use craft_storage::{SnapshotSummary, StorageDb};
use crossbeam_channel::{Receiver, Sender, bounded};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug)]
pub enum WorkerCommand {
    Bootstrap,
    RefreshVolumes,
    RefreshMemory,
    Scan {
        request: ScanRequest,
        control: ScanControl,
    },
    LoadHistory {
        volume_id: String,
        range: HistoryRange,
        total_capacity: u64,
    },
    CompareSnapshots {
        older_id: i64,
        newer_id: i64,
    },
    RefreshApps,
    LaunchUninstaller(InstalledApp),
    RefreshDocker,
    ScanDuplicates {
        root: PathBuf,
        min_bytes: u64,
        exclusions: Vec<PathBuf>,
        control: ScanControl,
    },
    ExecuteCleanup {
        preview: CleanupPreview,
        allow_permanent_delete: bool,
        cancel_flag: Arc<AtomicBool>,
    },
    RevealPath(PathBuf),
    OpenSystemTrash,
    ExportReport {
        path: PathBuf,
        markdown: String,
    },
    TrackTarget {
        kind: String,
        target_key: String,
        label: String,
    },
    UntrackTarget(i64),
    LoadTrackedSeries {
        target: TrackedTarget,
        volume_id: String,
    },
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

#[derive(Debug)]
pub enum WorkerEvent {
    VolumesUpdated(Vec<VolumeInfo>),
    MemoryUpdated(SystemMemoryInfo),
    ScanProgress(ScanProgress),
    ScanCompleted {
        result: Box<ScanResult>,
        candidates: Vec<CleanupCandidate>,
    },
    HistoryLoaded {
        snapshots: Vec<SnapshotSummary>,
        analytics: Box<StorageAnalytics>,
        growth_24h: Option<i64>,
        growth_7d: Option<i64>,
        growth_30d: Option<i64>,
        latest_diff: Option<Box<SnapshotDiff>>,
    },
    SnapshotDiffReady(Box<SnapshotDiff>),
    AppsLoaded(Vec<InstalledApp>),
    DockerLoaded(Option<DevProject>),
    DuplicatesLoaded {
        groups: Vec<DuplicateGroup>,
    },
    CleanupProgress(CleanupProgress),
    CleanupCompleted {
        events: Vec<CleanupEventRecord>,
    },
    DbInfo {
        path: PathBuf,
        size_bytes: u64,
    },
    CleanupEventsLoaded(Vec<CleanupEventRecord>),
    TrackedTargetsLoaded(Vec<TrackedTarget>),
    TrackedSeriesLoaded {
        target: TrackedTarget,
        series: Vec<(i64, u64)>,
    },
    HistoryCleared,
    IntegrationUpdated(SystemIntegrationStatus),
    UpdateCheckFinished(UpdateCheckOutcome),
    UpdateInstallFinished(UpdateInstallOutcome),
    Status(String),
}

pub struct BackendWorker {
    pub cmd_tx: Sender<WorkerCommand>,
    pub evt_rx: Receiver<WorkerEvent>,
}

impl BackendWorker {
    pub fn spawn(paths: AppPaths, ctx: egui::Context) -> Self {
        let (cmd_tx, cmd_rx) = bounded::<WorkerCommand>(64);
        let (evt_tx, evt_rx) = bounded::<WorkerEvent>(256);

        let active_scan_lock = Arc::new(Mutex::new(()));

        thread::Builder::new()
            .name("crab-worker".into())
            .spawn(move || {
                let mut db = match StorageDb::open(&paths.db_file) {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = evt_tx.send(WorkerEvent::Status(format!(
                            "Failed to open SQLite database: {e}"
                        )));
                        return;
                    }
                };

                while let Ok(cmd) = cmd_rx.recv() {
                    handle_command(cmd, &mut db, &paths, &evt_tx, &ctx, &active_scan_lock);
                    ctx.request_repaint();
                }
            })
            .expect("spawn craft-worker thread");

        Self { cmd_tx, evt_rx }
    }
}

fn handle_command(
    cmd: WorkerCommand,
    db: &mut StorageDb,
    paths: &AppPaths,
    evt_tx: &Sender<WorkerEvent>,
    ctx: &egui::Context,
    _scan_lock: &Arc<Mutex<()>>,
) {
    match cmd {
        WorkerCommand::Bootstrap => {
            let mut vols = volumes::list_volumes();
            for v in &mut vols {
                if let Ok(last) = db.last_scanned_at(&v.stable_id) {
                    v.last_scanned_at = last;
                }
                let _ = db.upsert_volume(v);
            }
            let default_vol = vols.first().cloned();
            let _ = evt_tx.send(WorkerEvent::VolumesUpdated(vols));
            let _ = evt_tx.send(WorkerEvent::MemoryUpdated(memory::read_system_memory()));
            let db_size = std::fs::metadata(&paths.db_file)
                .map(|m| m.len())
                .unwrap_or(0);
            let _ = evt_tx.send(WorkerEvent::DbInfo {
                path: paths.db_file.clone(),
                size_bytes: db_size,
            });

            if let Ok(Some(cached)) =
                db.load_latest_scan(default_vol.as_ref().map(|v| v.stable_id.as_str()))
            {
                let candidates = build_candidates(&cached, &[]);
                let _ = evt_tx.send(WorkerEvent::ScanCompleted {
                    result: Box::new(cached),
                    candidates,
                });
            }

            if let Some(v) = default_vol {
                send_history(
                    db,
                    &v.stable_id,
                    HistoryRange::Days30,
                    v.total_bytes,
                    evt_tx,
                );
            }

            if let Ok(events) = db.recent_cleanup_events(30) {
                let _ = evt_tx.send(WorkerEvent::CleanupEventsLoaded(events));
            }
            if let Ok(targets) = db.list_tracked_targets() {
                let _ = evt_tx.send(WorkerEvent::TrackedTargetsLoaded(targets));
            }
            let _ = evt_tx.send(WorkerEvent::IntegrationUpdated(
                integration::inspect_integration(),
            ));
        }

        WorkerCommand::RefreshVolumes => {
            let mut vols = volumes::list_volumes();
            for v in &mut vols {
                if let Ok(last) = db.last_scanned_at(&v.stable_id) {
                    v.last_scanned_at = last;
                }
                let _ = db.upsert_volume(v);
            }
            let _ = evt_tx.send(WorkerEvent::VolumesUpdated(vols));
            let _ = evt_tx.send(WorkerEvent::MemoryUpdated(memory::read_system_memory()));
            let _ = evt_tx.send(WorkerEvent::Status("Volumes refreshed.".to_string()));
        }

        WorkerCommand::RefreshMemory => {
            let _ = evt_tx.send(WorkerEvent::MemoryUpdated(memory::read_system_memory()));
        }

        WorkerCommand::Scan { request, control } => {
            let db_path = paths.db_file.clone();
            let evt_tx = evt_tx.clone();
            let ctx = ctx.clone();

            let _ = thread::Builder::new()
                .name("crab-scan".into())
                .spawn(move || {
                    let (prog_tx, prog_rx) = bounded::<ScanProgress>(32);
                    let evt_tx_prog = evt_tx.clone();
                    let ctx_prog = ctx.clone();

                    let forwarder = thread::spawn(move || {
                        while let Ok(p) = prog_rx.recv() {
                            let _ = evt_tx_prog.try_send(WorkerEvent::ScanProgress(p));
                            ctx_prog.request_repaint();
                        }
                    });

                    let scanner = PortableScanner;
                    let scan_res = scanner.scan(&request, &control, Some(&prog_tx));
                    drop(prog_tx);
                    let _ = forwarder.join();

                    match scan_res {
                        Ok(result) => {
                            let candidates = build_candidates(&result, &[]);
                            let vid = result.volume_id.clone();
                            let total_cap = result.os_total_bytes;
                            let cancelled = result.was_cancelled;
                            if !cancelled && let Ok(mut scan_db) = StorageDb::open(&db_path) {
                                let _ = scan_db.record_scan_result(&result);
                                send_history(
                                    &scan_db,
                                    &vid,
                                    HistoryRange::Days30,
                                    total_cap,
                                    &evt_tx,
                                );
                            }
                            let _ = evt_tx.send(WorkerEvent::ScanCompleted {
                                result: Box::new(result),
                                candidates,
                            });
                            let _ = evt_tx
                                .send(WorkerEvent::MemoryUpdated(memory::read_system_memory()));
                            let db_size = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
                            let _ = evt_tx.send(WorkerEvent::DbInfo {
                                path: db_path,
                                size_bytes: db_size,
                            });
                            let _ = evt_tx.send(WorkerEvent::Status(if cancelled {
                                "Scan cancelled (partial results shown).".to_string()
                            } else {
                                "Scan completed and snapshot saved.".to_string()
                            }));
                        }
                        Err(e) => {
                            let _ = evt_tx.send(WorkerEvent::Status(format!("Scan failed: {e}")));
                        }
                    }
                    ctx.request_repaint();
                });
        }

        WorkerCommand::LoadHistory {
            volume_id,
            range,
            total_capacity,
        } => {
            send_history(db, &volume_id, range, total_capacity, evt_tx);
        }

        WorkerCommand::CompareSnapshots { older_id, newer_id } => {
            if let (Ok(Some(older)), Ok(Some(newer))) =
                (db.snapshot_by_id(older_id), db.snapshot_by_id(newer_id))
                && let Ok(diff) = compare_snapshots(db, &older, &newer)
            {
                let _ = evt_tx.send(WorkerEvent::SnapshotDiffReady(Box::new(diff)));
            }
        }

        WorkerCommand::RefreshApps => {
            let discovered = apps::discover_installed_apps();
            let _ = db.record_installed_apps(&discovered);
            let _ = evt_tx.send(WorkerEvent::AppsLoaded(discovered));
        }

        WorkerCommand::LaunchUninstaller(app) => match apps::launch_official_uninstaller(&app) {
            Ok(()) => {
                let _ = evt_tx.send(WorkerEvent::Status(format!(
                    "Launched official uninstaller for {}.",
                    app.name
                )));
            }
            Err(e) => {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Uninstaller error: {e}")));
            }
        },

        WorkerCommand::RefreshDocker => {
            let docker_proj = docker::inspect_docker_usage();
            let _ = evt_tx.send(WorkerEvent::DockerLoaded(docker_proj));
        }

        WorkerCommand::ScanDuplicates {
            root,
            min_bytes,
            exclusions,
            control,
        } => {
            let db_path = paths.db_file.clone();
            let evt_tx = evt_tx.clone();
            let ctx = ctx.clone();

            let _ = thread::Builder::new()
                .name("crab-dups".into())
                .spawn(move || {
                    let cfg = DuplicateConfig {
                        root,
                        min_file_size: min_bytes,
                        exclusions,
                        verify_byte_for_byte: true,
                    };
                    match find_duplicates(&cfg, &control) {
                        Ok(groups) => {
                            if let Ok(mut dup_db) = StorageDb::open(&db_path) {
                                let _ = dup_db.record_duplicate_groups(&groups);
                            }
                            let count = groups.len();
                            let _ = evt_tx.send(WorkerEvent::DuplicatesLoaded { groups });
                            let _ = evt_tx.send(WorkerEvent::Status(format!(
                                "Duplicate scan complete: {count} exact groups found."
                            )));
                        }
                        Err(e) => {
                            let _ = evt_tx
                                .send(WorkerEvent::Status(format!("Duplicate scan failed: {e}")));
                        }
                    }
                    ctx.request_repaint();
                });
        }

        WorkerCommand::ExecuteCleanup {
            preview,
            allow_permanent_delete,
            cancel_flag,
        } => {
            let db_path = paths.db_file.clone();
            let evt_tx = evt_tx.clone();
            let ctx = ctx.clone();

            let _ = thread::Builder::new()
                .name("crab-cleanup".into())
                .spawn(move || {
                    let (prog_tx, prog_rx) = bounded::<CleanupProgress>(32);
                    let evt_tx_prog = evt_tx.clone();
                    let ctx_prog = ctx.clone();

                    let forwarder = thread::spawn(move || {
                        while let Ok(p) = prog_rx.recv() {
                            let _ = evt_tx_prog.try_send(WorkerEvent::CleanupProgress(p));
                            ctx_prog.request_repaint();
                        }
                    });

                    let res = execute_cleanup_with_progress(
                        &preview,
                        allow_permanent_delete,
                        Some(&cancel_flag),
                        Some(&prog_tx),
                    );
                    drop(prog_tx);
                    let _ = forwarder.join();

                    match res {
                        Ok(events) => {
                            let ok_count = events.iter().filter(|e| e.success).count();
                            if let Ok(mut clean_db) = StorageDb::open(&db_path) {
                                let _ = clean_db.record_cleanup_events_batch(&events);
                                if let Ok(recent) = clean_db.recent_cleanup_events(30) {
                                    let _ = evt_tx.send(WorkerEvent::CleanupEventsLoaded(recent));
                                }
                            }
                            let _ = evt_tx.send(WorkerEvent::CleanupCompleted { events });
                            let vols = volumes::list_volumes();
                            let _ = evt_tx.send(WorkerEvent::VolumesUpdated(vols));
                            let _ = evt_tx
                                .send(WorkerEvent::MemoryUpdated(memory::read_system_memory()));
                            let _ = evt_tx.send(WorkerEvent::Status(format!(
                                "Cleanup finished: {ok_count} item(s) processed."
                            )));
                        }
                        Err(e) => {
                            let err_event = CleanupEventRecord {
                                timestamp: chrono::Utc::now().timestamp(),
                                path: preview
                                    .items
                                    .first()
                                    .map(|i| i.path.clone())
                                    .unwrap_or_default(),
                                size_bytes: preview.total_bytes,
                                mode: preview.mode,
                                success: false,
                                detail: e.to_string(),
                            };
                            let _ = evt_tx.send(WorkerEvent::CleanupCompleted {
                                events: vec![err_event],
                            });
                            let _ =
                                evt_tx.send(WorkerEvent::Status(format!("Cleanup blocked: {e}")));
                        }
                    }
                    ctx.request_repaint();
                });
        }

        WorkerCommand::RevealPath(path) => {
            if let Err(e) = fs_meta::reveal_in_file_manager(&path) {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Cannot reveal path: {e}")));
            }
        }

        WorkerCommand::OpenSystemTrash => {
            if let Err(e) = fs_meta::open_system_trash() {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Cannot open Trash: {e}")));
            }
        }

        WorkerCommand::ExportReport { path, markdown } => match std::fs::write(&path, markdown) {
            Ok(()) => {
                let _ = evt_tx.send(WorkerEvent::Status(format!(
                    "Report exported to {}",
                    path.display()
                )));
            }
            Err(e) => {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Export failed: {e}")));
            }
        },

        WorkerCommand::TrackTarget {
            kind,
            target_key,
            label,
        } => {
            if db.add_tracked_target(&kind, &target_key, &label).is_ok()
                && let Ok(targets) = db.list_tracked_targets()
            {
                let _ = evt_tx.send(WorkerEvent::TrackedTargetsLoaded(targets));
                let _ = evt_tx.send(WorkerEvent::Status(format!("Tracking \"{label}\".")));
            }
        }

        WorkerCommand::UntrackTarget(id) => {
            if db.remove_tracked_target(id).is_ok()
                && let Ok(targets) = db.list_tracked_targets()
            {
                let _ = evt_tx.send(WorkerEvent::TrackedTargetsLoaded(targets));
            }
        }

        WorkerCommand::LoadTrackedSeries { target, volume_id } => {
            let series = if target.kind == "category" {
                let cat = StorageCategory::from_key(&target.target_key);
                db.category_history(&volume_id, cat).unwrap_or_default()
            } else {
                db.directory_history(std::path::Path::new(&target.target_key))
                    .unwrap_or_default()
            };
            let _ = evt_tx.send(WorkerEvent::TrackedSeriesLoaded { target, series });
        }

        WorkerCommand::SaveConfig(cfg) => {
            let _ = db.apply_retention(cfg.retention_days);
            if let Err(e) = cfg.save(&paths.config_file) {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Failed to save config: {e}")));
            }
        }

        WorkerCommand::ClearAllHistory => match db.clear_all_history() {
            Ok(()) => {
                let _ = evt_tx.send(WorkerEvent::HistoryCleared);
                let _ = evt_tx.send(WorkerEvent::Status(
                    "All local history cleared.".to_string(),
                ));
            }
            Err(e) => {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Clear history failed: {e}")));
            }
        },

        WorkerCommand::CheckForUpdates => {
            let evt_tx = evt_tx.clone();
            let ctx = ctx.clone();
            let _ = thread::Builder::new()
                .name("crab-update-check".into())
                .spawn(move || {
                    let outcome = updates::check_for_updates();
                    let _ = evt_tx.send(WorkerEvent::UpdateCheckFinished(outcome));
                    ctx.request_repaint();
                });
        }

        WorkerCommand::InstallUpdate(update) => {
            let evt_tx = evt_tx.clone();
            let ctx = ctx.clone();
            let _ = thread::Builder::new()
                .name("crab-update-install".into())
                .spawn(move || {
                    let outcome = updates::download_and_install(&update);
                    let _ = evt_tx.send(WorkerEvent::UpdateInstallFinished(outcome));
                    ctx.request_repaint();
                });
        }

        WorkerCommand::SetContextMenu(enabled) => {
            match integration::set_context_menu_enabled(enabled) {
                Ok(()) => {
                    let _ = evt_tx.send(WorkerEvent::IntegrationUpdated(
                        integration::inspect_integration(),
                    ));
                    let _ = evt_tx.send(WorkerEvent::Status(if enabled {
                        "Added \"Analyze with CrabSpace\" to Explorer context menu.".to_string()
                    } else {
                        "Removed Explorer context menu integration.".to_string()
                    }));
                }
                Err(e) => {
                    let _ = evt_tx.send(WorkerEvent::Status(format!("Context menu error: {e}")));
                }
            }
        }

        WorkerCommand::SetStartup(enabled) => match integration::set_startup_enabled(enabled) {
            Ok(()) => {
                let _ = evt_tx.send(WorkerEvent::IntegrationUpdated(
                    integration::inspect_integration(),
                ));
                let _ = evt_tx.send(WorkerEvent::Status(if enabled {
                    "Enabled launch at sign-in.".to_string()
                } else {
                    "Disabled launch at sign-in.".to_string()
                }));
            }
            Err(e) => {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Startup toggle error: {e}")));
            }
        },

        WorkerCommand::CreateDesktopShortcut => match integration::create_desktop_shortcut() {
            Ok(()) => {
                let _ = evt_tx.send(WorkerEvent::Status(
                    "Created CrabSpace shortcut on Desktop.".to_string(),
                ));
            }
            Err(e) => {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Desktop shortcut error: {e}")));
            }
        },

        WorkerCommand::OpenDataFolder => {
            if let Err(e) = integration::open_directory(&paths.data_dir) {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Cannot open data folder: {e}")));
            }
        }

        WorkerCommand::OpenUrl(url) => {
            if let Err(e) = integration::open_url(&url) {
                let _ = evt_tx.send(WorkerEvent::Status(format!("Cannot open URL: {e}")));
            }
        }
    }
}

fn send_history(
    db: &StorageDb,
    volume_id: &str,
    range: HistoryRange,
    total_capacity: u64,
    evt_tx: &Sender<WorkerEvent>,
) {
    let snapshots = db
        .list_snapshots(volume_id, range.since_timestamp())
        .unwrap_or_default();
    let all_snaps = db.list_snapshots(volume_id, None).unwrap_or_default();

    let points: Vec<TimePoint> = snapshots
        .iter()
        .map(|s| TimePoint {
            timestamp_secs: s.captured_at,
            bytes: s.used_bytes,
        })
        .collect();
    let analytics = analyze_series(&points, total_capacity);

    let growth_24h = growth_over_window(&all_snaps, 86_400);
    let growth_7d = growth_over_window(&all_snaps, 7 * 86_400);
    let growth_30d = growth_over_window(&all_snaps, 30 * 86_400);

    let latest_diff = if snapshots.len() >= 2 {
        let older = &snapshots[snapshots.len() - 2];
        let newer = &snapshots[snapshots.len() - 1];
        compare_snapshots(db, older, newer).ok()
    } else {
        None
    };

    let _ = evt_tx.send(WorkerEvent::HistoryLoaded {
        snapshots,
        analytics: Box::new(analytics),
        growth_24h,
        growth_7d,
        growth_30d,
        latest_diff: latest_diff.map(Box::new),
    });
}
