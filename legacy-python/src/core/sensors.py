"""Lightweight hardware sensor reader (CPU/NVMe/Wi-Fi temps & laptop battery) via /sys."""

from __future__ import annotations

from pathlib import Path

from src.models import SensorInfo


def _read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="ignore").strip()
    except OSError:
        return ""


def _read_int(path: Path) -> int | None:
    val = _read_text(path)
    if not val:
        return None
    try:
        return int(val)
    except ValueError:
        return None


def parse_hwmon_temps(hwmon_root: Path = Path("/sys/class/hwmon")) -> tuple[float | None, float | None, float | None]:
    """Return (cpu_temp_c, nvme_temp_c, wifi_temp_c) from /sys/class/hwmon."""
    cpu_temp: float | None = None
    cpu_temp_fallback: float | None = None
    nvme_temp: float | None = None
    wifi_temp: float | None = None
    if not hwmon_root.is_dir():
        return cpu_temp, nvme_temp, wifi_temp

    for hw in sorted(hwmon_root.glob("hwmon*")):
        name = _read_text(hw / "name").lower()
        temp_raw = _read_int(hw / "temp1_input")
        if temp_raw is None:
            continue
        temp_c = temp_raw / 1000.0
        if temp_c <= -40 or temp_c > 150:
            continue
        if name in ("coretemp", "k10temp", "zenpower", "cpu_thermal") and cpu_temp is None:
            cpu_temp = temp_c
        elif name in ("thinkpad", "acpitz") and cpu_temp_fallback is None:
            cpu_temp_fallback = temp_c
        elif "nvme" in name and nvme_temp is None:
            nvme_temp = temp_c
        elif "iwlwifi" in name and wifi_temp is None:
            wifi_temp = temp_c
    return (cpu_temp if cpu_temp is not None else cpu_temp_fallback), nvme_temp, wifi_temp


def read_battery_info(power_root: Path = Path("/sys/class/power_supply")) -> tuple[int | None, str, float | None]:
    """Return (percent, status, power_watts) for the first Battery supply found."""
    if not power_root.is_dir():
        return None, "", None
    for supply in sorted(power_root.iterdir()):
        if _read_text(supply / "type") != "Battery":
            continue
        cap = _read_int(supply / "capacity")
        status = _read_text(supply / "status")
        power_uw = _read_int(supply / "power_now")
        power_w = (abs(power_uw) / 1_000_000.0) if power_uw is not None else None
        return cap, status, power_w
    return None, "", None


class SensorCollector:
    """Reads thermal & battery metrics directly from sysfs with minimal overhead."""

    def collect(self) -> SensorInfo:
        cpu_temp, nvme_temp, wifi_temp = parse_hwmon_temps()
        bat_pct, bat_status, bat_power = read_battery_info()
        return SensorInfo(
            cpu_temp_c=cpu_temp,
            nvme_temp_c=nvme_temp,
            wifi_temp_c=wifi_temp,
            battery_percent=bat_pct,
            battery_status=bat_status,
            battery_power_w=bat_power,
        )
