use crate::theme;
use craft_core::config::ThemeMode;
use craft_core::format::{format_bytes, format_percent};
use craft_core::model::{DirNode, StorageCategory, SystemMemoryInfo};
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2,
};

/// Renders the Crab Space mascot texture if loaded.
pub fn render_logo(ui: &mut Ui, logo: Option<&egui::TextureHandle>, size: f32) {
    if let Some(tex) = logo {
        ui.add(egui::Image::new((tex.id(), Vec2::splat(size))));
    }
}

/// Renders a smooth rotating activity ring while scanning or deleting.
/// Requests repaint only while actively drawn, keeping idle CPU usage at 0%.
pub fn paint_activity_spinner(ui: &mut Ui, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let time = ui.input(|i| i.time) as f32;
    let start = time * 4.2;
    let sweep = std::f32::consts::TAU * 0.68;
    paint_arc(
        ui.painter(),
        rect.center(),
        size * 0.38,
        start,
        start + sweep,
        (size * 0.14).clamp(1.5, 2.5),
        color,
    );
    ui.ctx().request_repaint();
}

/// Renders a sleek indeterminate sliding progress bar for live scanning / cleanup feedback.
pub fn paint_indeterminate_bar(ui: &mut Ui, height: f32, color: Color32, mode: ThemeMode) {
    let t = theme::tokens(mode);
    let width = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let p = ui.painter_at(rect);

    p.rect_filled(rect, CornerRadius::same(2), t.bg_secondary);

    let time = ui.input(|i| i.time) as f32;
    let cycle = (time * 0.65).fract();
    // Smooth ease-in-out sliding pulse
    let eased = cycle * cycle * (3.0 - 2.0 * cycle);
    let seg_w = (width * 0.28).clamp(48.0, 220.0);
    let x_start = rect.left() - seg_w + (width + seg_w) * eased;
    let seg_rect = Rect::from_min_max(
        Pos2::new(x_start.max(rect.left()), rect.top()),
        Pos2::new((x_start + seg_w).min(rect.right()), rect.bottom()),
    );
    if seg_rect.width() > 1.0 {
        p.rect_filled(seg_rect, CornerRadius::same(2), color);
    }

    ui.ctx().request_repaint();
}

/// Renders a crisp radial Storage Ring / Donut Chart using `egui::Painter`.
pub fn render_storage_donut(
    ui: &mut Ui,
    segments: &[(StorageCategory, u64)],
    total_bytes: u64,
    used_bytes: u64,
    mode: ThemeMode,
) {
    let t = theme::tokens(mode);
    let diameter = 148.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::hover());
    let p = ui.painter();
    let center = rect.center();
    let radius = diameter * 0.41;
    let thickness = 15.0;

    p.circle_stroke(center, radius, Stroke::new(thickness, t.bg_secondary));

    let denom = total_bytes.max(used_bytes).max(1) as f64;
    let mut start_angle = -std::f32::consts::FRAC_PI_2;

    if segments.is_empty() && used_bytes > 0 {
        let sweep = ((used_bytes as f64 / denom) as f32 * std::f32::consts::TAU)
            .clamp(0.02, std::f32::consts::TAU);
        paint_arc(
            p,
            center,
            radius,
            start_angle,
            start_angle + sweep,
            thickness,
            t.accent,
        );
    } else {
        for &(cat, bytes) in segments {
            let fraction = (bytes as f64 / denom) as f32;
            if fraction < 0.004 {
                continue;
            }
            let sweep = fraction * std::f32::consts::TAU;
            let color = theme::category_color(cat, mode);
            paint_arc(
                p,
                center,
                radius,
                start_angle,
                start_angle + sweep,
                thickness,
                color,
            );
            start_angle += sweep;
        }
    }

    let ratio = if total_bytes > 0 {
        used_bytes as f64 / total_bytes as f64
    } else {
        0.0
    };
    p.text(
        Pos2::new(center.x, center.y - 8.0),
        Align2::CENTER_CENTER,
        format_percent(ratio),
        FontId::monospace(18.0),
        t.text_primary,
    );
    p.text(
        Pos2::new(center.x, center.y + 11.0),
        Align2::CENTER_CENTER,
        format!(
            "{} free",
            format_bytes(total_bytes.saturating_sub(used_bytes))
        ),
        FontId::proportional(11.0),
        t.text_secondary,
    );

    resp.on_hover_text(format!(
        "Used: {} of {} ({})",
        format_bytes(used_bytes),
        format_bytes(total_bytes),
        format_percent(ratio)
    ));
}

/// Renders a smooth interpolated Area Curve (Catmull-Rom spline + translucent fill + dots).
/// Strictly bounded to `ui.available_width()` so it never overflows at any window size.
pub fn render_area_curve(
    ui: &mut Ui,
    labels: &[&str],
    values: &[u64],
    curve_color: Color32,
    mode: ThemeMode,
    height: f32,
) {
    let t = theme::tokens(mode);
    let width = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let p = ui.painter_at(rect);

    let plot_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 10.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 22.0),
    );

    // Subtle baseline
    p.line_segment(
        [
            Pos2::new(plot_rect.left(), plot_rect.bottom()),
            Pos2::new(plot_rect.right(), plot_rect.bottom()),
        ],
        Stroke::new(1.0, t.hairline),
    );

    if values.is_empty() || labels.len() != values.len() {
        return;
    }

    let max_val = values.iter().copied().max().unwrap_or(1).max(1) as f64;
    let n = values.len();
    let step_x = if n > 1 {
        plot_rect.width() / (n - 1) as f32
    } else {
        0.0
    };

    let anchors: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let x = plot_rect.left() + step_x * i as f32;
            let norm = (v as f64 / max_val) as f32;
            let y = plot_rect.bottom() - norm * (plot_rect.height() - 6.0);
            Pos2::new(x, y)
        })
        .collect();

    // Smooth Catmull-Rom curve points
    let smooth = catmull_rom_chain(&anchors, 10, plot_rect.top(), plot_rect.bottom());

    // Translucent area fill using vertical slices (works cleanly for concave curves!)
    let fill_color = curve_color.gamma_multiply(0.18);
    for w in smooth.windows(2) {
        let poly = vec![
            w[0],
            w[1],
            Pos2::new(w[1].x, plot_rect.bottom()),
            Pos2::new(w[0].x, plot_rect.bottom()),
        ];
        p.add(Shape::convex_polygon(poly, fill_color, Stroke::NONE));
    }

    // Crisp curve line
    p.add(Shape::line(smooth, Stroke::new(2.0, curve_color)));

    // Data point dots + X-axis labels
    let hover_pos = resp.hover_pos();
    let mut hovered_idx: Option<usize> = None;

    for (i, &pt) in anchors.iter().enumerate() {
        let is_near = hover_pos.is_some_and(|hp| (hp.x - pt.x).abs() < (step_x * 0.45).max(14.0));
        if is_near {
            hovered_idx = Some(i);
            p.line_segment(
                [
                    Pos2::new(pt.x, plot_rect.top()),
                    Pos2::new(pt.x, plot_rect.bottom()),
                ],
                Stroke::new(1.0, t.hairline),
            );
            p.circle_filled(pt, 4.5, curve_color);
        } else {
            p.circle_filled(pt, 2.8, curve_color);
        }

        let align = if i == 0 {
            Align2::LEFT_TOP
        } else if i + 1 == n {
            Align2::RIGHT_TOP
        } else {
            Align2::CENTER_TOP
        };
        p.text(
            Pos2::new(pt.x, plot_rect.bottom() + 5.0),
            align,
            labels[i],
            FontId::monospace(10.0),
            t.text_secondary,
        );
    }

    if let Some(idx) = hovered_idx {
        resp.on_hover_text(format!("{}: {}", labels[idx], format_bytes(values[idx])));
    }
}

/// Renders a "Storage Temperature" Thermal Heatmap Grid for top folders:
/// intensity runs from cool (low share) → warm amber → hot coral (highest consumer).
/// Returns the folder name if clicked so the user can jump directly to Explorer.
pub fn render_thermal_heatmap(ui: &mut Ui, folders: &[DirNode], mode: ThemeMode) -> Option<String> {
    let t = theme::tokens(mode);
    let top: Vec<&DirNode> = folders
        .iter()
        .filter(|d| d.logical_size > 0)
        .take(12)
        .collect();
    if top.is_empty() {
        return None;
    }

    let max_size = top[0].logical_size.max(1) as f64;
    let total_w = ui.available_width().max(180.0);
    let cols = if total_w >= 520.0 {
        4
    } else if total_w >= 320.0 {
        3
    } else {
        2
    };
    let gap = 6.0;
    let tile_w = ((total_w - gap * (cols - 1) as f32) / cols as f32).max(60.0);
    let tile_h = 46.0;
    let rows = top.len().div_ceil(cols);
    let total_h = rows as f32 * tile_h + (rows.saturating_sub(1)) as f32 * gap;

    let (grid_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    let mut clicked_folder: Option<String> = None;

    for (idx, folder) in top.iter().enumerate() {
        let r = idx / cols;
        let c = idx % cols;
        let min = Pos2::new(
            grid_rect.left() + c as f32 * (tile_w + gap),
            grid_rect.top() + r as f32 * (tile_h + gap),
        );
        let tile_rect = Rect::from_min_size(min, Vec2::new(tile_w, tile_h));

        // Thermal intensity [0.0 ..= 1.0] using sqrt curve for visual contrast
        let heat = (folder.logical_size as f64 / max_size).sqrt() as f32;
        let fill = thermal_color(heat, mode);

        let resp = ui
            .interact(
                tile_rect,
                ui.scope_id().with(("heat-tile", idx)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);

        let actual_fill = if resp.hovered() {
            fill.gamma_multiply(1.15)
        } else {
            fill
        };
        let p = ui.painter_at(tile_rect);
        p.rect_filled(tile_rect, CornerRadius::same(4), actual_fill);

        // High-contrast label clipped strictly inside the tile
        let fg = if heat > 0.45 || mode == ThemeMode::Dark {
            Color32::from_rgb(0xFA, 0xFA, 0xFA)
        } else {
            t.text_primary
        };
        let sub_fg = fg.gamma_multiply(0.84);

        let display_name = truncate_chars(&folder.name, ((tile_w - 14.0) / 7.0) as usize);
        p.text(
            Pos2::new(tile_rect.left() + 8.0, tile_rect.top() + 8.0),
            Align2::LEFT_TOP,
            display_name,
            FontId::proportional(12.0),
            fg,
        );
        p.text(
            Pos2::new(tile_rect.left() + 8.0, tile_rect.top() + 25.0),
            Align2::LEFT_TOP,
            format_bytes(folder.logical_size),
            FontId::monospace(11.0),
            sub_fg,
        );

        resp.clone().on_hover_text(format!(
            "{}\n{} · {} files\nClick to open in Explorer",
            folder.path.display(),
            format_bytes(folder.logical_size),
            folder.file_count
        ));
        if resp.clicked() {
            clicked_folder = Some(folder.name.clone());
        }
    }

    clicked_folder
}

/// Renders real OS RAM availability, swap, and Crab Space's own live RSS footprint.
/// Returns `true` if the user clicked the refresh button.
pub fn render_memory_strip(ui: &mut Ui, mem: &SystemMemoryInfo, mode: ThemeMode) -> bool {
    let t = theme::tokens(mode);
    let mut refresh_clicked = false;
    if mem.total_ram_bytes == 0 {
        return false;
    }

    egui::Sides::new().show(
        ui,
        |ui| {
            ui.label(
                RichText::new("System Memory (RAM)")
                    .strong()
                    .color(t.text_primary),
            );
        },
        |ui| {
            if ui.small_button("Refresh").clicked() {
                refresh_clicked = true;
            }
            if let Some(rss) = mem.app_rss_bytes {
                ui.label(
                    RichText::new(format!("Crab Space: {}", format_bytes(rss)))
                        .small()
                        .monospace()
                        .color(t.positive),
                );
            }
        },
    );

    ui.add_space(6.0);

    let w = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 10.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(3), t.bg_secondary);

    let ratio = mem.ram_usage_ratio().clamp(0.0, 1.0) as f32;
    let bar_color = if ratio > 0.85 {
        t.danger
    } else if ratio > 0.70 {
        t.warning
    } else {
        t.accent
    };
    let fill_w = (w * ratio).clamp(0.0, w);
    ui.painter().rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.left() + fill_w, rect.bottom())),
        CornerRadius::same(3),
        bar_color,
    );

    ui.add_space(5.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(16.0, 4.0);
        ui.label(
            RichText::new(format!(
                "Available: {}",
                format_bytes(mem.available_ram_bytes)
            ))
            .small()
            .monospace()
            .strong()
            .color(t.positive),
        );
        ui.label(
            RichText::new(format!(
                "Used: {} / {} ({})",
                format_bytes(mem.used_ram_bytes),
                format_bytes(mem.total_ram_bytes),
                format_percent(mem.ram_usage_ratio())
            ))
            .small()
            .monospace()
            .color(t.text_secondary),
        );
        if mem.total_swap_bytes > 0 {
            ui.label(
                RichText::new(format!(
                    "Swap: {} / {}",
                    format_bytes(mem.used_swap_bytes),
                    format_bytes(mem.total_swap_bytes)
                ))
                .small()
                .monospace()
                .color(t.text_secondary),
            );
        }
    });

    refresh_clicked
}

/// Renders precomputed Top File Types strictly clipped to the current column width (zero per-frame allocs).
pub fn render_top_extensions(
    ui: &mut Ui,
    ranked: &[(String, u64, StorageCategory)],
    mode: ThemeMode,
) {
    let t = theme::tokens(mode);
    if ranked.is_empty() {
        return;
    }

    let max_bytes = ranked.first().map(|r| r.1).unwrap_or(1).max(1) as f64;
    let width = ui.available_width().max(80.0);

    for (ext, bytes, cat) in ranked {
        let frac = (*bytes as f64 / max_bytes).clamp(0.03, 1.0) as f32;
        let color = theme::category_color(*cat, mode);

        let (row_rect, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
        let p = ui.painter_at(row_rect);

        // Extension name on left, size on right (strictly clipped to row_rect!)
        p.text(
            Pos2::new(row_rect.left(), row_rect.top()),
            Align2::LEFT_TOP,
            ext,
            FontId::monospace(11.5),
            t.text_primary,
        );
        p.text(
            Pos2::new(row_rect.right(), row_rect.top()),
            Align2::RIGHT_TOP,
            format_bytes(*bytes),
            FontId::monospace(11.5),
            t.text_secondary,
        );

        // Proportional bar underneath
        let bar_rect = Rect::from_min_max(
            Pos2::new(row_rect.left(), row_rect.top() + 16.0),
            Pos2::new(row_rect.right(), row_rect.top() + 21.0),
        );
        p.rect_filled(bar_rect, CornerRadius::same(2), t.bg_secondary);
        p.rect_filled(
            Rect::from_min_max(
                bar_rect.min,
                Pos2::new(bar_rect.left() + bar_rect.width() * frac, bar_rect.bottom()),
            ),
            CornerRadius::same(2),
            color,
        );
        ui.add_space(4.0);
    }
}

fn thermal_color(heat: f32, mode: ThemeMode) -> Color32 {
    let h = heat.clamp(0.0, 1.0);
    // Cool slate-teal -> warm amber -> hot coral-red
    let (cool, mid, hot) = match mode {
        ThemeMode::Light => (
            [0x6A_u8, 0x8F, 0xA6],
            [0xCF, 0x8D, 0x42],
            [0xC9, 0x4B, 0x3B],
        ),
        ThemeMode::Dark => ([0x3A, 0x5A, 0x6E], [0xB5, 0x76, 0x32], [0xC7, 0x4C, 0x3C]),
    };
    let (a, b, t) = if h < 0.5 {
        (cool, mid, h * 2.0)
    } else {
        (mid, hot, (h - 0.5) * 2.0)
    };
    Color32::from_rgb(
        lerp_u8(a[0], b[0], t),
        lerp_u8(a[1], b[1], t),
        lerp_u8(a[2], b[2], t),
    )
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let max = max_chars.max(4);
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max - 1).collect();
        format!("{cut}…")
    }
}

fn catmull_rom_chain(pts: &[Pos2], subdivisions: usize, min_y: f32, max_y: f32) -> Vec<Pos2> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len() * subdivisions);
    for i in 0..pts.len() - 1 {
        let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = if i + 2 < pts.len() {
            pts[i + 2]
        } else {
            pts[pts.len() - 1]
        };
        for s in 0..subdivisions {
            let t = s as f32 / subdivisions as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let x = 0.5
                * ((2.0 * p1.x)
                    + (-p0.x + p2.x) * t
                    + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2
                    + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3);
            let y = 0.5
                * ((2.0 * p1.y)
                    + (-p0.y + p2.y) * t
                    + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
                    + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
            out.push(Pos2::new(x, y.clamp(min_y, max_y)));
        }
    }
    if let Some(&last) = pts.last() {
        out.push(last);
    }
    out
}

fn paint_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    thickness: f32,
    color: Color32,
) {
    let span = (end_angle - start_angle).abs();
    let steps = ((span * 28.0).ceil() as usize).clamp(4, 96);
    let points: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = start_angle + (end_angle - start_angle) * (i as f32 / steps as f32);
            Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius)
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(thickness, color)));
}
