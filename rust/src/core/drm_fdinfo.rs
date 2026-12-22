//! Per-process Intel/AMD GPU utilization & memory via Linux DRM `fdinfo` (`/proc/<pid>/fdinfo/*`).
//!
//! Works without `root` for all processes owned by the current user on kernels with
//! DRM fdinfo support (Linux 5.18+ for amdgpu, 6.0+ for i915, 6.8+ for xe).

use std::collections::HashMap;
use std::fs;
use std::time::Instant;

#[derive(Default, Debug, Clone, PartialEq)]
pub struct FdInfoSample {
    pub driver: String,
    pub client_id: String,
    pub engine_ns: u64,
    pub mem_bytes: u64,
}

/// Parse a single `/proc/<pid>/fdinfo/<fd>` text block into `FdInfoSample` if it is a DRM client.
pub fn parse_drm_fdinfo(text: &str) -> Option<FdInfoSample> {
    let mut driver = String::new();
    let mut client_id = String::new();
    let mut engine_ns = 0u64;
    let mut mem_bytes = 0u64;

    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let key = k.trim();
        let val = v.trim();
        match key {
            "drm-driver" => driver = val.to_lowercase(),
            "drm-client-id" => client_id = val.to_string(),
            k if k.starts_with("drm-engine-") => {
                // Format: "12345678 ns"
                if let Some(tok) = val.split_whitespace().next() {
                    if let Ok(ns) = tok.parse::<u64>() {
                        engine_ns = engine_ns.saturating_add(ns);
                    }
                }
            }
            "drm-memory-vram" | "drm-resident-vram0" | "drm-resident-system0" => {
                // Format: "12345 KiB" or "12345 MiB" or "12345 B"
                let mut parts = val.split_whitespace();
                if let Some(num_s) = parts.next() {
                    if let Ok(num) = num_s.parse::<u64>() {
                        let unit = parts.next().unwrap_or("B").to_lowercase();
                        let bytes = match unit.as_str() {
                            "kib" | "kb" => num.saturating_mul(1024),
                            "mib" | "mb" => num.saturating_mul(1024 * 1024),
                            "gib" | "gb" => num.saturating_mul(1024 * 1024 * 1024),
                            _ => num,
                        };
                        mem_bytes = mem_bytes.saturating_add(bytes);
                    }
                }
            }
            _ => {}
        }
    }

    if driver.is_empty() || client_id.is_empty() {
        return None;
    }
    Some(FdInfoSample {
        driver,
        client_id,
        engine_ns,
        mem_bytes,
    })
}

pub struct DrmFdInfoCollector {
    prev_ns: HashMap<(i32, String), u64>,
    prev_time: Instant,
}

impl DrmFdInfoCollector {
    pub fn new() -> Self {
        Self {
            prev_ns: HashMap::new(),
            prev_time: Instant::now(),
        }
    }

    /// Return `{pid: (util_pct, mem_bytes, gpu_label)}` for accessible Intel/AMD DRM clients.
    pub fn collect(&mut self) -> HashMap<i32, (f64, Option<u64>, String)> {
        let now = Instant::now();
        let elapsed_ns = now.duration_since(self.prev_time).as_nanos() as f64;
        self.prev_time = now;

        let mut curr_ns: HashMap<(i32, String), u64> = HashMap::new();
        let mut out: HashMap<i32, (f64, Option<u64>, String)> = HashMap::new();

        let Ok(proc_entries) = fs::read_dir("/proc") else {
            return out;
        };
        for entry in proc_entries.flatten() {
            let fname = entry.file_name();
            let s = fname.to_string_lossy();
            let Ok(pid) = s.parse::<i32>() else { continue };
            let fdinfo_dir = entry.path().join("fdinfo");
            let Ok(fds) = fs::read_dir(&fdinfo_dir) else { continue };

            let mut pid_pct = 0.0_f64;
            let mut pid_mem = 0u64;
            let mut pid_label = String::new();

            for fd in fds.flatten() {
                let Ok(text) = fs::read_to_string(fd.path()) else { continue };
                if !text.contains("drm-driver:") {
                    continue;
                }
                let Some(sample) = parse_drm_fdinfo(&text) else { continue };
                // Skip NVIDIA proprietary driver here (handled via NVML direct).
                if sample.driver == "nvidia" {
                    continue;
                }
                let key = (pid, sample.client_id);
                if curr_ns.contains_key(&key) {
                    continue;
                }
                curr_ns.insert(key.clone(), sample.engine_ns);

                if elapsed_ns > 0.0 {
                    if let Some(&prev) = self.prev_ns.get(&key) {
                        let delta = sample.engine_ns.saturating_sub(prev) as f64;
                        let pct = ((delta / elapsed_ns) * 100.0).clamp(0.0, 100.0);
                        pid_pct += pct;
                    }
                }
                pid_mem = pid_mem.saturating_add(sample.mem_bytes);
                if pid_label.is_empty() {
                    pid_label = match sample.driver.as_str() {
                        "i915" | "xe" => "Intel".into(),
                        "amdgpu" => "AMD".into(),
                        other => other.to_uppercase(),
                    };
                }
            }

            if !pid_label.is_empty() && (pid_pct > 0.05 || pid_mem > 0) {
                let mem_opt = if pid_mem > 0 { Some(pid_mem) } else { None };
                out.insert(pid, (pid_pct.clamp(0.0, 100.0), mem_opt, pid_label));
            }
        }

        self.prev_ns = curr_ns;
        out
    }
}
