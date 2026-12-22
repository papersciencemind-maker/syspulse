"""Multi-GPU collector supporting NVIDIA (nvidia-smi), Intel (i915/xe sysfs), and AMD (amdgpu sysfs)."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import threading
from pathlib import Path

from src.models import GpuInfo


def _read_int(path: Path) -> int | None:
    try:
        return int(path.read_text(encoding="utf-8").strip())
    except (OSError, ValueError):
        return None


def _read_str(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8").strip()
    except OSError:
        return ""


def _read_hwmon_temp_c(device_dir: Path) -> float | None:
    hwmon_root = device_dir / "hwmon"
    if not hwmon_root.is_dir():
        return None
    for hw in sorted(hwmon_root.glob("hwmon*")):
        temp_val = _read_int(hw / "temp1_input")
        if temp_val is not None:
            return temp_val / 1000.0
    return None


def shorten_gpu_name(full_name: str, vendor: str = "") -> str:
    """Create a concise GPU label suitable for sidebars and process tables."""
    s = full_name
    for noise in (
        "Corporation ",
        "Laptop GPU",
        "Mobile",
        "PCIe",
        "Graphics Controller",
    ):
        s = s.replace(noise, " ")
    # Extract bracketed friendly name if present, e.g. "TigerLake-H GT1 [UHD Graphics]"
    if "[" in s and "]" in s:
        inner = s[s.index("[") + 1 : s.index("]")].strip()
        if vendor == "intel":
            s = f"Intel {inner}"
        elif vendor == "amd":
            s = f"AMD {inner}"
        else:
            s = inner
    s = " ".join(s.split())
    if s.startswith("NVIDIA "):
        s = s.replace("NVIDIA GeForce ", "", 1)
        s = s.replace("NVIDIA ", "", 1)
    return s[:24].strip() if len(s) > 24 else s


def parse_nvidia_pmon_output(raw: str) -> dict[int, tuple[float, int | None]]:
    """Parse `nvidia-smi pmon -c 1 -s um` output into {pid: (util_pct, fb_bytes)}."""
    result: dict[int, tuple[float, int | None]] = {}
    for line in raw.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if len(parts) < 10:
            continue
        pid_s = parts[1]
        if not pid_s.isdigit():
            continue
        pid = int(pid_s)

        def _num(tok: str) -> float:
            try:
                return float(tok)
            except ValueError:
                return 0.0

        # Columns: gpu pid type sm mem enc dec jpg ofa fb ccpm command
        sm = _num(parts[3])
        mem = _num(parts[4])
        enc = _num(parts[5])
        dec = _num(parts[6])
        util = max(sm, mem, enc, dec)

        fb_bytes: int | None = None
        if len(parts) >= 11:
            fb_tok = parts[9]
            try:
                fb_mb = float(fb_tok)
                if fb_mb >= 0:
                    fb_bytes = int(fb_mb * 1024 * 1024)
            except ValueError:
                fb_bytes = None

        prev = result.get(pid)
        if prev is None:
            result[pid] = (util, fb_bytes)
        else:
            prev_util, prev_fb = prev
            merged_fb = (prev_fb or 0) + (fb_bytes or 0) if (prev_fb is not None or fb_bytes is not None) else None
            result[pid] = (max(prev_util, util), merged_fb)
    return result


def parse_nvidia_smi_output(raw: str) -> list[GpuInfo]:
    """Parse CSV output from nvidia-smi --query-gpu=... --format=csv,noheader,nounits."""
    gpus: list[GpuInfo] = []
    for line in raw.splitlines():
        line = line.strip()
        if not line:
            continue
        parts = [p.strip() for p in line.split(",")]
        if len(parts) < 8:
            continue
        idx, name, util_s, mem_used_s, mem_total_s, temp_s, power_s, clock_s = parts[:8]

        def _f(val: str) -> float | None:
            try:
                return float(val)
            except ValueError:
                return None

        mem_used_mib = _f(mem_used_s)
        mem_total_mib = _f(mem_total_s)
        clock_f = _f(clock_s)
        full_name = name or f"NVIDIA GPU {idx}"
        gpus.append(
            GpuInfo(
                id=f"nvidia:{idx}",
                name=full_name,
                short_name=shorten_gpu_name(full_name, "nvidia"),
                vendor="nvidia",
                driver="nvidia",
                utilization_percent=_f(util_s),
                util_is_estimated=False,
                memory_used_bytes=int(mem_used_mib * 1024 * 1024) if mem_used_mib is not None else None,
                memory_total_bytes=int(mem_total_mib * 1024 * 1024) if mem_total_mib is not None else None,
                temperature_c=_f(temp_s),
                power_watts=_f(power_s),
                clock_mhz=int(clock_f) if clock_f is not None else None,
                clock_max_mhz=None,
                note="Source: nvidia-smi",
            )
        )
    return gpus


def _lookup_pci_name(pci_slot: str) -> str:
    if not pci_slot or not shutil.which("lspci"):
        return ""
    try:
        res = subprocess.run(
            ["lspci", "-s", pci_slot],
            capture_output=True,
            text=True,
            timeout=2.0,
        )
        if res.returncode == 0 and res.stdout.strip():
            # Format: "00:02.0 VGA compatible controller: Intel Corporation TigerLake-H GT1 [UHD Graphics] (rev 01)"
            _, _, rest = res.stdout.strip().partition(": ")
            cleaned = re.sub(r"\s*\(rev [^)]+\)\s*$", "", rest).strip()
            return cleaned
    except (OSError, subprocess.SubprocessError):
        pass
    return ""


def _discover_drm_gpus() -> list[tuple[str, Path, str, str, str]]:
    """Return list of (card_name, card_path, vendor_id, driver, friendly_name)."""
    drm_root = Path("/sys/class/drm")
    if not drm_root.is_dir():
        return []
    found: list[tuple[str, Path, str, str, str]] = []
    for entry in sorted(drm_root.iterdir()):
        if not re.fullmatch(r"card\d+", entry.name):
            continue
        dev = entry / "device"
        if not dev.is_dir():
            continue
        vendor = _read_str(dev / "vendor").lower()
        driver_link = dev / "driver"
        driver = os.path.basename(os.path.realpath(driver_link)) if driver_link.exists() else "unknown"
        pci_slot = os.path.basename(os.path.realpath(dev))
        friendly = _lookup_pci_name(pci_slot)
        found.append((entry.name, entry, vendor, driver, friendly))
    return found


def parse_intel_gpu_top_json(raw: str) -> dict[str, float] | None:
    """Extract utilization/frequency/power from one JSON object emitted by `intel_gpu_top -J`."""
    try:
        data = json.loads(raw)
    except (json.JSONDecodeError, ValueError):
        return None
    if not isinstance(data, dict):
        return None

    engines = data.get("engines", {})
    busy_vals: list[float] = []
    if isinstance(engines, dict):
        for eng in engines.values():
            if isinstance(eng, dict) and "busy" in eng:
                try:
                    busy_vals.append(float(eng["busy"]))
                except (TypeError, ValueError):
                    pass

    freq = data.get("frequency", {})
    actual_mhz = None
    if isinstance(freq, dict):
        try:
            if freq.get("actual") is not None:
                actual_mhz = float(freq["actual"])
        except (TypeError, ValueError):
            pass

    power = data.get("power", {})
    power_w = None
    if isinstance(power, dict):
        try:
            if power.get("GPU") is not None:
                power_w = float(power["GPU"])
            elif power.get("Package") is not None:
                power_w = float(power["Package"])
        except (TypeError, ValueError):
            pass

    if not busy_vals and actual_mhz is None and power_w is None:
        return None
    result: dict[str, float] = {}
    if busy_vals:
        result["util"] = max(0.0, min(100.0, max(busy_vals)))
    if actual_mhz is not None:
        result["clock_mhz"] = actual_mhz
    if power_w is not None:
        result["power_w"] = power_w
    return result


class _IntelGpuTopReader:
    """Background reader for `intel_gpu_top -J -s 1000` (requires CAP_PERFMON)."""

    def __init__(self, binary: str) -> None:
        self._bin = binary
        self._lock = threading.Lock()
        self._latest: dict[str, float] | None = None
        self._failed = False
        self._stop = threading.Event()
        self._proc: subprocess.Popen[str] | None = None
        self._thread = threading.Thread(target=self._run, name="mint-tm-igt", daemon=True)
        self._thread.start()

    @property
    def active(self) -> bool:
        return not self._failed

    def get_latest(self) -> dict[str, float] | None:
        with self._lock:
            return dict(self._latest) if self._latest is not None else None

    def stop(self) -> None:
        self._stop.set()
        if self._proc is not None:
            try:
                self._proc.terminate()
                self._proc.wait(timeout=1.5)
            except (OSError, subprocess.SubprocessError):
                try:
                    self._proc.kill()
                except OSError:
                    pass
            self._proc = None

    def _run(self) -> None:
        try:
            proc = subprocess.Popen(
                [self._bin, "-J", "-s", "1000"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                bufsize=1,
            )
            self._proc = proc
        except OSError:
            self._failed = True
            return

        buf: list[str] = []
        depth = 0
        try:
            assert proc.stdout is not None
            for line in proc.stdout:
                if self._stop.is_set():
                    break
                # intel_gpu_top -J emits a stream of pretty-printed JSON objects.
                s = line.strip()
                if not s or s in ("[", "]", ","):
                    continue
                if s.startswith(","):
                    s = s[1:].strip()
                if not buf and s.startswith("{"):
                    depth = s.count("{") - s.count("}")
                    buf = [s]
                elif buf:
                    depth += s.count("{") - s.count("}")
                    buf.append(s)
                if buf and depth <= 0:
                    parsed = parse_intel_gpu_top_json("\n".join(buf))
                    if parsed is not None:
                        with self._lock:
                            self._latest = parsed
                    buf = []
                    depth = 0
        except OSError:
            pass
        finally:
            if not self._stop.is_set() and proc.poll() not in (None, 0):
                self._failed = True


class GpuCollector:
    """Discovers and polls Intel, AMD, and NVIDIA GPUs with safe fallbacks."""

    def __init__(self) -> None:
        self._nvidia_smi = shutil.which("nvidia-smi")
        self._drm_cards = _discover_drm_gpus()
        self._igt_reader: _IntelGpuTopReader | None = None
        igt_bin = shutil.which("intel_gpu_top")
        has_intel = any(v == "0x8086" for _, _, v, _, _ in self._drm_cards)
        if igt_bin and has_intel:
            self._igt_reader = _IntelGpuTopReader(igt_bin)

    def stop(self) -> None:
        if self._igt_reader is not None:
            self._igt_reader.stop()

    def collect(self) -> list[GpuInfo]:
        gpus: list[GpuInfo] = []
        nvidia_found = False

        # 1. Intel & AMD via sysfs
        for card_name, card_path, vendor, driver, friendly in self._drm_cards:
            if vendor == "0x8086":
                gpus.append(self._read_intel_card(card_name, card_path, driver, friendly))
            elif vendor == "0x1002":
                gpus.append(self._read_amd_card(card_name, card_path, driver, friendly))
            elif vendor == "0x10de" and not self._nvidia_smi:
                # Fallback placeholder if NVIDIA driver is present without nvidia-smi
                gpus.append(
                    GpuInfo(
                        id=f"drm:{card_name}",
                        name=friendly or "NVIDIA GPU",
                        short_name=shorten_gpu_name(friendly or "NVIDIA GPU", "nvidia"),
                        vendor="nvidia",
                        driver=driver,
                        utilization_percent=None,
                        note="Install nvidia-smi for live metrics",
                    )
                )
                nvidia_found = True

        # 2. NVIDIA via nvidia-smi (gives exact utilization, VRAM, temp, power, clock)
        if self._nvidia_smi:
            nv_gpus = self._query_nvidia_smi()
            if nv_gpus:
                gpus.extend(nv_gpus)
                nvidia_found = True

        _ = nvidia_found
        return gpus

    def collect_process_gpu(self) -> dict[int, tuple[float, int | None, str]]:
        """Return {pid: (util_pct, vram_bytes, gpu_short_name)} from NVIDIA pmon."""
        if not self._nvidia_smi:
            return {}
        try:
            res = subprocess.run(
                [self._nvidia_smi, "pmon", "-c", "1", "-s", "um"],
                capture_output=True,
                text=True,
                timeout=2.0,
            )
            if res.returncode != 0:
                return {}
            raw_map = parse_nvidia_pmon_output(res.stdout)
            return {pid: (util, fb, "NVIDIA") for pid, (util, fb) in raw_map.items()}
        except (OSError, subprocess.SubprocessError):
            return {}

    def _query_nvidia_smi(self) -> list[GpuInfo]:
        if not self._nvidia_smi:
            return []
        try:
            res = subprocess.run(
                [
                    self._nvidia_smi,
                    "--query-gpu=index,name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,clocks.current.graphics",
                    "--format=csv,noheader,nounits",
                ],
                capture_output=True,
                text=True,
                timeout=2.0,
            )
            if res.returncode != 0:
                return []
            return parse_nvidia_smi_output(res.stdout)
        except (OSError, subprocess.SubprocessError):
            return []

    def _read_intel_card(self, card_name: str, card_path: Path, driver: str, friendly: str) -> GpuInfo:
        act_freq = _read_int(card_path / "gt_act_freq_mhz")
        cur_freq = _read_int(card_path / "gt_cur_freq_mhz")
        max_freq = _read_int(card_path / "gt_max_freq_mhz")
        display_freq = act_freq if act_freq is not None else cur_freq

        # Prefer exact readings from `intel_gpu_top -J` if installed & permitted (CAP_PERFMON).
        igt = self._igt_reader.get_latest() if (self._igt_reader and self._igt_reader.active) else None
        if igt is not None and "util" in igt:
            util_val: float | None = igt["util"]
            is_est = False
            power_w = igt.get("power_w")
            if "clock_mhz" in igt:
                display_freq = int(round(igt["clock_mhz"]))
            note = "Source: intel_gpu_top (exact PMU)"
        else:
            # Fallback: estimate activity from actual clock / max clock via i915 sysfs.
            util_val = None
            if act_freq is not None and max_freq and max_freq > 0:
                util_val = max(0.0, min(100.0, (act_freq / max_freq) * 100.0))
            is_est = util_val is not None
            power_w = None
            note = "Clock activity est. (install intel-gpu-tools + cap_perfmon for exact 3D%)"

        full_name = friendly or f"Intel Graphics ({card_name})"
        return GpuInfo(
            id=f"intel:{card_name}",
            name=full_name,
            short_name=shorten_gpu_name(full_name, "intel"),
            vendor="intel",
            driver=driver,
            utilization_percent=util_val,
            util_is_estimated=is_est,
            temperature_c=_read_hwmon_temp_c(card_path / "device"),
            power_watts=power_w,
            clock_mhz=display_freq,
            clock_max_mhz=max_freq,
            note=note,
        )

    def _read_amd_card(self, card_name: str, card_path: Path, driver: str, friendly: str) -> GpuInfo:
        dev = card_path / "device"
        busy = _read_int(dev / "gpu_busy_percent")
        vram_used = _read_int(dev / "mem_info_vram_used")
        vram_total = _read_int(dev / "mem_info_vram_total")
        full_name = friendly or f"AMD Radeon ({card_name})"
        return GpuInfo(
            id=f"amd:{card_name}",
            name=full_name,
            short_name=shorten_gpu_name(full_name, "amd"),
            vendor="amd",
            driver=driver,
            utilization_percent=float(busy) if busy is not None else None,
            util_is_estimated=False,
            memory_used_bytes=vram_used,
            memory_total_bytes=vram_total,
            temperature_c=_read_hwmon_temp_c(dev),
            note="Source: amdgpu sysfs",
        )
