pub mod applications;
pub mod category_inspector;
pub mod cleanup;
pub mod development;
pub mod disks;
pub mod duplicates;
pub mod explorer;
pub mod history;
pub mod overview;
pub mod settings;

use crate::artwork;
use crate::icons::{self, Icon};
use crate::state::{NavSection, UiAction, UiState};
use crate::theme;
use craft_core::APPLICATION_NAME;
use craft_core::config::ThemeMode;
use egui::{
    CornerRadius, CursorIcon, Frame, Margin, Pos2, Rect, ResizeDirection, RichText, Sense, Vec2,
};

pub fn render_shell(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    handle_shortcuts(ui.ctx(), state, actions);
    let t = theme::tokens(state.config.theme);

    // 1. Integrated Titlebar
    // IMPORTANT: Never call `ui.interact(bar_rect, ...)` over the whole bar AFTER drawing buttons,
    // because that steals clicks from Close/Maximize/Minimize/Theme/Refresh/Sidebar!
    // Instead, compute the exact empty gap between the left and right controls and make ONLY that gap draggable.
    egui::Panel::top("crab-titlebar")
        .exact_size(40.0)
        .frame(
            Frame::NONE
                .fill(t.bg_secondary)
                .inner_margin(Margin::symmetric(10, 5)),
        )
        .show(ui, |ui| {
            let bar_rect = ui.max_rect();
            let mut toggle_sidebar = false;
            let mut select_vol: Option<String> = None;
            let mut toggle_theme = false;
            let mut toggle_pause = false;
            let mut cancel_scan = false;
            let mut scan_vol: Option<String> = None;
            let mut left_end_x = bar_rect.left();
            let mut right_start_x = bar_rect.right();

            egui::Sides::new().show(
                ui,
                |ui| {
                    if cfg!(target_os = "macos") {
                        ui.add_space(72.0);
                    }

                    if icons::icon_button(
                        ui,
                        Icon::Sidebar,
                        "Toggle sidebar",
                        true,
                        state.sidebar_collapsed,
                    )
                    .clicked()
                    {
                        toggle_sidebar = true;
                    }

                    ui.add_space(4.0);
                    artwork::render_logo(ui, state.logo_texture.as_ref(), 22.0);
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(APPLICATION_NAME)
                            .strong()
                            .size(13.5)
                            .color(t.text_primary),
                    );

                    ui.add_space(10.0);

                    let current_label = state
                        .selected_volume()
                        .map(|v| format!("{} ({})", v.name, v.mount_point.display()))
                        .unwrap_or_else(|| "No volume".to_string());

                    egui::ComboBox::from_id_salt("titlebar-volume-selector")
                        .selected_text(current_label)
                        .width(190.0)
                        .show_ui(ui, |ui| {
                            for v in &state.volumes {
                                let label = format!("{} ({})", v.name, v.mount_point.display());
                                let selected = state.selected_volume_id.as_deref()
                                    == Some(v.stable_id.as_str());
                                if ui.selectable_label(selected, label).clicked() {
                                    select_vol = Some(v.stable_id.clone());
                                }
                            }
                        });

                    left_end_x = ui.min_rect().right();
                },
                |ui| {
                    if !cfg!(target_os = "macos") {
                        let is_max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                        if icons::caption_button(
                            ui,
                            Icon::Close,
                            Vec2::new(34.0, 28.0),
                            true,
                            "Close",
                        )
                        .clicked()
                        {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if icons::caption_button(
                            ui,
                            Icon::Maximize(is_max),
                            Vec2::new(34.0, 28.0),
                            false,
                            if is_max { "Restore" } else { "Maximize" },
                        )
                        .clicked()
                        {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                        }
                        if icons::caption_button(
                            ui,
                            Icon::Minimize,
                            Vec2::new(34.0, 28.0),
                            false,
                            "Minimize",
                        )
                        .clicked()
                        {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        ui.add_space(6.0);
                    }

                    if icons::icon_button(ui, Icon::Theme, "Toggle light / dark theme", true, false)
                        .clicked()
                    {
                        toggle_theme = true;
                    }

                    if state.scanning {
                        if icons::icon_button(ui, Icon::Stop, "Cancel scan", true, false).clicked()
                        {
                            cancel_scan = true;
                        }
                        if icons::icon_button(
                            ui,
                            Icon::Pause,
                            if state.scan_paused {
                                "Resume scan"
                            } else {
                                "Pause scan"
                            },
                            true,
                            state.scan_paused,
                        )
                        .clicked()
                        {
                            toggle_pause = true;
                        }
                    } else if let Some(vol) = state.selected_volume()
                        && icons::icon_button(
                            ui,
                            Icon::Refresh,
                            "Scan selected volume",
                            true,
                            false,
                        )
                        .clicked()
                    {
                        scan_vol = Some(vol.stable_id.clone());
                    }

                    right_start_x = ui.min_rect().left();
                },
            );

            // Drag & double-click maximize ONLY in the empty gap between left and right controls!
            let gap_left = left_end_x + 8.0;
            let gap_right = right_start_x - 8.0;
            if gap_right > gap_left + 12.0 {
                let drag_rect = Rect::from_min_max(
                    Pos2::new(gap_left, bar_rect.top()),
                    Pos2::new(gap_right, bar_rect.bottom()),
                );
                let drag_resp = ui.interact(
                    drag_rect,
                    ui.scope_id().with("titlebar-drag-gap"),
                    Sense::click_and_drag(),
                );
                if drag_resp.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag_resp.double_clicked() {
                    let is_max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                }
            }

            if toggle_sidebar {
                state.sidebar_collapsed = !state.sidebar_collapsed;
            }
            if let Some(id) = select_vol {
                state.selected_volume_id = Some(id.clone());
                state.config.last_selected_volume = Some(id.clone());
                actions.push(UiAction::SaveConfig(state.config.clone()));
                actions.push(UiAction::RefreshHistory {
                    volume_id: id,
                    range: state.history_range,
                });
            }
            if toggle_theme {
                state.config.theme = match state.config.theme {
                    ThemeMode::Light => ThemeMode::Dark,
                    ThemeMode::Dark => ThemeMode::Light,
                };
                theme::apply_theme(ui.ctx(), state.config.theme);
                actions.push(UiAction::SaveConfig(state.config.clone()));
            }
            if cancel_scan {
                actions.push(UiAction::CancelScan);
            }
            if toggle_pause {
                state.scan_paused = !state.scan_paused;
                actions.push(UiAction::PauseScan(state.scan_paused));
            }
            if let Some(vid) = scan_vol {
                actions.push(UiAction::ScanVolume(vid));
            }
        });

    // 2. Global animated activity strip when scanning, deleting, or hashing duplicates
    if state.scanning || state.cleaning || state.duplicates_scanning || state.update_installing {
        let accent = if state.cleaning {
            t.warning
        } else if state.update_installing {
            t.positive
        } else {
            t.accent
        };
        egui::Panel::top("crab-activity-strip")
            .exact_size(3.5)
            .frame(Frame::NONE.fill(t.bg_secondary))
            .show(ui, |ui| {
                artwork::paint_indeterminate_bar(ui, 3.5, accent, state.config.theme);
            });
    }

    // 2b. Discreet update banner when a newer official GitHub release is available
    if !state.update_banner_dismissed
        && let Some(upd) = state.available_update.clone()
    {
        let mut do_install = false;
        let mut do_notes = false;
        let mut do_dismiss = false;
        egui::Panel::top("crab-update-banner")
            .exact_size(34.0)
            .frame(
                Frame::NONE
                    .fill(t.bg_secondary)
                    .stroke(egui::Stroke::new(1.0, t.hairline))
                    .inner_margin(Margin::symmetric(14, 4)),
            )
            .show(ui, |ui| {
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new(format!(
                                "CrabSpace v{} is available ({}) · Verified SHA-256 official release",
                                upd.version,
                                craft_core::format::format_bytes(upd.size_bytes)
                            ))
                            .small()
                            .color(t.text_primary),
                        );
                    },
                    |ui| {
                        if ui.small_button("Dismiss").clicked() {
                            do_dismiss = true;
                        }
                        if ui.small_button("Release Notes").clicked() {
                            do_notes = true;
                        }
                        if ui
                            .add_enabled(
                                !state.update_installing,
                                egui::Button::new(
                                    RichText::new(if state.update_installing {
                                        "Downloading..."
                                    } else {
                                        "Download & Install"
                                    })
                                    .small()
                                    .color(t.brand),
                                ),
                            )
                            .clicked()
                        {
                            do_install = true;
                        }
                    },
                );
            });
        if do_install {
            actions.push(UiAction::InstallUpdate(upd.clone()));
        }
        if do_notes {
            actions.push(UiAction::OpenUrl(upd.notes_url));
        }
        if do_dismiss {
            state.update_banner_dismissed = true;
        }
    }

    // 3. Collapsible Left Sidebar
    let sidebar_width = if state.sidebar_collapsed { 52.0 } else { 192.0 };
    egui::Panel::left("crab-sidebar")
        .exact_size(sidebar_width)
        .frame(
            Frame::NONE
                .fill(t.bg_secondary)
                .stroke(egui::Stroke::new(1.0, t.hairline))
                .inner_margin(Margin::symmetric(8, 10)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 3.0);
            for section in NavSection::ALL {
                let selected = state.nav == section;
                let row_h = 32.0;
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
                if selected {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(6), t.selected);
                    // Crisp coral vertical accent pill (Crab ecosystem signature)
                    let pill = Rect::from_min_max(
                        Pos2::new(rect.left() + 2.0, rect.top() + 7.0),
                        Pos2::new(rect.left() + 5.0, rect.bottom() - 7.0),
                    );
                    ui.painter()
                        .rect_filled(pill, CornerRadius::same(2), t.brand);
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(6), t.hover);
                }

                let icon = match section {
                    NavSection::Overview => Icon::Overview,
                    NavSection::Disks => Icon::Disks,
                    NavSection::Explorer => Icon::Explorer,
                    NavSection::History => Icon::History,
                    NavSection::Applications => Icon::Applications,
                    NavSection::Development => Icon::Development,
                    NavSection::Duplicates => Icon::Duplicates,
                    NavSection::Cleanup => Icon::Cleanup,
                    NavSection::Settings => Icon::Settings,
                };

                let fg = if selected {
                    t.text_primary
                } else {
                    t.text_secondary
                };

                let icon_rect = Rect::from_center_size(
                    Pos2::new(rect.left() + 18.0, rect.center().y),
                    Vec2::splat(14.0),
                );
                icons::paint(ui, icon, icon_rect, fg);

                if !state.sidebar_collapsed {
                    ui.painter().text(
                        Pos2::new(rect.left() + 36.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        section.label(),
                        egui::FontId::proportional(13.0),
                        fg,
                    );
                }

                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let resp = if state.sidebar_collapsed {
                    resp.on_hover_text(section.label())
                } else {
                    resp
                };

                if resp.clicked() {
                    state.nav = section;
                    if section == NavSection::Applications
                        && state.installed_apps.is_empty()
                        && !state.apps_loading
                    {
                        actions.push(UiAction::RefreshApps);
                    }
                    if section == NavSection::Development && !state.docker_checked {
                        actions.push(UiAction::RefreshDocker);
                    }
                }
            }

            // Bottom quick-command & version footer inside sidebar
            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                ui.add_space(4.0);
                if !state.sidebar_collapsed {
                    ui.label(
                        RichText::new(format!(
                            "v{} · {}",
                            craft_platform::updates::CURRENT_VERSION,
                            state.integration.install_mode_label
                        ))
                        .small()
                        .monospace()
                        .color(t.text_secondary),
                    );
                    ui.add_space(4.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Quick Jump   Ctrl+K")
                                    .small()
                                    .color(t.text_secondary),
                            )
                            .min_size(Vec2::new(ui.available_width(), 26.0)),
                        )
                        .clicked()
                    {
                        state.command_palette_open = true;
                        state.command_palette_query.clear();
                    }
                }
            });
        });

    // 4. Main Content Area (no nested ScrollAreas for virtualized full-viewport views)
    let uses_own_scroll = matches!(
        state.nav,
        NavSection::Explorer
            | NavSection::Applications
            | NavSection::Cleanup
            | NavSection::Duplicates
    );

    egui::CentralPanel::default()
        .frame(
            Frame::NONE
                .fill(t.bg_primary)
                .inner_margin(Margin::symmetric(28, 22)),
        )
        .show(ui, |ui| {
            if uses_own_scroll {
                match state.nav {
                    NavSection::Explorer => explorer::render(ui, state, actions),
                    NavSection::Applications => applications::render(ui, state, actions),
                    NavSection::Cleanup => cleanup::render(ui, state, actions),
                    NavSection::Duplicates => duplicates::render(ui, state, actions),
                    _ => {}
                }
            } else {
                // Clamp inner width strictly to the CentralPanel viewport minus scrollbar width
                // so charts, heatmaps, and 2-column grids NEVER overflow or clip on the right edge!
                let content_w = (ui.available_width() - 16.0).max(320.0);
                egui::ScrollArea::vertical()
                    .id_salt(("main-scroll", state.nav as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(content_w);
                        match state.nav {
                            NavSection::Overview => overview::render(ui, state, actions),
                            NavSection::Disks => disks::render(ui, state, actions),
                            NavSection::History => history::render(ui, state, actions),
                            NavSection::Development => development::render(ui, state, actions),
                            NavSection::Settings => settings::render(ui, state, actions),
                            NavSection::Explorer
                            | NavSection::Applications
                            | NavSection::Cleanup
                            | NavSection::Duplicates => {}
                        }
                    });
            }
        });

    // 5. Quick Command Palette (Ctrl+K)
    if state.command_palette_open {
        render_command_palette(ui.ctx(), state, actions);
    }

    // 6. Frameless Window Edge Resizing on Windows & Linux (all 4 edges + 4 corners)
    if !cfg!(target_os = "macos") {
        handle_window_resize_edges(ui.ctx());
    }
}

fn render_command_palette(ctx: &egui::Context, state: &mut UiState, actions: &mut Vec<UiAction>) {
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

            type PaletteAction = Box<dyn FnOnce(&mut UiState, &mut Vec<UiAction>)>;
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

fn handle_window_resize_edges(ctx: &egui::Context) {
    let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if is_maximized {
        return;
    }

    let rect = ctx.viewport_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };

    const EDGE: f32 = 6.0;
    let left = pos.x <= rect.left() + EDGE;
    let right = pos.x >= rect.right() - EDGE;
    let top = pos.y <= rect.top() + EDGE;
    let bottom = pos.y >= rect.bottom() - EDGE;

    let direction = match (left, right, top, bottom) {
        (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
        (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
        (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
        (true, _, _, _) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
        (_, true, _, _) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
        (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
        (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
        _ => None,
    };

    if let Some((dir, cursor)) = direction {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

fn handle_shortcuts(ctx: &egui::Context, state: &mut UiState, actions: &mut Vec<UiAction>) {
    // Allow Ctrl+K / Escape even when typing in the palette
    let (toggle_palette, escape_key) = ctx.input(|i| {
        let cmd = i.modifiers.command;
        (
            cmd && i.key_pressed(egui::Key::K),
            i.key_pressed(egui::Key::Escape),
        )
    });
    if toggle_palette {
        state.command_palette_open = !state.command_palette_open;
        state.command_palette_query.clear();
        return;
    }
    if state.command_palette_open {
        if escape_key {
            state.command_palette_open = false;
            state.command_palette_query.clear();
        }
        return;
    }

    // Do not hijack keys while typing in a text input
    if ctx.egui_wants_keyboard_input() {
        return;
    }

    let (toggle_sidebar, refresh_scan, escape, nav_idx) = ctx.input(|i| {
        let cmd = i.modifiers.command;
        let toggle_sidebar = cmd && i.key_pressed(egui::Key::B);
        let refresh_scan = i.key_pressed(egui::Key::F5) || (cmd && i.key_pressed(egui::Key::R));
        let escape = i.key_pressed(egui::Key::Escape);
        let nav_idx = if cmd {
            [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
                egui::Key::Num7,
                egui::Key::Num8,
                egui::Key::Num9,
            ]
            .iter()
            .position(|&k| i.key_pressed(k))
        } else {
            None
        };
        (toggle_sidebar, refresh_scan, escape, nav_idx)
    });

    if toggle_sidebar {
        state.sidebar_collapsed = !state.sidebar_collapsed;
    }
    if refresh_scan
        && !state.scanning
        && let Some(vol) = state.selected_volume()
    {
        actions.push(UiAction::ScanVolume(vol.stable_id.clone()));
    }
    if escape {
        state.inspected_category = None;
        state.cleanup_preview = None;
    }
    if let Some(idx) = nav_idx
        && let Some(&section) = NavSection::ALL.get(idx)
    {
        state.nav = section;
    }
}
