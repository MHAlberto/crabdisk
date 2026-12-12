use crate::artwork;
use crate::state::{NavSection, UiAction, UiState};
use crate::theme;
use craft_core::format::{format_bytes, format_timestamp};
use craft_core::model::{CleanupCandidate, CleanupCategory, RiskLevel};
use egui::{RichText, Vec2};

enum DupRow {
    GroupHeader(usize),
    CopyRow { group_idx: usize, copy_idx: usize },
}

pub fn render(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);

    egui::Sides::new().show(
        ui,
        |ui| {
            ui.label(
                RichText::new("Duplicate Files")
                    .heading()
                    .color(t.text_primary),
            );
        },
        |ui| {
            if ui
                .add_enabled(
                    !state.duplicates_scanning,
                    egui::Button::new("Scan Folder for Duplicates..."),
                )
                .clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                actions.push(UiAction::RunDuplicateScan(folder));
            }
            if let Some(scan) = &state.active_scan {
                let root = scan.root_path.clone();
                if ui
                    .add_enabled(
                        !state.duplicates_scanning,
                        egui::Button::new("Scan Current Root"),
                    )
                    .clicked()
                {
                    actions.push(UiAction::RunDuplicateScan(root));
                }
            }
        },
    );

    ui.add_space(6.0);
    ui.label(
        RichText::new(
            "5-phase verification: exact size -> singleton filter -> partial hash -> full BLAKE3 hash -> byte-for-byte check. At least one copy in every group is always protected from selection.",
        )
        .small()
        .color(t.text_secondary),
    );
    ui.add_space(14.0);

    if state.duplicates_scanning {
        ui.horizontal(|ui| {
            artwork::paint_activity_spinner(ui, 16.0, t.accent);
            ui.label(RichText::new("Hashing and verifying duplicate files...").color(t.accent));
        });
        return;
    }

    if state.duplicate_groups.is_empty() {
        ui.label(
            RichText::new(
                "No duplicate groups loaded. Run a duplicate scan on a folder or your current scan root.",
            )
            .color(t.text_secondary),
        );
        return;
    }

    let total_recoverable: u64 = state
        .duplicate_groups
        .iter()
        .map(|g| g.recoverable_bytes())
        .sum();
    let selected_count: usize = state
        .duplicate_groups
        .iter()
        .flat_map(|g| g.copies.iter())
        .filter(|c| c.selected_for_removal)
        .count();

    let mut stage_selected = false;
    let mut select_all_keep_oldest = false;

    egui::Sides::new().show(
        ui,
        |ui| {
            ui.label(
                RichText::new(format!(
                    "{} exact groups · Potentially recoverable: {}",
                    state.duplicate_groups.len(),
                    format_bytes(total_recoverable)
                ))
                .monospace()
                .color(t.text_primary),
            );
        },
        |ui| {
            if ui
                .add_enabled(
                    selected_count > 0,
                    egui::Button::new(format!("Stage {selected_count} Selected for Cleanup")),
                )
                .clicked()
            {
                stage_selected = true;
            }
            if ui.button("Select All (Keep Oldest)").clicked() {
                select_all_keep_oldest = true;
            }
        },
    );

    if select_all_keep_oldest {
        for group in &mut state.duplicate_groups {
            let mut kept_one = false;
            for copy in &mut group.copies {
                if copy.is_hardlink_peer {
                    copy.selected_for_removal = false;
                } else if !kept_one {
                    copy.selected_for_removal = false;
                    kept_one = true;
                } else {
                    copy.selected_for_removal = true;
                }
            }
        }
    }

    if stage_selected {
        for group in &state.duplicate_groups {
            for copy in &group.copies {
                if copy.selected_for_removal {
                    let id = format!("dup::{}", copy.path.display());
                    if let Some(existing) = state.cleanup_candidates.iter_mut().find(|c| c.id == id)
                    {
                        existing.selected = true;
                    } else {
                        state.cleanup_candidates.push(CleanupCandidate {
                            id,
                            path: copy.path.clone(),
                            size_bytes: group.file_size,
                            category: CleanupCategory::DuplicateFiles,
                            risk: RiskLevel::ReviewRequired,
                            evidence: format!(
                                "Verified BLAKE3 duplicate ({} copies; another copy preserved).",
                                group.copies.len()
                            ),
                            modified_at: copy.modified_at,
                            is_dir: false,
                            selected: true,
                        });
                    }
                }
            }
        }
        state.recompute_overview_caches();
        state.nav = NavSection::Cleanup;
        return;
    }

    ui.add_space(10.0);

    // Flatten groups into virtualized rows so thousands of duplicate groups render at 60 FPS!
    let mut flat_rows = Vec::new();
    for (g_idx, group) in state.duplicate_groups.iter().enumerate() {
        flat_rows.push(DupRow::GroupHeader(g_idx));
        for c_idx in 0..group.copies.len() {
            flat_rows.push(DupRow::CopyRow {
                group_idx: g_idx,
                copy_idx: c_idx,
            });
        }
    }

    let row_height = 28.0;
    let total_w = (ui.available_width() - 14.0).max(460.0);
    let right_w = 190.0;
    let path_w = (total_w - right_w - 50.0).max(180.0);

    egui::ScrollArea::vertical()
        .id_salt("duplicates-virtual-rows")
        .auto_shrink([false, false])
        .show_rows(ui, row_height, flat_rows.len(), |ui, range| {
            for pos in range {
                match flat_rows[pos] {
                    DupRow::GroupHeader(g_idx) => {
                        let group = &state.duplicate_groups[g_idx];
                        ui.horizontal(|ui| {
                            ui.set_height(row_height);
                            ui.label(
                                RichText::new(format!(
                                    "{} × {} copies · Recoverable: {}",
                                    format_bytes(group.file_size),
                                    group.copies.len(),
                                    format_bytes(group.recoverable_bytes())
                                ))
                                .strong()
                                .monospace()
                                .color(t.text_primary),
                            );
                            if group.hardlink_count > 0 {
                                ui.label(
                                    RichText::new(format!("({} hard links)", group.hardlink_count))
                                        .small()
                                        .color(t.text_secondary),
                                );
                            }
                            ui.label(
                                RichText::new(format!(
                                    "BLAKE3 {}…",
                                    &group.hash_blake3[..12.min(group.hash_blake3.len())]
                                ))
                                .small()
                                .monospace()
                                .color(t.text_secondary),
                            );
                        });
                    }
                    DupRow::CopyRow {
                        group_idx,
                        copy_idx,
                    } => {
                        let kept_count = state.duplicate_groups[group_idx]
                            .copies
                            .iter()
                            .filter(|c| !c.selected_for_removal && !c.is_hardlink_peer)
                            .count();
                        let copy = &mut state.duplicate_groups[group_idx].copies[copy_idx];

                        ui.horizontal(|ui| {
                            ui.set_height(row_height);
                            ui.add_space(12.0);
                            let can_select = !copy.is_hardlink_peer
                                && (copy.selected_for_removal || kept_count > 1);
                            ui.add_enabled_ui(can_select, |ui| {
                                ui.checkbox(&mut copy.selected_for_removal, "");
                            });

                            ui.allocate_ui_with_layout(
                                Vec2::new(path_w, row_height),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_width(path_w);
                                    ui.set_max_width(path_w);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(copy.path.display().to_string())
                                                .small()
                                                .monospace()
                                                .color(if copy.is_hardlink_peer {
                                                    t.text_secondary
                                                } else {
                                                    t.text_primary
                                                }),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(copy.path.display().to_string());
                                    if copy.is_hardlink_peer {
                                        ui.label(
                                            RichText::new("Hard Link").small().color(t.accent),
                                        );
                                    }
                                },
                            );

                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, row_height),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("Reveal").clicked() {
                                        actions
                                            .push(UiAction::RevealInFileManager(copy.path.clone()));
                                    }
                                    ui.label(
                                        RichText::new(format_timestamp(copy.modified_at))
                                            .small()
                                            .monospace()
                                            .color(t.text_secondary),
                                    );
                                },
                            );
                        });
                    }
                }
            }
        });
}
