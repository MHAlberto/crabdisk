use crate::state::{UiAction, UiState};
use crate::theme;
use craft_core::format::{format_bytes, format_percent, format_timestamp};
use egui::{CornerRadius, Pos2, Rect, RichText, Sense, Vec2};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Disks & Volumes")
                .heading()
                .color(t.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Scan Custom Folder...").clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                actions.push(UiAction::ScanFolder(folder));
            }
            if ui.button("Refresh Volumes").clicked() {
                actions.push(UiAction::RefreshVolumes);
            }
        });
    });

    ui.add_space(6.0);
    ui.label(
        RichText::new(
            "Volumes are detected directly from the operating system. Unverified hardware telemetry (SMART health, temperature, SSD wear) is intentionally omitted.",
        )
        .small()
        .color(t.text_secondary),
    );
    ui.add_space(18.0);

    if state.volumes.is_empty() {
        ui.label(RichText::new("No mounted volumes detected.").color(t.text_secondary));
        return;
    }

    let mut select_vol: Option<String> = None;
    let mut analyze_vol: Option<String> = None;

    for vol in &state.volumes {
        let selected = state.selected_volume_id.as_deref() == Some(vol.stable_id.as_str());
        let usage = vol.usage_ratio();
        let bar_color = if usage >= 0.90 {
            t.danger
        } else if usage >= 0.75 {
            t.warning
        } else {
            t.accent
        };

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&vol.name)
                            .strong()
                            .size(15.0)
                            .color(t.text_primary),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {} · {} · {}",
                            vol.media_kind.label(),
                            vol.device_layer.label(),
                            vol.filesystem,
                            if vol.is_connected {
                                "Connected"
                            } else {
                                "Offline"
                            }
                        ))
                        .small()
                        .color(t.text_secondary),
                    );
                    if selected {
                        ui.label(RichText::new("Selected").small().color(t.accent));
                    }
                });

                ui.label(
                    RichText::new(format!(
                        "Mount: {}  ·  ID: {}  ·  Last scan: {}",
                        vol.mount_point.display(),
                        vol.stable_id,
                        format_timestamp(vol.last_scanned_at)
                    ))
                    .small()
                    .monospace()
                    .color(t.text_secondary),
                );

                ui.add_space(6.0);

                // Minimalist proportional bar with semantic threshold color
                let bar_w = (ui.available_width() - 160.0).max(120.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 8.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(2), t.bg_secondary);
                let fill_w = (usage as f32 * bar_w).clamp(0.0, bar_w);
                ui.painter().rect_filled(
                    Rect::from_min_max(rect.min, Pos2::new(rect.left() + fill_w, rect.bottom())),
                    CornerRadius::same(2),
                    bar_color,
                );

                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{} used of {} ({}) · {} available",
                        format_bytes(vol.used_bytes),
                        format_bytes(vol.total_bytes),
                        format_percent(usage),
                        format_bytes(vol.available_bytes)
                    ))
                    .small()
                    .monospace()
                    .color(t.text_primary),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!state.scanning, egui::Button::new("Analyze"))
                    .clicked()
                {
                    analyze_vol = Some(vol.stable_id.clone());
                }
                if ui.button("Select").clicked() {
                    select_vol = Some(vol.stable_id.clone());
                }
            });
        });

        ui.add_space(18.0);
    }

    if let Some(vid) = analyze_vol {
        state.selected_volume_id = Some(vid.clone());
        actions.push(UiAction::ScanVolume(vid));
    } else if let Some(vid) = select_vol {
        state.selected_volume_id = Some(vid.clone());
        actions.push(UiAction::RefreshHistory {
            volume_id: vid,
            range: state.history_range,
        });
    }
}
