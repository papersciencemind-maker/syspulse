"""Immutable data models passed from core collectors to the GTK UI."""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass(frozen=True)
class CpuInfo:
    total_percent: float
    per_core_percent: tuple[float, ...]
    freq_current_mhz: float
    freq_min_mhz: float
    freq_max_mhz: float
    physical_cores: int
    logical_cores: int
    load_avg: tuple[float, float, float]
    model_name: str
    uptime_seconds: float
    total_processes: int
    total_threads: int


@dataclass(frozen=True)
class MemoryInfo:
    total_bytes: int
    available_bytes: int
    used_bytes: int
    cached_bytes: int
    buffers_bytes: int
    percent: float
    swap_total_bytes: int
    swap_used_bytes: int
    swap_percent: float


@dataclass(frozen=True)
class ProcessInfo:
    pid: int
    ppid: int
    name: str
    display_name: str
    group_key: str
    group_name: str
    icon_name: str
    is_app: bool
    user: str
    status: str
    cpu_percent: float
    memory_bytes: int
    memory_percent: float
    vms_bytes: int
    nice: int
    read_bps: float | None  # None when /proc/<pid>/io is inaccessible
    write_bps: float | None
    net_rx_bps: float | None  # None when nethogs unavailable/unprivileged
    net_tx_bps: float | None
    gpu_percent: float | None  # None when not available/not using NVIDIA GPU
    gpu_mem_bytes: int | None
    gpu_name: str
    num_threads: int
    cmdline: str


@dataclass(frozen=True)
class GpuInfo:
    id: str
    name: str
    short_name: str
    vendor: str  # "nvidia", "intel", "amd", "unknown"
    driver: str
    utilization_percent: float | None
    util_is_estimated: bool = False
    memory_used_bytes: int | None = None
    memory_total_bytes: int | None = None
    temperature_c: float | None = None
    power_watts: float | None = None
    clock_mhz: int | None = None
    clock_max_mhz: int | None = None
    note: str = ""


@dataclass(frozen=True)
class DiskInfo:
    name: str
    model: str
    size_bytes: int
    read_bps: float
    write_bps: float
    read_iops: float
    write_iops: float
    active_percent: float


@dataclass(frozen=True)
class NetInterfaceInfo:
    name: str
    is_up: bool
    ipv4: str
    speed_mbps: int | None
    rx_bps: float
    tx_bps: float
    total_rx_bytes: int
    total_tx_bytes: int


@dataclass(frozen=True)
class StartupEntry:
    id: str
    name: str
    command: str
    comment: str
    enabled: bool
    scope: str  # "user" or "system"
    path: str


@dataclass(frozen=True)
class ServiceInfo:
    unit: str
    load: str
    active: str
    sub: str
    description: str
    scope: str = "system"  # "system" or "user"


@dataclass(frozen=True)
class SensorInfo:
    cpu_temp_c: float | None = None
    nvme_temp_c: float | None = None
    wifi_temp_c: float | None = None
    battery_percent: int | None = None
    battery_status: str = ""
    battery_power_w: float | None = None


@dataclass(frozen=True)
class SystemSnapshot:
    timestamp: float
    cpu: CpuInfo
    memory: MemoryInfo
    processes: tuple[ProcessInfo, ...] = field(default_factory=tuple)
    gpus: tuple[GpuInfo, ...] = field(default_factory=tuple)
    disks: tuple[DiskInfo, ...] = field(default_factory=tuple)
    networks: tuple[NetInterfaceInfo, ...] = field(default_factory=tuple)
    sensors: SensorInfo = field(default_factory=SensorInfo)
    cpu_history: tuple[float, ...] = field(default_factory=tuple)
    mem_history: tuple[float, ...] = field(default_factory=tuple)
    per_core_history: tuple[tuple[float, ...], ...] = field(default_factory=tuple)
    gpu_histories: tuple[tuple[float, ...], ...] = field(default_factory=tuple)
    disk_histories: tuple[tuple[float, ...], ...] = field(default_factory=tuple)
    net_rx_histories: tuple[tuple[float, ...], ...] = field(default_factory=tuple)
    net_tx_histories: tuple[tuple[float, ...], ...] = field(default_factory=tuple)
