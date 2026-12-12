use crate::state::{NavSection, UiAction, UiState};
use crate::theme;
use craft_cleanup::preview_cleanup;
use craft_core::format::format_bytes;
use craft_core::model::{CleanupActionMode, RiskLevel, StorageCategory};
use egui::{CornerRadius, RichText, Sense, Vec2};

/// Interactive inspector showing what actually lives inside a category (especially "Other"),
/// with type explanations, safe-vs-caution guidance, and direct Reveal / Trash actions.
pub fn render(
    ui: &mut egui::Ui,
    state: &mut UiState,
    category: StorageCategory,
    actions: &mut Vec<UiAction>,
) {
    let t = theme::tokens(state.config.theme);
    let mut close_inspector = false;
    let mut open_explorer = false;
    let mut quick_trash_file: Option<(std::path::PathBuf, u64)> = None;

    egui::Frame::NONE
        .fill(t.bg_secondary)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            let cat_bytes = state
                .active_scan
                .as_ref()
                .map(|s| s.categories.get(category))
                .unwrap_or(0);

            egui::Sides::new().show(
                ui,
                |ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().rect_filled(
                        dot,
                        2.0,
                        theme::category_color(category, state.config.theme),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Inspecting: {} ({})",
                            category.label(),
                            format_bytes(cat_bytes)
                        ))
                        .strong()
                        .color(t.text_primary),
                    );
                },
                |ui| {
                    if ui.small_button("Close").clicked() {
                        close_inspector = true;
                    }
                    if ui.small_button("Open in Explorer").clicked() {
                        open_explorer = true;
                    }
                },
            );

            ui.add_space(6.0);
            ui.label(
                RichText::new(category_guidance(category))
                    .small()
                    .color(t.text_secondary),
            );
            ui.add_space(10.0);

            if let Some(scan) = &state.active_scan {
                let matching: Vec<_> = scan
                    .top_files
                    .iter()
                    .filter(|f| f.category == category)
                    .collect();

                if matching.is_empty() {
                    ui.label(
                        RichText::new(
                            "No large individual files in this category (mostly smaller files). Click \"Open in Explorer\" to browse folders.",
                        )
                        .small()
                        .color(t.text_secondary),
                    );
                } else {
                    for file in matching.iter().take(6) {
                        let ext = file
                            .path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        let (hint, safe_to_trash) = file_extension_advice(&ext);

                        egui::Sides::new().show(
                            ui,
                            |ui| {
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&file.name)
                                                .small()
                                                .monospace()
                                                .color(t.text_primary),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(file.path.display().to_string());
                                    ui.add(
                                        egui::Label::new(RichText::new(hint).small().color(
                                            if safe_to_trash {
                                                t.positive
                                            } else {
                                                t.text_secondary
                                            },
                                        ))
                                        .truncate(),
                                    );
                                });
                            },
                            |ui| {
                                if safe_to_trash
                                    && !craft_cleanup::is_protected_path(&file.path)
                                    && ui.small_button("Trash").clicked()
                                {
                                    quick_trash_file = Some((file.path.clone(), file.logical_size));
                                }
                                if ui.small_button("Reveal").clicked() {
                                    actions.push(UiAction::RevealInFileManager(file.path.clone()));
                                }
                                ui.label(
                                    RichText::new(format_bytes(file.logical_size))
                                        .small()
                                        .monospace()
                                        .color(t.text_primary),
                                );
                            },
                        );
                        ui.add_space(4.0);
                    }
                }
            }
        });

    if close_inspector {
        state.inspected_category = None;
    }
    if open_explorer {
        state.explorer_category_filter = Some(category);
        state.nav = NavSection::Explorer;
    }
    if let Some((path, size)) = quick_trash_file {
        let cand = craft_core::model::CleanupCandidate {
            id: format!("inspect::{}", path.display()),
            path,
            size_bytes: size,
            category: craft_core::model::CleanupCategory::LargeUnusedFiles,
            risk: RiskLevel::ReviewRequired,
            evidence: format!("Selected from {} inspector.", category.label()),
            modified_at: None,
            is_dir: false,
            selected: true,
        };
        let preview = preview_cleanup(&[cand], CleanupActionMode::Trash);
        actions.push(UiAction::ExecuteCleanup { preview });
    }
}

pub fn category_guidance(cat: StorageCategory) -> &'static str {
    match cat {
        StorageCategory::Other => {
            "Other contains archives (.zip/.rar/.7z), virtual disks (.vhdx/.vdi), disc images (.iso), databases, and specialized app data. Inspect items below before removing."
        }
        StorageCategory::Applications => {
            "Installed program binaries and shared libraries. Always use the Applications view's official uninstaller instead of deleting program folders manually."
        }
        StorageCategory::CachesAndTemp => {
            "Temporary files, shader caches, logs, and regenerable caches. Most items here are low-risk and safe to move to Trash."
        }
        StorageCategory::Development => {
            "Source code, build outputs (target, node_modules, obj, build), and package caches. Review regenerable artifacts in Development."
        }
        StorageCategory::System => {
            "Operating system files, pagefile/hiberfil, and protected OS directories. Do not delete manually."
        }
        _ => {
            "Top largest files detected in this category. Click Reveal to inspect or Open in Explorer for the full tree."
        }
    }
}

pub fn file_extension_advice(ext: &str) -> (&'static str, bool) {
    match ext {
        "vhdx" | "vhd" | "vdi" | "vmdk" => (
            "Virtual disk (Docker/WSL2/VM) — DO NOT delete manually; compact via Docker or WSL.",
            false,
        ),
        "iso" | "img" => (
            "Disc / OS installer image — often safe to remove after installation.",
            true,
        ),
        "zip" | "rar" | "7z" | "tar" | "gz" | "xz" => {
            ("Compressed archive — review if already extracted.", true)
        }
        "msi" | "exe" => (
            "Installer or executable — safe only if it is a downloaded installer, not an installed app.",
            false,
        ),
        "log" | "dmp" | "tmp" | "bak" => (
            "Log, crash dump, or backup — generally safe to Trash.",
            true,
        ),
        "pak" | "vpk" | "bin" => (
            "Application or game data package — verify before removing.",
            false,
        ),
        "db" | "sqlite" | "sqlite3" => (
            "Local database file — check owning app before deleting.",
            false,
        ),
        _ => (
            "Unclassified file type — click Reveal to inspect its folder.",
            false,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vhdx_is_never_marked_safe_to_trash_while_logs_and_isos_are() {
        assert!(!file_extension_advice("vhdx").1);
        assert!(!file_extension_advice("db").1);
        assert!(file_extension_advice("log").1);
        assert!(file_extension_advice("iso").1);
    }
}
