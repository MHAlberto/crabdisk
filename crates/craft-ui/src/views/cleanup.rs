use crate::artwork;
use crate::state::{CleanupFilterKey, UiAction, UiState};
use crate::theme;
use craft_cleanup::preview_cleanup;
use craft_core::format::{format_bytes, format_count, format_timestamp};
use craft_core::model::{CleanupActionMode, CleanupCategory, RiskLevel};
use egui::{Pos2, Rect, RichText, Sense, Vec2};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);

    let selected_count = state
        .cleanup_candidates
        .iter()
        .filter(|c| c.selected)
        .count();
    let selected_bytes: u64 = state
        .cleanup_candidates
        .iter()
        .filter(|c| c.selected)
        .map(|c| c.size_bytes)
        .sum();

    let mut do_preview = false;
    let mut do_clear = false;
    let mut do_select_low = false;

    egui::Sides::new().show(
        ui,
        |ui| {
            ui.label(
                RichText::new("Safe Cleanup")
                    .heading()
                    .color(t.text_primary),
            );
        },
        |ui| {
            if ui
                .add_enabled(
                    selected_count > 0 && !state.cleaning,
                    egui::Button::new(format!(
                        "Preview ({selected_count} · {})",
                        format_bytes(selected_bytes)
                    )),
                )
                .clicked()
            {
                do_preview = true;
            }
            if ui.button("Open Recycle Bin").clicked() {
                actions.push(UiAction::OpenSystemTrash);
            }
            if ui.button("Clear Selection").clicked() {
                do_clear = true;
            }
            if ui.button("Select Low Risk").clicked() {
                do_select_low = true;
            }
        },
    );

    if do_preview {
        state.cleanup_preview = Some(preview_cleanup(
            &state.cleanup_candidates,
            state.cleanup_mode,
        ));
        state.cleanup_confirm_permanent = false;
    }
    if do_clear {
        for c in &mut state.cleanup_candidates {
            c.selected = false;
        }
        state.cleanup_preview = None;
    }
    if do_select_low {
        for c in &mut state.cleanup_candidates {
            if c.risk == RiskLevel::LowRisk {
                c.selected = true;
            }
        }
    }

    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Pipeline: Detect -> Classify -> Evidence -> Select -> Preview -> Confirm -> Re-validate -> Move to Trash (default) -> Audit Log.",
        )
        .small()
        .color(t.text_secondary),
    );
    ui.add_space(10.0);

    // Risk, category, search & mode controls
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut state.cleanup_risk_filter, None, "All Risk");
        ui.selectable_value(
            &mut state.cleanup_risk_filter,
            Some(RiskLevel::LowRisk),
            "Low Risk",
        );
        ui.selectable_value(
            &mut state.cleanup_risk_filter,
            Some(RiskLevel::ReviewRequired),
            "Review",
        );

        ui.add_space(6.0);
        egui::ComboBox::from_id_salt("cleanup-cat-filter")
            .selected_text(
                state
                    .cleanup_category_filter
                    .map(|c| c.label())
                    .unwrap_or("All Categories"),
            )
            .width(145.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.cleanup_category_filter, None, "All Categories");
                for cat in [
                    CleanupCategory::TempFiles,
                    CleanupCategory::RegenerableCaches,
                    CleanupCategory::OldBuilds,
                    CleanupCategory::DownloadedInstallers,
                    CleanupCategory::AppLogs,
                    CleanupCategory::DuplicateFiles,
                ] {
                    ui.selectable_value(&mut state.cleanup_category_filter, Some(cat), cat.label());
                }
            });

        ui.add(
            egui::TextEdit::singleline(&mut state.cleanup_search)
                .hint_text("Filter path...")
                .desired_width(160.0),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.selectable_value(
                &mut state.cleanup_mode,
                CleanupActionMode::Permanent,
                "Permanent (Fast)",
            )
            .on_hover_text(
                "Bypasses Recycle Bin: frees disk space immediately and skips locked files gracefully. Requires explicit confirmation.",
            );
            ui.selectable_value(
                &mut state.cleanup_mode,
                CleanupActionMode::Trash,
                "Trash (Default)",
            )
            .on_hover_text(
                "Moves items to your OS Recycle Bin (recoverable, but disk space is only freed after emptying Recycle Bin).",
            );
        });
    });

    ui.add_space(10.0);

    // Live animated progress bar with processed/remaining count, percentage, freed bytes, skipped count, and Cancel
    if state.cleaning {
        let mut cancel_clicked = false;
        let action_verb = match state.cleanup_mode {
            CleanupActionMode::Trash => "Moving to Trash",
            CleanupActionMode::Permanent => "Deleting permanently",
        };
        egui::Frame::NONE
            .fill(t.bg_secondary)
            .corner_radius(egui::CornerRadius::same(4))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                egui::Sides::new().show(
                    ui,
                    |ui| {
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
                                    "{action_verb}: {} / {} ({pct:.1}%) · {} remaining · {} freed · {} skipped",
                                    format_count(p.processed as u64),
                                    format_count(p.total as u64),
                                    format_count(remaining as u64),
                                    format_bytes(p.freed_bytes),
                                    format_count(p.skipped as u64)
                                ))
                                .small()
                                .monospace()
                                .color(t.warning),
                            );
                        } else {
                            ui.label(
                                RichText::new(if state.cleaning_label.is_empty() {
                                    format!("{action_verb}...")
                                } else {
                                    state.cleaning_label.clone()
                                })
                                .small()
                                .color(t.warning),
                            );
                        }
                    },
                    |ui| {
                        if ui.small_button("Cancel").clicked() {
                            cancel_clicked = true;
                        }
                    },
                );

                ui.add_space(6.0);
                if let Some(p) = &state.cleanup_progress
                    && p.total > 0
                {
                    let frac = (p.processed as f32 / p.total as f32).clamp(0.0, 1.0);
                    let w = ui.available_width().max(80.0);
                    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
                    ui.painter().rect_filled(bar_rect, 2.0, t.bg_primary);
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            bar_rect.min,
                            Pos2::new(bar_rect.left() + w * frac, bar_rect.bottom()),
                        ),
                        2.0,
                        t.warning,
                    );
                    if !p.current_path.as_os_str().is_empty() {
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(p.current_path.display().to_string())
                                    .small()
                                    .monospace()
                                    .color(t.text_secondary),
                            )
                            .truncate(),
                        );
                    }
                } else {
                    artwork::paint_indeterminate_bar(ui, 6.0, t.warning, state.config.theme);
                }
            });
        if cancel_clicked {
            actions.push(UiAction::CancelCleanup);
        }
        ui.add_space(8.0);
    }

    // Clear feedback banner after running a cleanup (with Rescan button & Recycle Bin note)
    if let Some((all_ok, msg)) = state.last_cleanup_banner.clone() {
        let mut dismiss = false;
        let mut rescan = false;
        egui::Frame::NONE
            .fill(t.bg_secondary)
            .corner_radius(egui::CornerRadius::same(4))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&msg).small().color(if all_ok {
                                t.positive
                            } else {
                                t.warning
                            }));
                            if state.cleanup_mode == CleanupActionMode::Trash {
                                ui.label(
                                    RichText::new(
                                        "Tip: Items moved to Trash remain in $Recycle.Bin until you empty the Windows Recycle Bin.",
                                    )
                                    .small()
                                    .color(t.text_secondary),
                                );
                            }
                        });
                    },
                    |ui| {
                        if ui.small_button("Dismiss").clicked() {
                            dismiss = true;
                        }
                        if state.selected_volume().is_some()
                            && !state.scanning
                            && ui.small_button("Rescan Volume").clicked()
                        {
                            rescan = true;
                        }
                    },
                );
            });
        if dismiss {
            state.last_cleanup_banner = None;
        }
        if rescan && let Some(vol) = state.selected_volume() {
            actions.push(UiAction::ScanVolume(vol.stable_id.clone()));
        }
        ui.add_space(8.0);
    }

    // Preview & Confirmation Panel (Steps 5 & 6)
    if let Some(preview) = state.cleanup_preview.clone() {
        egui::Frame::NONE
            .fill(t.bg_secondary)
            .inner_margin(egui::Margin::same(12))
            .corner_radius(egui::CornerRadius::same(4))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Cleanup Preview — Confirmation Required")
                        .strong()
                        .color(t.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{} items · {} to reclaim · Low Risk: {} · Review: {} · Mode: {}",
                        preview.selected_count,
                        format_bytes(preview.total_bytes),
                        preview.low_risk_count,
                        preview.review_required_count,
                        match preview.mode {
                            CleanupActionMode::Trash => "System Trash",
                            CleanupActionMode::Permanent => "PERMANENT DELETE",
                        }
                    ))
                    .small()
                    .monospace()
                    .color(t.text_primary),
                );
                if preview.blocked_protected_count > 0 {
                    ui.label(
                        RichText::new(format!(
                            "{} protected items were automatically excluded.",
                            preview.blocked_protected_count
                        ))
                        .small()
                        .color(t.danger),
                    );
                }

                if preview.mode == CleanupActionMode::Permanent {
                    ui.add_space(6.0);
                    ui.checkbox(
                        &mut state.cleanup_confirm_permanent,
                        RichText::new(
                            "I understand these files will be permanently deleted and cannot be recovered from Trash.",
                        )
                        .small()
                        .color(t.danger),
                    );
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let can_run = preview.selected_count > 0
                        && !state.cleaning
                        && (preview.mode == CleanupActionMode::Trash
                            || state.cleanup_confirm_permanent);
                    if ui
                        .add_enabled(can_run, egui::Button::new("Confirm & Execute"))
                        .clicked()
                    {
                        actions.push(UiAction::ExecuteCleanup {
                            preview: preview.clone(),
                        });
                        state.cleanup_preview = None;
                        state.cleanup_confirm_permanent = false;
                    }
                    if ui.button("Cancel Preview").clicked() {
                        state.cleanup_preview = None;
                    }
                });
            });
        ui.add_space(10.0);
    }

    let filter_key = CleanupFilterKey {
        generation: state.data_generation,
        candidate_len: state.cleanup_candidates.len(),
        risk: state.cleanup_risk_filter,
        category: state.cleanup_category_filter,
        search: state.cleanup_search.trim().to_ascii_lowercase(),
    };
    if state.cleanup_cache_key.as_ref() != Some(&filter_key) {
        let risk_filter = filter_key.risk;
        let cat_filter = filter_key.category;
        let search_q = &filter_key.search;
        state.cached_cleanup_indices = state
            .cleanup_candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                risk_filter.is_none_or(|rf| c.risk == rf)
                    && cat_filter.is_none_or(|cf| c.category == cf)
                    && (search_q.is_empty()
                        || c.path
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .contains(search_q))
            })
            .map(|(i, _)| i)
            .collect();
        state.cleanup_cache_key = Some(filter_key);
    }
    let visible_indices = std::mem::take(&mut state.cached_cleanup_indices);

    ui.label(
        RichText::new(format!(
            "{} candidates shown",
            format_count(visible_indices.len() as u64)
        ))
        .small()
        .color(t.text_secondary),
    );
    ui.add_space(6.0);

    let audit_reserve = if state.cleanup_events.is_empty() {
        0.0
    } else {
        110.0
    };
    let list_height = (ui.available_height() - audit_reserve).max(160.0);
    let row_height = 42.0;

    if visible_indices.is_empty() {
        ui.label(
            RichText::new("No cleanup candidates detected in the current scan.")
                .color(t.text_secondary),
        );
    } else {
        let total_w = (ui.available_width() - 14.0).max(460.0);
        let right_w = 150.0;
        let main_w = (total_w - right_w - 40.0).max(200.0);

        egui::ScrollArea::vertical()
            .id_salt("cleanup-virtual-candidates")
            .max_height(list_height)
            .auto_shrink([false, false])
            .show_rows(ui, row_height, visible_indices.len(), |ui, range| {
                for pos in range {
                    let idx = visible_indices[pos];
                    let cand = &mut state.cleanup_candidates[idx];
                    let risk_color = match cand.risk {
                        RiskLevel::LowRisk => t.positive,
                        RiskLevel::ReviewRequired => t.warning,
                        RiskLevel::Protected => t.danger,
                    };

                    ui.horizontal(|ui| {
                        ui.set_height(row_height);
                        let selectable = cand.risk != RiskLevel::Protected && !state.cleaning;
                        ui.add_enabled_ui(selectable, |ui| {
                            ui.checkbox(&mut cand.selected, "");
                        });

                        ui.allocate_ui_with_layout(
                            Vec2::new(main_w, row_height),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                ui.set_min_width(main_w);
                                ui.set_max_width(main_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(cand.path.display().to_string())
                                            .small()
                                            .monospace()
                                            .color(t.text_primary),
                                    )
                                    .truncate(),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(cand.category.label())
                                            .small()
                                            .color(t.text_secondary),
                                    );
                                    ui.label(
                                        RichText::new(cand.risk.label()).small().color(risk_color),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&cand.evidence)
                                                .small()
                                                .color(t.text_secondary),
                                        )
                                        .truncate(),
                                    );
                                });
                            },
                        );

                        ui.allocate_ui_with_layout(
                            Vec2::new(right_w, row_height),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.small_button("Reveal").clicked() {
                                    actions.push(UiAction::RevealInFileManager(cand.path.clone()));
                                }
                                ui.label(
                                    RichText::new(format_bytes(cand.size_bytes))
                                        .small()
                                        .monospace()
                                        .color(t.text_primary),
                                );
                            },
                        );
                    });
                }
            });
    }
    state.cached_cleanup_indices = visible_indices;

    // Compact Audit Log (Step 9)
    if !state.cleanup_events.is_empty() {
        ui.add_space(10.0);
        ui.label(
            RichText::new("Recent Cleanup Audit Log")
                .small()
                .strong()
                .color(t.text_primary),
        );
        ui.add_space(4.0);
        for ev in state.cleanup_events.iter().take(4) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format_timestamp(Some(ev.timestamp)))
                        .small()
                        .monospace()
                        .color(t.text_secondary),
                );
                ui.label(
                    RichText::new(if ev.success { "OK" } else { "SKIPPED" })
                        .small()
                        .color(if ev.success { t.positive } else { t.warning }),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{} — {}", ev.path.display(), ev.detail))
                            .small()
                            .monospace()
                            .color(t.text_secondary),
                    )
                    .truncate(),
                );
            });
        }
    }
}
