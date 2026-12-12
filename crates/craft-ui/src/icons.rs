use egui::{Color32, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

/// Crisp monochromatic vector icons drawn with exact geometry via `egui::Painter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Overview,
    Disks,
    Explorer,
    History,
    Applications,
    Development,
    Duplicates,
    Cleanup,
    Settings,
    Sidebar,
    Theme,
    Refresh,
    Pause,
    Stop,
    Folder,
    Tree,
    Treemap,
    Minimize,
    Maximize(bool),
    Close,
}

pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
    selected: bool,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
        let visuals = ui.style().interact(&response);
        if response.hovered() || selected {
            let bg = if selected {
                ui.visuals().selection.bg_fill
            } else {
                visuals.bg_fill
            };
            ui.painter().rect_filled(rect, 4, bg);
        }
        paint(ui, icon, rect.shrink(6.5), visuals.fg_stroke.color);
        response
            .on_hover_text(tooltip)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

pub fn caption_button(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    danger: bool,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if response.hovered() {
        let fill = if danger {
            Color32::from_rgb(202, 54, 65)
        } else {
            ui.visuals().widgets.hovered.bg_fill
        };
        ui.painter().rect_filled(rect, 0, fill);
    }
    let color = if danger && response.hovered() {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(10.0));
    paint(ui, icon, icon_rect, color);
    response.on_hover_text(tooltip)
}

pub fn paint(ui: &Ui, icon: Icon, rect: Rect, color: Color32) {
    let p = ui.painter();
    let stroke = Stroke::new(1.45, color);
    let pt = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + rect.width() * x,
            rect.top() + rect.height() * y,
        )
    };
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], stroke);
    };

    match icon {
        Icon::Overview => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.08, 0.08), pt(0.45, 0.45)),
                1.5,
                stroke,
                StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(0.55, 0.08), pt(0.92, 0.45)),
                1.5,
                stroke,
                StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(0.08, 0.55), pt(0.92, 0.92)),
                1.5,
                stroke,
                StrokeKind::Inside,
            );
        }
        Icon::Disks => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.08, 0.22), pt(0.92, 0.78)),
                2.0,
                stroke,
                StrokeKind::Inside,
            );
            line((0.08, 0.56), (0.92, 0.56));
            p.circle_filled(pt(0.76, 0.67), 1.4, color);
        }
        Icon::Explorer | Icon::Folder => {
            p.add(egui::Shape::closed_line(
                vec![
                    pt(0.08, 0.22),
                    pt(0.40, 0.22),
                    pt(0.50, 0.34),
                    pt(0.92, 0.34),
                    pt(0.92, 0.84),
                    pt(0.08, 0.84),
                ],
                stroke,
            ));
        }
        Icon::History => {
            p.circle_stroke(rect.center(), rect.width() * 0.40, stroke);
            line((0.50, 0.26), (0.50, 0.52));
            line((0.50, 0.52), (0.68, 0.62));
        }
        Icon::Applications => {
            for (x, y) in [(0.12, 0.12), (0.56, 0.12), (0.12, 0.56), (0.56, 0.56)] {
                p.rect_stroke(
                    Rect::from_min_max(pt(x, y), pt(x + 0.32, y + 0.32)),
                    1.5,
                    stroke,
                    StrokeKind::Inside,
                );
            }
        }
        Icon::Development => {
            line((0.32, 0.24), (0.10, 0.50));
            line((0.10, 0.50), (0.32, 0.76));
            line((0.68, 0.24), (0.90, 0.50));
            line((0.90, 0.50), (0.68, 0.76));
            line((0.56, 0.18), (0.44, 0.82));
        }
        Icon::Duplicates => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.10, 0.26), pt(0.68, 0.88)),
                1.5,
                stroke,
                StrokeKind::Inside,
            );
            line((0.30, 0.26), (0.30, 0.12));
            line((0.30, 0.12), (0.88, 0.12));
            line((0.88, 0.12), (0.88, 0.74));
            line((0.88, 0.74), (0.68, 0.74));
        }
        Icon::Cleanup => {
            line((0.14, 0.24), (0.86, 0.24));
            line((0.36, 0.12), (0.64, 0.12));
            p.rect_stroke(
                Rect::from_min_max(pt(0.24, 0.24), pt(0.76, 0.88)),
                1.5,
                stroke,
                StrokeKind::Inside,
            );
            line((0.42, 0.40), (0.42, 0.74));
            line((0.58, 0.40), (0.58, 0.74));
        }
        Icon::Settings => {
            let c = rect.center();
            let r_in = rect.width() * 0.19;
            let r_mid = rect.width() * 0.33;
            let r_out = rect.width() * 0.44;
            p.circle_stroke(c, r_in, stroke);
            p.circle_stroke(c, r_mid, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let dir = Vec2::new(a.cos(), a.sin());
                p.line_segment([c + dir * r_mid, c + dir * r_out], stroke);
            }
        }
        Icon::Sidebar => {
            p.rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
            line((0.34, 0.0), (0.34, 1.0));
        }
        Icon::Theme => {
            // Crisp sun with balanced short rays
            let c = rect.center();
            p.circle_stroke(c, rect.width() * 0.22, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let dir = Vec2::new(a.cos(), a.sin());
                p.line_segment(
                    [
                        c + dir * (rect.width() * 0.35),
                        c + dir * (rect.width() * 0.46),
                    ],
                    stroke,
                );
            }
        }
        Icon::Refresh => {
            // Clean 280-degree clockwise circular arrow with properly aligned arrowhead at tip
            let c = rect.center();
            let r = rect.width() * 0.37;
            let start_deg: f32 = 35.0;
            let end_deg: f32 = 315.0;
            let steps = 20;
            let arc_pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let deg = start_deg + (end_deg - start_deg) * (i as f32 / steps as f32);
                    let rad = deg.to_radians();
                    Pos2::new(c.x + rad.cos() * r, c.y + rad.sin() * r)
                })
                .collect();
            let tip = *arc_pts.last().unwrap_or(&c);
            p.add(egui::Shape::line(arc_pts, stroke));

            // Arrowhead wings anchored directly on the tip at 315 degrees (top-right)
            let head_len = rect.width() * 0.24;
            p.line_segment(
                [
                    tip,
                    Pos2::new(tip.x - head_len * 0.95, tip.y - head_len * 0.10),
                ],
                stroke,
            );
            p.line_segment(
                [
                    tip,
                    Pos2::new(tip.x + head_len * 0.05, tip.y - head_len * 0.95),
                ],
                stroke,
            );
        }
        Icon::Pause => {
            line((0.34, 0.18), (0.34, 0.82));
            line((0.66, 0.18), (0.66, 0.82));
        }
        Icon::Stop => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.20, 0.20), pt(0.80, 0.80)),
                1.5,
                stroke,
                StrokeKind::Inside,
            );
        }
        Icon::Tree => {
            line((0.15, 0.22), (0.85, 0.22));
            line((0.30, 0.50), (0.85, 0.50));
            line((0.45, 0.78), (0.85, 0.78));
        }
        Icon::Treemap => {
            p.rect_stroke(rect, 1.5, stroke, StrokeKind::Inside);
            line((0.54, 0.0), (0.54, 1.0));
            line((0.54, 0.54), (1.0, 0.54));
        }
        Icon::Minimize => {
            line((0.10, 0.55), (0.90, 0.55));
        }
        Icon::Maximize(is_max) => {
            if is_max {
                p.rect_stroke(
                    Rect::from_min_max(pt(0.10, 0.26), pt(0.76, 0.92)),
                    0.0,
                    stroke,
                    StrokeKind::Inside,
                );
                line((0.26, 0.26), (0.26, 0.10));
                line((0.26, 0.10), (0.92, 0.10));
                line((0.92, 0.10), (0.92, 0.76));
                line((0.92, 0.76), (0.76, 0.76));
            } else {
                p.rect_stroke(rect, 0.0, stroke, StrokeKind::Inside);
            }
        }
        Icon::Close => {
            line((0.14, 0.14), (0.86, 0.86));
            line((0.86, 0.14), (0.14, 0.86));
        }
    }
}
