//! Immutable data models passed from the background collector thread to GTK3 UI.

#[derive(Clone, Debug, Default)]
pub struct CpuInfo {
    pub total_percent: f64,
    pub per_core_percent: Vec<f64>,
    pub freq_current_mhz: f64,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub load_avg: (f64, f64, f64),
    pub model_name: String,
    pub uptime_seconds: f64,
    pub total_processes: usize,
    pub total_threads: usize,
}

#[derive(Clone, Debug, Default)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub cached_bytes: u64,
    pub buffers_bytes: u64,
    pub percent: f64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct ProcessInfo {
    pub pid: i32,
    pub ppid: i32,
    pub name: String,
    pub group_key: String,
    pub group_name: String,
    pub icon_name: String,
    pub is_app: bool,
    pub user: String,
    pub status: String,
    pub cpu_percent: f64,
    pub memory_bytes: u64,
    pub memory_percent: f64,
    pub vms_bytes: u64,
    pub nice: i32,
    pub read_bps: Option<f64>,
    pub write_bps: Option<f64>,
    pub net_rx_bps: Option<f64>,
    pub net_tx_bps: Option<f64>,
    pub gpu_percent: Option<f64>,
    pub gpu_mem_bytes: Option<u64>,
    pub gpu_name: String,
    pub num_threads: u64,
    pub cmdline: String,
}

#[derive(Clone, Debug)]
pub struct GpuInfo {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub vendor: String,
    pub driver: String,
    pub utilization_percent: Option<f64>,
    pub util_is_estimated: bool,
    pub memory_used_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    pub temperature_c: Option<f64>,
    pub power_watts: Option<f64>,
    pub clock_mhz: Option<u32>,
    pub clock_max_mhz: Option<u32>,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct DiskInfo {
    pub name: String,
    pub model: String,
    pub size_bytes: u64,
    pub read_bps: f64,
    pub write_bps: f64,
    pub read_iops: f64,
    pub write_iops: f64,
    pub active_percent: f64,
}

#[derive(Clone, Debug)]
pub struct NetInterfaceInfo {
    pub name: String,
    pub is_up: bool,
    pub ipv4: String,
    pub speed_mbps: Option<u32>,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub total_rx_bytes: u64,
    pub total_tx_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct SensorInfo {
    pub cpu_temp_c: Option<f64>,
    pub nvme_temp_c: Option<f64>,
    pub wifi_temp_c: Option<f64>,
    pub battery_percent: Option<i32>,
    pub battery_status: String,
}

#[derive(Clone, Debug)]
pub struct StartupEntry {
    pub id: String,
    pub name: String,
    pub command: String,
    pub comment: String,
    pub enabled: bool,
    pub scope: String,
    pub path: String,
    /// False when OnlyShowIn / NotShowIn keeps it from starting on this desktop.
    pub runs_here: bool,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct ServiceInfo {
    pub unit: String,
    pub load: String,
    pub active: String,
    pub sub: String,
    pub description: String,
    pub scope: String,
}

#[derive(Clone, Debug, Default)]
pub struct SystemSnapshot {
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub processes: Vec<ProcessInfo>,
    pub gpus: Vec<GpuInfo>,
    pub disks: Vec<DiskInfo>,
    pub networks: Vec<NetInterfaceInfo>,
    pub sensors: SensorInfo,
    pub cpu_history: Vec<f64>,
    pub mem_history: Vec<f64>,
    pub per_core_history: Vec<Vec<f64>>,
    pub gpu_histories: Vec<Vec<f64>>,
    pub disk_histories: Vec<Vec<f64>>,
    pub net_rx_histories: Vec<Vec<f64>>,
    pub net_tx_histories: Vec<Vec<f64>>,
}
