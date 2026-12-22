"""Process actions (kill/force-kill with pkexec fallback) and formatting helpers."""

from __future__ import annotations

import os
import shutil
import signal
import subprocess


def format_bytes(num_bytes: float) -> str:
    """Format byte count into human-readable units (B, KB, MB, GB, TB)."""
    val = float(max(0.0, num_bytes))
    for unit in ("B", "KB", "MB", "GB", "TB"):
        if val < 1024.0 or unit == "TB":
            if unit in ("B", "KB"):
                return f"{val:.0f} {unit}"
            if unit == "MB":
                return f"{val:.1f} {unit}"
            return f"{val:.2f} {unit}"
        val /= 1024.0
    return f"{val:.1f} TB"


def format_rate(bytes_per_sec: float | None) -> str:
    """Format throughput rate in bytes/s, or '—' when unavailable."""
    if bytes_per_sec is None:
        return "—"
    if bytes_per_sec < 1024:
        return f"{bytes_per_sec:.0f} B/s"
    return f"{format_bytes(bytes_per_sec)}/s"


def format_uptime(seconds: float) -> str:
    """Format uptime in seconds as 'D:HH:MM:SS' or 'HH:MM:SS'."""
    total = int(max(0, seconds))
    days, rem = divmod(total, 86400)
    hours, rem = divmod(rem, 3600)
    minutes, secs = divmod(rem, 60)
    if days > 0:
        return f"{days}d {hours:02d}:{minutes:02d}:{secs:02d}"
    return f"{hours:02d}:{minutes:02d}:{secs:02d}"


def send_signal_to_pids(pids: list[int], force: bool = False) -> tuple[bool, str]:
    """Send SIGTERM (or SIGKILL when force=True) to one or more PIDs.

    Falls back to PolicyKit (`pkexec kill`) if PermissionError occurs.
    """
    if not pids:
        return False, "No process selected."
    sig = signal.SIGKILL if force else signal.SIGTERM
    denied: list[int] = []
    errors: list[str] = []

    for pid in pids:
        try:
            os.kill(pid, sig)
        except ProcessLookupError:
            continue
        except PermissionError:
            denied.append(pid)
        except OSError as exc:
            errors.append(f"PID {pid}: {exc.strerror}")

    if denied:
        pkexec = shutil.which("pkexec")
        if not pkexec:
            return False, f"Permission denied for PID(s): {', '.join(map(str, denied))}"
        cmd = [pkexec, "kill", f"-{int(sig)}"] + [str(p) for p in denied]
        try:
            res = subprocess.run(cmd, capture_output=True, text=True, timeout=30)
            if res.returncode != 0:
                msg = res.stderr.strip() or "Authorization cancelled or failed."
                return False, msg
        except (OSError, subprocess.SubprocessError) as exc:
            return False, str(exc)

    if errors:
        return False, "; ".join(errors)
    return True, ""


def set_process_nice(pid: int, nice_value: int) -> tuple[bool, str]:
    """Change process scheduling priority (-20 highest .. 19 lowest)."""
    clamped = max(-20, min(19, int(nice_value)))
    try:
        os.setpriority(os.PRIO_PROCESS, pid, clamped)
        return True, ""
    except PermissionError:
        pkexec = shutil.which("pkexec")
        if not pkexec:
            return False, "Permission denied."
        try:
            res = subprocess.run(
                [pkexec, "renice", "-n", str(clamped), "-p", str(pid)],
                capture_output=True,
                text=True,
                timeout=30,
            )
            if res.returncode != 0:
                return False, res.stderr.strip() or "Authorization cancelled or failed."
            return True, ""
        except (OSError, subprocess.SubprocessError) as exc:
            return False, str(exc)
    except OSError as exc:
        return False, exc.strerror or str(exc)


def signal_pause_resume(pid: int, pause: bool) -> tuple[bool, str]:
    """Send SIGSTOP (pause=True) or SIGCONT (pause=False) to a process."""
    sig = signal.SIGSTOP if pause else signal.SIGCONT
    try:
        os.kill(pid, sig)
        return True, ""
    except PermissionError:
        pkexec = shutil.which("pkexec")
        if not pkexec:
            return False, "Permission denied."
        try:
            res = subprocess.run(
                [pkexec, "kill", f"-{int(sig)}", str(pid)],
                capture_output=True,
                text=True,
                timeout=30,
            )
            if res.returncode != 0:
                return False, res.stderr.strip() or "Authorization cancelled or failed."
            return True, ""
        except (OSError, subprocess.SubprocessError) as exc:
            return False, str(exc)
    except OSError as exc:
        return False, exc.strerror or str(exc)
