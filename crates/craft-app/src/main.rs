#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod worker;

use craft_core::APPLICATION_NAME;
use craft_core::config::{AppConfig, AppPaths};
use craft_scanner::{ScanControl, ScanRequest};
use craft_ui::theme;
use craft_ui::views;
use craft_ui::{UiAction, UiState};
use eframe::egui;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use worker::{BackendWorker, WorkerCommand, WorkerEvent};

const LOGO_PNG: &[u8] = include_bytes!("../../../assets/crabspace-logo.png");

struct CrabSpaceApp {
    state: UiState,
    worker: BackendWorker,
    active_control: Option<ScanControl>,
    cleanup_cancel: Option<Arc<AtomicBool>>,
    theme_applied: bool,
}

impl CrabSpaceApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        paths: AppPaths,
        config: AppConfig,
        initial_folder: Option<std::path::PathBuf>,
    ) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        theme::apply_theme(&cc.egui_ctx, config.theme);
        let worker = BackendWorker::spawn(paths, cc.egui_ctx.clone());
        let _ = worker.cmd_tx.send(WorkerCommand::Bootstrap);
        let auto_check_updates = config.check_updates_on_startup;
        let mut state = UiState::new(config);
        if let Ok(icon) = eframe::icon_data::from_png_bytes(LOGO_PNG) {
            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            state.logo_texture = Some(cc.egui_ctx.load_texture(
                "crabspace-logo",
                color_image,
                egui::TextureOptions::LINEAR,
            ));
        }
        let mut app = Self {
            state,
            worker,
            active_control: None,
            cleanup_cancel: None,
            theme_applied: true,
        };
        if let Some(folder) = initial_folder {
            app.dispatch_actions(vec![UiAction::ScanFolder(folder)]);
        }
        if auto_check_updates {
            app.dispatch_actions(vec![UiAction::CheckForUpdates]);
        }
        app
    }

    fn drain_worker_events(&mut self) {
        while let Ok(evt) = self.worker.evt_rx.try_recv() {
            match evt {
                WorkerEvent::VolumesUpdated(vols) => {
                    if self.state.selected_volume_id.is_none()
                        && let Some(first) = vols.first()
                    {
                        self.state.selected_volume_id = Some(first.stable_id.clone());
                    }
                    self.state.volumes = vols;
                }
                WorkerEvent::MemoryUpdated(mem) => {
                    self.state.system_memory = mem;
                }
                WorkerEvent::ScanProgress(p) => {
                    self.state.scan_progress = Some(p);
                }
                WorkerEvent::ScanCompleted { result, candidates } => {
                    self.state.scanning = false;
                    self.state.scan_paused = false;
                    self.state.scan_progress = None;
                    self.active_control = None;
                    self.state.explorer_path.clear();
                    self.state.active_scan = Some(*result);
                    self.state.cleanup_candidates = candidates;
                    self.state.recompute_overview_caches();
                    self.enrich_app_sizes_from_scan();
                }
                WorkerEvent::HistoryLoaded {
                    snapshots,
                    analytics,
                    growth_24h,
                    growth_7d,
                    growth_30d,
                    latest_diff,
                } => {
                    self.state.snapshots = snapshots;
                    self.state.analytics = *analytics;
                    self.state.growth_24h = growth_24h;
                    self.state.growth_7d = growth_7d;
                    self.state.growth_30d = growth_30d;
                    self.state.snapshot_diff = latest_diff.map(|d| *d);
                    self.state.compare_older_idx = None;
                    self.state.compare_newer_idx = None;
                }
                WorkerEvent::SnapshotDiffReady(diff) => {
                    self.state.snapshot_diff = Some(*diff);
                }
                WorkerEvent::AppsLoaded(apps) => {
                    self.state.apps_loading = false;
                    self.state.installed_apps = apps;
                    self.enrich_app_sizes_from_scan();
                }
                WorkerEvent::DockerLoaded(proj) => {
                    self.state.docker_checked = true;
                    self.state.docker_project = proj;
                }
                WorkerEvent::DuplicatesLoaded { groups } => {
                    self.state.duplicates_scanning = false;
                    self.state.duplicate_groups = groups;
                }
                WorkerEvent::CleanupProgress(p) => {
                    self.state.cleanup_progress = Some(p);
                }
                WorkerEvent::DbInfo { path, size_bytes } => {
                    self.state.db_path = Some(path);
                    self.state.db_size_bytes = size_bytes;
                }
                WorkerEvent::CleanupCompleted { events } => {
                    self.state.cleaning = false;
                    self.state.cleaning_label.clear();
                    self.state.cleanup_progress = None;
                    self.cleanup_cancel = None;
                    let mut ok_count = 0usize;
                    let mut fail_count = 0usize;
                    let mut freed_bytes = 0u64;
                    let mut first_err: Option<String> = None;
                    let mut was_permanent = false;
                    for ev in &events {
                        if ev.mode == craft_core::model::CleanupActionMode::Permanent {
                            was_permanent = true;
                        }
                        if ev.success {
                            ok_count += 1;
                            freed_bytes = freed_bytes.saturating_add(ev.size_bytes);
                            self.state.cleanup_candidates.retain(|c| c.path != ev.path);
                        } else {
                            fail_count += 1;
                            if first_err.is_none() {
                                first_err = Some(ev.detail.clone());
                            }
                        }
                    }
                    if was_permanent
                        && freed_bytes > 0
                        && let Some(scan) = &mut self.state.active_scan
                    {
                        scan.os_used_bytes = scan.os_used_bytes.saturating_sub(freed_bytes);
                        scan.os_available_bytes =
                            scan.os_available_bytes.saturating_add(freed_bytes);
                    }
                    self.state.recompute_overview_caches();
                    let verb = if was_permanent {
                        "Permanently deleted"
                    } else {
                        "Moved to Trash"
                    };
                    let msg = if fail_count == 0 {
                        format!(
                            "{verb}: {ok_count} item(s) ({} freed).",
                            craft_core::format::format_bytes(freed_bytes)
                        )
                    } else if ok_count == 0 {
                        format!(
                            "Could not remove {fail_count} item(s): {}",
                            first_err.unwrap_or_else(|| "locked or permission denied".to_string())
                        )
                    } else {
                        format!(
                            "{verb}: {ok_count} item(s) ({} freed); {fail_count} skipped ({}).",
                            craft_core::format::format_bytes(freed_bytes),
                            first_err.unwrap_or_else(|| "locked/in use".to_string())
                        )
                    };
                    self.state.status_message = msg.clone();
                    self.state.last_cleanup_banner = Some((fail_count == 0, msg));
                }
                WorkerEvent::CleanupEventsLoaded(events) => {
                    self.state.cleanup_events = events;
                }
                WorkerEvent::TrackedTargetsLoaded(targets) => {
                    self.state.tracked_targets = targets;
                }
                WorkerEvent::TrackedSeriesLoaded { target, series } => {
                    self.state.active_tracked_series = Some((target, series));
                }
                WorkerEvent::HistoryCleared => {
                    self.state.snapshots.clear();
                    self.state.snapshot_diff = None;
                    self.state.analytics = Default::default();
                    self.state.growth_24h = None;
                    self.state.growth_7d = None;
                    self.state.growth_30d = None;
                    self.state.cleanup_events.clear();
                    self.state.tracked_targets.clear();
                    self.state.active_tracked_series = None;
                }
                WorkerEvent::IntegrationUpdated(info) => {
                    self.state.config.start_with_system = info.startup_enabled;
                    self.state.integration = info;
                }
                WorkerEvent::UpdateCheckFinished(outcome) => {
                    self.state.update_checking = false;
                    match outcome {
                        craft_platform::updates::UpdateCheckOutcome::UpToDate { current } => {
                            self.state.available_update = None;
                            self.state.update_status_msg =
                                Some((true, format!("CrabSpace v{current} is up to date.")));
                        }
                        craft_platform::updates::UpdateCheckOutcome::Available(upd) => {
                            let msg = format!(
                                "Update available: CrabSpace v{} ({}).",
                                upd.version,
                                craft_core::format::format_bytes(upd.size_bytes)
                            );
                            self.state.update_banner_dismissed = false;
                            self.state.available_update = Some(upd);
                            self.state.update_status_msg = Some((true, msg.clone()));
                            self.state.status_message = msg;
                        }
                        craft_platform::updates::UpdateCheckOutcome::Error(err) => {
                            self.state.update_status_msg = Some((false, err.clone()));
                            self.state.status_message = err;
                        }
                    }
                }
                WorkerEvent::UpdateInstallFinished(outcome) => {
                    self.state.update_installing = false;
                    match outcome {
                        craft_platform::updates::UpdateInstallOutcome::InstallerLaunched {
                            message,
                            ..
                        }
                        | craft_platform::updates::UpdateInstallOutcome::DownloadedToFolder {
                            message,
                            ..
                        } => {
                            self.state.update_status_msg = Some((true, message.clone()));
                            self.state.status_message = message;
                        }
                        craft_platform::updates::UpdateInstallOutcome::Error(err) => {
                            self.state.update_status_msg = Some((false, err.clone()));
                            self.state.status_message = err;
                        }
                    }
                }
                WorkerEvent::Status(msg) => {
                    self.state.status_message = msg;
                }
            }
        }
    }

    fn enrich_app_sizes_from_scan(&mut self) {
        let Some(scan) = &self.state.active_scan else {
            return;
        };
        if self.state.installed_apps.is_empty() {
            return;
        }
        for app in &mut self.state.installed_apps {
            if let Some(loc) = &app.install_location
                && let Some(measured) = find_dir_size(&scan.root_tree, loc)
            {
                app.measured_size_bytes = Some(measured);
            }
        }
        self.state
            .installed_apps
            .sort_by_key(|a| std::cmp::Reverse(a.best_size_bytes()));
    }

    fn dispatch_actions(&mut self, actions: Vec<UiAction>) {
        for action in actions {
            match action {
                UiAction::RefreshVolumes => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::RefreshVolumes);
                }
                UiAction::RefreshMemory => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::RefreshMemory);
                }
                UiAction::ScanVolume(vid) => {
                    if let Some(vol) = self.state.volumes.iter().find(|v| v.stable_id == vid) {
                        let control = ScanControl::new();
                        let req = ScanRequest {
                            volume_id: vol.stable_id.clone(),
                            root_path: vol.mount_point.clone(),
                            os_total_bytes: vol.total_bytes,
                            os_used_bytes: vol.used_bytes,
                            os_available_bytes: vol.available_bytes,
                            is_volume_root: true,
                            exclusions: self.state.config.exclusions.clone(),
                            cross_mount_points: self.state.config.cross_mount_points,
                            max_threads: self.state.config.max_scan_threads,
                            max_direct_files_per_dir: 128,
                        };
                        self.state.scanning = true;
                        self.state.scan_paused = false;
                        self.active_control = Some(control.clone());
                        let _ = self.worker.cmd_tx.try_send(WorkerCommand::Scan {
                            request: req,
                            control,
                        });
                    }
                }
                UiAction::ScanFolder(folder) => {
                    let control = ScanControl::new();
                    let mut req = ScanRequest::for_folder(folder);
                    req.exclusions = self.state.config.exclusions.clone();
                    req.max_threads = self.state.config.max_scan_threads;
                    req.cross_mount_points = self.state.config.cross_mount_points;
                    self.state.scanning = true;
                    self.state.scan_paused = false;
                    self.active_control = Some(control.clone());
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::Scan {
                        request: req,
                        control,
                    });
                }
                UiAction::PauseScan(paused) => {
                    if let Some(ctrl) = &self.active_control {
                        ctrl.set_paused(paused);
                    }
                }
                UiAction::CancelScan => {
                    if let Some(ctrl) = &self.active_control {
                        ctrl.cancel();
                    }
                }
                UiAction::RefreshHistory { volume_id, range } => {
                    let cap = self
                        .state
                        .volumes
                        .iter()
                        .find(|v| v.stable_id == volume_id)
                        .map(|v| v.total_bytes)
                        .unwrap_or(0);
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::LoadHistory {
                        volume_id,
                        range,
                        total_capacity: cap,
                    });
                }
                UiAction::CompareSnapshots { older_id, newer_id } => {
                    let _ = self
                        .worker
                        .cmd_tx
                        .try_send(WorkerCommand::CompareSnapshots { older_id, newer_id });
                }
                UiAction::RefreshApps => {
                    self.state.apps_loading = true;
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::RefreshApps);
                }
                UiAction::LaunchUninstaller(app) => {
                    let _ = self
                        .worker
                        .cmd_tx
                        .try_send(WorkerCommand::LaunchUninstaller(app));
                }
                UiAction::RefreshDocker => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::RefreshDocker);
                }
                UiAction::RunDuplicateScan(root) => {
                    let control = ScanControl::new();
                    self.state.duplicates_scanning = true;
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::ScanDuplicates {
                        root,
                        min_bytes: self.state.duplicate_min_kb * 1024,
                        exclusions: self.state.config.exclusions.clone(),
                        control,
                    });
                }
                UiAction::ExecuteCleanup { preview } => {
                    let cancel_flag = Arc::new(AtomicBool::new(false));
                    self.cleanup_cancel = Some(cancel_flag.clone());
                    self.state.cleaning = true;
                    self.state.cleanup_progress = None;
                    let is_permanent =
                        preview.mode == craft_core::model::CleanupActionMode::Permanent;
                    self.state.cleaning_label = format!(
                        "{} {} item(s) ({})...",
                        if is_permanent {
                            "Deleting"
                        } else {
                            "Moving to Trash:"
                        },
                        preview.selected_count,
                        craft_core::format::format_bytes(preview.total_bytes),
                    );
                    self.state.last_cleanup_banner = None;
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::ExecuteCleanup {
                        preview,
                        // Permanent mode in the UI requires passing the explicit confirmation
                        // checkbox in Cleanup Preview before ExecuteCleanup can be dispatched.
                        allow_permanent_delete: is_permanent
                            || self.state.config.allow_permanent_delete,
                        cancel_flag,
                    });
                }
                UiAction::CancelCleanup => {
                    if let Some(flag) = &self.cleanup_cancel {
                        flag.store(true, Ordering::SeqCst);
                    }
                }
                UiAction::RevealInFileManager(path) => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::RevealPath(path));
                }
                UiAction::OpenSystemTrash => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::OpenSystemTrash);
                }
                UiAction::ExportReport(path) => {
                    if let Some(scan) = &self.state.active_scan {
                        let markdown = build_markdown_report(scan, &self.state.cleanup_candidates);
                        let _ = self
                            .worker
                            .cmd_tx
                            .try_send(WorkerCommand::ExportReport { path, markdown });
                    }
                }
                UiAction::TrackTarget {
                    kind,
                    target_key,
                    label,
                } => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::TrackTarget {
                        kind,
                        target_key,
                        label,
                    });
                }
                UiAction::UntrackTarget(id) => {
                    let _ = self
                        .worker
                        .cmd_tx
                        .try_send(WorkerCommand::UntrackTarget(id));
                }
                UiAction::LoadTrackedSeries(target) => {
                    let vid = self.state.selected_volume_id.clone().unwrap_or_default();
                    let _ = self
                        .worker
                        .cmd_tx
                        .try_send(WorkerCommand::LoadTrackedSeries {
                            target,
                            volume_id: vid,
                        });
                }
                UiAction::SaveConfig(cfg) => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::SaveConfig(cfg));
                }
                UiAction::ClearAllHistory => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::ClearAllHistory);
                }
                UiAction::CheckForUpdates => {
                    if !self.state.update_checking {
                        self.state.update_checking = true;
                        self.state.update_status_msg =
                            Some((true, "Checking GitHub Releases...".to_string()));
                        let _ = self.worker.cmd_tx.try_send(WorkerCommand::CheckForUpdates);
                    }
                }
                UiAction::InstallUpdate(update) => {
                    if !self.state.update_installing {
                        self.state.update_installing = true;
                        self.state.update_status_msg = Some((
                            true,
                            format!("Downloading & verifying {}...", update.asset_name),
                        ));
                        let _ = self
                            .worker
                            .cmd_tx
                            .try_send(WorkerCommand::InstallUpdate(update));
                    }
                }
                UiAction::SetContextMenu(enabled) => {
                    let _ = self
                        .worker
                        .cmd_tx
                        .try_send(WorkerCommand::SetContextMenu(enabled));
                }
                UiAction::SetStartup(enabled) => {
                    let _ = self
                        .worker
                        .cmd_tx
                        .try_send(WorkerCommand::SetStartup(enabled));
                }
                UiAction::CreateDesktopShortcut => {
                    let _ = self
                        .worker
                        .cmd_tx
                        .try_send(WorkerCommand::CreateDesktopShortcut);
                }
                UiAction::OpenDataFolder => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::OpenDataFolder);
                }
                UiAction::OpenUrl(url) => {
                    let _ = self.worker.cmd_tx.try_send(WorkerCommand::OpenUrl(url));
                }
            }
        }
    }
}

impl eframe::App for CrabSpaceApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.theme_applied {
            theme::apply_theme(ui.ctx(), self.state.config.theme);
            self.theme_applied = true;
        }

        self.drain_worker_events();

        let mut actions = Vec::new();
        views::render_shell(ui, &mut self.state, &mut actions);
        self.dispatch_actions(actions);
    }
}

fn find_dir_size(node: &craft_core::model::DirNode, target: &std::path::Path) -> Option<u64> {
    if node.path.eq_ignore_ascii_case_path(target) {
        return Some(node.logical_size);
    }
    for child in &node.children {
        if target_could_be_under(&child.path, target)
            && let Some(sz) = find_dir_size(child, target)
        {
            return Some(sz);
        }
    }
    None
}

trait PathAsciiEq {
    fn eq_ignore_ascii_case_path(&self, other: &std::path::Path) -> bool;
}

impl PathAsciiEq for std::path::Path {
    fn eq_ignore_ascii_case_path(&self, other: &std::path::Path) -> bool {
        let a = self.to_string_lossy().replace('\\', "/");
        let b = other.to_string_lossy().replace('\\', "/");
        a.trim_end_matches('/')
            .eq_ignore_ascii_case(b.trim_end_matches('/'))
    }
}

fn target_could_be_under(dir: &std::path::Path, target: &std::path::Path) -> bool {
    let d = dir
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let t = target
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let d_trim = d.trim_end_matches('/');
    t == d_trim || t.starts_with(&format!("{d_trim}/"))
}

fn build_markdown_report(
    scan: &craft_core::model::ScanResult,
    candidates: &[craft_core::model::CleanupCandidate],
) -> String {
    use craft_core::format::{format_bytes, format_count, format_timestamp};
    let mut out = String::new();
    out.push_str("# CrabSpace Storage Intelligence Report\n\n");
    out.push_str(&format!("- **Root**: `{}`\n", scan.root_path.display()));
    out.push_str(&format!(
        "- **Scanned At**: {}\n",
        format_timestamp(Some(scan.finished_at))
    ));
    out.push_str(&format!(
        "- **Files / Directories**: {} files · {} dirs\n",
        format_count(scan.file_count),
        format_count(scan.dir_count)
    ));
    out.push_str(&format!(
        "- **Scanned Logical Size**: {}\n",
        format_bytes(scan.scanned_logical_bytes)
    ));
    if scan.unaccounted_bytes > 0 {
        out.push_str(&format!(
            "- **Unaccounted OS Space**: {}\n",
            format_bytes(scan.unaccounted_bytes)
        ));
    }
    out.push_str("\n## Categories\n\n");
    for (cat, bytes) in scan.categories.sorted_nonzero() {
        out.push_str(&format!("- **{}**: {}\n", cat.label(), format_bytes(bytes)));
    }
    out.push_str("\n## Top Folders\n\n");
    for child in scan.root_tree.children.iter().take(15) {
        out.push_str(&format!(
            "- `{}` — {}\n",
            child.path.display(),
            format_bytes(child.logical_size)
        ));
    }
    let recoverable: u64 = candidates.iter().map(|c| c.size_bytes).sum();
    out.push_str(&format!(
        "\n## Cleanup Candidates ({} total · {} potentially recoverable)\n\n",
        candidates.len(),
        format_bytes(recoverable)
    ));
    for cand in candidates.iter().take(20) {
        out.push_str(&format!(
            "- `[{}]` `{}` — {} ({})\n",
            cand.risk.label(),
            cand.path.display(),
            format_bytes(cand.size_bytes),
            cand.category.label()
        ));
    }
    out
}

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let paths = AppPaths::resolve().expect("resolve platform app paths");
    let config = AppConfig::load(&paths.config_file).unwrap_or_default();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APPLICATION_NAME)
        .with_app_id(craft_core::APPLICATION_ID)
        .with_inner_size([1180.0, 740.0])
        .with_min_inner_size([840.0, 560.0])
        .with_decorations(cfg!(target_os = "macos"))
        .with_fullsize_content_view(cfg!(target_os = "macos"))
        .with_titlebar_shown(!cfg!(target_os = "macos"))
        .with_title_shown(!cfg!(target_os = "macos"));

    if let Ok(icon) = eframe::icon_data::from_png_bytes(LOGO_PNG) {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let initial_folder = std::env::args_os()
        .nth(1)
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_dir());

    eframe::run_native(
        APPLICATION_NAME,
        options,
        Box::new(move |cc| {
            Ok(Box::new(CrabSpaceApp::new(
                cc,
                paths,
                config,
                initial_folder,
            )))
        }),
    )
}
