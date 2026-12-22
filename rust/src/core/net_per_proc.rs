//! Optional per-process Network I/O reader via `nethogs -t -d 1`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

pub fn parse_nethogs_line(line: &str) -> Option<(i32, f64, f64)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with("Refreshing:") || line.starts_with("Adding local address") {
        return None;
    }
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() < 3 {
        return None;
    }
    let tokens: Vec<&str> = parts[0].trim().split('/').collect();
    if tokens.len() < 2 {
        return None;
    }
    let pid: i32 = tokens[tokens.len() - 2].parse().ok()?;
    if pid <= 0 {
        return None;
    }
    let sent_kbps: f64 = parts[1].trim().parse().ok()?;
    let recv_kbps: f64 = parts[2].trim().parse().ok()?;
    Some((pid, (recv_kbps * 1024.0).max(0.0), (sent_kbps * 1024.0).max(0.0)))
}

pub struct NetPerProcessCollector {
    available: bool,
    failed: Arc<AtomicBool>,
    enabled: bool,
    stop: Arc<AtomicBool>,
    latest: Arc<Mutex<HashMap<i32, (f64, f64)>>>,
    child: Arc<Mutex<Option<Child>>>,
}

impl NetPerProcessCollector {
    pub fn new() -> Self {
        let available = Command::new("which")
            .arg("nethogs")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        Self {
            available,
            failed: Arc::new(AtomicBool::new(false)),
            enabled: false,
            stop: Arc::new(AtomicBool::new(false)),
            latest: Arc::new(Mutex::new(HashMap::new())),
            child: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if enabled == self.enabled {
            return;
        }
        self.enabled = enabled;
        if enabled && self.available && !self.failed.load(Ordering::Relaxed) {
            self.start();
        } else {
            self.stop();
        }
    }

    pub fn get_rates(&self) -> HashMap<i32, (f64, f64)> {
        self.latest.lock().unwrap().clone()
    }

    fn start(&self) {
        self.stop.store(false, Ordering::Relaxed);
        let latest = Arc::clone(&self.latest);
        let stop = Arc::clone(&self.stop);
        let failed = Arc::clone(&self.failed);
        let child_slot = Arc::clone(&self.child);

        thread::spawn(move || {
            let Ok(mut proc) = Command::new("nethogs")
                .args(["-t", "-d", "1"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                failed.store(true, Ordering::Relaxed);
                return;
            };
            let Some(stdout) = proc.stdout.take() else {
                failed.store(true, Ordering::Relaxed);
                return;
            };
            *child_slot.lock().unwrap() = Some(proc);

            let mut batch: HashMap<i32, (f64, f64)> = HashMap::new();
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if line.starts_with("Refreshing:") {
                    *latest.lock().unwrap() = std::mem::take(&mut batch);
                    continue;
                }
                if let Some((pid, rx, tx)) = parse_nethogs_line(&line) {
                    batch
                        .entry(pid)
                        .and_modify(|e| {
                            e.0 += rx;
                            e.1 += tx;
                        })
                        .or_insert((rx, tx));
                }
            }
            if !stop.load(Ordering::Relaxed) {
                failed.store(true, Ordering::Relaxed);
            }
        });
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(mut ch) = self.child.lock().unwrap().take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
        self.latest.lock().unwrap().clear();
    }
}
