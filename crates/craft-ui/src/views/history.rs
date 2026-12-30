use crate::state::{UiAction, UiState};
use crate::theme;
use craft_core::format::{format_bytes, format_signed_bytes, format_timestamp};
use craft_history::HistoryRange;
use egui::RichText;
use egui_plot::{Legend, Line, Plot, PlotPoints, Points};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("History & Storage Intelligence")
                .heading()
                .color(t.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for range in HistoryRange::ALL.into_iter().rev() {
                if ui
                    .selectable_label(state.history_range == range, range.label())
                    .clicked()
                {
                    state.history_range = range;
                    if let Some(vol) = state.selected_volume() {
                        actions.push(UiAction::RefreshHistory {
                            volume_id: vol.stable_id.clone(),
                            range,
                        });
                    }
                }
            }
        });
    });

    ui.add_space(16.0);

    // Historical Chart with 7d/30d Moving Average & Anomalies
    if state.snapshots.len() >= 2 {
        let t0 = state.snapshots[0].captured_at as f64;
        let t_last = state
            .snapshots
            .last()
            .map(|s| s.captured_at as f64)
            .unwrap_or(t0);
        let span_days = ((t_last - t0) / 86_400.0).max(0.0);
        let used_pts: PlotPoints = state
            .snapshots
            .iter()
            .map(|s| {
                [
                    (s.captured_at as f64 - t0) / 86_400.0,
                    s.used_bytes as f64 / 1e9,
                ]
            })
            .collect();
        let ma7_pts: PlotPoints = state
            .analytics
            .moving_avg_7d
            .iter()
            .map(|p| {
                [
                    (p.timestamp_secs as f64 - t0) / 86_400.0,
                    p.bytes as f64 / 1e9,
                ]
            })
            .collect();
        let anomaly_pts: PlotPoints = state
            .analytics
            .anomalies
            .iter()
            .filter_map(|a| {
                state
                    .snapshots
                    .iter()
                    .find(|s| s.captured_at == a.timestamp_secs)
                    .map(|s| {
                        [
                            (a.timestamp_secs as f64 - t0) / 86_400.0,
                            s.used_bytes as f64 / 1e9,
                        ]
                    })
            })
            .collect();

        Plot::new("history-main-plot")
            .height(225.0)
            .legend(Legend::default())
            .x_axis_formatter(move |mark, _range| format_axis_date(t0, mark.value, span_days))
            .y_axis_formatter(|mark, _range| format!("{:.1} GB", mark.value))
            .label_formatter(move |pos| match pos {
                egui_plot::HoverPosition::NearDataPoint {
                    plot_name,
                    position,
                    ..
                } => {
                    let ts = format_axis_date(t0, position.x, span_days.min(1.0));
                    if plot_name.is_empty() {
                        Some(format!("{ts}\n{:.2} GB", position.y))
                    } else {
                        Some(format!("{plot_name}\n{ts} · {:.2} GB", position.y))
                    }
                }
                _ => None,
            })
            .show(ui, |plot_ui| {
                plot_ui.line(
                    Line::new("Observed Used", used_pts)
                        .color(t.accent)
                        .width(2.0),
                );
                plot_ui.line(
                    Line::new("7d Moving Avg", ma7_pts)
                        .color(t.positive)
                        .width(1.5),
                );
                if !state.analytics.anomalies.is_empty() {
                    plot_ui.points(
                        Points::new("Anomalous Spike", anomaly_pts)
                            .color(t.danger)
                            .radius(4.5),
                    );
                }
            });
    } else {
        ui.label(
            RichText::new(
                "At least two snapshots are required to plot trends and compute statistics. Each scan automatically records a compact snapshot in SQLite.",
            )
            .color(t.text_secondary),
        );
    }

    ui.add_space(20.0);

    // Statistical Summary
    ui.label(
        RichText::new("Statistical Analysis")
            .strong()
            .color(t.text_primary),
    );
    ui.add_space(8.0);
    let a = &state.analytics;
    ui.columns(4, |cols| {
        stat_cell(
            &mut cols[0],
            "Net Change",
            &a.absolute_change
                .map(format_signed_bytes)
                .unwrap_or_else(|| "—".into()),
            t,
        );
        stat_cell(
            &mut cols[1],
            "Daily Trend",
            &a.daily_growth_bytes
                .map(|v| format!("{}/day", format_signed_bytes(v as i64)))
                .unwrap_or_else(|| "—".into()),
            t,
        );
        stat_cell(
            &mut cols[2],
            "Median Step",
            &a.median_delta_bytes
                .map(|v| format_signed_bytes(v as i64))
                .unwrap_or_else(|| "—".into()),
            t,
        );
        stat_cell(
            &mut cols[3],
            "Std Dev",
            &a.std_dev_delta_bytes
                .map(|v| format_bytes(v.abs() as u64))
                .unwrap_or_else(|| "—".into()),
            t,
        );
    });

    if let Some(proj) = &a.projection {
        ui.add_space(10.0);
        ui.label(
            RichText::new(format!(
                "Linear Capacity Estimate: ~{:.0} days remaining at {}/day",
                proj.days_remaining,
                format_bytes(proj.slope_bytes_per_day.max(0.0) as u64)
            ))
            .color(t.warning),
        );
        ui.label(RichText::new(&proj.caveat).small().color(t.text_secondary));
    }

    ui.add_space(24.0);

    // Snapshot Comparison
    ui.label(
        RichText::new("Compare Snapshots")
            .strong()
            .color(t.text_primary),
    );
    ui.add_space(8.0);

    if state.snapshots.len() >= 2 {
        let len = state.snapshots.len();
        let older_idx = state.compare_older_idx.unwrap_or(0).min(len - 1);
        let newer_idx = state.compare_newer_idx.unwrap_or(len - 1).min(len - 1);
        state.compare_older_idx = Some(older_idx);
        state.compare_newer_idx = Some(newer_idx);

        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("snap-older")
                .selected_text(format_timestamp(Some(
                    state.snapshots[older_idx].captured_at,
                )))
                .show_ui(ui, |ui| {
                    for (i, s) in state.snapshots.iter().enumerate() {
                        ui.selectable_value(
                            &mut state.compare_older_idx,
                            Some(i),
                            format!(
                                "#{} · {} ({})",
                                s.id,
                                format_timestamp(Some(s.captured_at)),
                                format_bytes(s.used_bytes)
                            ),
                        );
                    }
                });

            ui.label(RichText::new("->").color(t.text_secondary));

            egui::ComboBox::from_id_salt("snap-newer")
                .selected_text(format_timestamp(Some(
                    state.snapshots[newer_idx].captured_at,
                )))
                .show_ui(ui, |ui| {
                    for (i, s) in state.snapshots.iter().enumerate() {
                        ui.selectable_value(
                            &mut state.compare_newer_idx,
                            Some(i),
                            format!(
                                "#{} · {} ({})",
                                s.id,
                                format_timestamp(Some(s.captured_at)),
                                format_bytes(s.used_bytes)
                            ),
                        );
                    }
                });

            if ui.button("Compare").clicked() {
                let older_id = state.snapshots[older_idx].id;
                let newer_id = state.snapshots[newer_idx].id;
                actions.push(UiAction::CompareSnapshots { older_id, newer_id });
            }
        });

        if let Some(diff) = &state.snapshot_diff {
            ui.add_space(12.0);
            ui.label(
                RichText::new(format!(
                    "Net: {}  ·  Observed Added: +{}  ·  Observed Removed: -{}",
                    format_signed_bytes(diff.net_delta_bytes),
                    format_bytes(diff.observed_added_bytes),
                    format_bytes(diff.observed_removed_bytes)
                ))
                .monospace()
                .color(t.text_primary),
            );
            ui.label(
                RichText::new(&diff.comparability_note)
                    .small()
                    .color(t.text_secondary),
            );

            ui.add_space(10.0);
            ui.columns(2, |cols| {
                let left_col_w = (cols[0].available_width() - 12.0).max(180.0);
                let delta_w = 82.0;
                let left_label_w = (left_col_w - delta_w - 8.0).max(90.0);

                cols[0].label(
                    RichText::new("Growing Folders")
                        .small()
                        .strong()
                        .color(t.text_primary),
                );
                cols[0].add_space(4.0);
                for f in diff.growing_folders.iter().take(8) {
                    cols[0].horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::Vec2::new(left_label_w, 18.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_max_width(left_label_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(f.path.display().to_string())
                                            .small()
                                            .monospace()
                                            .color(t.text_secondary),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(f.path.display().to_string());
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::Vec2::new(delta_w, 18.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(format_signed_bytes(f.delta_bytes))
                                        .small()
                                        .monospace()
                                        .color(t.warning),
                                );
                            },
                        );
                    });
                    cols[0].add_space(3.0);
                }

                let right_col_w = (cols[1].available_width() - 8.0).max(180.0);
                let right_label_w = (right_col_w - delta_w - 8.0).max(90.0);

                cols[1].label(
                    RichText::new("Category Deltas")
                        .small()
                        .strong()
                        .color(t.text_primary),
                );
                cols[1].add_space(4.0);
                for c in diff.category_deltas.iter().take(8) {
                    cols[1].horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::Vec2::new(right_label_w, 18.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_max_width(right_label_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(c.category.label())
                                            .small()
                                            .color(t.text_primary),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::Vec2::new(delta_w, 18.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(format_signed_bytes(c.delta_bytes))
                                        .small()
                                        .monospace()
                                        .color(if c.delta_bytes > 0 {
                                            t.warning
                                        } else {
                                            t.positive
                                        }),
                                );
                            },
                        );
                    });
                    cols[1].add_space(3.0);
                }
            });
        }
    } else {
        ui.label(
            RichText::new("Capture at least two snapshots to compare changes between scans.")
                .small()
                .color(t.text_secondary),
        );
    }

    // Tracked Targets
    if !state.tracked_targets.is_empty() {
        ui.add_space(24.0);
        ui.label(
            RichText::new("Tracked Folders & Categories")
                .strong()
                .color(t.text_primary),
        );
        ui.add_space(6.0);
        let targets = state.tracked_targets.clone();
        for target in targets {
            ui.horizontal(|ui| {
                if ui.small_button(&target.label).clicked() {
                    actions.push(UiAction::LoadTrackedSeries(target.clone()));
                }
                ui.label(
                    RichText::new(&target.target_key)
                        .small()
                        .monospace()
                        .color(t.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Untrack").clicked() {
                        actions.push(UiAction::UntrackTarget(target.id));
                    }
                });
            });
        }

        if let Some((target, series)) = &state.active_tracked_series {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "Tracked series for {} ({} points)",
                    target.label,
                    series.len()
                ))
                .small()
                .color(t.accent),
            );
        }
    }
}

fn stat_cell(ui: &mut egui::Ui, label: &str, value: &str, t: theme::DesignTokens) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).small().color(t.text_secondary));
        ui.label(
            RichText::new(value)
                .monospace()
                .strong()
                .color(t.text_primary),
        );
    });
}

pub(crate) fn format_axis_date(base_ts: f64, days_offset: f64, span_days: f64) -> String {
    let ts = (base_ts + days_offset * 86_400.0).round() as i64;
    let Some(dt_utc) = chrono::DateTime::from_timestamp(ts, 0) else {
        return format!("{days_offset:.1}d");
    };
    let local = dt_utc.with_timezone(&chrono::Local);
    if span_days < 2.0 {
        local.format("%b %d %H:%M").to_string()
    } else {
        local.format("%b %d").to_string()
    }
}
