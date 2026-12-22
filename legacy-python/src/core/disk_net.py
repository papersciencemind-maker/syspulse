"""Disk (/proc/diskstats) and Network (/proc/net/dev) collectors."""

from __future__ import annotations

import re
import time
from pathlib import Path

import psutil

from src.models import DiskInfo, NetInterfaceInfo

SECTOR_SIZE = 512
_PHYSICAL_DISK_RE = re.compile(r"^(nvme\d+n\d+|sd[a-z]+|vd[a-z]+|hd[a-z]+|mmcblk\d+)$")
_VIRTUAL_IFACE_PREFIXES = ("lo", "docker", "br-", "veth", "virbr", "zt", "tun", "tap")


def is_virtual_interface(iface: str) -> bool:
    """Return True for loopback, container bridges, and virtual tunnel interfaces."""
    return iface == "lo" or iface.startswith(_VIRTUAL_IFACE_PREFIXES)


def parse_diskstats(text: str) -> dict[str, tuple[int, int, int, int, int]]:
    """Return {dev: (reads_completed, sectors_read, writes_completed, sectors_written, io_ms)}."""
    result: dict[str, tuple[int, int, int, int, int]] = {}
    for line in text.splitlines():
        parts = line.split()
        if len(parts) < 14:
            continue
        name = parts[2]
        if not _PHYSICAL_DISK_RE.match(name):
            continue
        try:
            reads = int(parts[3])
            sectors_read = int(parts[5])
            writes = int(parts[7])
            sectors_written = int(parts[9])
            io_ms = int(parts[12])
            result[name] = (reads, sectors_read, writes, sectors_written, io_ms)
        except ValueError:
            continue
    return result


def parse_net_dev(text: str, include_virtual: bool = False) -> dict[str, tuple[int, int]]:
    """Return {iface: (rx_bytes, tx_bytes)} excluding loopback (and virtual bridges by default)."""
    result: dict[str, tuple[int, int]] = {}
    for line in text.splitlines()[2:]:
        if ":" not in line:
            continue
        name, _, rest = line.partition(":")
        iface = name.strip()
        if iface == "lo":
            continue
        if not include_virtual and is_virtual_interface(iface):
            continue
        cols = rest.split()
        if len(cols) < 9:
            continue
        try:
            rx = int(cols[0])
            tx = int(cols[8])
            result[iface] = (rx, tx)
        except ValueError:
            continue
    return result


def _read_disk_model(dev_name: str) -> str:
    for rel in ("device/model", "device/name"):
        p = Path("/sys/block") / dev_name / rel
        if p.is_file():
            try:
                val = p.read_text(encoding="utf-8", errors="ignore").strip()
                if val:
                    return val
            except OSError:
                pass
    return dev_name


def _read_disk_size(dev_name: str) -> int:
    p = Path("/sys/block") / dev_name / "size"
    try:
        return int(p.read_text(encoding="utf-8").strip()) * SECTOR_SIZE
    except (OSError, ValueError):
        return 0


class DiskNetCollector:
    """Tracks previous counters to compute real-time disk and network throughput."""

    def __init__(self) -> None:
        self._prev_time = time.monotonic()
        self._prev_disks: dict[str, tuple[int, int, int, int, int]] = {}
        self._prev_net: dict[str, tuple[int, int]] = {}
        self._disk_models: dict[str, str] = {}
        self._disk_sizes: dict[str, int] = {}
        try:
            self._prev_disks = parse_diskstats(Path("/proc/diskstats").read_text(encoding="utf-8"))
        except OSError:
            pass
        try:
            self._prev_net = parse_net_dev(Path("/proc/net/dev").read_text(encoding="utf-8"))
        except OSError:
            pass

    def collect(self) -> tuple[list[DiskInfo], list[NetInterfaceInfo]]:
        now = time.monotonic()
        elapsed = now - self._prev_time
        self._prev_time = now
        if elapsed <= 0:
            elapsed = 1.0

        disks = self._collect_disks(elapsed)
        nets = self._collect_networks(elapsed)
        return disks, nets

    def _collect_disks(self, elapsed: float) -> list[DiskInfo]:
        try:
            curr = parse_diskstats(Path("/proc/diskstats").read_text(encoding="utf-8"))
        except OSError:
            return []

        results: list[DiskInfo] = []
        for dev in sorted(curr):
            r, sr, w, sw, io_ms = curr[dev]
            if dev in self._prev_disks:
                pr, psr, pw, psw, pio = self._prev_disks[dev]
                read_bps = max(0.0, (sr - psr) * SECTOR_SIZE / elapsed)
                write_bps = max(0.0, (sw - psw) * SECTOR_SIZE / elapsed)
                read_iops = max(0.0, (r - pr) / elapsed)
                write_iops = max(0.0, (w - pw) / elapsed)
                active_pct = max(0.0, min(100.0, ((io_ms - pio) / (elapsed * 1000.0)) * 100.0))
            else:
                read_bps = write_bps = read_iops = write_iops = active_pct = 0.0

            if dev not in self._disk_models:
                self._disk_models[dev] = _read_disk_model(dev)
                self._disk_sizes[dev] = _read_disk_size(dev)

            results.append(
                DiskInfo(
                    name=dev,
                    model=self._disk_models[dev],
                    size_bytes=self._disk_sizes[dev],
                    read_bps=read_bps,
                    write_bps=write_bps,
                    read_iops=read_iops,
                    write_iops=write_iops,
                    active_percent=active_pct,
                )
            )
        self._prev_disks = curr
        return results

    def _collect_networks(self, elapsed: float) -> list[NetInterfaceInfo]:
        try:
            curr = parse_net_dev(Path("/proc/net/dev").read_text(encoding="utf-8"))
        except OSError:
            return []

        addrs = psutil.net_if_addrs()
        stats = psutil.net_if_stats()
        results: list[NetInterfaceInfo] = []
        for iface in sorted(curr):
            rx, tx = curr[iface]
            if iface in self._prev_net:
                prx, ptx = self._prev_net[iface]
                rx_bps = max(0.0, (rx - prx) / elapsed)
                tx_bps = max(0.0, (tx - ptx) / elapsed)
            else:
                rx_bps = tx_bps = 0.0

            ipv4 = "—"
            for addr in addrs.get(iface, ()):
                if getattr(addr.family, "name", "") == "AF_INET":
                    ipv4 = addr.address
                    break

            st = stats.get(iface)
            is_up = bool(st.isup) if st else False
            speed = int(st.speed) if (st and st.speed > 0) else None

            results.append(
                NetInterfaceInfo(
                    name=iface,
                    is_up=is_up,
                    ipv4=ipv4,
                    speed_mbps=speed,
                    rx_bps=rx_bps,
                    tx_bps=tx_bps,
                    total_rx_bytes=rx,
                    total_tx_bytes=tx,
                )
            )
        self._prev_net = curr
        return results
