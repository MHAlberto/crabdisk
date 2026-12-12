use chrono::{DateTime, Local, TimeZone, Utc};

const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB", "PB"];

/// Formats bytes using decimal SI units (1000-based) for storage clarity,
/// consistent with macOS Storage Management and disk manufacturers.
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut unit = 0;
    while val >= 1000.0 && unit + 1 < UNITS.len() {
        val /= 1000.0;
        unit += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", UNITS[unit])
    } else if val >= 10.0 {
        format!("{val:.1} {}", UNITS[unit])
    } else {
        format!("{val:.2} {}", UNITS[unit])
    }
}

/// Formats a signed byte delta with explicit `+` or `-` prefix.
pub fn format_signed_bytes(delta: i64) -> String {
    if delta == 0 {
        return "0 B".to_string();
    }
    let abs = delta.unsigned_abs();
    if delta > 0 {
        format!("+{}", format_bytes(abs))
    } else {
        format!("-{}", format_bytes(abs))
    }
}

pub fn format_percent(ratio: f64) -> String {
    let pct = (ratio * 100.0).clamp(0.0, 100.0);
    if pct >= 10.0 {
        format!("{pct:.1}%")
    } else {
        format!("{pct:.2}%")
    }
}

pub fn format_timestamp(ts: Option<i64>) -> String {
    match ts {
        Some(secs) => match Utc.timestamp_opt(secs, 0).single() {
            Some(dt) => {
                let local: DateTime<Local> = DateTime::from(dt);
                local.format("%Y-%m-%d %H:%M").to_string()
            }
            None => "Unknown".to_string(),
        },
        None => "Never".to_string(),
    }
}

pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_and_deltas() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1_500), "1.50 KB");
        assert_eq!(format_bytes(2_500_000_000), "2.50 GB");
        assert_eq!(format_signed_bytes(-5_000_000), "-5.00 MB");
        assert_eq!(format_signed_bytes(0), "0 B");
        assert_eq!(format_count(1_234_567), "1,234,567");
    }
}
