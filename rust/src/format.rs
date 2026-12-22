//! Formatting helpers for byte counts, throughput rates, and uptimes.

pub fn format_bytes(num_bytes: f64) -> String {
    let mut val = num_bytes.max(0.0);
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    for (i, unit) in UNITS.iter().enumerate() {
        if val < 1024.0 || i == UNITS.len() - 1 {
            return match *unit {
                "B" | "KB" => format!("{val:.0} {unit}"),
                "MB" => format!("{val:.1} {unit}"),
                _ => format!("{val:.2} {unit}"),
            };
        }
        val /= 1024.0;
    }
    format!("{val:.1} TB")
}

pub fn format_rate(bps: Option<f64>) -> String {
    match bps {
        None => "—".to_string(),
        Some(v) if v < 1024.0 => format!("{:.0} B/s", v.max(0.0)),
        Some(v) => format!("{}/s", format_bytes(v)),
    }
}

pub fn format_uptime(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let days = total / 86_400;
    let rem = total % 86_400;
    let hours = rem / 3_600;
    let rem = rem % 3_600;
    let mins = rem / 60;
    let secs = rem % 60;
    if days > 0 {
        format!("{days}d {hours:02}:{mins:02}:{secs:02}")
    } else {
        format!("{hours:02}:{mins:02}:{secs:02}")
    }
}
