use crate::state::{UiAction, UiState};
use crate::theme;
use craft_core::config::ThemeMode;
use craft_core::format::format_bytes;
use egui::{CornerRadius, Frame, Margin, RichText};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);
    let mut changed = false;

    ui.label(RichText::new("Settings").heading().color(t.text_primary));
    ui.label(
        RichText::new("Local-first configuration. Changes are saved automatically to config.toml.")
            .small()
            .color(t.text_secondary),
    );
    ui.add_space(18.0);

    // 1. Appearance Section
    section_panel(ui, t, "Appearance", |ui| {
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Color Theme").color(t.text_primary));
                    ui.label(
                        RichText::new("Minimalist flat Light and Dark palettes.")
                            .small()
                            .color(t.text_secondary),
                    );
                });
            },
            |ui| {
                if ui
                    .selectable_label(state.config.theme == ThemeMode::Dark, "Dark")
                    .clicked()
                {
                    state.config.theme = ThemeMode::Dark;
                    theme::apply_theme(ui.ctx(), state.config.theme);
                    changed = true;
                }
                if ui
                    .selectable_label(state.config.theme == ThemeMode::Light, "Light")
                    .clicked()
                {
                    state.config.theme = ThemeMode::Light;
                    theme::apply_theme(ui.ctx(), state.config.theme);
                    changed = true;
                }
            },
        );
    });

    ui.add_space(14.0);

    // 2. Scanner Performance & Exclusions
    section_panel(ui, t, "Scanner Engine", |ui| {
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Parallel Worker Threads").color(t.text_primary));
                    ui.label(
                        RichText::new("Controls Rayon concurrency during filesystem traversal.")
                            .small()
                            .color(t.text_secondary),
                    );
                });
            },
            |ui| {
                if ui
                    .add(egui::Slider::new(
                        &mut state.config.max_scan_threads,
                        1..=16,
                    ))
                    .changed()
                {
                    changed = true;
                }
            },
        );

        ui.add_space(10.0);
        if ui
            .checkbox(
                &mut state.config.cross_mount_points,
                "Cross mount-point boundaries during volume scans (Unix)",
            )
            .changed()
        {
            changed = true;
        }

        ui.add_space(12.0);
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.label(RichText::new("Excluded Folders").color(t.text_primary));
            },
            |ui| {
                if ui.small_button("Add Folder...").clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                    && !state.config.exclusions.contains(&folder)
                {
                    state.config.exclusions.push(folder);
                    changed = true;
                }
            },
        );

        if state.config.exclusions.is_empty() {
            ui.label(
                RichText::new("No folders excluded.")
                    .small()
                    .color(t.text_secondary),
            );
        } else {
            ui.add_space(4.0);
            let mut remove_idx = None;
            for (idx, path) in state.config.exclusions.iter().enumerate() {
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(path.display().to_string())
                                    .small()
                                    .monospace()
                                    .color(t.text_primary),
                            )
                            .truncate(),
                        );
                    },
                    |ui| {
                        if ui.small_button("Remove").clicked() {
                            remove_idx = Some(idx);
                        }
                    },
                );
            }
            if let Some(idx) = remove_idx {
                state.config.exclusions.remove(idx);
                changed = true;
            }
        }
    });

    ui.add_space(14.0);

    // 3. History & Local Database
    section_panel(ui, t, "History & Local Database", |ui| {
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Snapshot Retention").color(t.text_primary));
                    ui.label(
                        RichText::new("Older snapshots are pruned automatically.")
                            .small()
                            .color(t.text_secondary),
                    );
                });
            },
            |ui| {
                ui.label(RichText::new("days").small().color(t.text_secondary));
                if ui
                    .add(egui::DragValue::new(&mut state.config.retention_days).range(7..=3650))
                    .changed()
                {
                    changed = true;
                }
            },
        );

        if let Some(db_path) = state.db_path.clone() {
            ui.add_space(10.0);
            egui::Sides::new().show(
                ui,
                |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "SQLite Database ({})",
                                format_bytes(state.db_size_bytes)
                            ))
                            .small()
                            .color(t.text_primary),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(db_path.display().to_string())
                                    .small()
                                    .monospace()
                                    .color(t.text_secondary),
                            )
                            .truncate(),
                        );
                    });
                },
                |ui| {
                    if ui.small_button("Reveal DB").clicked() {
                        actions.push(UiAction::RevealInFileManager(db_path.clone()));
                    }
                },
            );
        }
    });

    ui.add_space(14.0);

    // 4. Updates & Self-Management
    section_panel(ui, t, "Updates & Self-Management", |ui| {
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "CrabSpace v{} ({})",
                            craft_platform::updates::CURRENT_VERSION,
                            state.integration.install_mode_label
                        ))
                        .color(t.text_primary),
                    );
                    let pkg_label = craft_platform::updates::UpdatePackageKind::detect()
                        .map(|k| k.label())
                        .unwrap_or("Manual download");
                    ui.label(
                        RichText::new(format!(
                            "Package channel: {pkg_label} · Official GitHub Releases with SHA-256 verification."
                        ))
                        .small()
                        .color(t.text_secondary),
                    );
                });
            },
            |ui| {
                if ui
                    .add_enabled(
                        !state.update_checking && !state.update_installing,
                        egui::Button::new(if state.update_checking {
                            "Checking..."
                        } else {
                            "Check for Updates"
                        }),
                    )
                    .clicked()
                {
                    actions.push(UiAction::CheckForUpdates);
                }
                if ui.button("Releases Page").clicked() {
                    actions.push(UiAction::OpenUrl(
                        craft_platform::updates::RELEASES_URL.to_string(),
                    ));
                }
            },
        );

        ui.add_space(8.0);
        if ui
            .checkbox(
                &mut state.config.check_updates_on_startup,
                "Check GitHub Releases for updates automatically on startup (anonymous HTTPS GET, zero telemetry)",
            )
            .changed()
        {
            changed = true;
        }

        if let Some((ok, msg)) = &state.update_status_msg {
            ui.add_space(6.0);
            ui.label(
                RichText::new(msg)
                    .small()
                    .color(if *ok { t.positive } else { t.warning }),
            );
        }

        if let Some(upd) = state.available_update.clone() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !state.update_installing,
                        egui::Button::new(if state.update_installing {
                            "Downloading & Verifying..."
                        } else {
                            "Download & Install Update"
                        }),
                    )
                    .clicked()
                {
                    actions.push(UiAction::InstallUpdate(upd.clone()));
                }
                if ui.button("View Release Notes").clicked() {
                    actions.push(UiAction::OpenUrl(upd.notes_url));
                }
            });
        }
    });

    ui.add_space(14.0);

    // 5. PC Installation & System Integration
    section_panel(ui, t, "System Integration", |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "Executable: {}",
                    state.integration.executable_path.display()
                ))
                .small()
                .monospace()
                .color(t.text_secondary),
            )
            .truncate(),
        );
        ui.add_space(8.0);

        #[cfg(windows)]
        {
            let mut ctx_menu = state.integration.context_menu_enabled;
            if ui
                .checkbox(
                    &mut ctx_menu,
                    "Add \"Analyze with CrabSpace\" to Windows Explorer right-click menu (per-user, no admin)",
                )
                .changed()
            {
                actions.push(UiAction::SetContextMenu(ctx_menu));
            }

            let mut startup = state.integration.startup_enabled;
            if ui
                .checkbox(
                    &mut startup,
                    "Launch CrabSpace automatically when signing into Windows",
                )
                .changed()
            {
                actions.push(UiAction::SetStartup(startup));
            }
            ui.add_space(8.0);
        }

        ui.horizontal_wrapped(|ui| {
            #[cfg(windows)]
            if ui.button("Create Desktop Shortcut").clicked() {
                actions.push(UiAction::CreateDesktopShortcut);
            }
            if ui.button("Open Data Folder").clicked() {
                actions.push(UiAction::OpenDataFolder);
            }
            if ui.button("Open Recycle Bin").clicked() {
                actions.push(UiAction::OpenSystemTrash);
            }
        });
    });

    ui.add_space(14.0);

    // 6. Safety & Privacy
    section_panel(ui, t, "Safety & Privacy", |ui| {
        if ui
            .checkbox(
                &mut state.config.allow_permanent_delete,
                "Allow permanent deletion mode in Cleanup (bypasses system Trash; requires explicit confirmation)",
            )
            .changed()
        {
            changed = true;
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "CrabSpace runs 100% locally. Zero telemetry, zero accounts, zero cloud uploads, and zero network requests.",
            )
            .small()
            .color(t.text_secondary),
        );

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if !state.confirm_clear_history {
                if ui.button("Clear All Local History...").clicked() {
                    state.confirm_clear_history = true;
                }
            } else {
                ui.label(
                    RichText::new("Delete all snapshots, cached scans, and logs?")
                        .small()
                        .color(t.danger),
                );
                if ui.button("Confirm Clear").clicked() {
                    actions.push(UiAction::ClearAllHistory);
                    state.confirm_clear_history = false;
                }
                if ui.button("Cancel").clicked() {
                    state.confirm_clear_history = false;
                }
            }
        });
    });

    if changed {
        actions.push(UiAction::SaveConfig(state.config.clone()));
    }
}

fn section_panel(
    ui: &mut egui::Ui,
    t: theme::DesignTokens,
    title: &str,
    content: impl FnOnce(&mut egui::Ui),
) {
    ui.label(RichText::new(title).strong().color(t.text_primary));
    ui.add_space(6.0);
    Frame::NONE
        .fill(t.bg_secondary)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}
