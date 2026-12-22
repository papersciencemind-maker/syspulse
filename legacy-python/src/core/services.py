"""systemd service listing, control (with pkexec for system units), and journal logs."""

from __future__ import annotations

import shutil
import subprocess

from src.models import ServiceInfo


def list_services(scope: str = "system") -> tuple[list[ServiceInfo], str]:
    """Return (services, error_message) from systemctl."""
    systemctl = shutil.which("systemctl")
    if not systemctl:
        return [], "systemctl not found."
    cmd = [systemctl]
    if scope == "user":
        cmd.append("--user")
    cmd.extend(["list-units", "--type=service", "--all", "--no-pager", "--no-legend", "--plain"])
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=5.0)
        if res.returncode != 0 and not res.stdout.strip():
            return [], res.stderr.strip() or "Failed to query systemctl."
    except (OSError, subprocess.SubprocessError) as exc:
        return [], str(exc)

    services: list[ServiceInfo] = []
    for line in res.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        parts = line.split(None, 4)
        if len(parts) < 4:
            continue
        unit, load, active, sub = parts[:4]
        desc = parts[4] if len(parts) > 4 else ""
        services.append(
            ServiceInfo(
                unit=unit,
                load=load,
                active=active,
                sub=sub,
                description=desc,
                scope=scope,
            )
        )
    return services, ""


def control_service(unit: str, action: str, scope: str = "system") -> tuple[bool, str]:
    """Run start/stop/restart on a systemd service."""
    if action not in ("start", "stop", "restart"):
        return False, f"Unsupported action: {action}"
    systemctl = shutil.which("systemctl")
    if not systemctl:
        return False, "systemctl not found."
    if scope == "user":
        cmd = [systemctl, "--user", action, unit]
    else:
        pkexec = shutil.which("pkexec")
        cmd = [pkexec, systemctl, action, unit] if pkexec else [systemctl, action, unit]
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=30.0)
        if res.returncode != 0:
            return False, res.stderr.strip() or f"{action} failed."
        return True, ""
    except (OSError, subprocess.SubprocessError) as exc:
        return False, str(exc)


def get_service_logs(unit: str, scope: str = "system", lines: int = 25) -> str:
    """Return recent journalctl lines for the given service."""
    journalctl = shutil.which("journalctl")
    if not journalctl:
        return "journalctl not found."
    cmd = [journalctl]
    if scope == "user":
        cmd.append("--user")
    cmd.extend(["-u", unit, "-n", str(lines), "--no-pager"])
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=5.0)
        return res.stdout.strip() or res.stderr.strip() or "(no log entries)"
    except (OSError, subprocess.SubprocessError) as exc:
        return str(exc)
