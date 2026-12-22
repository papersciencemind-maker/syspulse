"""CPU and Memory collector using /proc and psutil with delta-based CPU % calculation."""

from __future__ import annotations

import os
from pathlib import Path

import psutil

from src.models import CpuInfo, MemoryInfo


def _read_cpu_model_name() -> str:
    try:
        for line in Path("/proc/cpuinfo").read_text(encoding="utf-8", errors="ignore").splitlines():
            if line.lower().startswith("model name"):
                _, _, value = line.partition(":")
                cleaned = " ".join(value.strip().split())
                if cleaned:
                    return cleaned
    except OSError:
        pass
    return "Unknown CPU"


def _read_uptime_seconds() -> float:
    try:
        raw = Path("/proc/uptime").read_text(encoding="utf-8").split()[0]
        return float(raw)
    except (OSError, ValueError, IndexError):
        return 0.0


def compute_cpu_percent(prev: tuple[int, ...], curr: tuple[int, ...]) -> float:
    """Compute CPU utilization % from two /proc/stat counter tuples.

    Fields: (user, nice, system, idle, iowait, irq, softirq, steal)
    """
    if len(prev) < 4 or len(curr) < 4:
        return 0.0
    prev_idle = prev[3] + (prev[4] if len(prev) > 4 else 0)
    curr_idle = curr[3] + (curr[4] if len(curr) > 4 else 0)
    prev_total = sum(prev[:8])
    curr_total = sum(curr[:8])

    total_delta = curr_total - prev_total
    idle_delta = curr_idle - prev_idle
    if total_delta <= 0:
        return 0.0
    busy = max(0, total_delta - idle_delta)
    return max(0.0, min(100.0, (busy / total_delta) * 100.0))


def _read_proc_stat() -> tuple[tuple[int, ...], list[tuple[int, ...]]]:
    total: tuple[int, ...] = ()
    cores: list[tuple[int, ...]] = []
    try:
        with open("/proc/stat", "r", encoding="utf-8") as fh:
            for line in fh:
                if not line.startswith("cpu"):
                    break
                parts = line.split()
                vals = tuple(int(x) for x in parts[1:9])
                if parts[0] == "cpu":
                    total = vals
                elif parts[0][3:].isdigit():
                    cores.append(vals)
    except OSError:
        pass
    return total, cores


class CpuMemCollector:
    """Maintains previous /proc/stat sample to compute accurate deltas."""

    def __init__(self) -> None:
        self.model_name = _read_cpu_model_name()
        self.physical_cores = psutil.cpu_count(logical=False) or 1
        self.logical_cores = psutil.cpu_count(logical=True) or os.cpu_count() or 1
        self._prev_total, self._prev_cores = _read_proc_stat()

    def collect_cpu(self, total_processes: int, total_threads: int) -> CpuInfo:
        curr_total, curr_cores = _read_proc_stat()
        total_pct = compute_cpu_percent(self._prev_total, curr_total)
        per_core = tuple(
            compute_cpu_percent(p, c)
            for p, c in zip(self._prev_cores, curr_cores)
        )
        if not per_core:
            per_core = tuple(0.0 for _ in range(self.logical_cores))

        self._prev_total = curr_total
        self._prev_cores = curr_cores

        freq_curr = 0.0
        freq_min = 0.0
        freq_max = 0.0
        try:
            freq = psutil.cpu_freq(percpu=False)
            if freq:
                freq_curr = freq.current
                freq_min = freq.min
                freq_max = freq.max
        except (OSError, NotImplementedError):
            pass

        try:
            load_avg = os.getloadavg()
        except OSError:
            load_avg = (0.0, 0.0, 0.0)

        return CpuInfo(
            total_percent=total_pct,
            per_core_percent=per_core,
            freq_current_mhz=freq_curr,
            freq_min_mhz=freq_min,
            freq_max_mhz=freq_max,
            physical_cores=self.physical_cores,
            logical_cores=self.logical_cores,
            load_avg=load_avg,
            model_name=self.model_name,
            uptime_seconds=_read_uptime_seconds(),
            total_processes=total_processes,
            total_threads=total_threads,
        )

    def collect_memory(self) -> MemoryInfo:
        vm = psutil.virtual_memory()
        sw = psutil.swap_memory()
        cached = int(getattr(vm, "cached", 0))
        buffers = int(getattr(vm, "buffers", 0))
        # Available-based "Used" matches modern Task Manager / free -h semantics.
        used_bytes = max(0, int(vm.total) - int(vm.available))
        pct = (used_bytes / vm.total * 100.0) if vm.total > 0 else 0.0
        return MemoryInfo(
            total_bytes=int(vm.total),
            available_bytes=int(vm.available),
            used_bytes=used_bytes,
            cached_bytes=cached,
            buffers_bytes=buffers,
            percent=max(0.0, min(100.0, pct)),
            swap_total_bytes=int(sw.total),
            swap_used_bytes=int(sw.used),
            swap_percent=float(sw.percent),
        )
