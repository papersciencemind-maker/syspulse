"""Process collector with delta-based CPU/IO math and smart app grouping."""

from __future__ import annotations

import os
import time
from typing import Mapping

import psutil

from src.core.desktop_apps import DesktopAppIndex
from src.models import ProcessInfo

# Known multi-process browsers/apps whose helper subprocesses share a group.
KNOWN_GROUP_PREFIXES: dict[str, tuple[str, str]] = {
    "chrome": ("Google Chrome", "google-chrome"),
    "chromium": ("Chromium", "chromium"),
    "brave": ("Brave Browser", "brave-browser"),
    "firefox": ("Firefox", "firefox"),
    "code": ("Visual Studio Code", "code"),
    "antigravity": ("Antigravity", "application-x-executable"),
    "discord": ("Discord", "discord"),
    "slack": ("Slack", "slack"),
    "spotify": ("Spotify", "spotify"),
    "telegram": ("Telegram", "telegram"),
}


def compute_process_cpu_percent(
    prev_cpu_time: float,
    curr_cpu_time: float,
    elapsed_sec: float,
    logical_cores: int,
    solaris_mode: bool = True,
) -> float:
    """Compute a process's CPU % between two snapshots."""
    if elapsed_sec <= 0.0:
        return 0.0
    delta = curr_cpu_time - prev_cpu_time
    if delta <= 0.0:
        return 0.0
    raw_pct = (delta / elapsed_sec) * 100.0
    if solaris_mode and logical_cores > 0:
        raw_pct /= logical_cores
        return max(0.0, min(100.0, raw_pct))
    return max(0.0, min(100.0 * max(1, logical_cores), raw_pct))


def resolve_app_group(
    pid: int,
    ppid: int,
    name: str,
    exe: str,
    cmdline: str,
    desktop_index: DesktopAppIndex,
    proc_map: Mapping[int, tuple[int, str, str, str]],
) -> tuple[str, str, str, bool]:
    """Return (group_key, group_name, icon_name, is_app) for a process.

    Walks up the parent chain briefly so helper subprocesses inherit their
    parent desktop application's name and icon.
    """
    curr_pid = pid
    visited: set[int] = set()
    for _ in range(5):
        if curr_pid in visited or curr_pid <= 1:
            break
        visited.add(curr_pid)
        c_ppid, c_name, c_exe, c_cmd = proc_map.get(curr_pid, (0, name, exe, cmdline))

        app = desktop_index.match(c_name, c_exe, c_cmd)
        if app is not None:
            return (f"app:{app.desktop_id}", app.name, app.icon, True)

        low_name = c_name.lower()
        for prefix, (label, icon) in KNOWN_GROUP_PREFIXES.items():
            if low_name == prefix or low_name.startswith(prefix + "-") or low_name.startswith(prefix + "_"):
                return (f"app:{prefix}", label, icon, True)

        if c_ppid <= 1 or c_ppid == curr_pid:
            break
        curr_pid = c_ppid

    fallback = name or f"pid-{pid}"
    return (f"bg:{fallback.lower()}", fallback, "application-x-executable", False)


class ProcessCollector:
    """Collects running processes with delta CPU% and optional Disk I/O rates."""

    def __init__(self, desktop_index: DesktopAppIndex | None = None) -> None:
        self.desktop_index = desktop_index or DesktopAppIndex()
        self.logical_cores = psutil.cpu_count(logical=True) or os.cpu_count() or 1
        self._prev_cpu: dict[int, float] = {}
        self._prev_io: dict[int, tuple[int, int]] = {}
        self._prev_time: float = time.monotonic()

    def collect(
        self,
        total_mem_bytes: int,
        solaris_mode: bool = True,
        gpu_by_pid: Mapping[int, tuple[float, int | None, str]] | None = None,
        net_by_pid: Mapping[int, tuple[float, float]] | None = None,
    ) -> tuple[list[ProcessInfo], int]:
        now = time.monotonic()
        elapsed = now - self._prev_time
        self._prev_time = now
        gpu_map = gpu_by_pid or {}
        net_map = net_by_pid or {}

        raw_records: list[dict] = []
        proc_map: dict[int, tuple[int, str, str, str]] = {}
        curr_cpu: dict[int, float] = {}
        curr_io: dict[int, tuple[int, int]] = {}
        total_threads = 0

        attrs = [
            "pid",
            "ppid",
            "name",
            "username",
            "status",
            "cpu_times",
            "memory_info",
            "num_threads",
            "nice",
            "cmdline",
            "exe",
        ]
        for proc in psutil.process_iter(attrs=attrs):
            try:
                info = proc.info
                pid = int(info["pid"])
                ppid = int(info["ppid"] or 0)
                name = str(info["name"] or "")
                exe = str(info["exe"] or "")
                cmdline_list = info["cmdline"] or []
                cmdline = " ".join(cmdline_list)
                cpu_times = info["cpu_times"]
                cpu_time = float(cpu_times.user + cpu_times.system) if cpu_times else 0.0
                mem_info = info["memory_info"]
                rss = int(mem_info.rss) if mem_info else 0
                vms = int(mem_info.vms) if mem_info else 0
                nice_val = int(info["nice"]) if info["nice"] is not None else 0
                threads = int(info["num_threads"] or 1)
                total_threads += threads

                read_bps: float | None = None
                write_bps: float | None = None
                try:
                    io = proc.io_counters()
                    curr_io[pid] = (int(io.read_bytes), int(io.write_bytes))
                    if elapsed > 0 and pid in self._prev_io:
                        pr, pw = self._prev_io[pid]
                        read_bps = max(0.0, (io.read_bytes - pr) / elapsed)
                        write_bps = max(0.0, (io.write_bytes - pw) / elapsed)
                except (psutil.AccessDenied, psutil.NoSuchProcess, OSError, AttributeError):
                    pass

                curr_cpu[pid] = cpu_time
                prev_t = self._prev_cpu.get(pid)
                cpu_pct = (
                    compute_process_cpu_percent(prev_t, cpu_time, elapsed, self.logical_cores, solaris_mode)
                    if prev_t is not None
                    else 0.0
                )
                mem_pct = (rss / total_mem_bytes * 100.0) if total_mem_bytes > 0 else 0.0

                proc_map[pid] = (ppid, name, exe, cmdline)
                raw_records.append(
                    {
                        "pid": pid,
                        "ppid": ppid,
                        "name": name,
                        "exe": exe,
                        "cmdline": cmdline,
                        "user": str(info["username"] or ""),
                        "status": str(info["status"] or ""),
                        "cpu_percent": cpu_pct,
                        "memory_bytes": rss,
                        "memory_percent": mem_pct,
                        "vms_bytes": vms,
                        "nice": nice_val,
                        "read_bps": read_bps,
                        "write_bps": write_bps,
                        "num_threads": threads,
                    }
                )
            except (psutil.NoSuchProcess, psutil.AccessDenied, psutil.ZombieProcess):
                continue

        self._prev_cpu = curr_cpu
        self._prev_io = curr_io

        results: list[ProcessInfo] = []
        for rec in raw_records:
            group_key, group_name, icon_name, is_app = resolve_app_group(
                rec["pid"],
                rec["ppid"],
                rec["name"],
                rec["exe"],
                rec["cmdline"],
                self.desktop_index,
                proc_map,
            )
            gpu_entry = gpu_map.get(rec["pid"])
            gpu_pct = gpu_entry[0] if gpu_entry else None
            gpu_mem = gpu_entry[1] if gpu_entry else None
            gpu_name = gpu_entry[2] if gpu_entry else ""
            net_entry = net_map.get(rec["pid"])
            net_rx = net_entry[0] if net_entry else None
            net_tx = net_entry[1] if net_entry else None
            results.append(
                ProcessInfo(
                    pid=rec["pid"],
                    ppid=rec["ppid"],
                    name=rec["name"],
                    display_name=rec["name"] or f"pid-{rec['pid']}",
                    group_key=group_key,
                    group_name=group_name,
                    icon_name=icon_name,
                    is_app=is_app,
                    user=rec["user"],
                    status=rec["status"],
                    cpu_percent=rec["cpu_percent"],
                    memory_bytes=rec["memory_bytes"],
                    memory_percent=rec["memory_percent"],
                    vms_bytes=rec["vms_bytes"],
                    nice=rec["nice"],
                    read_bps=rec["read_bps"],
                    write_bps=rec["write_bps"],
                    net_rx_bps=net_rx,
                    net_tx_bps=net_tx,
                    gpu_percent=gpu_pct,
                    gpu_mem_bytes=gpu_mem,
                    gpu_name=gpu_name,
                    num_threads=rec["num_threads"],
                    cmdline=rec["cmdline"],
                )
            )
        return results, total_threads
