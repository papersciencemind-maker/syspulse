"""Optional per-process Network I/O collector using `nethogs -t -d 1`.

Requires `nethogs` installed and granted `cap_net_admin,cap_net_raw+ep` (configured
automatically by the .deb postinst script). Silently degrades to empty dict if
unavailable or unprivileged.
"""

from __future__ import annotations

import shutil
import subprocess
import threading
import time


def parse_nethogs_trace_line(line: str) -> tuple[int, float, float] | None:
    """Parse one line of `nethogs -t` output into (pid, rx_bps, tx_bps).

    Format example:
        /usr/bin/google-chrome/1234/1000\t12.34\t56.78
    Where col 2 is sent (KB/s) and col 3 is received (KB/s).
    """
    line = line.strip()
    if not line or line.startswith("Refreshing:") or line.startswith("Adding local address"):
        return None
    parts = line.split("\t")
    if len(parts) < 3:
        return None
    proc_field = parts[0].strip()
    # Extract PID from ".../pid/uid"
    tokens = proc_field.split("/")
    if len(tokens) < 2:
        return None
    pid_tok = tokens[-2]
    if not pid_tok.isdigit():
        return None
    pid = int(pid_tok)
    if pid <= 0:
        return None
    try:
        sent_kbps = float(parts[1].strip())
        recv_kbps = float(parts[2].strip())
    except ValueError:
        return None
    return pid, max(0.0, recv_kbps * 1024.0), max(0.0, sent_kbps * 1024.0)


class NetPerProcessCollector:
    """Streams `nethogs -t -d 1` in a daemon thread when enabled."""

    def __init__(self) -> None:
        self._nethogs = shutil.which("nethogs")
        self._lock = threading.Lock()
        self._latest: dict[int, tuple[float, float]] = {}
        self._enabled = False
        self._failed = False
        self._stop = threading.Event()
        self._thread: threading.Thread | None = None
        self._proc: subprocess.Popen[str] | None = None

    @property
    def available(self) -> bool:
        return bool(self._nethogs) and not self._failed

    def set_enabled(self, enabled: bool) -> None:
        if enabled == self._enabled:
            return
        self._enabled = enabled
        if enabled and self.available:
            self._start()
        else:
            self.stop()

    def get_rates(self) -> dict[int, tuple[float, float]]:
        with self._lock:
            return dict(self._latest)

    def _start(self) -> None:
        if not self._nethogs or self._failed:
            return
        if self._thread is not None and self._thread.is_alive():
            return
        self._stop.clear()
        self._thread = threading.Thread(target=self._run, name="mint-tm-nethogs", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        proc = self._proc
        if proc is not None:
            try:
                proc.terminate()
                proc.wait(timeout=1.5)
            except (OSError, subprocess.SubprocessError):
                try:
                    proc.kill()
                except OSError:
                    pass
            self._proc = None
        with self._lock:
            self._latest.clear()

    def _run(self) -> None:
        assert self._nethogs is not None
        try:
            proc = subprocess.Popen(
                [self._nethogs, "-t", "-d", "1"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                bufsize=1,
            )
            self._proc = proc
        except OSError:
            self._failed = True
            return

        batch: dict[int, tuple[float, float]] = {}
        try:
            assert proc.stdout is not None
            for line in proc.stdout:
                if self._stop.is_set():
                    break
                if line.startswith("Refreshing:"):
                    with self._lock:
                        self._latest = batch
                    batch = {}
                    continue
                parsed = parse_nethogs_trace_line(line)
                if parsed is not None:
                    pid, rx_bps, tx_bps = parsed
                    prev = batch.get(pid)
                    if prev:
                        batch[pid] = (prev[0] + rx_bps, prev[1] + tx_bps)
                    else:
                        batch[pid] = (rx_bps, tx_bps)
        except OSError:
            pass
        finally:
            rc = proc.poll()
            if rc not in (None, 0) and not self._stop.is_set():
                # Likely missing capabilities; disable silently so we don't respawn in a loop.
                self._failed = True
            time.sleep(0.05)
