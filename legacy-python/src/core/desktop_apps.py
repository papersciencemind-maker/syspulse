"""Lightweight XDG .desktop index for friendly app names and icons."""

from __future__ import annotations

import configparser
import os
import shlex
from dataclasses import dataclass
from pathlib import Path

SEARCH_DIRS = (
    Path.home() / ".local/share/applications",
    Path.home() / ".local/share/flatpak/exports/share/applications",
    Path("/var/lib/flatpak/exports/share/applications"),
    Path("/usr/local/share/applications"),
    Path("/usr/share/applications"),
)

IGNORE_EXECUTABLES = {
    "sh",
    "bash",
    "dash",
    "zsh",
    "env",
    "python",
    "python3",
    "node",
    "java",
    "bwrap",
    "flatpak",
    "xdg-open",
    "gtk-launch",
}


@dataclass(frozen=True)
class DesktopApp:
    name: str
    icon: str
    exec_name: str
    desktop_id: str


class DesktopAppIndex:
    """Indexes installed .desktop files once for fast O(1) process lookup."""

    def __init__(self) -> None:
        self._by_exec: dict[str, DesktopApp] = {}
        self._by_id: dict[str, DesktopApp] = {}
        self._scan()

    def _scan(self) -> None:
        for base in SEARCH_DIRS:
            if not base.is_dir():
                continue
            try:
                entries = list(base.glob("*.desktop"))
            except OSError:
                continue
            for path in entries:
                app = self._parse_desktop(path)
                if not app:
                    continue
                if app.exec_name and app.exec_name not in self._by_exec:
                    self._by_exec[app.exec_name] = app
                if app.desktop_id and app.desktop_id not in self._by_id:
                    self._by_id[app.desktop_id] = app

    @staticmethod
    def _parse_desktop(path: Path) -> DesktopApp | None:
        parser = configparser.ConfigParser(interpolation=None)
        try:
            parser.read(path, encoding="utf-8")
        except (configparser.Error, OSError, UnicodeDecodeError):
            return None
        if not parser.has_section("Desktop Entry"):
            return None
        entry = parser["Desktop Entry"]
        if entry.get("Type") != "Application":
            return None
        if entry.get("NoDisplay", "").lower() == "true":
            return None
        name = entry.get("Name", "").strip()
        if not name:
            return None
        icon = entry.get("Icon", "").strip() or "application-x-executable"
        exec_line = entry.get("Exec", "").strip()
        exec_name = _extract_exec_basename(exec_line)
        desktop_id = path.stem.lower()
        return DesktopApp(name=name, icon=icon, exec_name=exec_name, desktop_id=desktop_id)

    def match(self, name: str, exe: str = "", cmdline: str = "") -> DesktopApp | None:
        candidates: list[str] = []
        if exe:
            candidates.append(os.path.basename(exe).lower())
        if name:
            candidates.append(name.lower())

        # Detect Flatpak app ID in cmdline (e.g. "flatpak run org.mozilla.firefox")
        if "flatpak" in cmdline:
            for token in cmdline.split():
                if token.count(".") >= 2 and token.lower() in self._by_id:
                    return self._by_id[token.lower()]

        for cand in candidates:
            if not cand or cand in IGNORE_EXECUTABLES:
                continue
            if cand in self._by_exec:
                return self._by_exec[cand]
            if cand in self._by_id:
                return self._by_id[cand]
            # Strip common helper suffixes (e.g. "chrome-sandbox" or "code-insiders")
            base = cand.split("-")[0]
            if base and base not in IGNORE_EXECUTABLES and base in self._by_exec:
                return self._by_exec[base]
        return None


def _extract_exec_basename(exec_line: str) -> str:
    if not exec_line:
        return ""
    try:
        parts = shlex.split(exec_line)
    except ValueError:
        parts = exec_line.split()
    for token in parts:
        if "=" in token and not token.startswith(("/", ".")):
            # Skip env assignments like FOO=bar
            continue
        base = os.path.basename(token).lower()
        if base in ("env", "flatpak", "run"):
            continue
        return base
    return ""
