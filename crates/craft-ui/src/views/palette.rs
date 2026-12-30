use crate::state::{NavSection, UiAction, UiState};
use crate::theme;
use craft_core::config::ThemeMode;
use egui::{CornerRadius, Frame, Margin, RichText, Vec2};

type PaletteAction = Box<dyn FnOnce(&mut UiState, &mut Vec<UiAction>)>;

pub fn render_command_palette(
    ctx: &egui::Context,
    state: &mut UiState,
    actions: &mut Vec<UiAction>,
) {
    let t = theme::tokens(state.config.theme);
    let mut open = state.command_palette_open;
    let mut close_now = false;

    egui::Window::new("Quick Command")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 72.0))
        .min_width(440.0)
        .max_width(440.0)
        .frame(
            Frame::NONE
                .fill(t.bg_secondary)
                .stroke(egui::Stroke::new(1.0, t.hairline))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12)),
        )
        .open(&mut open)
        .show(ctx, |ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.command_palette_query)
                    .hint_text("Jump to view or run action (Esc to close)...")
                    .desired_width(f32::INFINITY),
            );
            resp.request_focus();
            ui.add_space(8.0);

            let q = state.command_palette_query.trim().to_ascii_lowercase();
            let mut entries: Vec<(String, String, PaletteAction)> = Vec::new();

            for (idx, section) in NavSection::ALL.iter().enumerate() {
                let sec = *section;
                entries.push((
                    format!("Go to {}", sec.label()),
                    format!("Ctrl+{}", idx + 1),
                    Box::new(move |st, _| st.nav = sec),
                ));
            }
            if let Some(vol) = state.selected_volume() {
                let vid = vol.stable_id.clone();
                let vname = vol.name.clone();
                entries.push((
                    format!("Scan Volume {vname}"),
                    "F5".to_string(),
                    Box::new(move |_, acts| acts.push(UiAction::ScanVolume(vid))),
                ));
            }
            entries.push((
                "Scan Custom Folder...".to_string(),
                "Disks".to_string(),
                Box::new(|_, acts| {
                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                        acts.push(UiAction::ScanFolder(folder));
                    }
                }),
            ));
            entries.push((
                "Check for Updates (GitHub Releases)".to_string(),
                "Updates".to_string(),
                Box::new(|_, acts| acts.push(UiAction::CheckForUpdates)),
            ));
            entries.push((
                "Open System Recycle Bin / Trash".to_string(),
                "Cleanup".to_string(),
                Box::new(|_, acts| acts.push(UiAction::OpenSystemTrash)),
            ));
            entries.push((
                "Open Local Data Folder".to_string(),
                "Settings".to_string(),
                Box::new(|_, acts| acts.push(UiAction::OpenDataFolder)),
            ));
            entries.push((
                "Toggle Light / Dark Theme".to_string(),
                "Theme".to_string(),
                Box::new(|st, acts| {
                    st.config.theme = match st.config.theme {
                        ThemeMode::Light => ThemeMode::Dark,
                        ThemeMode::Dark => ThemeMode::Light,
                    };
                    acts.push(UiAction::SaveConfig(st.config.clone()));
                }),
            ));

            let mut matched = 0usize;
            for (title, badge, run) in entries {
                if !q.is_empty() && !title.to_ascii_lowercase().contains(&q) {
                    continue;
                }
                matched += 1;
                if matched > 8 {
                    break;
                }
                let mut clicked = false;
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        if ui
                            .selectable_label(false, RichText::new(&title).color(t.text_primary))
                            .clicked()
                        {
                            clicked = true;
                        }
                    },
                    |ui| {
                        ui.label(
                            RichText::new(&badge)
                                .small()
                                .monospace()
                                .color(t.text_secondary),
                        );
                    },
                );
                if clicked {
                    run(state, actions);
                    theme::apply_theme(ctx, state.config.theme);
                    close_now = true;
                    break;
                }
            }
            if matched == 0 {
                ui.label(
                    RichText::new("No matching commands.")
                        .small()
                        .color(t.text_secondary),
                );
            }
        });

    if close_now || !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.command_palette_open = false;
        state.command_palette_query.clear();
    }
}
