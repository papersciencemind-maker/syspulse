"""Clean, theme-adaptive GTK3 CSS polish for Mint Task Manager."""

from __future__ import annotations

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, Gtk  # noqa: E402

APP_CSS = b"""
.perf-sidebar {
    background-color: transparent;
    padding: 6px;
}

.perf-sidebar row {
    border-radius: 8px;
    margin: 2px 4px;
    padding: 2px 4px;
    transition: background-color 120ms ease;
}

.perf-sidebar row:hover {
    background-color: alpha(@theme_fg_color, 0.06);
}

.perf-sidebar row:selected {
    background-color: alpha(#1d8cf8, 0.16);
    color: @theme_fg_color;
}

.perf-sidebar row:selected label {
    color: @theme_fg_color;
}

.stat-card {
    background-color: alpha(@theme_fg_color, 0.035);
    border: 1px solid alpha(@theme_fg_color, 0.08);
    border-radius: 8px;
    padding: 8px 12px;
}

.status-bar {
    padding: 4px 12px;
    font-size: 92%;
}

.tab-switcher button {
    font-weight: 500;
}
"""


def apply_app_theme() -> None:
    """Install lightweight CSS tweaks without overriding Linux Mint's light/dark theme."""
    provider = Gtk.CssProvider()
    provider.load_from_data(APP_CSS)
    screen = Gdk.Screen.get_default()
    if screen is not None:
        Gtk.StyleContext.add_provider_for_screen(
            screen,
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION,
        )
