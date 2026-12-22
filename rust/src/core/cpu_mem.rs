//! Pure-Rust CPU and Memory collector reading /proc directly.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::models::{CpuInfo, MemoryInfo};

pub fn compute_cpu_percent(prev: &[u64], curr: &[u64]) -> f64 {
    if prev.len() < 4 || curr.len() < 4 {
        return 0.0;
    }
    let prev_idle = prev[3] + prev.get(4).copied().unwrap_or(0);
    let curr_idle = curr[3] + curr.get(4).copied().unwrap_or(0);
    let prev_total: u64 = prev.iter().take(8).sum();
    let curr_total: u64 = curr.iter().take(8).sum();
    if curr_total <= prev_total {
        return 0.0;
    }
    let total_delta = (curr_total - prev_total) as f64;
    let idle_delta = curr_idle.saturating_sub(prev_idle) as f64;
    let busy = (total_delta - idle_delta).max(0.0);
    ((busy / total_delta) * 100.0).clamp(0.0, 100.0)
}

fn read_proc_stat() -> (Vec<u64>, Vec<Vec<u64>>) {
    let mut total = Vec::new();
    let mut cores = Vec::new();
    if let Ok(text) = fs::read_to_string("/proc/stat") {
        for line in text.lines() {
            if !line.starts_with("cpu") {
                break;
            }
            let mut parts = line.split_whitespace();
            let Some(label) = parts.next() else { continue };
            let vals: Vec<u64> = parts.take(8).filter_map(|s| s.parse().ok()).collect();
            if label == "cpu" {
                total = vals;
            } else if label[3..].bytes().all(|b| b.is_ascii_digit()) {
                cores.push(vals);
            }
        }
    }
    (total, cores)
}

fn read_cpu_info() -> (String, usize, usize) {
    let mut model = String::from("Unknown CPU");
    let mut logical = 0usize;
    let mut physical_ids: HashSet<(String, String)> = HashSet::new();
    let mut cur_phys = String::new();
    let mut cur_core = String::new();

    if let Ok(text) = fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            if line.trim().is_empty() {
                if !cur_core.is_empty() {
                    physical_ids.insert((cur_phys.clone(), cur_core.clone()));
                }
                cur_phys.clear();
                cur_core.clear();
                continue;
            }
            let Some((k, v)) = line.split_once(':') else { continue };
            let key = k.trim();
            let val = v.trim();
            match key {
                "processor" => logical += 1,
                "model name" if model == "Unknown CPU" => {
                    model = val.split_whitespace().collect::<Vec<_>>().join(" ");
                }
                "physical id" => cur_phys = val.to_string(),
                "core id" => cur_core = val.to_string(),
                _ => {}
            }
        }
        if !cur_core.is_empty() {
            physical_ids.insert((cur_phys, cur_core));
        }
    }
    if logical == 0 {
        logical = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    }
    let physical = if physical_ids.is_empty() { logical } else { physical_ids.len() };
    (model, physical, logical)
}

fn read_avg_freq_mhz() -> f64 {
    let cpu_dir = Path::new("/sys/devices/system/cpu");
    if let Ok(entries) = fs::read_dir(cpu_dir) {
        let mut sum = 0.0;
        let mut count = 0usize;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if let Some(rest) = s.strip_prefix("cpu") {
                if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
                    let p = entry.path().join("cpufreq/scaling_cur_freq");
                    if let Ok(raw) = fs::read_to_string(p) {
                        if let Ok(khz) = raw.trim().parse::<f64>() {
                            sum += khz / 1000.0;
                            count += 1;
                        }
                    }
                }
            }
        }
        if count > 0 {
            return sum / count as f64;
        }
    }
    // Fallback to /proc/cpuinfo
    if let Ok(text) = fs::read_to_string("/proc/cpuinfo") {
        let mut sum = 0.0;
        let mut count = 0usize;
        for line in text.lines() {
            if let Some((_, v)) = line.split_once(':') {
                if line.starts_with("cpu MHz") {
                    if let Ok(mhz) = v.trim().parse::<f64>() {
                        sum += mhz;
                        count += 1;
                    }
                }
            }
        }
        if count > 0 {
            return sum / count as f64;
        }
    }
    0.0
}

fn read_uptime() -> f64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0)
}

fn read_load_avg() -> (f64, f64, f64) {
    if let Ok(text) = fs::read_to_string("/proc/loadavg") {
        let mut it = text.split_whitespace();
        let a = it.next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
        let b = it.next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
        let c = it.next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
        return (a, b, c);
    }
    (0.0, 0.0, 0.0)
}

pub struct CpuMemCollector {
    pub model_name: String,
    pub physical_cores: usize,
    pub logical_cores: usize,
    prev_total: Vec<u64>,
    prev_cores: Vec<Vec<u64>>,
}

impl CpuMemCollector {
    pub fn new() -> Self {
        let (model_name, physical_cores, logical_cores) = read_cpu_info();
        let (prev_total, prev_cores) = read_proc_stat();
        Self {
            model_name,
            physical_cores,
            logical_cores,
            prev_total,
            prev_cores,
        }
    }

    pub fn collect_cpu(&mut self, total_processes: usize, total_threads: usize) -> CpuInfo {
        let (curr_total, curr_cores) = read_proc_stat();
        let total_percent = compute_cpu_percent(&self.prev_total, &curr_total);
        let mut per_core: Vec<f64> = self
            .prev_cores
            .iter()
            .zip(curr_cores.iter())
            .map(|(p, c)| compute_cpu_percent(p, c))
            .collect();
        if per_core.is_empty() {
            per_core = vec![0.0; self.logical_cores];
        }
        self.prev_total = curr_total;
        self.prev_cores = curr_cores;

        CpuInfo {
            total_percent,
            per_core_percent: per_core,
            freq_current_mhz: read_avg_freq_mhz(),
            physical_cores: self.physical_cores,
            logical_cores: self.logical_cores,
            load_avg: read_load_avg(),
            model_name: self.model_name.clone(),
            uptime_seconds: read_uptime(),
            total_processes,
            total_threads,
        }
    }

    pub fn collect_memory(&self) -> MemoryInfo {
        let mut total_kb = 0u64;
        let mut avail_kb = 0u64;
        let mut buffers_kb = 0u64;
        let mut cached_kb = 0u64;
        let mut swap_total_kb = 0u64;
        let mut swap_free_kb = 0u64;

        if let Ok(text) = fs::read_to_string("/proc/meminfo") {
            for line in text.lines() {
                let mut parts = line.split_whitespace();
                let Some(key) = parts.next() else { continue };
                let Some(val_s) = parts.next() else { continue };
                let Ok(val) = val_s.parse::<u64>() else { continue };
                match key {
                    "MemTotal:" => total_kb = val,
                    "MemAvailable:" => avail_kb = val,
                    "Buffers:" => buffers_kb = val,
                    "Cached:" => cached_kb = val,
                    "SwapTotal:" => swap_total_kb = val,
                    "SwapFree:" => swap_free_kb = val,
                    _ => {}
                }
            }
        }
        let total = total_kb * 1024;
        let avail = avail_kb * 1024;
        let used = total.saturating_sub(avail);
        let pct = if total > 0 { (used as f64 / total as f64) * 100.0 } else { 0.0 };
        let swap_total = swap_total_kb * 1024;
        let swap_used = swap_total.saturating_sub(swap_free_kb * 1024);

        MemoryInfo {
            total_bytes: total,
            available_bytes: avail,
            used_bytes: used,
            cached_bytes: cached_kb * 1024,
            buffers_bytes: buffers_kb * 1024,
            percent: pct.clamp(0.0, 100.0),
            swap_total_bytes: swap_total,
            swap_used_bytes: swap_used,
        }
    }
}
