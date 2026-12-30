use craft_core::config::ThemeMode;
use craft_core::model::StorageCategory;
use egui::{Color32, CornerRadius, FontId, Stroke, TextStyle};

const INTER_FONT: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const IBM_PLEX_MONO_FONT: &[u8] = include_bytes!("../../../assets/fonts/ibmplexmono.ttf");

/// Installs embedded OFL typography (Inter for UI, IBM Plex Mono for tabular numbers & paths)
/// while keeping egui's default fonts as fallback for full Unicode coverage.
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    defs.font_data.insert(
        "Inter".to_owned(),
        egui::FontData::from_static(INTER_FONT).into(),
    );
    defs.font_data.insert(
        "IBMPlexMono".to_owned(),
        egui::FontData::from_static(IBM_PLEX_MONO_FONT).into(),
    );

    if let Some(prop) = defs.families.get_mut(&egui::FontFamily::Proportional) {
        prop.insert(0, "Inter".to_owned());
    }
    if let Some(mono) = defs.families.get_mut(&egui::FontFamily::Monospace) {
        mono.insert(0, "IBMPlexMono".to_owned());
    }

    ctx.set_fonts(defs);
}

/// Centralized design tokens aligned with Craft PDF's minimalist flat aesthetic.
#[derive(Debug, Clone, Copy)]
pub struct DesignTokens {
    pub bg_primary: Color32,
    pub bg_secondary: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub selected: Color32,
    pub hover: Color32,
    pub hairline: Color32,
    pub accent: Color32,
    pub brand: Color32,
    pub positive: Color32,
    pub warning: Color32,
    pub danger: Color32,
}

pub fn tokens(mode: ThemeMode) -> DesignTokens {
    match mode {
        ThemeMode::Light => DesignTokens {
            bg_primary: Color32::from_rgb(0xFA, 0xFA, 0xFA),
            bg_secondary: Color32::from_rgb(0xF2, 0xF2, 0xF2),
            text_primary: Color32::from_rgb(0x20, 0x20, 0x20),
            text_secondary: Color32::from_rgb(0x77, 0x77, 0x77),
            selected: Color32::from_rgb(0xE8, 0xE8, 0xE8),
            hover: Color32::from_rgb(0xEE, 0xEE, 0xEE),
            hairline: Color32::from_rgb(0xE4, 0xE4, 0xE4),
            accent: Color32::from_rgb(0x35, 0x5D, 0x9D),
            brand: Color32::from_rgb(0xD9, 0x52, 0x1E),
            positive: Color32::from_rgb(0x2E, 0x7D, 0x52),
            warning: Color32::from_rgb(0xB3, 0x6B, 0x1E),
            danger: Color32::from_rgb(0xB9, 0x38, 0x38),
        },
        ThemeMode::Dark => DesignTokens {
            bg_primary: Color32::from_rgb(0x18, 0x18, 0x18),
            bg_secondary: Color32::from_rgb(0x20, 0x20, 0x20),
            text_primary: Color32::from_rgb(0xEA, 0xEA, 0xEA),
            text_secondary: Color32::from_rgb(0x92, 0x92, 0x92),
            selected: Color32::from_rgb(0x30, 0x30, 0x30),
            hover: Color32::from_rgb(0x28, 0x28, 0x28),
            hairline: Color32::from_rgb(0x2A, 0x2A, 0x2A),
            accent: Color32::from_rgb(0x7B, 0xA4, 0xDB),
            brand: Color32::from_rgb(0xE8, 0x62, 0x2B),
            positive: Color32::from_rgb(0x52, 0xA8, 0x78),
            warning: Color32::from_rgb(0xD4, 0x94, 0x45),
            danger: Color32::from_rgb(0xD9, 0x5E, 0x5E),
        },
    }
}

/// Restrained, desaturated categorical palette for storage segments and treemap tiles.
pub fn category_color(cat: StorageCategory, mode: ThemeMode) -> Color32 {
    match (cat, mode) {
        (StorageCategory::System, ThemeMode::Light) => Color32::from_rgb(0x6E, 0x77, 0x85),
        (StorageCategory::System, ThemeMode::Dark) => Color32::from_rgb(0x7A, 0x84, 0x94),

        (StorageCategory::Applications, ThemeMode::Light) => Color32::from_rgb(0x4A, 0x6F, 0xA5),
        (StorageCategory::Applications, ThemeMode::Dark) => Color32::from_rgb(0x5C, 0x84, 0xBD),

        (StorageCategory::Documents, ThemeMode::Light) => Color32::from_rgb(0x4D, 0x8B, 0x7A),
        (StorageCategory::Documents, ThemeMode::Dark) => Color32::from_rgb(0x5B, 0x9E, 0x8B),

        (StorageCategory::Images, ThemeMode::Light) => Color32::from_rgb(0x7E, 0x6B, 0xA6),
        (StorageCategory::Images, ThemeMode::Dark) => Color32::from_rgb(0x91, 0x7D, 0xBA),

        (StorageCategory::Videos, ThemeMode::Light) => Color32::from_rgb(0xB8, 0x6B, 0x5A),
        (StorageCategory::Videos, ThemeMode::Dark) => Color32::from_rgb(0xC9, 0x7B, 0x69),

        (StorageCategory::Audio, ThemeMode::Light) => Color32::from_rgb(0xB8, 0x8C, 0x4A),
        (StorageCategory::Audio, ThemeMode::Dark) => Color32::from_rgb(0xC9, 0x9D, 0x5B),

        (StorageCategory::Games, ThemeMode::Light) => Color32::from_rgb(0x5D, 0x84, 0xA8),
        (StorageCategory::Games, ThemeMode::Dark) => Color32::from_rgb(0x6E, 0x97, 0xBD),

        (StorageCategory::Development, ThemeMode::Light) => Color32::from_rgb(0x3B, 0x7A, 0x9E),
        (StorageCategory::Development, ThemeMode::Dark) => Color32::from_rgb(0x4E, 0x92, 0xB8),

        (StorageCategory::Downloads, ThemeMode::Light) => Color32::from_rgb(0x7F, 0x8F, 0x56),
        (StorageCategory::Downloads, ThemeMode::Dark) => Color32::from_rgb(0x92, 0xA3, 0x67),

        (StorageCategory::CachesAndTemp, ThemeMode::Light) => Color32::from_rgb(0xB5, 0x7B, 0x4E),
        (StorageCategory::CachesAndTemp, ThemeMode::Dark) => Color32::from_rgb(0xC7, 0x8C, 0x5E),

        (StorageCategory::Other, ThemeMode::Light) => Color32::from_rgb(0x9C, 0x9C, 0x9C),
        (StorageCategory::Other, ThemeMode::Dark) => Color32::from_rgb(0x73, 0x73, 0x73),

        (StorageCategory::Unaccounted, ThemeMode::Light) => Color32::from_rgb(0xC5, 0xC5, 0xC5),
        (StorageCategory::Unaccounted, ThemeMode::Dark) => Color32::from_rgb(0x4D, 0x4D, 0x4D),
    }
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) {
    let t = tokens(mode);
    let egui_theme = match mode {
        ThemeMode::Light => egui::Theme::Light,
        ThemeMode::Dark => egui::Theme::Dark,
    };

    let mut visuals = match mode {
        ThemeMode::Light => egui::Visuals::light(),
        ThemeMode::Dark => egui::Visuals::dark(),
    };

    visuals.panel_fill = t.bg_primary;
    visuals.window_fill = t.bg_primary;
    visuals.extreme_bg_color = t.bg_secondary;
    visuals.faint_bg_color = t.bg_secondary;
    visuals.override_text_color = Some(t.text_primary);
    visuals.window_stroke = Stroke::new(1.0, t.hairline);
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;

    visuals.selection.bg_fill = t.selected;
    visuals.selection.stroke = Stroke::new(1.0, t.accent);

    visuals.widgets.noninteractive.bg_fill = t.bg_primary;
    visuals.widgets.noninteractive.weak_bg_fill = t.bg_secondary;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.hairline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text_primary);

    visuals.widgets.inactive.bg_fill = t.bg_secondary;
    visuals.widgets.inactive.weak_bg_fill = t.bg_secondary;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, t.hairline);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, t.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = t.hover;
    visuals.widgets.hovered.weak_bg_fill = t.hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, t.hairline);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, t.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = t.selected;
    visuals.widgets.active.weak_bg_fill = t.selected;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, t.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, t.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    ctx.set_theme(egui_theme);
    ctx.set_visuals_of(egui_theme, visuals);
    ctx.style_mut_of(egui_theme, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.scroll.fade.strength = 0.0;
        style.spacing.button_padding = egui::vec2(11.0, 6.5);
        style.spacing.interact_size.y = 29.0;
        style.animation_time = 0.14;
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(20.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(13.5));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(13.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(11.5));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(12.5));
    });
}
