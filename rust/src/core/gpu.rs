//! Multi-GPU collector: NVIDIA (nvidia-smi + pmon), Intel (intel_gpu_top -J / i915 sysfs), AMD (amdgpu).

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::core::drm_fdinfo::DrmFdInfoCollector;
use crate::core::nvml::NvmlClient;
use crate::models::GpuInfo;

pub fn shorten_gpu_name(full_name: &str, vendor: &str) -> String {
    let mut s = full_name
        .replace("Corporation ", " ")
        .replace("Laptop GPU", " ")
        .replace("Mobile", " ")
        .replace("PCIe", " ")
        .replace("Graphics Controller", " ");
    if let (Some(a), Some(b)) = (s.find('['), s.find(']')) {
        if b > a + 1 {
            let inner = s[a + 1..b].trim();
            s = match vendor {
                "intel" => format!("Intel {inner}"),
                "amd" => format!("AMD {inner}"),
                _ => inner.to_string(),
            };
        }
    }
    let mut clean = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.starts_with("NVIDIA GeForce ") {
        clean = clean.replacen("NVIDIA GeForce ", "", 1);
    } else if clean.starts_with("NVIDIA ") {
        clean = clean.replacen("NVIDIA ", "", 1);
    }
    if clean.len() > 24 {
        clean.chars().take(24).collect::<String>().trim().to_string()
    } else {
        clean
    }
}

pub fn parse_nvidia_smi(raw: &str) -> Vec<GpuInfo> {
    let mut gpus = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let p: Vec<&str> = line.split(',').map(|x| x.trim()).collect();
        if p.len() < 8 {
            continue;
        }
        let pf = |s: &str| s.parse::<f64>().ok();
        let full_name = if p[1].is_empty() {
            format!("NVIDIA GPU {}", p[0])
        } else {
            p[1].to_string()
        };
        gpus.push(GpuInfo {
            id: format!("nvidia:{}", p[0]),
            short_name: shorten_gpu_name(&full_name, "nvidia"),
            name: full_name,
            vendor: "nvidia".into(),
            driver: "nvidia".into(),
            utilization_percent: pf(p[2]),
            util_is_estimated: false,
            memory_used_bytes: pf(p[3]).map(|m| (m * 1024.0 * 1024.0) as u64),
            memory_total_bytes: pf(p[4]).map(|m| (m * 1024.0 * 1024.0) as u64),
            temperature_c: pf(p[5]),
            power_watts: pf(p[6]),
            clock_mhz: pf(p[7]).map(|c| c as u32),
            clock_max_mhz: None,
            note: "Source: nvidia-smi".into(),
        });
    }
    gpus
}

pub fn parse_nvidia_pmon(raw: &str) -> HashMap<i32, (f64, Option<u64>)> {
    let mut map: HashMap<i32, (f64, Option<u64>)> = HashMap::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 10 {
            continue;
        }
        let Ok(pid) = p[1].parse::<i32>() else { continue };
        let num = |tok: &str| tok.parse::<f64>().unwrap_or(0.0);
        let util = num(p[3]).max(num(p[4])).max(num(p[5])).max(num(p[6]));
        let fb_bytes = p
            .get(9)
            .and_then(|t| t.parse::<f64>().ok())
            .filter(|&v| v >= 0.0)
            .map(|mb| (mb * 1024.0 * 1024.0) as u64);
        map.entry(pid)
            .and_modify(|e| {
                e.0 = e.0.max(util);
                e.1 = match (e.1, fb_bytes) {
                    (Some(a), Some(b)) => Some(a + b),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
            })
            .or_insert((util, fb_bytes));
    }
    map
}

fn extract_json_number_after(text: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let after = text[pos + needle.len()..].trim_start();
    let after = after.strip_prefix(':')?.trim_start();
    let end = after
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(after.len());
    after[..end].parse::<f64>().ok()
}

pub fn parse_intel_gpu_top_json(raw: &str) -> Option<(Option<f64>, Option<u32>, Option<f64>)> {
    let mut max_busy: Option<f64> = None;
    let mut search = raw;
    while let Some(pos) = search.find("\"busy\"") {
        let slice = &search[pos..];
        if let Some(b) = extract_json_number_after(slice, "busy") {
            let c = b.clamp(0.0, 100.0);
            max_busy = Some(max_busy.map_or(c, |m| m.max(c)));
        }
        search = &slice[6..];
    }
    let freq = raw
        .find("\"frequency\"")
        .and_then(|p| extract_json_number_after(&raw[p..], "actual"))
        .map(|f| f.round() as u32);
    let power = raw.find("\"power\"").and_then(|p| {
        let sec = &raw[p..];
        extract_json_number_after(sec, "GPU").or_else(|| extract_json_number_after(sec, "Package"))
    });
    if max_busy.is_none() && freq.is_none() && power.is_none() {
        None
    } else {
        Some((max_busy, freq, power))
    }
}

fn which(bin: &str) -> bool {
    Command::new("which")
        .arg(bin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn read_int(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn read_hwmon_temp(device_dir: &Path) -> Option<f64> {
    let entries = fs::read_dir(device_dir.join("hwmon")).ok()?;
    for e in entries.flatten() {
        if let Some(v) = read_int(&e.path().join("temp1_input")) {
            return Some(v as f64 / 1000.0);
        }
    }
    None
}

fn lookup_pci_name(slot: &str) -> String {
    let Ok(out) = Command::new("lspci").args(["-s", slot]).output() else {
        return String::new();
    };
    if !out.status.success() {
        return String::new();
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let rest = s.trim().split_once(": ").map(|(_, r)| r).unwrap_or("");
    if let Some(idx) = rest.rfind(" (rev ") {
        rest[..idx].trim().to_string()
    } else {
        rest.trim().to_string()
    }
}

struct IntelGpuTopReader {
    latest: Arc<Mutex<Option<IntelSample>>>,
    failed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl IntelGpuTopReader {
    fn spawn() -> Self {
        let latest = Arc::new(Mutex::new(None));
        let failed = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));

        let l2 = Arc::clone(&latest);
        let f2 = Arc::clone(&failed);
        let s2 = Arc::clone(&stop);
        let c2 = Arc::clone(&child);

        thread::spawn(move || {
            let Ok(mut proc) = Command::new("intel_gpu_top")
                .args(["-J", "-s", "1000"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                f2.store(true, Ordering::Relaxed);
                return;
            };
            let Some(stdout) = proc.stdout.take() else {
                f2.store(true, Ordering::Relaxed);
                return;
            };
            *c2.lock().unwrap() = Some(proc);

            let reader = BufReader::new(stdout);
            let mut buf = String::new();
            let mut depth = 0i32;
            for line in reader.lines().map_while(Result::ok) {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                let mut t = line.trim();
                if t.is_empty() || t == "[" || t == "]" || t == "," {
                    continue;
                }
                if let Some(stripped) = t.strip_prefix(',') {
                    t = stripped.trim();
                }
                if buf.is_empty() && t.starts_with('{') {
                    depth = t.matches('{').count() as i32 - t.matches('}').count() as i32;
                    buf.push_str(t);
                    buf.push('\n');
                } else if !buf.is_empty() {
                    depth += t.matches('{').count() as i32 - t.matches('}').count() as i32;
                    buf.push_str(t);
                    buf.push('\n');
                }
                if !buf.is_empty() && depth <= 0 {
                    if let Some(parsed) = parse_intel_gpu_top_json(&buf) {
                        *l2.lock().unwrap() = Some(parsed);
                    }
                    buf.clear();
                    depth = 0;
                }
            }
            if !s2.load(Ordering::Relaxed) {
                f2.store(true, Ordering::Relaxed);
            }
        });

        Self {
            latest,
            failed,
            stop,
            child,
        }
    }

    fn get(&self) -> Option<(Option<f64>, Option<u32>, Option<f64>)> {
        if self.failed.load(Ordering::Relaxed) {
            return None;
        }
        *self.latest.lock().unwrap()
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(mut ch) = self.child.lock().unwrap().take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
    }
}

struct DrmCard {
    card_name: String,
    path: PathBuf,
    vendor: String,
    driver: String,
    friendly: String,
}

fn discover_drm() -> Vec<DrmCard> {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut cards = Vec::new();
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        if !name.starts_with("card") || name.len() <= 4 || !name[4..].bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let dev = path.join("device");
        if !dev.is_dir() {
            continue;
        }
        let vendor = fs::read_to_string(dev.join("vendor"))
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let driver = fs::canonicalize(dev.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| "unknown".into());
        let slot = fs::canonicalize(&dev)
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_default();
        let friendly = if !slot.is_empty() {
            lookup_pci_name(&slot)
        } else {
            String::new()
        };
        cards.push(DrmCard {
            card_name: name,
            path,
            vendor,
            driver,
            friendly,
        });
    }
    cards
}

/// (utilization %, frequency MHz, power W) from the latest intel_gpu_top sample.
type IntelSample = (Option<f64>, Option<u32>, Option<f64>);

pub struct GpuCollector {
    nvml: Option<NvmlClient>,
    has_nvidia_smi: bool,
    drm_cards: Vec<DrmCard>,
    igt: Option<IntelGpuTopReader>,
    fdinfo: Mutex<DrmFdInfoCollector>,
}

impl GpuCollector {
    pub fn new() -> Self {
        let nvml = NvmlClient::open();
        let has_nvidia_smi = which("nvidia-smi");
        let drm_cards = discover_drm();
        let has_intel = drm_cards.iter().any(|c| c.vendor == "0x8086");
        let igt = if has_intel && which("intel_gpu_top") {
            Some(IntelGpuTopReader::spawn())
        } else {
            None
        };
        Self {
            nvml,
            has_nvidia_smi,
            drm_cards,
            igt,
            fdinfo: Mutex::new(DrmFdInfoCollector::new()),
        }
    }

    pub fn stop(&self) {
        if let Some(ref r) = self.igt {
            r.stop();
        }
    }

    pub fn collect(&self) -> Vec<GpuInfo> {
        let mut gpus = Vec::new();
        for c in &self.drm_cards {
            match c.vendor.as_str() {
                "0x8086" => gpus.push(self.read_intel(c)),
                "0x1002" => gpus.push(self.read_amd(c)),
                "0x10de" if !self.has_nvidia_smi => {
                    let full = if c.friendly.is_empty() {
                        "NVIDIA GPU".into()
                    } else {
                        c.friendly.clone()
                    };
                    gpus.push(GpuInfo {
                        id: format!("drm:{}", c.card_name),
                        short_name: shorten_gpu_name(&full, "nvidia"),
                        name: full,
                        vendor: "nvidia".into(),
                        driver: c.driver.clone(),
                        utilization_percent: None,
                        util_is_estimated: false,
                        memory_used_bytes: None,
                        memory_total_bytes: None,
                        temperature_c: None,
                        power_watts: None,
                        clock_mhz: None,
                        clock_max_mhz: None,
                        note: "Install nvidia-smi for live metrics".into(),
                    });
                }
                _ => {}
            }
        }
        if let Some(ref nvml) = self.nvml {
            let nv_gpus = nvml.query_gpus();
            if !nv_gpus.is_empty() {
                gpus.extend(nv_gpus);
                return gpus;
            }
        }
        if self.has_nvidia_smi {
            if let Ok(out) = Command::new("nvidia-smi")
                .args([
                    "--query-gpu=index,name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,clocks.current.graphics",
                    "--format=csv,noheader,nounits",
                ])
                .output()
            {
                if out.status.success() {
                    gpus.extend(parse_nvidia_smi(&String::from_utf8_lossy(&out.stdout)));
                }
            }
        }
        gpus
    }

    pub fn collect_process_gpu(&self) -> HashMap<i32, (f64, Option<u64>, String)> {
        // 1. Intel / AMD per-process GPU% & VRAM via DRM fdinfo (zero root needed for own PIDs).
        let mut merged = self.fdinfo.lock().unwrap().collect();

        // 2. NVIDIA per-process GPU% & VRAM via zero-spawn NVML direct (fallback: nvidia-smi pmon).
        let nv_map: HashMap<i32, (f64, Option<u64>, String)> = if let Some(ref nvml) = self.nvml {
            let m = nvml.query_process_gpu();
            if !m.is_empty() {
                m
            } else {
                self.collect_pmon_fallback()
            }
        } else {
            self.collect_pmon_fallback()
        };

        for (pid, (u, fb, name)) in nv_map {
            merged
                .entry(pid)
                .and_modify(|e| {
                    if u >= e.0 {
                        e.0 = u;
                        e.2 = name.clone();
                    }
                    e.1 = match (e.1, fb) {
                        (Some(a), Some(b)) => Some(a + b),
                        (Some(a), None) => Some(a),
                        (None, Some(b)) => Some(b),
                        (None, None) => None,
                    };
                })
                .or_insert((u, fb, name));
        }
        merged
    }

    fn collect_pmon_fallback(&self) -> HashMap<i32, (f64, Option<u64>, String)> {
        if !self.has_nvidia_smi {
            return HashMap::new();
        }
        let Ok(out) = Command::new("nvidia-smi")
            .args(["pmon", "-c", "1", "-s", "um"])
            .output()
        else {
            return HashMap::new();
        };
        if !out.status.success() {
            return HashMap::new();
        }
        parse_nvidia_pmon(&String::from_utf8_lossy(&out.stdout))
            .into_iter()
            .map(|(pid, (u, fb))| (pid, (u, fb, "NVIDIA".to_string())))
            .collect()
    }

    fn read_intel(&self, c: &DrmCard) -> GpuInfo {
        let act = read_int(&c.path.join("gt_act_freq_mhz")).map(|v| v as u32);
        let cur = read_int(&c.path.join("gt_cur_freq_mhz")).map(|v| v as u32);
        let max = read_int(&c.path.join("gt_max_freq_mhz")).map(|v| v as u32);
        let mut clock = act.or(cur);
        let mut power = None;

        let (util, is_est, note) = if let Some((Some(u), f, pw)) = self.igt.as_ref().and_then(|r| r.get()) {
            if f.is_some() {
                clock = f;
            }
            power = pw;
            (Some(u), false, "Source: intel_gpu_top (exact PMU)".to_string())
        } else {
            let est = match (act, max) {
                (Some(a), Some(m)) if m > 0 => Some(((a as f64 / m as f64) * 100.0).clamp(0.0, 100.0)),
                _ => None,
            };
            (
                est,
                est.is_some(),
                "Clock activity est. (i915 sysfs; intel_gpu_top + cap_perfmon for exact 3D%)".to_string(),
            )
        };

        let full = if c.friendly.is_empty() {
            format!("Intel Graphics ({})", c.card_name)
        } else {
            c.friendly.clone()
        };
        GpuInfo {
            id: format!("intel:{}", c.card_name),
            short_name: shorten_gpu_name(&full, "intel"),
            name: full,
            vendor: "intel".into(),
            driver: c.driver.clone(),
            utilization_percent: util,
            util_is_estimated: is_est,
            memory_used_bytes: None,
            memory_total_bytes: None,
            temperature_c: read_hwmon_temp(&c.path.join("device")),
            power_watts: power,
            clock_mhz: clock,
            clock_max_mhz: max,
            note,
        }
    }

    fn read_amd(&self, c: &DrmCard) -> GpuInfo {
        let dev = c.path.join("device");
        let full = if c.friendly.is_empty() {
            format!("AMD Radeon ({})", c.card_name)
        } else {
            c.friendly.clone()
        };
        GpuInfo {
            id: format!("amd:{}", c.card_name),
            short_name: shorten_gpu_name(&full, "amd"),
            name: full,
            vendor: "amd".into(),
            driver: c.driver.clone(),
            utilization_percent: read_int(&dev.join("gpu_busy_percent")).map(|v| v as f64),
            util_is_estimated: false,
            memory_used_bytes: read_int(&dev.join("mem_info_vram_used")),
            memory_total_bytes: read_int(&dev.join("mem_info_vram_total")),
            temperature_c: read_hwmon_temp(&dev),
            power_watts: None,
            clock_mhz: None,
            clock_max_mhz: None,
            note: "Source: amdgpu sysfs".into(),
        }
    }
}
