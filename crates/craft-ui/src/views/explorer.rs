use crate::state::{
    ExplorerCacheKey, ExplorerMode, ExplorerRow as RowItem, ExplorerSort, UiAction, UiState,
};
use crate::theme;
use crate::treemap::{TreemapInput, layout_squarified};
use craft_core::format::{
    format_bytes, format_count, format_percent, format_signed_bytes, format_timestamp,
};
use craft_core::model::DirNode;
use egui::{CornerRadius, Pos2, Rect, RichText, Sense, Vec2};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);

    ui.horizontal(|ui| {
        ui.label(RichText::new("Explorer").heading().color(t.text_primary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .selectable_label(state.explorer_mode == ExplorerMode::Treemap, "Treemap")
                .clicked()
            {
                state.explorer_mode = ExplorerMode::Treemap;
            }
            if ui
                .selectable_label(state.explorer_mode == ExplorerMode::TreeView, "Tree View")
                .clicked()
            {
                state.explorer_mode = ExplorerMode::TreeView;
            }
        });
    });

    ui.add_space(10.0);

    let Some(scan) = state.active_scan.as_ref() else {
        ui.label(
            RichText::new("No scan loaded. Analyze a volume or folder from Overview or Disks.")
                .color(t.text_secondary),
        );
        return;
    };

    // Resolve current directory node from breadcrumb segments
    let current_node = resolve_node(&scan.root_tree, &state.explorer_path);
    let current_path = current_node.path.clone();
    let current_name = current_node.name.clone();
    let parent_size = current_node.logical_size.max(1);

    // Breadcrumbs & Controls (with Up button)
    ui.horizontal_wrapped(|ui| {
        if !state.explorer_path.is_empty() && ui.small_button("Up").clicked() {
            state.explorer_path.pop();
        }
        if ui.small_button(&scan.root_tree.name).clicked() {
            state.explorer_path.clear();
        }
        let crumbs = state.explorer_path.clone();
        for (idx, seg) in crumbs.iter().enumerate() {
            ui.label(RichText::new("/").color(t.text_secondary));
            if ui.small_button(seg).clicked() {
                state.explorer_path.truncate(idx + 1);
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Track Folder").clicked() {
                actions.push(UiAction::TrackTarget {
                    kind: "folder".to_string(),
                    target_key: current_path.to_string_lossy().to_string(),
                    label: current_name.clone(),
                });
            }
            if ui.small_button("Reveal").clicked() {
                actions.push(UiAction::RevealInFileManager(current_path.clone()));
            }
        });
    });

    ui.add_space(8.0);

    // Filter & Sort Toolbar
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.explorer_search)
                .hint_text("Filter by name...")
                .desired_width(220.0),
        );

        egui::ComboBox::from_id_salt("explorer-sort")
            .selected_text(match state.explorer_sort {
                ExplorerSort::SizeDesc => "Sort: Size",
                ExplorerSort::NameAsc => "Sort: Name",
                ExplorerSort::FilesDesc => "Sort: Files",
                ExplorerSort::ModifiedDesc => "Sort: Modified",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.explorer_sort, ExplorerSort::SizeDesc, "Size");
                ui.selectable_value(&mut state.explorer_sort, ExplorerSort::NameAsc, "Name");
                ui.selectable_value(&mut state.explorer_sort, ExplorerSort::FilesDesc, "Files");
                ui.selectable_value(
                    &mut state.explorer_sort,
                    ExplorerSort::ModifiedDesc,
                    "Modified",
                );
            });

        if let Some(cat) = state.explorer_category_filter
            && ui
                .small_button(format!("Category: {}  ×", cat.label()))
                .clicked()
        {
            state.explorer_category_filter = None;
        }
    });

    ui.add_space(12.0);

    // Recompute sorted/filtered rows ONLY when scan, path, search, sort, or category changes.
    let cache_key = ExplorerCacheKey {
        generation: state.data_generation,
        path: state.explorer_path.clone(),
        search: state.explorer_search.trim().to_ascii_lowercase(),
        sort: state.explorer_sort,
        category: state.explorer_category_filter,
    };

    if state.explorer_cache_key.as_ref() != Some(&cache_key) {
        let query = &cache_key.search;
        let cat_filter = cache_key.category;
        let mut rows: Vec<RowItem> =
            Vec::with_capacity(current_node.children.len() + current_node.direct_files.len());

        for child in &current_node.children {
            if !query.is_empty() && !child.name.to_ascii_lowercase().contains(query) {
                continue;
            }
            if let Some(cf) = cat_filter
                && child.dominant_category != cf
            {
                continue;
            }
            rows.push(RowItem {
                name: child.name.clone(),
                path: child.path.clone(),
                logical_size: child.logical_size,
                allocated_size: child.allocated_size,
                file_count: child.file_count,
                dir_count: child.dir_count,
                modified_at: child.modified_at,
                historical_delta: child.historical_delta,
                category: child.dominant_category,
                is_dir: true,
            });
        }

        for file in &current_node.direct_files {
            if !query.is_empty() && !file.name.to_ascii_lowercase().contains(query) {
                continue;
            }
            if let Some(cf) = cat_filter
                && file.category != cf
            {
                continue;
            }
            rows.push(RowItem {
                name: file.name.clone(),
                path: file.path.clone(),
                logical_size: file.logical_size,
                allocated_size: file.allocated_size.unwrap_or(file.logical_size),
                file_count: 1,
                dir_count: 0,
                modified_at: file.modified_at,
                historical_delta: None,
                category: file.category,
                is_dir: false,
            });
        }

        match cache_key.sort {
            ExplorerSort::SizeDesc => rows.sort_by_key(|b| std::cmp::Reverse(b.logical_size)),
            ExplorerSort::NameAsc => rows.sort_by(|a, b| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            }),
            ExplorerSort::FilesDesc => rows.sort_by_key(|b| std::cmp::Reverse(b.file_count)),
            ExplorerSort::ModifiedDesc => rows.sort_by_key(|b| std::cmp::Reverse(b.modified_at)),
        }

        state.cached_explorer_rows = rows;
        state.explorer_cache_key = Some(cache_key);
    }

    let rows = std::mem::take(&mut state.cached_explorer_rows);
    match state.explorer_mode {
        ExplorerMode::TreeView => render_tree_view(ui, state, &rows, parent_size, actions),
        ExplorerMode::Treemap => render_treemap(ui, state, &rows, parent_size),
    }
    state.cached_explorer_rows = rows;
}

fn render_tree_view(
    ui: &mut egui::Ui,
    state: &mut UiState,
    rows: &[RowItem],
    parent_size: u64,
    actions: &mut Vec<UiAction>,
) {
    let t = theme::tokens(state.config.theme);

    let total_w = ui.available_width().max(520.0);
    let share_w = 110.0;
    let size_w = 88.0;
    let alloc_w = 88.0;
    let files_w = 80.0;
    let mod_w = 118.0;
    let delta_w = 72.0;
    let name_w =
        (total_w - share_w - size_w - alloc_w - files_w - mod_w - delta_w - 56.0).max(160.0);

    // Clickable Header row for quick sorting
    ui.horizontal(|ui| {
        ui.allocate_ui(Vec2::new(name_w, 20.0), |ui| {
            let lbl = if state.explorer_sort == ExplorerSort::NameAsc {
                "Name ^"
            } else {
                "Name"
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(lbl).small().color(t.text_secondary))
                        .frame(false),
                )
                .clicked()
            {
                state.explorer_sort = ExplorerSort::NameAsc;
            }
        });
        ui.allocate_ui(Vec2::new(share_w, 20.0), |ui| {
            ui.label(RichText::new("Share").small().color(t.text_secondary));
        });
        ui.allocate_ui(Vec2::new(size_w, 20.0), |ui| {
            let lbl = if state.explorer_sort == ExplorerSort::SizeDesc {
                "Logical v"
            } else {
                "Logical"
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(lbl).small().color(t.text_secondary))
                        .frame(false),
                )
                .clicked()
            {
                state.explorer_sort = ExplorerSort::SizeDesc;
            }
        });
        ui.allocate_ui(Vec2::new(alloc_w, 20.0), |ui| {
            ui.label(RichText::new("Allocated").small().color(t.text_secondary));
        });
        ui.allocate_ui(Vec2::new(files_w, 20.0), |ui| {
            let lbl = if state.explorer_sort == ExplorerSort::FilesDesc {
                "Items v"
            } else {
                "Items"
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(lbl).small().color(t.text_secondary))
                        .frame(false),
                )
                .clicked()
            {
                state.explorer_sort = ExplorerSort::FilesDesc;
            }
        });
        ui.allocate_ui(Vec2::new(mod_w, 20.0), |ui| {
            let lbl = if state.explorer_sort == ExplorerSort::ModifiedDesc {
                "Modified v"
            } else {
                "Modified"
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(lbl).small().color(t.text_secondary))
                        .frame(false),
                )
                .clicked()
            {
                state.explorer_sort = ExplorerSort::ModifiedDesc;
            }
        });
        ui.allocate_ui(Vec2::new(delta_w, 20.0), |ui| {
            ui.label(RichText::new("Delta").small().color(t.text_secondary));
        });
    });

    ui.add_space(4.0);

    // Virtualized row list occupying the full remaining height (no nested scrollbars!)
    let row_height = 28.0;
    let mut drill_into: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("explorer-virtual-rows")
        .auto_shrink([false, false])
        .show_rows(ui, row_height, rows.len(), |ui, range| {
            for idx in range {
                let item = &rows[idx];
                let share = item.logical_size as f64 / parent_size as f64;
                let color = theme::category_color(item.category, state.config.theme);

                let resp = ui.horizontal(|ui| {
                    ui.set_height(row_height);

                    ui.allocate_ui_with_layout(
                        Vec2::new(name_w, row_height),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let (dot, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                            ui.painter().rect_filled(dot, 1.5, color);
                            let label = if item.is_dir {
                                format!("{}/", item.name)
                            } else {
                                item.name.clone()
                            };
                            let lbl = ui
                                .add(
                                    egui::Label::new(RichText::new(label).color(if item.is_dir {
                                        t.text_primary
                                    } else {
                                        t.text_secondary
                                    }))
                                    .truncate()
                                    .sense(Sense::click()),
                                )
                                .on_hover_cursor(if item.is_dir {
                                    egui::CursorIcon::PointingHand
                                } else {
                                    egui::CursorIcon::Default
                                });
                            if lbl.clicked() && item.is_dir {
                                drill_into = Some(item.name.clone());
                            }
                        },
                    );

                    // Proportional bar
                    ui.allocate_ui(Vec2::new(share_w, row_height), |ui| {
                        ui.horizontal_centered(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::new(56.0, 6.0), Sense::hover());
                            ui.painter()
                                .rect_filled(rect, CornerRadius::same(2), t.bg_secondary);
                            let w = (share as f32 * 56.0).clamp(1.0, 56.0);
                            ui.painter().rect_filled(
                                Rect::from_min_max(
                                    rect.min,
                                    Pos2::new(rect.left() + w, rect.bottom()),
                                ),
                                CornerRadius::same(2),
                                color,
                            );
                            ui.label(
                                RichText::new(format_percent(share))
                                    .small()
                                    .monospace()
                                    .color(t.text_secondary),
                            );
                        });
                    });

                    ui.allocate_ui(Vec2::new(size_w, row_height), |ui| {
                        ui.label(
                            RichText::new(format_bytes(item.logical_size))
                                .small()
                                .monospace()
                                .color(t.text_primary),
                        );
                    });

                    ui.allocate_ui(Vec2::new(alloc_w, row_height), |ui| {
                        ui.label(
                            RichText::new(format_bytes(item.allocated_size))
                                .small()
                                .monospace()
                                .color(t.text_secondary),
                        );
                    });

                    ui.allocate_ui(Vec2::new(files_w, row_height), |ui| {
                        let count_label = if item.is_dir {
                            format!(
                                "{} / {}d",
                                format_count(item.file_count),
                                format_count(item.dir_count)
                            )
                        } else {
                            format_count(item.file_count)
                        };
                        ui.label(
                            RichText::new(count_label)
                                .small()
                                .monospace()
                                .color(t.text_secondary),
                        );
                    });

                    ui.allocate_ui(Vec2::new(mod_w, row_height), |ui| {
                        ui.label(
                            RichText::new(format_timestamp(item.modified_at))
                                .small()
                                .monospace()
                                .color(t.text_secondary),
                        );
                    });

                    let delta_text = item
                        .historical_delta
                        .map(format_signed_bytes)
                        .unwrap_or_else(|| "—".to_string());
                    ui.label(
                        RichText::new(delta_text)
                            .small()
                            .monospace()
                            .color(t.text_secondary),
                    );
                });

                resp.response.context_menu(|ui| {
                    if item.is_dir && ui.button("Open Folder").clicked() {
                        drill_into = Some(item.name.clone());
                        ui.close();
                    }
                    if ui.button("Reveal in File Manager").clicked() {
                        actions.push(UiAction::RevealInFileManager(item.path.clone()));
                        ui.close();
                    }
                    if item.is_dir && ui.button("Track Folder Historically").clicked() {
                        actions.push(UiAction::TrackTarget {
                            kind: "folder".to_string(),
                            target_key: item.path.to_string_lossy().to_string(),
                            label: item.name.clone(),
                        });
                        ui.close();
                    }
                });
            }
        });

    if let Some(name) = drill_into {
        state.explorer_path.push(name);
    }
}

fn render_treemap(ui: &mut egui::Ui, state: &mut UiState, rows: &[RowItem], parent_size: u64) {
    let t = theme::tokens(state.config.theme);
    let height = (ui.available_height() - 12.0).max(280.0);
    let width = ui.available_width();
    let (bounds, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());

    // Limit to top 80 entries for legible rectangles and fast rendering
    let inputs: Vec<TreemapInput> = rows
        .iter()
        .take(80)
        .map(|r| TreemapInput {
            label: r.name.clone(),
            path: r.path.clone(),
            size: r.logical_size,
            category: r.category,
            is_dir: r.is_dir,
        })
        .collect();

    let tiles = layout_squarified(&inputs, bounds);
    let mut drill_into: Option<String> = None;

    for (i, tile) in tiles.iter().enumerate() {
        let inset = tile.rect.shrink(1.0);
        if inset.width() <= 1.0 || inset.height() <= 1.0 {
            continue;
        }
        let base_color = theme::category_color(tile.category, state.config.theme);
        let resp = ui.interact(
            inset,
            ui.scope_id().with(("treemap-tile", i)),
            Sense::click(),
        );
        let fill = if resp.hovered() {
            base_color.gamma_multiply(1.18)
        } else {
            base_color
        };

        ui.painter().rect_filled(inset, CornerRadius::same(2), fill);

        if inset.width() > 64.0 && inset.height() > 30.0 {
            let text_color = egui::Color32::from_rgb(0xFA, 0xFA, 0xFA);
            ui.painter().text(
                Pos2::new(inset.left() + 6.0, inset.top() + 6.0),
                egui::Align2::LEFT_TOP,
                &tile.label,
                egui::FontId::proportional(12.0),
                text_color,
            );
            if inset.height() > 44.0 {
                ui.painter().text(
                    Pos2::new(inset.left() + 6.0, inset.top() + 22.0),
                    egui::Align2::LEFT_TOP,
                    format_bytes(tile.size),
                    egui::FontId::monospace(11.0),
                    text_color.gamma_multiply(0.88),
                );
            }
        }

        let share = tile.size as f64 / parent_size as f64;
        resp.clone().on_hover_text(format!(
            "{}\n{} ({}) · {}{}",
            tile.path.display(),
            format_bytes(tile.size),
            format_percent(share),
            tile.category.label(),
            if tile.is_dir {
                "\nClick to zoom in"
            } else {
                ""
            }
        ));

        if resp.clicked() && tile.is_dir {
            drill_into = Some(tile.label.clone());
        }
    }

    if tiles.is_empty() {
        ui.painter()
            .rect_filled(bounds, CornerRadius::same(4), t.bg_secondary);
        ui.painter().text(
            bounds.center(),
            egui::Align2::CENTER_CENTER,
            "No items to visualize in this folder.",
            egui::FontId::proportional(13.0),
            t.text_secondary,
        );
    }

    if let Some(name) = drill_into {
        state.explorer_path.push(name);
    }
}

fn resolve_node<'a>(root: &'a DirNode, segments: &[String]) -> &'a DirNode {
    let mut current = root;
    for seg in segments {
        if let Some(child) = current.children.iter().find(|c| &c.name == seg) {
            current = child;
        } else {
            break;
        }
    }
    current
}
