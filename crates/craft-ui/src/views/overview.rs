use crate::artwork;
use crate::state::{NavSection, UiAction, UiState};
use crate::theme;
use craft_cleanup::preview_cleanup;
use craft_core::format::{
    format_bytes, format_count, format_percent, format_signed_bytes, format_timestamp,
};
use craft_core::model::{CleanupActionMode, RiskLevel, StorageCategory};
use egui::{CornerRadius, Pos2, Rect, RichText, Sense, Vec2};
use egui_plot::{Line, Plot, PlotPoints};

const SIZE_LABELS: [&str; 6] = ["<10KB", "10-100K", "100K-1M", "1-10M", "10-100M", ">100MB"];
const AGE_LABELS: [&str; 5] = ["<7d", "7-30d", "30-90d", "90d-1y", ">1y"];

pub fn render(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);

    // 1. Clean Header using egui::Sides
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Overview").heading().color(t.text_primary));
                if let Some(vol) = state.selected_volume() {
                    ui.label(
                        RichText::new(format!(
                            "{} · {} · {} · Last scan: {}",
                            vol.name,
                            vol.mount_point.display(),
                            vol.filesystem,
                            format_timestamp(
                                state
                                    .active_scan
                                    .as_ref()
                                    .map(|s| s.finished_at)
                                    .or(vol.last_scanned_at)
                            )
                        ))
                        .small()
                        .color(t.text_secondary),
                    );
                }
            });
        },
        |ui| {
            if state.active_scan.is_some()
                && ui.button("Export Report...").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_file_name("crabspace-report.md")
                    .add_filter("Markdown Report", &["md"])
                    .save_file()
            {
                actions.push(UiAction::ExportReport(path));
            }
            if ui.button("Scan Folder...").clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                actions.push(UiAction::ScanFolder(folder));
            }
            if let Some(vol) = state.selected_volume() {
                let vid = vol.stable_id.clone();
                if ui
                    .add_enabled(!state.scanning, egui::Button::new("Analyze Volume"))
                    .clicked()
                {
                    actions.push(UiAction::ScanVolume(vid));
                }
            }
        },
    );

    ui.add_space(10.0);

    // 2. Inline Scan & Cleanup Status Strip (with live progress bar & Cancel!)
    render_inline_status(ui, state, actions);

    ui.add_space(18.0);

    // 3. Key Capacity & Growth Metrics (full-width 4-column grid, zero overlap)
    let (total, used, available, ratio) = if let Some(vol) = state.selected_volume() {
        (
            vol.total_bytes,
            vol.used_bytes,
            vol.available_bytes,
            vol.usage_ratio(),
        )
    } else if let Some(scan) = &state.active_scan {
        (
            scan.scanned_logical_bytes,
            scan.scanned_logical_bytes,
            0,
            1.0,
        )
    } else {
        (0, 0, 0, 0.0)
    };

    let used_color = if ratio >= 0.90 {
        t.danger
    } else if ratio >= 0.75 {
        t.warning
    } else {
        t.text_primary
    };
    ui.columns(4, |cols| {
        metric_block(&mut cols[0], "Total Capacity", &format_bytes(total), t);
        metric_block_colored(
            &mut cols[1],
            "Used Space",
            &format!("{} ({})", format_bytes(used), format_percent(ratio)),
            used_color,
            t,
        );
        metric_block(&mut cols[2], "Available", &format_bytes(available), t);
        metric_block(
            &mut cols[3],
            "Potentially Recoverable",
            &format_bytes(state.potentially_recoverable_bytes()),
            t,
        );
    });

    ui.add_space(10.0);

    ui.columns(4, |cols| {
        delta_block(&mut cols[0], "24h Change", state.growth_24h, t);
        delta_block(&mut cols[1], "7d Change", state.growth_7d, t);
        delta_block(&mut cols[2], "30d Change", state.growth_30d, t);
        let snap_label = if state.snapshots.is_empty() {
            "No snapshots yet".to_string()
        } else {
            format!("{} recorded", state.snapshots.len())
        };
        metric_block(&mut cols[3], "Snapshots", &snap_label, t);
    });

    ui.add_space(22.0);

    // 4. Primary Storage Distribution Bar + Interactive Category Inspector (click "Other", etc.)
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.label(
                RichText::new("Storage Distribution")
                    .strong()
                    .color(t.text_primary),
            );
        },
        |ui| {
            ui.label(
                RichText::new("Click any category (like Other) to inspect what is inside")
                    .small()
                    .color(t.text_secondary),
            );
        },
    );
    ui.add_space(8.0);
    render_segmented_bar(ui, state, total, available);

    if let Some(inspected) = state.inspected_category {
        ui.add_space(12.0);
        super::category_inspector::render(ui, state, inspected, actions);
    }

    ui.add_space(22.0);

    // 5. System Memory (RAM) Strip
    if artwork::render_memory_strip(ui, &state.system_memory, state.config.theme) {
        actions.push(UiAction::RefreshMemory);
    }

    ui.add_space(24.0);

    // Empty state welcome with Crab Space logo
    if state.active_scan.is_none() && state.snapshots.len() < 2 {
        ui.add_space(10.0);
        ui.vertical_centered(|ui| {
            artwork::render_logo(ui, state.logo_texture.as_ref(), 76.0);
            ui.add_space(10.0);
            ui.label(
                RichText::new("Ready to inspect your storage")
                    .strong()
                    .color(t.text_primary),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Click \"Analyze Volume\" or \"Scan Folder...\" to map categories, thermal hotspots, size curves, and file types.",
                )
                .small()
                .color(t.text_secondary),
            );
        });
        return;
    }

    // 6. Visual Analytics Row 1: Storage Thermal Heatmap (ZERO tree cloning!)
    let mut clicked_hotspot: Option<String> = None;
    let mut open_explorer = false;
    if let Some(scan) = &state.active_scan
        && !scan.root_tree.children.is_empty()
    {
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.label(
                    RichText::new("Storage Temperature — Folder Hotspots")
                        .strong()
                        .color(t.text_primary),
                );
            },
            |ui| {
                if ui.small_button("Open Explorer").clicked() {
                    open_explorer = true;
                }
            },
        );
        ui.add_space(8.0);
        clicked_hotspot =
            artwork::render_thermal_heatmap(ui, &scan.root_tree.children, state.config.theme);
        ui.add_space(24.0);
    }
    if open_explorer {
        state.nav = NavSection::Explorer;
    }
    if let Some(clicked) = clicked_hotspot {
        state.explorer_path = vec![clicked];
        state.nav = NavSection::Explorer;
    }

    // 7. Visual Analytics Row 2: Smooth Area Curves (File Size Curve + File Age Curve)
    if let Some(scan) = &state.active_scan {
        let size_buckets = scan.size_bucket_bytes;
        let age_buckets = scan.age_bucket_bytes;
        let has_curves = size_buckets.iter().any(|&v| v > 0) || age_buckets.iter().any(|&v| v > 0);
        if has_curves {
            ui.columns(2, |cols| {
                cols[0].label(
                    RichText::new("File Size Distribution Curve")
                        .strong()
                        .color(t.text_primary),
                );
                cols[0].add_space(6.0);
                artwork::render_area_curve(
                    &mut cols[0],
                    &SIZE_LABELS,
                    &size_buckets,
                    t.accent,
                    state.config.theme,
                    148.0,
                );

                cols[1].label(
                    RichText::new("File Modification Age Curve")
                        .strong()
                        .color(t.text_primary),
                );
                cols[1].add_space(6.0);
                artwork::render_area_curve(
                    &mut cols[1],
                    &AGE_LABELS,
                    &age_buckets,
                    t.positive,
                    state.config.theme,
                    148.0,
                );
            });
            ui.add_space(24.0);
        }
    }

    // 8. Visual Analytics Row 3: Capacity Ring / Historical Curve + Top File Types (precomputed, zero allocs!)
    ui.columns(2, |cols| {
        if state.snapshots.len() >= 2 {
            egui::Sides::new().show(
                &mut cols[0],
                |ui| {
                    ui.label(
                        RichText::new("Historical Usage Curve")
                            .strong()
                            .color(t.text_primary),
                    );
                },
                |ui| {
                    if ui.small_button("View History").clicked() {
                        state.nav = NavSection::History;
                    }
                },
            );
            cols[0].add_space(8.0);
            let t0 = state.snapshots[0].captured_at as f64;
            let t_last = state
                .snapshots
                .last()
                .map(|s| s.captured_at as f64)
                .unwrap_or(t0);
            let span_days = ((t_last - t0) / 86_400.0).max(0.0);
            let pts: PlotPoints = state
                .snapshots
                .iter()
                .map(|s| {
                    let days = (s.captured_at as f64 - t0) / 86_400.0;
                    let gb = s.used_bytes as f64 / 1e9;
                    [days, gb]
                })
                .collect();
            let line = Line::new("Used (GB)", pts).color(t.accent).width(2.0);
            Plot::new("overview-history-plot")
                .height(165.0)
                .allow_drag(false)
                .allow_zoom(false)
                .allow_scroll(false)
                .show_axes([true, true])
                .x_axis_formatter(move |mark, _range| {
                    super::history::format_axis_date(t0, mark.value, span_days)
                })
                .y_axis_formatter(|mark, _range| format!("{:.0} GB", mark.value))
                .label_formatter(move |pos| match pos {
                    egui_plot::HoverPosition::NearDataPoint { position, .. } => {
                        let ts =
                            super::history::format_axis_date(t0, position.x, span_days.min(1.0));
                        Some(format!("{ts}\n{:.2} GB", position.y))
                    }
                    _ => None,
                })
                .show(&mut cols[0], |plot_ui| {
                    plot_ui.line(line);
                });
        } else {
            cols[0].label(
                RichText::new("Capacity Ring")
                    .strong()
                    .color(t.text_primary),
            );
            cols[0].add_space(8.0);
            cols[0].horizontal(|ui| {
                artwork::render_storage_donut(
                    ui,
                    &state.cached_segments,
                    total,
                    used,
                    state.config.theme,
                );
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    for &(cat, bytes) in state.cached_segments.iter().take(5) {
                        ui.horizontal(|ui| {
                            let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().rect_filled(
                                dot,
                                2.0,
                                theme::category_color(cat, state.config.theme),
                            );
                            ui.label(RichText::new(cat.label()).small().color(t.text_primary));
                            ui.label(
                                RichText::new(format_bytes(bytes))
                                    .small()
                                    .monospace()
                                    .color(t.text_secondary),
                            );
                        });
                    }
                });
            });
        }

        if !state.cached_top_extensions.is_empty() {
            cols[1].label(
                RichText::new("Top File Types")
                    .strong()
                    .color(t.text_primary),
            );
            cols[1].add_space(8.0);
            artwork::render_top_extensions(
                &mut cols[1],
                &state.cached_top_extensions,
                state.config.theme,
            );
        }
    });

    // 9. Actionable Post-Scan Row: Recommended Safe Cleanup + Largest Individual Files
    let has_low_risk = state
        .cleanup_candidates
        .iter()
        .any(|c| c.risk == RiskLevel::LowRisk);
    let has_top_files = state
        .active_scan
        .as_ref()
        .is_some_and(|s| !s.top_files.is_empty());

    if has_low_risk || has_top_files {
        ui.add_space(24.0);
        let mut quick_trash_idx: Option<usize> = None;
        let mut go_to_cleanup = false;

        ui.columns(2, |cols| {
            // Left: Quick Safe Cleanup Recommendations (Low Risk -> Move to Trash directly!)
            egui::Sides::new().show(
                &mut cols[0],
                |ui| {
                    ui.label(
                        RichText::new("Recommended to Clean (Low Risk)")
                            .strong()
                            .color(t.text_primary),
                    );
                },
                |ui| {
                    if ui.small_button("Open Cleanup").clicked() {
                        go_to_cleanup = true;
                    }
                },
            );
            cols[0].add_space(8.0);

            if has_low_risk {
                for (idx, cand) in state
                    .cleanup_candidates
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.risk == RiskLevel::LowRisk)
                    .take(5)
                {
                    let short_name = cand
                        .path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| cand.path.display().to_string());
                    egui::Sides::new().show(
                        &mut cols[0],
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{short_name} ({})",
                                        cand.category.label()
                                    ))
                                    .small()
                                    .color(t.text_primary),
                                )
                                .truncate(),
                            )
                            .on_hover_text(format!(
                                "{}\n{}",
                                cand.path.display(),
                                cand.evidence
                            ));
                        },
                        |ui| {
                            if ui.small_button("Trash").clicked() {
                                quick_trash_idx = Some(idx);
                            }
                            ui.label(
                                RichText::new(format_bytes(cand.size_bytes))
                                    .small()
                                    .monospace()
                                    .color(t.positive),
                            );
                        },
                    );
                    cols[0].add_space(4.0);
                }
            } else {
                cols[0].label(
                    RichText::new("No low-risk cleanup items pending.")
                        .small()
                        .color(t.text_secondary),
                );
            }

            // Right: Largest Individual Files
            cols[1].label(
                RichText::new("Largest Individual Files")
                    .strong()
                    .color(t.text_primary),
            );
            cols[1].add_space(8.0);

            if let Some(scan) = &state.active_scan {
                for file in scan.top_files.iter().take(5) {
                    egui::Sides::new().show(
                        &mut cols[1],
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&file.name).small().color(t.text_primary),
                                )
                                .truncate(),
                            )
                            .on_hover_text(file.path.display().to_string());
                        },
                        |ui| {
                            if ui.small_button("Reveal").clicked() {
                                actions.push(UiAction::RevealInFileManager(file.path.clone()));
                            }
                            ui.label(
                                RichText::new(format_bytes(file.logical_size))
                                    .small()
                                    .monospace()
                                    .color(t.text_secondary),
                            );
                        },
                    );
                    cols[1].add_space(4.0);
                }
            }
        });

        if go_to_cleanup {
            state.nav = NavSection::Cleanup;
        }
        if let Some(idx) = quick_trash_idx
            && let Some(cand) = state.cleanup_candidates.get(idx)
        {
            let mut single = cand.clone();
            single.selected = true;
            let preview = preview_cleanup(&[single], CleanupActionMode::Trash);
            actions.push(UiAction::ExecuteCleanup { preview });
        }
    }
}

fn render_inline_status(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);
    let mut cancel_cleanup = false;
    egui::Frame::NONE
        .fill(t.bg_secondary)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            egui::Sides::new().show(
                ui,
                |ui| {
                    if state.cleaning {
                        artwork::paint_activity_spinner(ui, 15.0, t.warning);
                        if let Some(p) = &state.cleanup_progress {
                            let remaining = p.total.saturating_sub(p.processed);
                            let pct = if p.total > 0 {
                                (p.processed as f64 / p.total as f64) * 100.0
                            } else {
                                0.0
                            };
                            ui.label(
                                RichText::new(format!(
                                    "Cleaning: {} / {} ({pct:.1}%) · {} remaining · {} freed",
                                    format_count(p.processed as u64),
                                    format_count(p.total as u64),
                                    format_count(remaining as u64),
                                    format_bytes(p.freed_bytes)
                                ))
                                .small()
                                .monospace()
                                .color(t.warning),
                            );
                        } else {
                            ui.label(
                                RichText::new(if state.cleaning_label.is_empty() {
                                    "Moving selected items to Trash..."
                                } else {
                                    &state.cleaning_label
                                })
                                .small()
                                .color(t.warning),
                            );
                        }
                    } else if state.scanning {
                        artwork::paint_activity_spinner(ui, 15.0, t.accent);
                        if let Some(p) = &state.scan_progress {
                            let status = if p.paused { "Paused" } else { "Scanning" };
                            ui.label(
                                RichText::new(format!(
                                    "{status} · {} files · {} dirs · {} · {} errors",
                                    format_count(p.scanned_files),
                                    format_count(p.scanned_dirs),
                                    format_bytes(p.scanned_bytes),
                                    format_count(p.error_count)
                                ))
                                .small()
                                .monospace()
                                .color(t.accent),
                            );
                        } else {
                            ui.label(RichText::new("Scanning...").small().color(t.accent));
                        }
                    } else if let Some((all_ok, msg)) = &state.last_cleanup_banner {
                        ui.label(RichText::new(msg).small().color(if *all_ok {
                            t.positive
                        } else {
                            t.warning
                        }));
                    } else {
                        ui.label(
                            RichText::new(&state.status_message)
                                .small()
                                .color(t.text_primary),
                        );
                    }
                },
                |ui| {
                    if state.cleaning {
                        if ui.small_button("Cancel").clicked() {
                            cancel_cleanup = true;
                        }
                    } else if let Some(scan) = &state.active_scan {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{} files · {} dirs · {}",
                                    format_count(scan.file_count),
                                    format_count(scan.dir_count),
                                    scan.root_path.display()
                                ))
                                .small()
                                .monospace()
                                .color(t.text_secondary),
                            )
                            .truncate(),
                        );
                    }
                },
            );

            if state.cleaning
                && let Some(p) = &state.cleanup_progress
                && p.total > 0
            {
                ui.add_space(6.0);
                let frac = (p.processed as f32 / p.total as f32).clamp(0.0, 1.0);
                let w = ui.available_width().max(80.0);
                let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(w, 5.0), Sense::hover());
                ui.painter().rect_filled(bar_rect, 2.0, t.bg_primary);
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        bar_rect.min,
                        Pos2::new(bar_rect.left() + w * frac, bar_rect.bottom()),
                    ),
                    2.0,
                    t.warning,
                );
            }
        });
    if cancel_cleanup {
        actions.push(UiAction::CancelCleanup);
    }
}

fn render_segmented_bar(ui: &mut egui::Ui, state: &mut UiState, total: u64, available: u64) {
    let t = theme::tokens(state.config.theme);
    let bar_height = 22.0;
    let width = ui.available_width().max(100.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, bar_height), Sense::hover());

    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), t.bg_secondary);

    let Some(scan) = &state.active_scan else {
        if total > 0 {
            let used_w = ((total.saturating_sub(available)) as f64 / total as f64) as f32 * width;
            let used_rect = Rect::from_min_max(
                rect.min,
                Pos2::new((rect.left() + used_w).min(rect.right()), rect.bottom()),
            );
            ui.painter()
                .rect_filled(used_rect, CornerRadius::same(4), t.accent);
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Run a scan to break down used space into mutually exclusive categories.",
            )
            .small()
            .color(t.text_secondary),
        );
        return;
    };

    let denom = total.max(scan.categories.total()).max(1) as f64;
    let mut cursor_x = rect.left();
    let mut clicked_cat: Option<StorageCategory> = None;

    for &(cat, bytes) in &state.cached_segments {
        let seg_w = (bytes as f64 / denom) as f32 * width;
        if seg_w < 1.5 {
            continue;
        }
        let seg_rect = Rect::from_min_max(
            Pos2::new(cursor_x, rect.top()),
            Pos2::new((cursor_x + seg_w).min(rect.right()), rect.bottom()),
        );
        let color = theme::category_color(cat, state.config.theme);
        ui.painter().rect_filled(seg_rect, 0.0, color);

        let resp = ui.interact(
            seg_rect,
            ui.scope_id().with(("seg-bar", cat as u8)),
            Sense::click(),
        );
        if resp.clicked() {
            clicked_cat = Some(cat);
        }
        resp.on_hover_text(format!(
            "{}: {} ({})",
            cat.label(),
            format_bytes(bytes),
            format_percent(bytes as f64 / denom)
        ));

        cursor_x = seg_rect.right();
    }

    if let Some(cat) = clicked_cat {
        state.inspected_category = if state.inspected_category == Some(cat) {
            None
        } else {
            Some(cat)
        };
    }

    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(14.0, 6.0);
        for &(cat, bytes) in &state.cached_segments {
            let color = theme::category_color(cat, state.config.theme);
            let is_inspected = state.inspected_category == Some(cat);
            let resp = ui
                .horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                    ui.painter().rect_filled(dot, 2.0, color);
                    let lbl = RichText::new(cat.label()).small().color(if is_inspected {
                        t.accent
                    } else {
                        t.text_primary
                    });
                    ui.label(if is_inspected { lbl.strong() } else { lbl });
                    ui.label(
                        RichText::new(format_bytes(bytes))
                            .small()
                            .monospace()
                            .color(t.text_secondary),
                    );
                })
                .response;
            if resp
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                state.inspected_category = if is_inspected { None } else { Some(cat) };
            }
        }
        if available > 0 {
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                ui.painter().rect_filled(dot, 2.0, t.bg_secondary);
                ui.label(RichText::new("Available").small().color(t.text_primary));
                ui.label(
                    RichText::new(format_bytes(available))
                        .small()
                        .monospace()
                        .color(t.text_secondary),
                );
            });
        }
    });

    if scan.unaccounted_bytes > 0 {
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "Note: {} reported as used by the OS could not be attributed during scanning (permissions, system snapshots, or filesystem metadata).",
                format_bytes(scan.unaccounted_bytes)
            ))
            .small()
            .color(t.text_secondary),
        );
    }
}

fn metric_block(ui: &mut egui::Ui, label: &str, value: &str, t: theme::DesignTokens) {
    metric_block_colored(ui, label, value, t.text_primary, t);
}

fn metric_block_colored(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    color: egui::Color32,
    t: theme::DesignTokens,
) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).small().color(t.text_secondary));
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                RichText::new(value)
                    .size(16.5)
                    .monospace()
                    .strong()
                    .color(color),
            )
            .truncate(),
        );
    });
}

fn delta_block(ui: &mut egui::Ui, label: &str, delta: Option<i64>, t: theme::DesignTokens) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).small().color(t.text_secondary));
        ui.add_space(2.0);
        match delta {
            Some(d) => {
                let color = if d > 0 {
                    t.warning
                } else if d < 0 {
                    t.positive
                } else {
                    t.text_secondary
                };
                ui.label(
                    RichText::new(format_signed_bytes(d))
                        .size(14.5)
                        .monospace()
                        .color(color),
                );
            }
            None => {
                ui.label(
                    RichText::new("—")
                        .size(14.5)
                        .monospace()
                        .color(t.text_secondary),
                );
            }
        }
    });
}
