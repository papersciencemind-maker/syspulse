"""User configuration management stored in ~/.config/mint-task-manager/config.json."""

from __future__ import annotations

import json
from dataclasses import asdict, dataclass
from pathlib import Path

CONFIG_DIR = Path.home() / ".config" / "mint-task-manager"
CONFIG_FILE = CONFIG_DIR / "config.json"


@dataclass
class AppConfig:
    refresh_interval: float = 1.0
    history_length: int = 60
    window_width: int = 1120
    window_height: int = 700
    window_maximized: bool = False
    perf_paned_pos: int = 250
    last_tab: str = "processes"
    group_by_app: bool = True
    show_per_core: bool = True
    cpu_solaris_mode: bool = True  # True: 0-100% total CPU (Windows style); False: Irix mode

    def save(self) -> None:
        try:
            CONFIG_DIR.mkdir(parents=True, exist_ok=True)
            CONFIG_FILE.write_text(json.dumps(asdict(self), indent=2), encoding="utf-8")
        except OSError:
            pass

    @classmethod
    def load(cls) -> "AppConfig":
        if not CONFIG_FILE.exists():
            return cls()
        try:
            data = json.loads(CONFIG_FILE.read_text(encoding="utf-8"))
            valid = {k: v for k, v in data.items() if k in cls.__dataclass_fields__}
            cfg = cls(**valid)
            # Clamp values to safe ranges
            if cfg.refresh_interval not in (0.5, 1.0, 2.0, 5.0):
                cfg.refresh_interval = 1.0
            cfg.history_length = max(30, min(300, int(cfg.history_length)))
            cfg.window_width = max(760, int(cfg.window_width))
            cfg.window_height = max(480, int(cfg.window_height))
            cfg.perf_paned_pos = max(180, min(420, int(cfg.perf_paned_pos)))
            return cfg
        except (OSError, ValueError, TypeError):
            return cls()
