//! Pure-Rust Disk (/proc/diskstats) and Network (/proc/net/dev) collectors.

use std::collections::{BTreeMap, HashMap};
use std::ffi::CStr;
use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::Instant;

use crate::models::{DiskInfo, NetInterfaceInfo};

const SECTOR_SIZE: f64 = 512.0;

fn is_physical_disk(name: &str) -> bool {
    if name.starts_with("nvme") {
        // nvme0n1 (yes), nvme0n1p1 (no)
        let bytes = name.as_bytes();
        if let Some(pos) = name.find('n') {
            let after_n = &bytes[pos + 1..];
            if let Some(pos2) = after_n.iter().position(|&b| b == b'n') {
                return after_n[pos2 + 1..].iter().all(|b| b.is_ascii_digit());
            }
        }
        return false;
    }
    for prefix in ["sd", "vd", "hd"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase());
        }
    }
    false
}

pub fn is_virtual_interface(iface: &str) -> bool {
    iface == "lo"
        || ["docker", "br-", "veth", "virbr", "zt", "tun", "tap"]
            .iter()
            .any(|p| iface.starts_with(p))
}

pub fn parse_diskstats(text: &str) -> BTreeMap<String, (u64, u64, u64, u64, u64)> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 14 {
            continue;
        }
        let name = p[2];
        if !is_physical_disk(name) {
            continue;
        }
        if let (Ok(r), Ok(sr), Ok(w), Ok(sw), Ok(io_ms)) = (
            p[3].parse::<u64>(),
            p[5].parse::<u64>(),
            p[7].parse::<u64>(),
            p[9].parse::<u64>(),
            p[12].parse::<u64>(),
        ) {
            map.insert(name.to_string(), (r, sr, w, sw, io_ms));
        }
    }
    map
}

pub fn parse_net_dev(text: &str, include_virtual: bool) -> BTreeMap<String, (u64, u64)> {
    let mut map = BTreeMap::new();
    for line in text.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':') else { continue };
        let iface = name.trim();
        if iface == "lo" || (!include_virtual && is_virtual_interface(iface)) {
            continue;
        }
        let cols: Vec<&str> = rest.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        if let (Ok(rx), Ok(tx)) = (cols[0].parse::<u64>(), cols[8].parse::<u64>()) {
            map.insert(iface.to_string(), (rx, tx));
        }
    }
    map
}

fn read_ipv4_map() -> HashMap<String, String> {
    let mut map = HashMap::new();
    unsafe {
        let mut ifaddrs: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifaddrs) != 0 {
            return map;
        }
        let mut cur = ifaddrs;
        while !cur.is_null() {
            let ifa = &*cur;
            if !ifa.ifa_name.is_null() && !ifa.ifa_addr.is_null()
                && (*ifa.ifa_addr).sa_family as i32 == libc::AF_INET {
                    let name = CStr::from_ptr(ifa.ifa_name).to_string_lossy().to_string();
                    let sa_in = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    let ip = Ipv4Addr::from(u32::from_be(sa_in.sin_addr.s_addr));
                    map.insert(name, ip.to_string());
                }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(ifaddrs);
    }
    map
}

fn read_disk_model(dev: &str) -> String {
    for rel in ["device/model", "device/name"] {
        let p = Path::new("/sys/block").join(dev).join(rel);
        if let Ok(val) = fs::read_to_string(p) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    dev.to_string()
}

fn read_disk_size(dev: &str) -> u64 {
    let p = Path::new("/sys/block").join(dev).join("size");
    fs::read_to_string(p)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|sectors| sectors * 512)
        .unwrap_or(0)
}

pub struct DiskNetCollector {
    prev_time: Instant,
    prev_disks: BTreeMap<String, (u64, u64, u64, u64, u64)>,
    prev_net: BTreeMap<String, (u64, u64)>,
    disk_models: HashMap<String, String>,
    disk_sizes: HashMap<String, u64>,
}

impl DiskNetCollector {
    pub fn new() -> Self {
        let prev_disks = fs::read_to_string("/proc/diskstats")
            .map(|t| parse_diskstats(&t))
            .unwrap_or_default();
        let prev_net = fs::read_to_string("/proc/net/dev")
            .map(|t| parse_net_dev(&t, false))
            .unwrap_or_default();
        Self {
            prev_time: Instant::now(),
            prev_disks,
            prev_net,
            disk_models: HashMap::new(),
            disk_sizes: HashMap::new(),
        }
    }

    pub fn collect(&mut self) -> (Vec<DiskInfo>, Vec<NetInterfaceInfo>) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.prev_time).as_secs_f64().max(0.1);
        self.prev_time = now;

        let disks = self.collect_disks(elapsed);
        let nets = self.collect_nets(elapsed);
        (disks, nets)
    }

    fn collect_disks(&mut self, elapsed: f64) -> Vec<DiskInfo> {
        let curr = fs::read_to_string("/proc/diskstats")
            .map(|t| parse_diskstats(&t))
            .unwrap_or_default();
        let mut out = Vec::with_capacity(curr.len());
        for (dev, &(r, sr, w, sw, io_ms)) in &curr {
            let (read_bps, write_bps, read_iops, write_iops, active_pct) =
                if let Some(&(pr, psr, pw, psw, pio)) = self.prev_disks.get(dev) {
                    (
                        sr.saturating_sub(psr) as f64 * SECTOR_SIZE / elapsed,
                        sw.saturating_sub(psw) as f64 * SECTOR_SIZE / elapsed,
                        r.saturating_sub(pr) as f64 / elapsed,
                        w.saturating_sub(pw) as f64 / elapsed,
                        ((io_ms.saturating_sub(pio) as f64 / (elapsed * 1000.0)) * 100.0)
                            .clamp(0.0, 100.0),
                    )
                } else {
                    (0.0, 0.0, 0.0, 0.0, 0.0)
                };
            let model = self
                .disk_models
                .entry(dev.clone())
                .or_insert_with(|| read_disk_model(dev))
                .clone();
            let size_bytes = *self
                .disk_sizes
                .entry(dev.clone())
                .or_insert_with(|| read_disk_size(dev));
            out.push(DiskInfo {
                name: dev.clone(),
                model,
                size_bytes,
                read_bps,
                write_bps,
                read_iops,
                write_iops,
                active_percent: active_pct,
            });
        }
        self.prev_disks = curr;
        out
    }

    fn collect_nets(&mut self, elapsed: f64) -> Vec<NetInterfaceInfo> {
        let curr = fs::read_to_string("/proc/net/dev")
            .map(|t| parse_net_dev(&t, false))
            .unwrap_or_default();
        let ipv4_map = read_ipv4_map();
        let mut out = Vec::with_capacity(curr.len());
        for (iface, &(rx, tx)) in &curr {
            let (rx_bps, tx_bps) = if let Some(&(prx, ptx)) = self.prev_net.get(iface) {
                (
                    rx.saturating_sub(prx) as f64 / elapsed,
                    tx.saturating_sub(ptx) as f64 / elapsed,
                )
            } else {
                (0.0, 0.0)
            };
            let oper = fs::read_to_string(format!("/sys/class/net/{iface}/operstate"))
                .unwrap_or_default();
            let is_up = oper.trim() == "up";
            let speed_mbps = fs::read_to_string(format!("/sys/class/net/{iface}/speed"))
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok())
                .filter(|&v| v > 0)
                .map(|v| v as u32);
            let ipv4 = ipv4_map
                .get(iface)
                .cloned()
                .unwrap_or_else(|| "—".to_string());
            out.push(NetInterfaceInfo {
                name: iface.clone(),
                is_up,
                ipv4,
                speed_mbps,
                rx_bps,
                tx_bps,
                total_rx_bytes: rx,
                total_tx_bytes: tx,
            });
        }
        self.prev_net = curr;
        out
    }
}
