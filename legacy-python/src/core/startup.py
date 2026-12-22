"""XDG Autostart (.desktop) reader and safe user-override toggle."""

from __future__ import annotations

import configparser
from pathlib import Path

from src.models import StartupEntry

USER_AUTOSTART_DIR = Path.home() / ".config/autostart"
SYSTEM_AUTOSTART_DIR = Path("/etc/xdg/autostart")


def parse_autostart_file(path: Path, scope: str) -> StartupEntry | None:
    """Parse a single XDG autostart .desktop file into StartupEntry."""
    parser = configparser.ConfigParser(interpolation=None)
    parser.optionxform = str  # preserve case
    try:
        parser.read(path, encoding="utf-8")
    except (configparser.Error, OSError, UnicodeDecodeError):
        return None
    if not parser.has_section("Desktop Entry"):
        return None
    entry = parser["Desktop Entry"]
    hidden = entry.get("Hidden", "false").strip().lower() == "true"
    gnome_enabled = entry.get("X-GNOME-Autostart-enabled", "true").strip().lower() != "false"
    enabled = (not hidden) and gnome_enabled
    name = entry.get("Name", "").strip() or path.stem
    command = entry.get("Exec", "").strip()
    comment = entry.get("Comment", "").strip()
    return StartupEntry(
        id=path.name,
        name=name,
        command=command,
        comment=comment,
        enabled=enabled,
        scope=scope,
        path=str(path),
    )


def list_startup_entries() -> list[StartupEntry]:
    """List merged user and system autostart entries (user overrides system)."""
    by_id: dict[str, StartupEntry] = {}
    if SYSTEM_AUTOSTART_DIR.is_dir():
        for p in sorted(SYSTEM_AUTOSTART_DIR.glob("*.desktop")):
            item = parse_autostart_file(p, "system")
            if item:
                by_id[item.id] = item
    if USER_AUTOSTART_DIR.is_dir():
        for p in sorted(USER_AUTOSTART_DIR.glob("*.desktop")):
            item = parse_autostart_file(p, "user")
            if item:
                by_id[item.id] = item
    return sorted(by_id.values(), key=lambda e: e.name.lower())


def set_startup_enabled(entry: StartupEntry, enabled: bool) -> tuple[bool, str]:
    """Enable/disable an autostart entry safely by writing only to ~/.config/autostart."""
    try:
        USER_AUTOSTART_DIR.mkdir(parents=True, exist_ok=True)
        src_path = Path(entry.path)
        dst_path = USER_AUTOSTART_DIR / entry.id

        parser = configparser.ConfigParser(interpolation=None)
        parser.optionxform = str
        if dst_path.is_file():
            parser.read(dst_path, encoding="utf-8")
        elif src_path.is_file():
            parser.read(src_path, encoding="utf-8")

        if not parser.has_section("Desktop Entry"):
            parser.add_section("Desktop Entry")

        parser["Desktop Entry"]["Hidden"] = "false" if enabled else "true"
        parser["Desktop Entry"]["X-GNOME-Autostart-enabled"] = "true" if enabled else "false"

        with dst_path.open("w", encoding="utf-8") as fh:
            parser.write(fh, space_around_delimiters=False)
        return True, ""
    except (configparser.Error, OSError) as exc:
        return False, str(exc)
