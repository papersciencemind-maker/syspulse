//! Hardware sensor reader (CPU/NVMe/Wi-Fi temps & laptop battery) via /sys.

use std::fs;
use std::path::Path;

use crate::models::SensorInfo;

fn read_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

fn read_i64(path: &Path) -> Option<i64> {
    read_text(path).parse().ok()
}

pub fn parse_hwmon_temps(hwmon_root: &Path) -> (Option<f64>, Option<f64>, Option<f64>) {
    let mut cpu_temp = None;
    let mut cpu_fallback = None;
    let mut nvme_temp = None;
    let mut wifi_temp = None;

    let Ok(entries) = fs::read_dir(hwmon_root) else {
        return (None, None, None);
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();

    for hw in paths {
        let name = read_text(&hw.join("name")).to_lowercase();
        let Some(raw) = read_i64(&hw.join("temp1_input")) else { continue };
        let temp_c = raw as f64 / 1000.0;
        if temp_c <= -40.0 || temp_c > 150.0 {
            continue;
        }
        match name.as_str() {
            "coretemp" | "k10temp" | "zenpower" | "cpu_thermal" if cpu_temp.is_none() => {
                cpu_temp = Some(temp_c);
            }
            "thinkpad" | "acpitz" if cpu_fallback.is_none() => {
                cpu_fallback = Some(temp_c);
            }
            n if n.contains("nvme") && nvme_temp.is_none() => nvme_temp = Some(temp_c),
            n if n.contains("iwlwifi") && wifi_temp.is_none() => wifi_temp = Some(temp_c),
            _ => {}
        }
    }
    (cpu_temp.or(cpu_fallback), nvme_temp, wifi_temp)
}

pub fn read_battery(power_root: &Path) -> (Option<i32>, String) {
    let Ok(entries) = fs::read_dir(power_root) else {
        return (None, String::new());
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();

    for p in paths {
        if read_text(&p.join("type")) != "Battery" {
            continue;
        }
        let cap = read_i64(&p.join("capacity")).map(|v| v as i32);
        let status = read_text(&p.join("status"));
        return (cap, status);
    }
    (None, String::new())
}

pub fn collect_sensors() -> SensorInfo {
    let (cpu_temp_c, nvme_temp_c, wifi_temp_c) = parse_hwmon_temps(Path::new("/sys/class/hwmon"));
    let (battery_percent, battery_status) = read_battery(Path::new("/sys/class/power_supply"));
    SensorInfo {
        cpu_temp_c,
        nvme_temp_c,
        wifi_temp_c,
        battery_percent,
        battery_status,
    }
}
