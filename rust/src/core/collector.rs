//! Background polling engine producing immutable SystemSnapshot values.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::core::cpu_mem::CpuMemCollector;
use crate::core::disk_net::DiskNetCollector;
use crate::core::gpu::GpuCollector;
use crate::core::net_per_proc::NetPerProcessCollector;
use crate::core::processes::ProcessCollector;
use crate::core::sensors::collect_sensors;
use crate::models::SystemSnapshot;

const HISTORY_LEN: usize = 60;

pub struct CollectorHandle {
    paused: Arc<AtomicBool>,
    interval_ms: Arc<AtomicU64>,
    need_proc_extras: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl CollectorHandle {
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn set_interval_ms(&self, ms: u64) {
        self.interval_ms.store(ms.max(250), Ordering::Relaxed);
    }

    pub fn set_need_process_extras(&self, enabled: bool) {
        self.need_proc_extras.store(enabled, Ordering::Relaxed);
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn start_collector<F>(interval_ms: u64, on_snapshot: F) -> CollectorHandle
where
    F: Fn(SystemSnapshot) + Send + 'static,
{
    let paused = Arc::new(AtomicBool::new(false));
    let interval = Arc::new(AtomicU64::new(interval_ms.max(250)));
    let need_extras = Arc::new(AtomicBool::new(true));
    let stop = Arc::new(AtomicBool::new(false));

    let p2 = Arc::clone(&paused);
    let i2 = Arc::clone(&interval);
    let n2 = Arc::clone(&need_extras);
    let s2 = Arc::clone(&stop);

    thread::Builder::new()
        .name("syspulse-col".into())
        .spawn(move || {
            let mut cpu_mem = CpuMemCollector::new();
            let mut disk_net = DiskNetCollector::new();
            let gpu = GpuCollector::new();
            let mut net_proc = NetPerProcessCollector::new();
            let mut procs = ProcessCollector::new(cpu_mem.logical_cores);

            let mut cpu_hist = VecDeque::from(vec![0.0; HISTORY_LEN]);
            let mut mem_hist = VecDeque::from(vec![0.0; HISTORY_LEN]);
            let mut core_hists: Vec<VecDeque<f64>> = (0..cpu_mem.logical_cores)
                .map(|_| VecDeque::from(vec![0.0; HISTORY_LEN]))
                .collect();
            let mut gpu_hists: HashMap<String, VecDeque<f64>> = HashMap::new();
            let mut disk_hists: HashMap<String, VecDeque<f64>> = HashMap::new();
            let mut net_rx_hists: HashMap<String, VecDeque<f64>> = HashMap::new();
            let mut net_tx_hists: HashMap<String, VecDeque<f64>> = HashMap::new();

            while !s2.load(Ordering::Relaxed) {
                if !p2.load(Ordering::Relaxed) {
                    let extras = n2.load(Ordering::Relaxed);
                    net_proc.set_enabled(extras);

                    let mem = cpu_mem.collect_memory();
                    let gpu_by_pid = if extras {
                        gpu.collect_process_gpu()
                    } else {
                        HashMap::new()
                    };
                    let net_by_pid = if extras {
                        net_proc.get_rates()
                    } else {
                        HashMap::new()
                    };
                    let (proc_list, total_threads) =
                        procs.collect(mem.total_bytes, &gpu_by_pid, &net_by_pid);
                    let cpu = cpu_mem.collect_cpu(proc_list.len(), total_threads);
                    let gpus = gpu.collect();
                    let (disks, networks) = disk_net.collect();
                    let sensors = collect_sensors();

                    push_hist(&mut cpu_hist, cpu.total_percent);
                    push_hist(&mut mem_hist, mem.percent);
                    for (idx, pct) in cpu.per_core_percent.iter().enumerate() {
                        if let Some(h) = core_hists.get_mut(idx) {
                            push_hist(h, *pct);
                        }
                    }

                    let mut gh_out = Vec::with_capacity(gpus.len());
                    for g in &gpus {
                        let h = gpu_hists
                            .entry(g.id.clone())
                            .or_insert_with(|| VecDeque::from(vec![0.0; HISTORY_LEN]));
                        push_hist(h, g.utilization_percent.unwrap_or(0.0));
                        gh_out.push(h.iter().copied().collect());
                    }

                    let mut dh_out = Vec::with_capacity(disks.len());
                    for d in &disks {
                        let h = disk_hists
                            .entry(d.name.clone())
                            .or_insert_with(|| VecDeque::from(vec![0.0; HISTORY_LEN]));
                        push_hist(h, d.active_percent);
                        dh_out.push(h.iter().copied().collect());
                    }

                    let mut rxh_out = Vec::with_capacity(networks.len());
                    let mut txh_out = Vec::with_capacity(networks.len());
                    for n in &networks {
                        let rh = net_rx_hists
                            .entry(n.name.clone())
                            .or_insert_with(|| VecDeque::from(vec![0.0; HISTORY_LEN]));
                        let th = net_tx_hists
                            .entry(n.name.clone())
                            .or_insert_with(|| VecDeque::from(vec![0.0; HISTORY_LEN]));
                        push_hist(rh, n.rx_bps);
                        push_hist(th, n.tx_bps);
                        rxh_out.push(rh.iter().copied().collect());
                        txh_out.push(th.iter().copied().collect());
                    }

                    on_snapshot(SystemSnapshot {
                        cpu,
                        memory: mem,
                        processes: proc_list,
                        gpus,
                        disks,
                        networks,
                        sensors,
                        cpu_history: cpu_hist.iter().copied().collect(),
                        mem_history: mem_hist.iter().copied().collect(),
                        per_core_history: core_hists
                            .iter()
                            .map(|d| d.iter().copied().collect())
                            .collect(),
                        gpu_histories: gh_out,
                        disk_histories: dh_out,
                        net_rx_histories: rxh_out,
                        net_tx_histories: txh_out,
                    });
                }

                // Sleep in small slices so stop/interval changes react quickly.
                let mut waited = 0u64;
                while !s2.load(Ordering::Relaxed) && waited < i2.load(Ordering::Relaxed) {
                    let step = (i2.load(Ordering::Relaxed) - waited).min(100);
                    thread::sleep(Duration::from_millis(step));
                    waited += step;
                }
            }
            net_proc.stop();
            gpu.stop();
        })
        .expect("spawn collector thread");

    CollectorHandle {
        paused,
        interval_ms: interval,
        need_proc_extras: need_extras,
        stop,
    }
}

fn push_hist(q: &mut VecDeque<f64>, val: f64) {
    if q.len() >= HISTORY_LEN {
        q.pop_front();
    }
    q.push_back(val);
}
