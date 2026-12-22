"""Background polling collector producing immutable SystemSnapshot instances."""

from __future__ import annotations

import threading
import time
from collections import deque
from typing import Callable

from src.core.cpu_mem import CpuMemCollector
from src.core.disk_net import DiskNetCollector
from src.core.gpu import GpuCollector
from src.core.net_per_proc import NetPerProcessCollector
from src.core.processes import ProcessCollector
from src.core.sensors import SensorCollector
from src.models import SystemSnapshot


class SystemCollector:
    """Runs periodic sampling on a daemon thread and invokes callback with snapshots."""

    def __init__(
        self,
        on_snapshot: Callable[[SystemSnapshot], None],
        interval: float = 1.0,
        history_length: int = 60,
        solaris_mode: bool = True,
    ) -> None:
        self._on_snapshot = on_snapshot
        self._interval = max(0.5, float(interval))
        self._history_length = max(30, int(history_length))
        self._solaris_mode = solaris_mode

        self._cpu_mem = CpuMemCollector()
        self._disk_net = DiskNetCollector()
        self._net_per_proc = NetPerProcessCollector()
        self._gpu_collector = GpuCollector()
        self._sensor_collector = SensorCollector()
        self._proc_collector = ProcessCollector()

        self._cpu_history: deque[float] = deque([0.0] * self._history_length, maxlen=self._history_length)
        self._mem_history: deque[float] = deque([0.0] * self._history_length, maxlen=self._history_length)
        self._core_histories: list[deque[float]] = [
            deque([0.0] * self._history_length, maxlen=self._history_length)
            for _ in range(self._cpu_mem.logical_cores)
        ]
        self._gpu_histories: dict[str, deque[float]] = {}
        self._disk_histories: dict[str, deque[float]] = {}
        self._net_rx_histories: dict[str, deque[float]] = {}
        self._net_tx_histories: dict[str, deque[float]] = {}

        self._stop_event = threading.Event()
        self._wake_event = threading.Event()
        self._paused = False
        self._need_process_gpu = True
        self._thread: threading.Thread | None = None

    @property
    def paused(self) -> bool:
        return self._paused

    def set_paused(self, paused: bool) -> None:
        self._paused = paused
        if not paused:
            self._wake_event.set()

    def set_need_process_gpu(self, enabled: bool) -> None:
        """Skip nvidia-smi pmon & nethogs when viewing Performance/Startup/Services."""
        self._need_process_gpu = enabled
        self._net_per_proc.set_enabled(enabled)

    def set_interval(self, interval: float) -> None:
        self._interval = max(0.5, float(interval))
        self._wake_event.set()

    def set_solaris_mode(self, enabled: bool) -> None:
        self._solaris_mode = enabled

    def start(self) -> None:
        if self._thread is not None and self._thread.is_alive():
            return
        self._stop_event.clear()
        self._thread = threading.Thread(target=self._loop, name="mint-tm-collector", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop_event.set()
        self._wake_event.set()
        self._net_per_proc.stop()
        self._gpu_collector.stop()
        if self._thread is not None:
            self._thread.join(timeout=2.0)

    def sample_once(self) -> SystemSnapshot:
        mem = self._cpu_mem.collect_memory()
        gpu_by_pid = self._gpu_collector.collect_process_gpu() if self._need_process_gpu else {}
        net_by_pid = self._net_per_proc.get_rates() if self._need_process_gpu else {}
        processes, total_threads = self._proc_collector.collect(
            total_mem_bytes=mem.total_bytes,
            solaris_mode=self._solaris_mode,
            gpu_by_pid=gpu_by_pid,
            net_by_pid=net_by_pid,
        )
        cpu = self._cpu_mem.collect_cpu(
            total_processes=len(processes),
            total_threads=total_threads,
        )
        gpus = self._gpu_collector.collect()
        disks, networks = self._disk_net.collect()
        sensors = self._sensor_collector.collect()

        self._cpu_history.append(cpu.total_percent)
        self._mem_history.append(mem.percent)
        for idx, pct in enumerate(cpu.per_core_percent):
            if idx < len(self._core_histories):
                self._core_histories[idx].append(pct)

        gpu_hists: list[tuple[float, ...]] = []
        for gpu in gpus:
            hist = self._gpu_histories.get(gpu.id)
            if hist is None:
                hist = deque([0.0] * self._history_length, maxlen=self._history_length)
                self._gpu_histories[gpu.id] = hist
            hist.append(gpu.utilization_percent if gpu.utilization_percent is not None else 0.0)
            gpu_hists.append(tuple(hist))

        disk_hists: list[tuple[float, ...]] = []
        for disk in disks:
            hist = self._disk_histories.get(disk.name)
            if hist is None:
                hist = deque([0.0] * self._history_length, maxlen=self._history_length)
                self._disk_histories[disk.name] = hist
            hist.append(disk.active_percent)
            disk_hists.append(tuple(hist))

        net_rx_hists: list[tuple[float, ...]] = []
        net_tx_hists: list[tuple[float, ...]] = []
        for net in networks:
            rxh = self._net_rx_histories.get(net.name)
            txh = self._net_tx_histories.get(net.name)
            if rxh is None:
                rxh = deque([0.0] * self._history_length, maxlen=self._history_length)
                self._net_rx_histories[net.name] = rxh
            if txh is None:
                txh = deque([0.0] * self._history_length, maxlen=self._history_length)
                self._net_tx_histories[net.name] = txh
            rxh.append(net.rx_bps)
            txh.append(net.tx_bps)
            net_rx_hists.append(tuple(rxh))
            net_tx_hists.append(tuple(txh))

        return SystemSnapshot(
            timestamp=time.time(),
            cpu=cpu,
            memory=mem,
            processes=tuple(processes),
            gpus=tuple(gpus),
            disks=tuple(disks),
            networks=tuple(networks),
            sensors=sensors,
            cpu_history=tuple(self._cpu_history),
            mem_history=tuple(self._mem_history),
            per_core_history=tuple(tuple(d) for d in self._core_histories),
            gpu_histories=tuple(gpu_hists),
            disk_histories=tuple(disk_hists),
            net_rx_histories=tuple(net_rx_hists),
            net_tx_histories=tuple(net_tx_hists),
        )

    def _loop(self) -> None:
        # Emit an initial snapshot immediately so the UI renders fast.
        try:
            self._on_snapshot(self.sample_once())
        except Exception:
            pass

        while not self._stop_event.is_set():
            self._wake_event.wait(timeout=self._interval)
            self._wake_event.clear()
            if self._stop_event.is_set():
                break
            if self._paused:
                continue
            start = time.monotonic()
            try:
                snap = self.sample_once()
                self._on_snapshot(snap)
            except Exception:
                # Keep polling even if a transient /proc read fails.
                pass
            # Subtract collection time slightly on next wait via normal interval.
            _ = start
