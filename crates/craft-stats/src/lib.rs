use serde::{Deserialize, Serialize};

/// A single timestamped storage measurement in bytes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct TimePoint {
    pub timestamp_secs: i64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct LinearRegression {
    /// Slope in bytes per day.
    pub slope_bytes_per_day: f64,
    /// Intercept at `t = 0` (relative to the first observation).
    pub intercept_bytes: f64,
    /// Coefficient of determination (0.0 ..= 1.0).
    pub r_squared: f64,
    pub sample_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnomalyPoint {
    pub timestamp_secs: i64,
    pub delta_bytes: i64,
    pub z_score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DepletionProjection {
    pub days_remaining: f64,
    pub slope_bytes_per_day: f64,
    pub r_squared: f64,
    pub sample_count: usize,
    pub caveat: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StorageAnalytics {
    pub absolute_change: Option<i64>,
    pub percent_change: Option<f64>,
    pub daily_growth_bytes: Option<f64>,
    pub weekly_growth_bytes: Option<f64>,
    pub mean_delta_bytes: Option<f64>,
    pub median_delta_bytes: Option<f64>,
    pub std_dev_delta_bytes: Option<f64>,
    pub moving_avg_7d: Vec<TimePoint>,
    pub moving_avg_30d: Vec<TimePoint>,
    pub regression: Option<LinearRegression>,
    pub anomalies: Vec<AnomalyPoint>,
    pub projection: Option<DepletionProjection>,
}

pub fn analyze_series(points: &[TimePoint], total_capacity_bytes: u64) -> StorageAnalytics {
    if points.is_empty() {
        return StorageAnalytics::default();
    }

    let mut sorted = points.to_vec();
    sorted.sort_by_key(|p| p.timestamp_secs);

    let absolute_change = if sorted.len() >= 2 {
        Some(sorted.last().unwrap().bytes as i64 - sorted.first().unwrap().bytes as i64)
    } else {
        None
    };

    let percent_change = if sorted.len() >= 2 {
        percent_delta(sorted.first().unwrap().bytes, sorted.last().unwrap().bytes)
    } else {
        None
    };

    let deltas: Vec<f64> = sorted
        .windows(2)
        .map(|w| w[1].bytes as f64 - w[0].bytes as f64)
        .collect();

    let mean_delta_bytes = mean(&deltas);
    let median_delta_bytes = median(&deltas);
    let std_dev_delta_bytes = std_dev(&deltas);

    let regression = linear_regression(&sorted);
    let daily_growth_bytes = regression.map(|r| r.slope_bytes_per_day);
    let weekly_growth_bytes = daily_growth_bytes.map(|d| d * 7.0);

    let moving_avg_7d = moving_average(&sorted, 7);
    let moving_avg_30d = moving_average(&sorted, 30);
    let anomalies = detect_anomalies(&sorted);
    let projection = project_depletion(&sorted, total_capacity_bytes);

    StorageAnalytics {
        absolute_change,
        percent_change,
        daily_growth_bytes,
        weekly_growth_bytes,
        mean_delta_bytes,
        median_delta_bytes,
        std_dev_delta_bytes,
        moving_avg_7d,
        moving_avg_30d,
        regression,
        anomalies,
        projection,
    }
}

pub fn percent_delta(before: u64, after: u64) -> Option<f64> {
    if before == 0 {
        return None;
    }
    Some(((after as f64 - before as f64) / before as f64) * 100.0)
}

pub fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    Some(values.iter().sum::<f64>() / values.len() as f64)
}

pub fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        Some((sorted[mid - 1] + sorted[mid]) / 2.0)
    } else {
        Some(sorted[mid])
    }
}

pub fn std_dev(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let m = mean(values)?;
    let variance = values.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (values.len() - 1) as f64;
    Some(variance.sqrt())
}

/// Time-windowed simple moving average over `window_days`.
pub fn moving_average(points: &[TimePoint], window_days: u32) -> Vec<TimePoint> {
    let window_secs = i64::from(window_days) * 86_400;
    points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let cutoff = p.timestamp_secs - window_secs;
            let mut sum = 0u128;
            let mut count = 0u128;
            for q in &points[..=i] {
                if q.timestamp_secs >= cutoff {
                    sum += u128::from(q.bytes);
                    count += 1;
                }
            }
            let avg = sum.checked_div(count).map_or(p.bytes, |v| v as u64);
            TimePoint {
                timestamp_secs: p.timestamp_secs,
                bytes: avg,
            }
        })
        .collect()
}

/// Ordinary least squares linear regression of storage bytes against elapsed days.
pub fn linear_regression(points: &[TimePoint]) -> Option<LinearRegression> {
    if points.len() < 2 {
        return None;
    }
    let t0 = points[0].timestamp_secs as f64;
    let xs: Vec<f64> = points
        .iter()
        .map(|p| (p.timestamp_secs as f64 - t0) / 86_400.0)
        .collect();
    let ys: Vec<f64> = points.iter().map(|p| p.bytes as f64).collect();

    let x_mean = mean(&xs)?;
    let y_mean = mean(&ys)?;

    let mut num = 0.0;
    let mut den = 0.0;
    for (x, y) in xs.iter().zip(ys.iter()) {
        let dx = x - x_mean;
        num += dx * (y - y_mean);
        den += dx * dx;
    }
    if den.abs() < 1e-9 {
        return None;
    }

    let slope = num / den;
    let intercept = y_mean - slope * x_mean;

    let ss_tot: f64 = ys.iter().map(|y| (y - y_mean).powi(2)).sum();
    let ss_res: f64 = xs
        .iter()
        .zip(ys.iter())
        .map(|(x, y)| (y - (slope * x + intercept)).powi(2))
        .sum();

    let r_squared = if ss_tot.abs() < 1e-9 {
        1.0
    } else {
        (1.0 - ss_res / ss_tot).clamp(0.0, 1.0)
    };

    Some(LinearRegression {
        slope_bytes_per_day: slope,
        intercept_bytes: intercept,
        r_squared,
        sample_count: points.len(),
    })
}

/// Flags step-to-step increases whose z-score exceeds 2.0 standard deviations.
pub fn detect_anomalies(points: &[TimePoint]) -> Vec<AnomalyPoint> {
    if points.len() < 4 {
        return Vec::new();
    }
    let deltas: Vec<(i64, i64)> = points
        .windows(2)
        .map(|w| (w[1].timestamp_secs, w[1].bytes as i64 - w[0].bytes as i64))
        .collect();
    let vals: Vec<f64> = deltas.iter().map(|(_, d)| *d as f64).collect();
    let Some(m) = mean(&vals) else {
        return Vec::new();
    };
    let Some(sd) = std_dev(&vals) else {
        return Vec::new();
    };
    if sd < 1.0 {
        return Vec::new();
    }

    deltas
        .into_iter()
        .filter_map(|(ts, delta)| {
            let z = (delta as f64 - m) / sd;
            if z > 2.0 && delta > 0 {
                Some(AnomalyPoint {
                    timestamp_secs: ts,
                    delta_bytes: delta,
                    z_score: z,
                })
            } else {
                None
            }
        })
        .collect()
}

/// Projects days until full capacity using linear regression.
/// Requires at least 3 comparable observations spanning at least 24 hours and a positive growth trend.
/// Always accompanies the result with a clear limitation caveat.
pub fn project_depletion(
    points: &[TimePoint],
    total_capacity_bytes: u64,
) -> Option<DepletionProjection> {
    if points.len() < 3 || total_capacity_bytes == 0 {
        return None;
    }
    let span_secs = points.last()?.timestamp_secs - points.first()?.timestamp_secs;
    if span_secs < 86_400 {
        return None;
    }
    let reg = linear_regression(points)?;
    if reg.slope_bytes_per_day <= 1.0 {
        return None;
    }
    let current_used = points.last()?.bytes;
    if current_used >= total_capacity_bytes {
        return Some(DepletionProjection {
            days_remaining: 0.0,
            slope_bytes_per_day: reg.slope_bytes_per_day,
            r_squared: reg.r_squared,
            sample_count: reg.sample_count,
            caveat: "Volume is already at or near capacity.".to_string(),
        });
    }

    let remaining = (total_capacity_bytes - current_used) as f64;
    let days_remaining = remaining / reg.slope_bytes_per_day;

    Some(DepletionProjection {
        days_remaining,
        slope_bytes_per_day: reg.slope_bytes_per_day,
        r_squared: reg.r_squared,
        sample_count: reg.sample_count,
        caveat: format!(
            "Linear estimate from {} snapshots (R² = {:.2}). Assumes constant growth and is not a guaranteed prediction.",
            reg.sample_count, reg.r_squared
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_exact_linear_growth_and_depletion() {
        let day = 86_400;
        let pts = vec![
            TimePoint {
                timestamp_secs: 0,
                bytes: 100_000_000_000,
            },
            TimePoint {
                timestamp_secs: day,
                bytes: 101_000_000_000,
            },
            TimePoint {
                timestamp_secs: 2 * day,
                bytes: 102_000_000_000,
            },
            TimePoint {
                timestamp_secs: 3 * day,
                bytes: 103_000_000_000,
            },
        ];
        let stats = analyze_series(&pts, 203_000_000_000);
        assert_eq!(stats.absolute_change, Some(3_000_000_000));
        let reg = stats.regression.expect("regression");
        assert!((reg.slope_bytes_per_day - 1_000_000_000.0).abs() < 1.0);
        assert!((reg.r_squared - 1.0).abs() < 1e-6);
        let proj = stats.projection.expect("projection");
        assert!((proj.days_remaining - 100.0).abs() < 1e-3);
    }

    #[test]
    fn refuses_projection_with_insufficient_observations() {
        let pts = vec![
            TimePoint {
                timestamp_secs: 0,
                bytes: 100,
            },
            TimePoint {
                timestamp_secs: 3600,
                bytes: 200,
            },
        ];
        assert!(project_depletion(&pts, 10_000).is_none());
    }

    #[test]
    fn detects_storage_spike_anomaly() {
        let day = 86_400;
        let pts = vec![
            TimePoint {
                timestamp_secs: 0,
                bytes: 1_000,
            },
            TimePoint {
                timestamp_secs: day,
                bytes: 1_010,
            },
            TimePoint {
                timestamp_secs: 2 * day,
                bytes: 1_020,
            },
            TimePoint {
                timestamp_secs: 3 * day,
                bytes: 1_030,
            },
            TimePoint {
                timestamp_secs: 4 * day,
                bytes: 1_040,
            },
            TimePoint {
                timestamp_secs: 5 * day,
                bytes: 1_050,
            },
            TimePoint {
                timestamp_secs: 6 * day,
                bytes: 100_000,
            },
        ];
        let anomalies = detect_anomalies(&pts);
        assert_eq!(anomalies.len(), 1);
        assert_eq!(anomalies[0].timestamp_secs, 6 * day);
    }
}
