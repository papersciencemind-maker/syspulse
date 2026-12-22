"""Lightweight Cairo chart widgets styled like modern Task Manager."""

from __future__ import annotations

import math
from typing import Sequence

import cairo
import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402


def _hex_to_rgb(color: str) -> tuple[float, float, float]:
    c = color.lstrip("#")
    return (int(c[0:2], 16) / 255.0, int(c[2:4], 16) / 255.0, int(c[4:6], 16) / 255.0)


def _is_dark_theme(widget: Gtk.Widget) -> bool:
    ctx = widget.get_style_context()
    fg = ctx.get_color(Gtk.StateFlags.NORMAL)
    luminance = 0.299 * fg.red + 0.587 * fg.green + 0.114 * fg.blue
    return luminance > 0.5


def _rounded_rect(cr: cairo.Context, x: float, y: float, w: float, h: float, r: float) -> None:
    r = max(0.0, min(r, w / 2.0, h / 2.0))
    cr.new_sub_path()
    cr.arc(x + w - r, y + r, r, -math.pi / 2.0, 0.0)
    cr.arc(x + w - r, y + h - r, r, 0.0, math.pi / 2.0)
    cr.arc(x + r, y + h - r, r, math.pi / 2.0, math.pi)
    cr.arc(x + r, y + r, r, math.pi, 3.0 * math.pi / 2.0)
    cr.close_path()


class LineChart(Gtk.DrawingArea):
    """Real-time percentage area/line chart (0–100%) with rounded frame and gradient fill."""

    def __init__(
        self,
        color: str = "#1d8cf8",
        label: str = "",
        show_grid: bool = True,
        min_height: int = 160,
        compact: bool = False,
        show_scale: bool = False,
    ) -> None:
        super().__init__()
        self._rgb = _hex_to_rgb(color)
        self._label = label
        self._show_grid = show_grid
        self._compact = compact
        self._show_scale = show_scale and not compact
        self._values: tuple[float, ...] = ()
        self.set_size_request(-1 if not compact else 64, min_height)
        self.set_hexpand(not compact)
        self.set_vexpand(not compact)
        self.connect("draw", self._on_draw)

    def set_data(self, values: Sequence[float], label: str | None = None) -> None:
        new_vals = tuple(values)
        if new_vals == self._values and (label is None or label == self._label):
            return
        self._values = new_vals
        if label is not None:
            self._label = label
        if self.get_mapped():
            self.queue_draw()

    def _on_draw(self, widget: Gtk.Widget, cr: cairo.Context) -> bool:
        alloc = widget.get_allocation()
        w, h = float(alloc.width), float(alloc.height)
        if w < 10 or h < 10:
            return False

        dark = _is_dark_theme(widget)
        r, g, b = self._rgb
        radius = 4.0 if self._compact else 8.0

        # Clip inside rounded rectangle
        cr.save()
        _rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, radius)
        cr.clip()

        # Subtle background surface
        if dark:
            cr.set_source_rgba(0.11, 0.12, 0.14, 0.92)
        else:
            cr.set_source_rgba(0.99, 0.995, 1.0, 1.0)
        cr.rectangle(0, 0, w, h)
        cr.fill()

        # Soft dashed grid lines
        if self._show_grid:
            cr.set_line_width(1.0)
            cr.set_dash([3.0, 3.0])
            grid_rgba = (1.0, 1.0, 1.0, 0.08) if dark else (0.0, 0.0, 0.0, 0.06)
            cr.set_source_rgba(*grid_rgba)
            rows = 4
            cols = 6
            for i in range(1, rows):
                y = round(h * (i / rows)) + 0.5
                cr.move_to(0, y)
                cr.line_to(w, y)
            for j in range(1, cols):
                x = round(w * (j / cols)) + 0.5
                cr.move_to(x, 0)
                cr.line_to(x, h)
            cr.stroke()
            cr.set_dash([])

        # Series line + vertical gradient fill
        vals = self._values
        if len(vals) >= 2:
            n = len(vals)
            pad_top = 4.0 if not self._compact else 2.5
            pad_bot = 1.5
            usable_h = max(1.0, h - pad_top - pad_bot)
            step_x = w / (n - 1)
            pts = [
                (i * step_x, pad_top + (1.0 - max(0.0, min(100.0, v)) / 100.0) * usable_h)
                for i, v in enumerate(vals)
            ]

            grad = cairo.LinearGradient(0, pad_top, 0, h)
            grad.add_color_stop_rgba(0.0, r, g, b, 0.30 if not self._compact else 0.28)
            grad.add_color_stop_rgba(1.0, r, g, b, 0.04)

            cr.move_to(0, h)
            for x, y in pts:
                cr.line_to(x, y)
            cr.line_to(w, h)
            cr.close_path()
            cr.set_source(grad)
            cr.fill()

            cr.move_to(pts[0][0], pts[0][1])
            for x, y in pts[1:]:
                cr.line_to(x, y)
            cr.set_source_rgba(r, g, b, 0.96)
            cr.set_line_width(1.9 if not self._compact else 1.25)
            cr.set_line_join(cairo.LINE_JOIN_ROUND)
            cr.set_line_cap(cairo.LINE_CAP_ROUND)
            cr.stroke()

        # Optional corner label
        if self._label:
            cr.select_font_face("Sans", cairo.FONT_SLANT_NORMAL, cairo.FONT_WEIGHT_NORMAL)
            cr.set_font_size(9.5 if self._compact else 10.5)
            if dark:
                cr.set_source_rgba(0.92, 0.94, 0.97, 0.80)
            else:
                cr.set_source_rgba(0.18, 0.20, 0.25, 0.78)
            cr.move_to(7, 14)
            cr.show_text(self._label)

        # Optional Y-axis percentage labels (100% / 50%)
        if self._show_scale and w >= 160 and h >= 70:
            cr.select_font_face("Sans", cairo.FONT_SLANT_NORMAL, cairo.FONT_WEIGHT_NORMAL)
            cr.set_font_size(9.5)
            if dark:
                cr.set_source_rgba(0.9, 0.92, 0.95, 0.45)
            else:
                cr.set_source_rgba(0.2, 0.22, 0.28, 0.42)
            cr.move_to(w - 36, 13)
            cr.show_text("100%")
            cr.move_to(w - 30, h * 0.5 - 3)
            cr.show_text("50%")

        cr.restore()

        # Crisp rounded border
        _rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, radius)
        border_alpha = 0.55 if self._compact else 0.42
        cr.set_source_rgba(r, g, b, border_alpha)
        cr.set_line_width(1.0)
        cr.stroke()
        return False


class MemoryBar(Gtk.DrawingArea):
    """Rounded stacked bar showing Used / Cached+Buffers / Available RAM."""

    def __init__(self, color_used: str = "#8b5cf6", color_cached: str = "#c4b5fd") -> None:
        super().__init__()
        self._rgb_used = _hex_to_rgb(color_used)
        self._rgb_cached = _hex_to_rgb(color_cached)
        self._used = 0.0
        self._cached = 0.0
        self._total = 1.0
        self.set_size_request(-1, 18)
        self.set_hexpand(True)
        self.connect("draw", self._on_draw)

    def set_values(self, used: float, cached_plus_buffers: float, total: float) -> None:
        self._used = max(0.0, used)
        self._cached = max(0.0, cached_plus_buffers)
        self._total = max(1.0, total)
        if self.get_mapped():
            self.queue_draw()

    def _on_draw(self, widget: Gtk.Widget, cr: cairo.Context) -> bool:
        alloc = widget.get_allocation()
        w, h = float(alloc.width), float(alloc.height)
        dark = _is_dark_theme(widget)

        cr.save()
        _rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 6.0)
        cr.clip()

        if dark:
            cr.set_source_rgba(0.16, 0.17, 0.20, 1.0)
        else:
            cr.set_source_rgba(0.91, 0.92, 0.95, 1.0)
        cr.rectangle(0, 0, w, h)
        cr.fill()

        used_w = min(w, (self._used / self._total) * w)
        cached_w = min(max(0.0, w - used_w), (self._cached / self._total) * w)

        cr.set_source_rgba(*self._rgb_used, 0.92)
        cr.rectangle(0, 0, used_w, h)
        cr.fill()

        cr.set_source_rgba(*self._rgb_cached, 0.65)
        cr.rectangle(used_w, 0, cached_w, h)
        cr.fill()
        cr.restore()

        _rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 6.0)
        cr.set_source_rgba(*self._rgb_used, 0.45)
        cr.set_line_width(1.0)
        cr.stroke()
        return False
