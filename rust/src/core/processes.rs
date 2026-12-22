//! Pure-Rust /proc/<pid> process collector with delta CPU%, Disk I/O, and app grouping.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use crate::models::ProcessInfo;

#[derive(Clone)]
struct DesktopApp {
    name: String,
    icon: String,
    id: String,
}

fn load_passwd_users() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    if let Ok(text) = fs::read_to_string("/etc/passwd") {
        for line in text.lines() {
            let p: Vec<&str> = line.split(':').collect();
            if p.len() >= 3 {
                if let Ok(uid) = p[2].parse::<u32>() {
                    map.insert(uid, p[0].to_string());
                }
            }
        }
    }
    map
}

fn load_desktop_index() -> HashMap<String, DesktopApp> {
    let mut map = HashMap::new();
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        format!("{home}/.local/share/applications"),
        format!("{home}/.local/share/flatpak/exports/share/applications"),
        "/var/lib/flatpak/exports/share/applications".into(),
        "/usr/local/share/applications".into(),
        "/usr/share/applications".into(),
    ];
    let ignore = ["sh", "bash", "dash", "zsh", "env", "python", "python3", "node", "java", "bwrap", "flatpak"];

    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&p) else { continue };
            let mut in_main = false;
            let mut is_app = false;
            let mut no_display = false;
            let mut name = String::new();
            let mut icon = String::from("application-x-executable");
            let mut exec_bin = String::new();
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with('[') {
                    in_main = line == "[Desktop Entry]";
                    continue;
                }
                if !in_main {
                    continue;
                }
                let Some((k, v)) = line.split_once('=') else { continue };
                match k.trim() {
                    "Type" => is_app = v.trim() == "Application",
                    "NoDisplay" => no_display = v.trim().eq_ignore_ascii_case("true"),
                    "Name" if name.is_empty() => name = v.trim().to_string(),
                    "Icon" => icon = v.trim().to_string(),
                    "Exec" if exec_bin.is_empty() => {
                        for tok in v.split_whitespace() {
                            if tok.contains('=') && !tok.starts_with('/') {
                                continue;
                            }
                            let base = Path::new(tok)
                                .file_name()
                                .map(|n| n.to_string_lossy().to_lowercase())
                                .unwrap_or_default();
                            if base == "env" || base == "flatpak" || base == "run" {
                                continue;
                            }
                            exec_bin = base;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if !is_app || no_display || name.is_empty() || exec_bin.is_empty() {
                continue;
            }
            if ignore.contains(&exec_bin.as_str()) {
                continue;
            }
            let id = p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
            map.entry(exec_bin).or_insert(DesktopApp { name, icon, id });
        }
    }
    map
}

fn known_prefix_group(name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let low = name.to_lowercase();
    const KNOWN: [(&str, &str, &str); 10] = [
        ("chrome", "Google Chrome", "google-chrome"),
        ("chromium", "Chromium", "chromium"),
        ("brave", "Brave Browser", "brave-browser"),
        ("firefox", "Firefox", "firefox"),
        ("code", "Visual Studio Code", "code"),
        ("antigravity", "Antigravity", "application-x-executable"),
        ("discord", "Discord", "discord"),
        ("slack", "Slack", "slack"),
        ("spotify", "Spotify", "spotify"),
        ("telegram", "Telegram", "telegram"),
    ];
    for (prefix, label, icon) in KNOWN {
        if low == prefix
            || low.starts_with(&format!("{prefix}-"))
            || low.starts_with(&format!("{prefix}_"))
        {
            return Some((prefix, label, icon));
        }
    }
    None
}

fn parse_proc_stat(text: &str) -> Option<(String, String, i32, u64, i32, u64)> {
    // Returns (comm, state, ppid, utime+stime, nice, num_threads)
    let l = text.find('(')?;
    let r = text.rfind(')')?;
    if r <= l {
        return None;
    }
    let comm = text[l + 1..r].to_string();
    let rest: Vec<&str> = text[r + 2..].split_whitespace().collect();
    if rest.len() < 18 {
        return None;
    }
    let state = match rest[0] {
        "R" => "running",
        "S" => "sleeping",
        "D" => "disk sleep",
        "T" => "stopped",
        "Z" => "zombie",
        "I" => "idle",
        other => other,
    }
    .to_string();
    let ppid = rest[1].parse().unwrap_or(0);
    let utime: u64 = rest[11].parse().unwrap_or(0);
    let stime: u64 = rest[12].parse().unwrap_or(0);
    let nice: i32 = rest[16].parse().unwrap_or(0);
    let threads: u64 = rest[17].parse().unwrap_or(1);
    Some((comm, state, ppid, utime + stime, nice, threads))
}

fn read_proc_status(pid: i32) -> (u32, u64, u64) {
    // Returns (uid, rss_bytes, vms_bytes)
    let mut uid = 0u32;
    let mut rss_kb = 0u64;
    let mut vms_kb = 0u64;
    if let Ok(text) = fs::read_to_string(format!("/proc/{pid}/status")) {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Uid:") {
                uid = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("VmRSS:") {
                rss_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("VmSize:") {
                vms_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
            }
        }
    }
    (uid, rss_kb * 1024, vms_kb * 1024)
}

fn read_proc_io(pid: i32) -> Option<(u64, u64)> {
    let text = fs::read_to_string(format!("/proc/{pid}/io")).ok()?;
    let mut r = 0u64;
    let mut w = 0u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("read_bytes:") {
            r = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("write_bytes:") {
            w = rest.trim().parse().unwrap_or(0);
        }
    }
    Some((r, w))
}

pub struct ProcessCollector {
    users: HashMap<u32, String>,
    desktop_apps: HashMap<String, DesktopApp>,
    clk_tck: f64,
    logical_cores: f64,
    prev_cpu: HashMap<i32, u64>,
    prev_io: HashMap<i32, (u64, u64)>,
    prev_time: Instant,
}

impl ProcessCollector {
    pub fn new(logical_cores: usize) -> Self {
        let clk_tck = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
        Self {
            users: load_passwd_users(),
            desktop_apps: load_desktop_index(),
            clk_tck,
            logical_cores: logical_cores.max(1) as f64,
            prev_cpu: HashMap::new(),
            prev_io: HashMap::new(),
            prev_time: Instant::now(),
        }
    }

    pub fn collect(
        &mut self,
        total_mem_bytes: u64,
        gpu_by_pid: &HashMap<i32, (f64, Option<u64>, String)>,
        net_by_pid: &HashMap<i32, (f64, f64)>,
    ) -> (Vec<ProcessInfo>, usize) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.prev_time).as_secs_f64().max(0.05);
        self.prev_time = now;

        let mut curr_cpu = HashMap::new();
        let mut curr_io = HashMap::new();
        let mut proc_map: HashMap<i32, (i32, String, String)> = HashMap::new();
        let mut total_threads = 0usize;

        struct RawProc {
            pid: i32,
            ppid: i32,
            name: String,
            exe_base: String,
            user: String,
            status: String,
            cpu_pct: f64,
            rss: u64,
            vms: u64,
            nice: i32,
            read_bps: Option<f64>,
            write_bps: Option<f64>,
            threads: u64,
            cmdline: String,
        }

        let mut raws = Vec::new();
        let Ok(entries) = fs::read_dir("/proc") else {
            return (Vec::new(), 0);
        };
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let s = fname.to_string_lossy();
            let Ok(pid) = s.parse::<i32>() else { continue };
            let Ok(stat_text) = fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
            let Some((name, status, ppid, ticks, nice, threads)) = parse_proc_stat(&stat_text) else {
                continue;
            };
            total_threads += threads as usize;

            let (uid, rss, vms) = read_proc_status(pid);
            let user = self
                .users
                .get(&uid)
                .cloned()
                .unwrap_or_else(|| uid.to_string());

            curr_cpu.insert(pid, ticks);
            let cpu_pct = if let Some(&prev_ticks) = self.prev_cpu.get(&pid) {
                let dt_sec = ticks.saturating_sub(prev_ticks) as f64 / self.clk_tck;
                ((dt_sec / elapsed) * 100.0 / self.logical_cores).clamp(0.0, 100.0)
            } else {
                0.0
            };

            let (read_bps, write_bps) = if let Some((r, w)) = read_proc_io(pid) {
                curr_io.insert(pid, (r, w));
                if let Some(&(pr, pw)) = self.prev_io.get(&pid) {
                    (
                        Some(r.saturating_sub(pr) as f64 / elapsed),
                        Some(w.saturating_sub(pw) as f64 / elapsed),
                    )
                } else {
                    (Some(0.0), Some(0.0))
                }
            } else {
                (None, None)
            };

            let exe_base = fs::read_link(format!("/proc/{pid}/exe"))
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
                .unwrap_or_default();

            let cmdline = fs::read(format!("/proc/{pid}/cmdline"))
                .map(|bytes| {
                    bytes
                        .split(|&b| b == 0)
                        .filter(|seg| !seg.is_empty())
                        .map(|seg| String::from_utf8_lossy(seg).into_owned())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();

            proc_map.insert(pid, (ppid, name.clone(), exe_base.clone()));
            raws.push(RawProc {
                pid,
                ppid,
                name,
                exe_base,
                user,
                status,
                cpu_pct,
                rss,
                vms,
                nice,
                read_bps,
                write_bps,
                threads,
                cmdline,
            });
        }

        self.prev_cpu = curr_cpu;
        self.prev_io = curr_io;

        let mut results = Vec::with_capacity(raws.len());
        for r in raws {
            let (group_key, group_name, icon_name, is_app) =
                self.resolve_group(r.pid, r.ppid, &r.name, &r.exe_base, &proc_map);
            let mem_pct = if total_mem_bytes > 0 {
                (r.rss as f64 / total_mem_bytes as f64) * 100.0
            } else {
                0.0
            };
            let (gpu_percent, gpu_mem_bytes, gpu_name) = match gpu_by_pid.get(&r.pid) {
                Some((u, fb, gn)) => (Some(*u), *fb, gn.clone()),
                None => (None, None, String::new()),
            };
            let (net_rx_bps, net_tx_bps) = match net_by_pid.get(&r.pid) {
                Some(&(rx, tx)) => (Some(rx), Some(tx)),
                None => (None, None),
            };
            results.push(ProcessInfo {
                pid: r.pid,
                ppid: r.ppid,
                name: r.name,
                group_key,
                group_name,
                icon_name,
                is_app,
                user: r.user,
                status: r.status,
                cpu_percent: r.cpu_pct,
                memory_bytes: r.rss,
                memory_percent: mem_pct,
                vms_bytes: r.vms,
                nice: r.nice,
                read_bps: r.read_bps,
                write_bps: r.write_bps,
                net_rx_bps,
                net_tx_bps,
                gpu_percent,
                gpu_mem_bytes,
                gpu_name,
                num_threads: r.threads,
                cmdline: r.cmdline,
            });
        }
        (results, total_threads)
    }

    fn resolve_group(
        &self,
        pid: i32,
        ppid: i32,
        name: &str,
        exe_base: &str,
        proc_map: &HashMap<i32, (i32, String, String)>,
    ) -> (String, String, String, bool) {
        let mut cur = pid;
        let mut cur_ppid = ppid;
        let mut cur_name = name;
        let mut cur_exe = exe_base;
        let mut visited = HashSet::new();

        for _ in 0..5 {
            if cur <= 1 || !visited.insert(cur) {
                break;
            }
            if !cur_exe.is_empty() {
                if let Some(app) = self.desktop_apps.get(cur_exe) {
                    return (
                        format!("app:{}", app.id),
                        app.name.clone(),
                        app.icon.clone(),
                        true,
                    );
                }
            }
            let low = cur_name.to_lowercase();
            if let Some(app) = self.desktop_apps.get(&low) {
                return (
                    format!("app:{}", app.id),
                    app.name.clone(),
                    app.icon.clone(),
                    true,
                );
            }
            if let Some((prefix, label, icon)) = known_prefix_group(cur_name) {
                return (
                    format!("app:{prefix}"),
                    label.to_string(),
                    icon.to_string(),
                    true,
                );
            }
            if cur_ppid <= 1 || cur_ppid == cur {
                break;
            }
            if let Some((p_ppid, p_name, p_exe)) = proc_map.get(&cur_ppid) {
                cur = cur_ppid;
                cur_ppid = *p_ppid;
                cur_name = p_name;
                cur_exe = p_exe;
            } else {
                break;
            }
        }
        (
            format!("bg:{}", name.to_lowercase()),
            name.to_string(),
            "application-x-executable".to_string(),
            false,
        )
    }
}
