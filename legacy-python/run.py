#!/usr/bin/env python3
"""Entry point for Mint Task Manager (experimental MVP)."""

import sys
from pathlib import Path

# Ensure the project root is importable regardless of current working directory.
ROOT = Path(__file__).resolve().parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from src.ui.main_window import run_app


if __name__ == "__main__":
    raise SystemExit(run_app())
