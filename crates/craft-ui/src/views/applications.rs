use crate::state::{UiAction, UiState};
use crate::theme;
use craft_core::format::format_bytes;
use egui::{RichText, Vec2};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Applications")
                .heading()
                .color(t.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!state.apps_loading, egui::Button::new("Refresh"))
                .clicked()
            {
                actions.push(UiAction::RefreshApps);
            }
        });
    });

    ui.add_space(6.0);
    ui.label(
        RichText::new(
            "Distinguishes installer-declared sizes from scanner-measured directory sizes. Uninstall always delegates to the OS's official uninstaller.",
        )
        .small()
        .color(t.text_secondary),
    );
    ui.add_space(12.0);

    ui.add(
        egui::TextEdit::singleline(&mut state.apps_search)
            .hint_text("Search installed applications...")
            .desired_width(280.0),
    );
    ui.add_space(12.0);

    if state.apps_loading {
        ui.label(RichText::new("Discovering installed applications...").color(t.text_secondary));
        return;
    }

    let query = state.apps_search.trim().to_ascii_lowercase();
    let filtered_indices: Vec<usize> = state
        .installed_apps
        .iter()
        .enumerate()
        .filter(|(_, app)| {
            query.is_empty()
                || app.name.to_ascii_lowercase().contains(&query)
                || app
                    .publisher
                    .as_deref()
                    .is_some_and(|p| p.to_ascii_lowercase().contains(&query))
        })
        .map(|(i, _)| i)
        .collect();

    if filtered_indices.is_empty() {
        ui.label(RichText::new("No matching applications found.").color(t.text_secondary));
        return;
    }

    let row_h = 34.0;
    egui::ScrollArea::vertical()
        .id_salt("apps-virtual-list")
        .max_height((ui.available_height() - 16.0).max(300.0))
        .show_rows(ui, row_h, filtered_indices.len(), |ui, range| {
            for pos in range {
                let app = &state.installed_apps[filtered_indices[pos]];
                ui.horizontal(|ui| {
                    ui.set_height(row_h);
                    ui.allocate_ui(Vec2::new(260.0, row_h), |ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&app.name).color(t.text_primary));
                            if let Some(pub_name) = &app.publisher {
                                ui.label(RichText::new(pub_name).small().color(t.text_secondary));
                            }
                        });
                    });

                    ui.allocate_ui(Vec2::new(140.0, row_h), |ui| {
                        let size = app.best_size_bytes();
                        let label = if size == 0 {
                            "—".to_string()
                        } else if app.size_is_measured() {
                            format!("{} (Measured)", format_bytes(size))
                        } else {
                            format!("{} (Declared)", format_bytes(size))
                        };
                        ui.label(
                            RichText::new(label)
                                .small()
                                .monospace()
                                .color(t.text_primary),
                        );
                    });

                    ui.allocate_ui(Vec2::new(110.0, row_h), |ui| {
                        ui.label(
                            RichText::new(app.source.label())
                                .small()
                                .color(t.text_secondary),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if app.uninstall_command.is_some() && ui.small_button("Uninstall").clicked()
                        {
                            actions.push(UiAction::LaunchUninstaller(app.clone()));
                        }
                        if let Some(loc) = &app.install_location
                            && ui.small_button("Reveal").clicked()
                        {
                            actions.push(UiAction::RevealInFileManager(loc.clone()));
                        }
                    });
                });
            }
        });
}
