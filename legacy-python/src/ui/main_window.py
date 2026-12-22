"""Main GTK3 application window for Mint Task Manager."""

from __future__ import annotations

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

from src import APP_NAME, __version__
from src.config import AppConfig
from src.core.actions import format_uptime
from src.core.collector import SystemCollector
from src.models import SystemSnapshot
from src.ui.details_tab import DetailsTab
from src.ui.performance_tab import PerformanceTab
from src.ui.processes_tab import ProcessesTab
from src.ui.services_tab import ServicesTab
from src.ui.startup_tab import StartupTab
from src.ui.theme import apply_app_theme

REFRESH_CHOICES = (0.5, 1.0, 2.0, 5.0)


class MainWindow(Gtk.ApplicationWindow):
    """Top-level window hosting Processes and Performance tabs."""

    def __init__(self, app: Gtk.Application, config: AppConfig) -> None:
        super().__init__(application=app, title=APP_NAME)
        self.config = config
        self._last_snapshot: SystemSnapshot | None = None
        apply_app_theme()
        self.set_size_request(760, 480)
        self.set_default_size(config.window_width, config.window_height)
        self.set_icon_name("utilities-system-monitor")
        if config.window_maximized:
            self.maximize()

        self._build_header()
        self._build_body()
        self._build_status_bar()

        self.connect("key-press-event", self._on_key_press)
        self.connect("delete-event", self._on_delete_event)

        self.collector = SystemCollector(
            on_snapshot=self._schedule_snapshot_update,
            interval=config.refresh_interval,
            history_length=config.history_length,
            solaris_mode=config.cpu_solaris_mode,
        )
        self._sync_collector_mode()
        self.collector.start()

    def _build_header(self) -> None:
        header = Gtk.HeaderBar()
        header.set_show_close_button(True)
        header.set_title(APP_NAME)
        header.set_subtitle(f"v{__version__} (MVP)")

        self.stack = Gtk.Stack()
        self.stack.set_transition_type(Gtk.StackTransitionType.SLIDE_LEFT_RIGHT)
        self.stack.set_transition_duration(140)

        switcher = Gtk.StackSwitcher()
        switcher.get_style_context().add_class("tab-switcher")
        switcher.set_stack(self.stack)
        header.set_custom_title(switcher)

        # Pause/Resume toggle
        self.pause_btn = Gtk.ToggleButton()
        self.pause_btn.set_tooltip_text("Pause / Resume updates")
        self.pause_icon = Gtk.Image.new_from_icon_name("media-playback-pause-symbolic", Gtk.IconSize.BUTTON)
        self.pause_btn.add(self.pause_icon)
        self.pause_btn.connect("toggled", self._on_pause_toggled)
        header.pack_end(self.pause_btn)

        # Refresh interval selector
        self.rate_combo = Gtk.ComboBoxText()
        self.rate_combo.set_tooltip_text("Refresh interval")
        active_idx = 1
        for idx, sec in enumerate(REFRESH_CHOICES):
            self.rate_combo.append(str(sec), f"{sec:g}s")
            if abs(sec - self.config.refresh_interval) < 0.01:
                active_idx = idx
        self.rate_combo.set_active(active_idx)
        self.rate_combo.connect("changed", self._on_rate_changed)
        header.pack_end(self.rate_combo)

        self.set_titlebar(header)

    def _build_body(self) -> None:
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)

        self.processes_tab = ProcessesTab(
            group_by_app=self.config.group_by_app,
            on_group_toggled=self._on_group_toggled,
        )
        self.performance_tab = PerformanceTab(
            show_per_core=self.config.show_per_core,
            paned_pos=self.config.perf_paned_pos,
        )
        self.startup_tab = StartupTab()
        self.services_tab = ServicesTab()
        self.details_tab = DetailsTab()

        self.stack.add_titled(self.processes_tab, "processes", "Processes")
        self.stack.add_titled(self.performance_tab, "performance", "Performance")
        self.stack.add_titled(self.startup_tab, "startup", "Startup")
        self.stack.add_titled(self.services_tab, "services", "Services")
        self.stack.add_titled(self.details_tab, "details", "Details")

        if self.config.last_tab in ("processes", "performance", "startup", "services", "details"):
            self.stack.set_visible_child_name(self.config.last_tab)

        self.stack.connect("notify::visible-child-name", self._on_tab_changed)

        root.pack_start(self.stack, True, True, 0)
        self._root_box = root
        self.add(root)

    def _build_status_bar(self) -> None:
        sep = Gtk.Separator(orientation=Gtk.Orientation.HORIZONTAL)
        self._root_box.pack_start(sep, False, False, 0)

        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=18)
        bar.get_style_context().add_class("status-bar")

        self.status_cpu = Gtk.Label(label="CPU: —")
        self.status_mem = Gtk.Label(label="Memory: —")
        self.status_gpu = Gtk.Label(label="")
        self.status_gpu.set_ellipsize(3)
        self.status_battery = Gtk.Label(label="")
        self.status_procs = Gtk.Label(label="Processes: —")
        self.status_uptime = Gtk.Label(label="Up time: —")
        self.status_uptime.set_xalign(1.0)

        bar.pack_start(self.status_cpu, False, False, 0)
        bar.pack_start(self.status_mem, False, False, 0)
        bar.pack_start(self.status_gpu, True, True, 0)
        bar.pack_start(self.status_battery, False, False, 0)
        bar.pack_start(self.status_procs, False, False, 0)
        self.status_cpu.set_xalign(0.0)
        self.status_mem.set_xalign(0.0)
        self.status_gpu.set_xalign(0.0)
        self.status_battery.set_xalign(0.0)
        self.status_procs.set_xalign(0.0)
        bar.pack_end(self.status_uptime, False, False, 0)

        self._root_box.pack_start(bar, False, False, 0)

    def _sync_collector_mode(self) -> None:
        visible = self.stack.get_visible_child_name() or "processes"
        self.collector.set_need_process_gpu(visible in ("processes", "details"))

    def _on_tab_changed(self, *_args) -> None:
        if hasattr(self, "collector"):
            self._sync_collector_mode()
        if self._last_snapshot is not None:
            self._update_visible_tab(self._last_snapshot)

    def _update_visible_tab(self, snapshot: SystemSnapshot) -> None:
        visible = self.stack.get_visible_child_name() or "processes"
        if visible == "processes":
            self.processes_tab.update_snapshot(snapshot)
        elif visible == "performance":
            self.performance_tab.update_snapshot(snapshot)
        elif visible == "details":
            self.details_tab.update_snapshot(snapshot)

    def _schedule_snapshot_update(self, snapshot: SystemSnapshot) -> None:
        GLib.idle_add(self._apply_snapshot, snapshot)

    def _apply_snapshot(self, snapshot: SystemSnapshot) -> bool:
        self._last_snapshot = snapshot
        self._update_visible_tab(snapshot)

        s = snapshot.sensors
        cpu_temp_suffix = f" ({s.cpu_temp_c:.0f}°C)" if s.cpu_temp_c is not None else ""
        self.status_cpu.set_text(f"CPU: {snapshot.cpu.total_percent:.0f}%{cpu_temp_suffix}")
        self.status_mem.set_text(f"Memory: {snapshot.memory.percent:.0f}%")
        if snapshot.gpus:
            parts = []
            for g in snapshot.gpus:
                if g.utilization_percent is not None:
                    prefix = "~" if g.util_is_estimated else ""
                    parts.append(f"{g.short_name}: {prefix}{g.utilization_percent:.0f}%")
            self.status_gpu.set_text("  |  ".join(parts))
        else:
            self.status_gpu.set_text("")
        if s.battery_percent is not None:
            bat_str = f"Battery: {s.battery_percent}%"
            if s.battery_status:
                bat_str += f" ({s.battery_status})"
            self.status_battery.set_text(bat_str)
        else:
            self.status_battery.set_text("")
        self.status_procs.set_text(f"Processes: {snapshot.cpu.total_processes}")
        self.status_uptime.set_text(f"Up time: {format_uptime(snapshot.cpu.uptime_seconds)}")
        return False

    def _on_pause_toggled(self, btn: Gtk.ToggleButton) -> None:
        paused = btn.get_active()
        self.collector.set_paused(paused)
        icon_name = "media-playback-start-symbolic" if paused else "media-playback-pause-symbolic"
        self.pause_icon.set_from_icon_name(icon_name, Gtk.IconSize.BUTTON)

    def _on_rate_changed(self, combo: Gtk.ComboBoxText) -> None:
        active_id = combo.get_active_id()
        if not active_id:
            return
        try:
            interval = float(active_id)
        except ValueError:
            return
        self.config.refresh_interval = interval
        self.collector.set_interval(interval)

    def _on_group_toggled(self, enabled: bool) -> None:
        self.config.group_by_app = enabled

    def _on_key_press(self, _widget: Gtk.Widget, event: Gdk.EventKey) -> bool:
        ctrl = bool(event.state & Gdk.ModifierType.CONTROL_MASK)
        if ctrl and event.keyval in (Gdk.KEY_f, Gdk.KEY_F):
            self.stack.set_visible_child_name("processes")
            self.processes_tab.focus_search()
            return True
        if ctrl and event.keyval in (Gdk.KEY_q, Gdk.KEY_Q):
            self.close()
            return True
        if event.keyval == Gdk.KEY_Delete and self.stack.get_visible_child_name() == "processes":
            # Avoid triggering End Task while typing inside the search entry.
            focus = self.get_focus()
            if not isinstance(focus, Gtk.Editable):
                self.processes_tab.kill_selected(force=False)
                return True
        return False

    def _on_delete_event(self, *_args) -> bool:
        self.config.window_maximized = bool(self.is_maximized())
        if not self.config.window_maximized:
            w, h = self.get_size()
            self.config.window_width = w
            self.config.window_height = h
        self.config.perf_paned_pos = self.performance_tab.get_paned_position()
        self.config.last_tab = self.stack.get_visible_child_name() or "processes"
        self.config.show_per_core = self.performance_tab.per_core_check.get_active()
        self.config.save()
        self.collector.stop()
        return False


class TaskManagerApp(Gtk.Application):
    def __init__(self) -> None:
        super().__init__(application_id="org.mint.TaskManager")
        self._window: MainWindow | None = None

    def do_activate(self) -> None:
        if self._window is None:
            config = AppConfig.load()
            self._window = MainWindow(self, config)
        self._window.show_all()
        self._window.present()


def run_app() -> int:
    app = TaskManagerApp()
    return app.run(None)
