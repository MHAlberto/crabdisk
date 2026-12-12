use craft_core::model::StorageCategory;
use egui::{Pos2, Rect};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct TreemapInput {
    pub label: String,
    pub path: PathBuf,
    pub size: u64,
    pub category: StorageCategory,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
pub struct TreemapRect {
    pub rect: Rect,
    pub label: String,
    pub path: PathBuf,
    pub size: u64,
    pub category: StorageCategory,
    pub is_dir: bool,
}

/// Pure-Rust Squarified Treemap layout (Bruls, Huizing, van Wijk).
/// Produces low-aspect-ratio rectangles whose areas are strictly proportional to `size`.
pub fn layout_squarified(items: &[TreemapInput], bounds: Rect) -> Vec<TreemapRect> {
    let mut filtered: Vec<&TreemapInput> = items.iter().filter(|i| i.size > 0).collect();
    if filtered.is_empty() || bounds.width() <= 1.0 || bounds.height() <= 1.0 {
        return Vec::new();
    }
    filtered.sort_by_key(|b| std::cmp::Reverse(b.size));

    let total_size: f64 = filtered.iter().map(|i| i.size as f64).sum();
    let total_area = f64::from(bounds.width()) * f64::from(bounds.height());
    if total_size <= 0.0 || total_area <= 0.0 {
        return Vec::new();
    }

    let areas: Vec<f64> = filtered
        .iter()
        .map(|i| (i.size as f64 / total_size) * total_area)
        .collect();

    let mut out = Vec::with_capacity(filtered.len());
    let mut remaining = bounds;
    let mut idx = 0usize;

    while idx < filtered.len() {
        let short_side = f64::from(remaining.width().min(remaining.height())).max(1.0);
        let mut row_end = idx + 1;
        let mut current_worst = worst_aspect(&areas[idx..row_end], short_side);

        while row_end < filtered.len() {
            let next_worst = worst_aspect(&areas[idx..=row_end], short_side);
            if next_worst <= current_worst {
                current_worst = next_worst;
                row_end += 1;
            } else {
                break;
            }
        }

        let row_areas = &areas[idx..row_end];
        let row_sum: f64 = row_areas.iter().sum();
        let horizontal_split = remaining.width() >= remaining.height();

        if horizontal_split {
            let strip_w = (row_sum / f64::from(remaining.height()).max(1.0)) as f32;
            let strip_w = strip_w.min(remaining.width());
            let mut y = remaining.top();
            for (k, &area) in row_areas.iter().enumerate() {
                let h = if strip_w > 0.0 {
                    (area / f64::from(strip_w)) as f32
                } else {
                    0.0
                };
                let bottom = if k + 1 == row_areas.len() {
                    remaining.bottom()
                } else {
                    (y + h).min(remaining.bottom())
                };
                let item = filtered[idx + k];
                out.push(TreemapRect {
                    rect: Rect::from_min_max(
                        Pos2::new(remaining.left(), y),
                        Pos2::new(remaining.left() + strip_w, bottom),
                    ),
                    label: item.label.clone(),
                    path: item.path.clone(),
                    size: item.size,
                    category: item.category,
                    is_dir: item.is_dir,
                });
                y = bottom;
            }
            remaining = Rect::from_min_max(
                Pos2::new(
                    (remaining.left() + strip_w).min(remaining.right()),
                    remaining.top(),
                ),
                remaining.max,
            );
        } else {
            let strip_h = (row_sum / f64::from(remaining.width()).max(1.0)) as f32;
            let strip_h = strip_h.min(remaining.height());
            let mut x = remaining.left();
            for (k, &area) in row_areas.iter().enumerate() {
                let w = if strip_h > 0.0 {
                    (area / f64::from(strip_h)) as f32
                } else {
                    0.0
                };
                let right = if k + 1 == row_areas.len() {
                    remaining.right()
                } else {
                    (x + w).min(remaining.right())
                };
                let item = filtered[idx + k];
                out.push(TreemapRect {
                    rect: Rect::from_min_max(
                        Pos2::new(x, remaining.top()),
                        Pos2::new(right, remaining.top() + strip_h),
                    ),
                    label: item.label.clone(),
                    path: item.path.clone(),
                    size: item.size,
                    category: item.category,
                    is_dir: item.is_dir,
                });
                x = right;
            }
            remaining = Rect::from_min_max(
                Pos2::new(
                    remaining.left(),
                    (remaining.top() + strip_h).min(remaining.bottom()),
                ),
                remaining.max,
            );
        }

        idx = row_end;
    }

    out
}

fn worst_aspect(row: &[f64], side: f64) -> f64 {
    if row.is_empty() || side <= 0.0 {
        return f64::INFINITY;
    }
    let sum: f64 = row.iter().sum();
    if sum <= 0.0 {
        return f64::INFINITY;
    }
    let min_a = row.iter().copied().fold(f64::INFINITY, f64::min).max(1e-6);
    let max_a = row.iter().copied().fold(0.0_f64, f64::max).max(1e-6);
    let s2 = side * side;
    let sum2 = sum * sum;
    ((s2 * max_a) / sum2).max(sum2 / (s2 * min_a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn treemap_preserves_total_area_and_bounds() {
        let bounds = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(600.0, 400.0));
        let inputs = vec![
            TreemapInput {
                label: "A".into(),
                path: PathBuf::from("A"),
                size: 60,
                category: StorageCategory::Development,
                is_dir: true,
            },
            TreemapInput {
                label: "B".into(),
                path: PathBuf::from("B"),
                size: 30,
                category: StorageCategory::Videos,
                is_dir: true,
            },
            TreemapInput {
                label: "C".into(),
                path: PathBuf::from("C"),
                size: 10,
                category: StorageCategory::Documents,
                is_dir: true,
            },
        ];

        let rects = layout_squarified(&inputs, bounds);
        assert_eq!(rects.len(), 3);
        let sum_area: f32 = rects.iter().map(|r| r.rect.area()).sum();
        assert!((sum_area - bounds.area()).abs() < 5.0);
    }
}
