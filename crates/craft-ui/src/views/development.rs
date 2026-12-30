use crate::state::{NavSection, UiAction, UiState};
use crate::theme;
use craft_core::format::{format_bytes, format_percent};
use craft_core::model::{CleanupCandidate, CleanupCategory, RiskLevel};
use egui::{CornerRadius, Pos2, Rect, RichText, Sense, Vec2};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, actions: &mut Vec<UiAction>) {
    let t = theme::tokens(state.config.theme);

    ui.horizontal(|ui| {
        ui.label(RichText::new("Development").heading().color(t.text_primary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Check Docker CLI").clicked() {
                actions.push(UiAction::RefreshDocker);
            }
        });
    });

    ui.add_space(6.0);
    ui.label(
        RichText::new(
            "Projects and build artifacts detected from your latest scan. Source code, Git repositories, and virtual environments are highlighted with caution.",
        )
        .small()
        .color(t.text_secondary),
    );
    ui.add_space(16.0);

    let scan_projects: &[craft_core::model::DevProject] = state
        .active_scan
        .as_ref()
        .map(|s| s.dev_projects.as_slice())
        .unwrap_or(&[]);
    let docker_ref = state.docker_project.as_ref();

    if scan_projects.is_empty() && docker_ref.is_none() {
        ui.label(
            RichText::new(
                "No development projects detected in the current scan. Scan your projects workspace folder to analyze Rust, JS/TS, Python, CMake, Gradle, Git, and caches.",
            )
            .color(t.text_secondary),
        );
        return;
    }

    let project_count = scan_projects.len() + usize::from(docker_ref.is_some());
    let total_artifacts: u64 = docker_ref
        .into_iter()
        .chain(scan_projects.iter())
        .map(|p| p.artifact_bytes)
        .sum();
    let total_source: u64 = docker_ref
        .into_iter()
        .chain(scan_projects.iter())
        .map(|p| p.source_bytes)
        .sum();
    ui.label(
        RichText::new(format!(
            "{project_count} projects/caches · Source: {} · Artifacts & Dependencies: {}",
            format_bytes(total_source),
            format_bytes(total_artifacts)
        ))
        .small()
        .monospace()
        .color(t.text_primary),
    );
    ui.add_space(16.0);

    let mut stage_artifact: Option<(String, std::path::PathBuf, u64)> = None;

    for proj in docker_ref.into_iter().chain(scan_projects.iter()) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&proj.name).strong().color(t.text_primary));
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    proj.kind.label(),
                    proj.root_path.display()
                ))
                .small()
                .monospace()
                .color(t.text_secondary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format_bytes(proj.total_bytes()))
                        .monospace()
                        .strong()
                        .color(t.text_primary),
                );
            });
        });

        // Source vs Artifact proportion bar
        let bar_w = ui.available_width().min(480.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 6.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(2), t.bg_secondary);
        let art_w = (proj.artifact_ratio() as f32 * bar_w).clamp(0.0, bar_w);
        ui.painter().rect_filled(
            Rect::from_min_max(rect.min, Pos2::new(rect.left() + art_w, rect.bottom())),
            CornerRadius::same(2),
            t.warning,
        );
        ui.label(
            RichText::new(format!(
                "Artifacts: {} ({}) · Source/Other: {}",
                format_bytes(proj.artifact_bytes),
                format_percent(proj.artifact_ratio()),
                format_bytes(proj.source_bytes)
            ))
            .small()
            .monospace()
            .color(t.text_secondary),
        );

        ui.add_space(4.0);
        for art in &proj.artifacts {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new(&art.name)
                        .small()
                        .monospace()
                        .color(t.text_primary),
                );
                ui.label(
                    RichText::new(format_bytes(art.size_bytes))
                        .small()
                        .monospace()
                        .color(t.text_secondary),
                );
                if art.regenerable {
                    ui.label(RichText::new("Regenerable").small().color(t.positive));
                } else {
                    ui.label(RichText::new("Protected / Caution").small().color(t.danger));
                }
                if let Some(note) = &art.caution_note {
                    ui.label(RichText::new(note).small().color(t.text_secondary));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let is_virtual = art.path.to_string_lossy().starts_with("docker://");
                    if art.regenerable
                        && !is_virtual
                        && ui.small_button("Stage for Cleanup").clicked()
                    {
                        stage_artifact =
                            Some((proj.name.clone(), art.path.clone(), art.size_bytes));
                    }
                    if !is_virtual && ui.small_button("Reveal").clicked() {
                        actions.push(UiAction::RevealInFileManager(art.path.clone()));
                    }
                });
            });
        }

        ui.add_space(16.0);
    }

    if let Some((proj_name, art_path, art_size)) = stage_artifact {
        let id = format!("dev::{}", art_path.display());
        if let Some(existing) = state.cleanup_candidates.iter_mut().find(|c| c.id == id) {
            existing.selected = true;
        } else {
            state.cleanup_candidates.push(CleanupCandidate {
                id,
                path: art_path,
                size_bytes: art_size,
                category: CleanupCategory::OldBuilds,
                risk: RiskLevel::LowRisk,
                evidence: format!("Regenerable artifact from {proj_name}"),
                modified_at: None,
                is_dir: true,
                selected: true,
            });
            state.recompute_overview_caches();
        }
        state.nav = NavSection::Cleanup;
    }
}
