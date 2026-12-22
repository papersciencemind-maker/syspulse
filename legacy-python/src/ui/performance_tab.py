"""Performance tab with sidebar sparklines, CPU overall/per-core charts, and Memory view."""

from __future__ import annotations

import math

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402

from src.core.actions import format_bytes, format_rate, format_uptime
from src.models import DiskInfo, GpuInfo, NetInterfaceInfo, SystemSnapshot
from src.ui.charts import LineChart, MemoryBar

GPU_COLORS = ("#10b981", "#06b6d4", "#f59e0b", "#ec4899")
DISK_COLOR = "#f59e0b"
NET_RX_COLOR = "#0ea5e9"
NET_TX_COLOR = "#f43f5e"


class PerformanceTab(Gtk.Box):
    """Windows Task Manager-inspired Performance view (CPU, Memory, Disk, Network, Multi-GPU)."""

    def __init__(self, show_per_core: bool = True, paned_pos: int = 250) -> None:
        super().__init__(orientation=Gtk.Orientation.HORIZONTAL, spacing=0)
        self._show_per_core = show_per_core
        self._core_charts: list[LineChart] = []
        self._gpu_widgets: dict[str, dict] = {}
        self._disk_widgets: dict[str, dict] = {}
        self._net_widgets: dict[str, dict] = {}

        self.paned = Gtk.Paned(orientation=Gtk.Orientation.HORIZONTAL)
        self.paned.set_wide_handle(False)
        self.paned.set_position(max(180, min(420, paned_pos)))
        self.pack_start(self.paned, True, True, 0)

        self._build_sidebar()
        self._build_detail_stack()

    def get_paned_position(self) -> int:
        return int(self.paned.get_position())

    @staticmethod
    def _wrap_page(widget: Gtk.Widget) -> Gtk.ScrolledWindow:
        scroller = Gtk.ScrolledWindow()
        scroller.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        scroller.set_shadow_type(Gtk.ShadowType.NONE)
        scroller.add(widget)
        return scroller

    def _build_sidebar(self) -> None:
        self.sidebar = Gtk.ListBox()
        self.sidebar.set_selection_mode(Gtk.SelectionMode.BROWSE)
        self.sidebar.get_style_context().add_class("perf-sidebar")
        self.sidebar.connect("row-selected", self._on_sidebar_selected)

        # CPU row
        self.cpu_spark = LineChart(color="#1d8cf8", show_grid=False, min_height=36, compact=True)
        self.cpu_side_sub = Gtk.Label(label="0%")
        self.cpu_side_sub.set_xalign(0.0)
        self.cpu_side_sub.get_style_context().add_class("dim-label")
        cpu_row = self._make_sidebar_row("CPU", self.cpu_side_sub, self.cpu_spark, "cpu")
        self.sidebar.add(cpu_row)

        # Memory row
        self.mem_spark = LineChart(color="#8b5cf6", show_grid=False, min_height=36, compact=True)
        self.mem_side_sub = Gtk.Label(label="0 / 0 GB (0%)")
        self.mem_side_sub.set_xalign(0.0)
        self.mem_side_sub.get_style_context().add_class("dim-label")
        mem_row = self._make_sidebar_row("Memory", self.mem_side_sub, self.mem_spark, "memory")
        self.sidebar.add(mem_row)

        self.sidebar.select_row(cpu_row)

        sidebar_scroll = Gtk.ScrolledWindow()
        sidebar_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        sidebar_scroll.set_size_request(190, -1)
        sidebar_scroll.add(self.sidebar)

        self.paned.pack1(sidebar_scroll, resize=False, shrink=False)

    def _make_sidebar_row(
        self, title: str, subtitle_lbl: Gtk.Label, spark: LineChart, page_name: str
    ) -> Gtk.ListBoxRow:
        row = Gtk.ListBoxRow()
        row.page_name = page_name  # type: ignore[attr-defined]
        row.set_halign(Gtk.Align.FILL)

        box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        box.set_border_width(6)
        box.set_hexpand(True)
        box.set_halign(Gtk.Align.FILL)

        spark.set_size_request(64, 38)
        spark.set_hexpand(False)
        spark.set_vexpand(False)
        spark.set_valign(Gtk.Align.CENTER)
        box.pack_start(spark, False, False, 0)

        text_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        text_box.set_hexpand(True)
        text_box.set_halign(Gtk.Align.FILL)
        text_box.set_valign(Gtk.Align.CENTER)

        title_lbl = Gtk.Label()
        title_lbl.set_markup(f"<b>{title}</b>")
        title_lbl.set_xalign(0.0)
        title_lbl.set_ellipsize(3)
        text_box.pack_start(title_lbl, False, False, 0)

        subtitle_lbl.set_xalign(0.0)
        subtitle_lbl.set_ellipsize(3)
        text_box.pack_start(subtitle_lbl, False, False, 0)
        box.pack_start(text_box, True, True, 0)

        row.add(box)
        return row

    def _build_detail_stack(self) -> None:
        self.detail_stack = Gtk.Stack()
        self.detail_stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.detail_stack.set_transition_duration(120)
        self.detail_stack.set_hexpand(True)
        self.detail_stack.set_vexpand(True)

        self.detail_stack.add_named(self._wrap_page(self._build_cpu_page()), "cpu")
        self.detail_stack.add_named(self._wrap_page(self._build_memory_page()), "memory")
        self.paned.pack2(self.detail_stack, resize=True, shrink=False)

    def _build_cpu_page(self) -> Gtk.Widget:
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        box.set_border_width(14)

        header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        title = Gtk.Label()
        title.set_markup("<span size='x-large' weight='bold'>CPU</span>")
        title.set_xalign(0.0)
        header.pack_start(title, False, False, 0)

        self.cpu_model_label = Gtk.Label(label="")
        self.cpu_model_label.set_xalign(1.0)
        self.cpu_model_label.set_ellipsize(3)
        self.cpu_model_label.get_style_context().add_class("dim-label")
        header.pack_end(self.cpu_model_label, True, True, 0)
        box.pack_start(header, False, False, 0)

        # Toggle between overall graph and per-core grid
        mode_bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        sub_lbl = Gtk.Label(label="% Utilization (60 seconds)")
        sub_lbl.get_style_context().add_class("dim-label")
        mode_bar.pack_start(sub_lbl, False, False, 0)

        self.per_core_check = Gtk.CheckButton(label="Show logical processors")
        self.per_core_check.set_active(self._show_per_core)
        self.per_core_check.connect("toggled", self._on_per_core_toggled)
        mode_bar.pack_end(self.per_core_check, False, False, 0)
        box.pack_start(mode_bar, False, False, 0)

        self.cpu_chart_stack = Gtk.Stack()
        self.cpu_main_chart = LineChart(color="#1d8cf8", min_height=150, show_scale=True)
        self.cpu_chart_stack.add_named(self.cpu_main_chart, "overall")

        self.core_grid = Gtk.Grid(column_spacing=6, row_spacing=6)
        self.core_grid.set_column_homogeneous(True)
        self.core_grid.set_row_homogeneous(True)
        core_scroll = Gtk.ScrolledWindow()
        core_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        core_scroll.add(self.core_grid)
        self.cpu_chart_stack.add_named(core_scroll, "cores")

        box.pack_start(self.cpu_chart_stack, True, True, 0)

        # Stats grid
        stats = Gtk.Grid(column_spacing=10, row_spacing=10)
        stats.set_column_homogeneous(True)
        stats.set_margin_top(4)
        self.lbl_cpu_util = self._add_stat(stats, 0, 0, "Utilization", "0%")
        self.lbl_cpu_speed = self._add_stat(stats, 1, 0, "Speed", "0.00 GHz")
        self.lbl_cpu_cores = self._add_stat(stats, 2, 0, "Cores / Threads", "0 / 0")
        self.lbl_cpu_procs = self._add_stat(stats, 0, 1, "Processes", "0")
        self.lbl_cpu_threads = self._add_stat(stats, 1, 1, "Total Threads", "0")
        self.lbl_cpu_uptime = self._add_stat(stats, 2, 1, "Up time", "00:00:00")
        self.lbl_cpu_temp = self._add_stat(stats, 3, 1, "Temperature", "—")
        self.lbl_cpu_load = self._add_stat(stats, 3, 0, "Load avg (1/5/15m)", "0.00 / 0.00 / 0.00")
        box.pack_start(stats, False, False, 0)

        return box

    def _build_memory_page(self) -> Gtk.Widget:
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        box.set_border_width(14)

        header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        title = Gtk.Label()
        title.set_markup("<span size='x-large' weight='bold'>Memory</span>")
        title.set_xalign(0.0)
        header.pack_start(title, False, False, 0)

        self.mem_total_label = Gtk.Label(label="")
        self.mem_total_label.set_xalign(1.0)
        self.mem_total_label.get_style_context().add_class("dim-label")
        header.pack_end(self.mem_total_label, True, True, 0)
        box.pack_start(header, False, False, 0)

        sub_lbl = Gtk.Label(label="Memory usage (60 seconds)")
        sub_lbl.set_xalign(0.0)
        sub_lbl.get_style_context().add_class("dim-label")
        box.pack_start(sub_lbl, False, False, 0)

        self.mem_main_chart = LineChart(color="#8b5cf6", min_height=150, show_scale=True)
        box.pack_start(self.mem_main_chart, True, True, 0)

        self.mem_bar = MemoryBar()
        box.pack_start(self.mem_bar, False, False, 0)

        legend = Gtk.Label(label="■ Used   ■ Cached + Buffers   □ Available")
        legend.set_xalign(0.0)
        legend.get_style_context().add_class("dim-label")
        box.pack_start(legend, False, False, 0)

        stats = Gtk.Grid(column_spacing=10, row_spacing=10)
        stats.set_column_homogeneous(True)
        stats.set_margin_top(4)
        self.lbl_mem_used = self._add_stat(stats, 0, 0, "In use", "0 GB")
        self.lbl_mem_avail = self._add_stat(stats, 1, 0, "Available", "0 GB")
        self.lbl_mem_cached = self._add_stat(stats, 2, 0, "Cached", "0 GB")
        self.lbl_mem_buffers = self._add_stat(stats, 0, 1, "Buffers", "0 MB")
        self.lbl_mem_swap = self._add_stat(stats, 1, 1, "Swap used", "0 / 0 GB")
        box.pack_start(stats, False, False, 0)

        return box

    def _add_stat(self, grid: Gtk.Grid, col: int, row: int, title: str, value: str) -> Gtk.Label:
        cell = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        cell.get_style_context().add_class("stat-card")
        t = Gtk.Label(label=title)
        t.set_xalign(0.0)
        t.get_style_context().add_class("dim-label")
        v = Gtk.Label()
        v.set_markup(f"<span size='large' weight='bold'>{value}</span>")
        v.set_xalign(0.0)
        v.set_ellipsize(3)
        cell.pack_start(t, False, False, 0)
        cell.pack_start(v, False, False, 0)
        grid.attach(cell, col, row, 1, 1)
        return v

    def _ensure_core_charts(self, count: int) -> None:
        if len(self._core_charts) == count or count <= 0:
            return
        for child in self.core_grid.get_children():
            self.core_grid.remove(child)
        self._core_charts.clear()

        cols = max(2, math.ceil(math.sqrt(count)))
        for idx in range(count):
            chart = LineChart(color="#1d8cf8", label=f"CPU {idx}", compact=True, min_height=58)
            self._core_charts.append(chart)
            self.core_grid.attach(chart, idx % cols, idx // cols, 1, 1)
        self.core_grid.show_all()

    def _on_sidebar_selected(self, _lb: Gtk.ListBox, row: Gtk.ListBoxRow | None) -> None:
        if row is not None and hasattr(row, "page_name"):
            self.detail_stack.set_visible_child_name(row.page_name)

    def _on_per_core_toggled(self, btn: Gtk.CheckButton) -> None:
        self._show_per_core = btn.get_active()
        self.cpu_chart_stack.set_visible_child_name("cores" if self._show_per_core else "overall")

    def update_snapshot(self, snapshot: SystemSnapshot) -> None:
        cpu = snapshot.cpu
        mem = snapshot.memory

        # Sidebar sparklines
        self.cpu_spark.set_data(snapshot.cpu_history)
        ghz = cpu.freq_current_mhz / 1000.0
        self.cpu_side_sub.set_text(f"{cpu.total_percent:.0f}%  {ghz:.2f} GHz" if ghz > 0 else f"{cpu.total_percent:.0f}%")

        self.mem_spark.set_data(snapshot.mem_history)
        used_gb = mem.used_bytes / (1024 ** 3)
        total_gb = mem.total_bytes / (1024 ** 3)
        self.mem_side_sub.set_text(f"{used_gb:.1f}/{total_gb:.1f} GB ({mem.percent:.0f}%)")

        # CPU page
        self.cpu_model_label.set_text(cpu.model_name)
        self.cpu_main_chart.set_data(snapshot.cpu_history)
        self._ensure_core_charts(len(snapshot.per_core_history))
        for idx, hist in enumerate(snapshot.per_core_history):
            pct = cpu.per_core_percent[idx] if idx < len(cpu.per_core_percent) else 0.0
            self._core_charts[idx].set_data(hist, label=f"CPU {idx}  {pct:.0f}%")
        self.cpu_chart_stack.set_visible_child_name("cores" if self._show_per_core else "overall")

        self.lbl_cpu_util.set_markup(f"<span size='large' weight='bold'>{cpu.total_percent:.0f}%</span>")
        self.lbl_cpu_speed.set_markup(
            f"<span size='large' weight='bold'>{ghz:.2f} GHz</span>" if ghz > 0 else "<span size='large' weight='bold'>—</span>"
        )
        self.lbl_cpu_cores.set_markup(
            f"<span size='large' weight='bold'>{cpu.physical_cores} / {cpu.logical_cores}</span>"
        )
        self.lbl_cpu_procs.set_markup(f"<span size='large' weight='bold'>{cpu.total_processes}</span>")
        self.lbl_cpu_threads.set_markup(f"<span size='large' weight='bold'>{cpu.total_threads}</span>")
        self.lbl_cpu_uptime.set_markup(
            f"<span size='large' weight='bold'>{format_uptime(cpu.uptime_seconds)}</span>"
        )
        la1, la5, la15 = cpu.load_avg
        self.lbl_cpu_load.set_markup(
            f"<span size='large' weight='bold'>{la1:.2f} / {la5:.2f} / {la15:.2f}</span>"
        )
        cpu_temp = snapshot.sensors.cpu_temp_c
        temp_txt = f"{cpu_temp:.0f} °C" if cpu_temp is not None else "—"
        self.lbl_cpu_temp.set_markup(f"<span size='large' weight='bold'>{temp_txt}</span>")

        # Memory page
        self.mem_total_label.set_text(f"{total_gb:.1f} GB total")
        self.mem_main_chart.set_data(snapshot.mem_history)
        self.mem_bar.set_values(mem.used_bytes, mem.cached_bytes + mem.buffers_bytes, mem.total_bytes)

        self.lbl_mem_used.set_markup(
            f"<span size='large' weight='bold'>{format_bytes(mem.used_bytes)} ({mem.percent:.0f}%)</span>"
        )
        self.lbl_mem_avail.set_markup(f"<span size='large' weight='bold'>{format_bytes(mem.available_bytes)}</span>")
        self.lbl_mem_cached.set_markup(f"<span size='large' weight='bold'>{format_bytes(mem.cached_bytes)}</span>")
        self.lbl_mem_buffers.set_markup(f"<span size='large' weight='bold'>{format_bytes(mem.buffers_bytes)}</span>")
        self.lbl_mem_swap.set_markup(
            f"<span size='large' weight='bold'>{format_bytes(mem.swap_used_bytes)} / {format_bytes(mem.swap_total_bytes)}</span>"
        )

        # Disk pages
        for idx, disk in enumerate(snapshot.disks):
            hist = snapshot.disk_histories[idx] if idx < len(snapshot.disk_histories) else ()
            self._ensure_disk_entry(idx, disk)
            self._update_disk_entry(disk, hist)

        # Network pages
        for idx, net in enumerate(snapshot.networks):
            rxh = snapshot.net_rx_histories[idx] if idx < len(snapshot.net_rx_histories) else ()
            txh = snapshot.net_tx_histories[idx] if idx < len(snapshot.net_tx_histories) else ()
            self._ensure_net_entry(idx, net)
            self._update_net_entry(net, rxh, txh)

        # GPU pages (created dynamically on first discovery)
        for idx, gpu in enumerate(snapshot.gpus):
            hist = snapshot.gpu_histories[idx] if idx < len(snapshot.gpu_histories) else ()
            self._ensure_gpu_entry(idx, gpu)
            self._update_gpu_entry(gpu, hist)

    def _ensure_disk_entry(self, idx: int, disk: DiskInfo) -> None:
        if disk.name in self._disk_widgets:
            return
        page_name = f"disk:{disk.name}"
        spark = LineChart(color=DISK_COLOR, show_grid=False, min_height=40, compact=True)
        side_sub = Gtk.Label(label="0%")
        side_sub.set_xalign(0.0)
        side_sub.set_ellipsize(3)
        side_sub.get_style_context().add_class("dim-label")
        row = self._make_sidebar_row(f"Disk {idx} ({disk.name})", side_sub, spark, page_name)
        self.sidebar.add(row)
        row.show_all()

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        box.set_border_width(14)

        header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        title = Gtk.Label()
        title.set_markup(f"<span size='x-large' weight='bold'>Disk {idx} ({disk.name})</span>")
        title.set_xalign(0.0)
        header.pack_start(title, False, False, 0)
        model_lbl = Gtk.Label(label=disk.model)
        model_lbl.set_xalign(1.0)
        model_lbl.set_ellipsize(3)
        model_lbl.get_style_context().add_class("dim-label")
        header.pack_end(model_lbl, True, True, 0)
        box.pack_start(header, False, False, 0)

        sub_lbl = Gtk.Label(label="Active time % (60 seconds)")
        sub_lbl.set_xalign(0.0)
        sub_lbl.get_style_context().add_class("dim-label")
        box.pack_start(sub_lbl, False, False, 0)

        main_chart = LineChart(color=DISK_COLOR, min_height=150, show_scale=True)
        box.pack_start(main_chart, True, True, 0)

        stats = Gtk.Grid(column_spacing=10, row_spacing=10)
        stats.set_column_homogeneous(True)
        stats.set_margin_top(4)
        lbl_active = self._add_stat(stats, 0, 0, "Active time", "0%")
        lbl_read = self._add_stat(stats, 1, 0, "Read speed", "0 B/s")
        lbl_write = self._add_stat(stats, 2, 0, "Write speed", "0 B/s")
        lbl_size = self._add_stat(stats, 0, 1, "Capacity", format_bytes(disk.size_bytes))
        lbl_riops = self._add_stat(stats, 1, 1, "Read IOPS", "0")
        lbl_wiops = self._add_stat(stats, 2, 1, "Write IOPS", "0")
        box.pack_start(stats, False, False, 0)

        wrapped_disk = self._wrap_page(box)
        wrapped_disk.show_all()
        self.detail_stack.add_named(wrapped_disk, page_name)
        self._disk_widgets[disk.name] = {
            "spark": spark,
            "side_sub": side_sub,
            "main_chart": main_chart,
            "lbl_active": lbl_active,
            "lbl_read": lbl_read,
            "lbl_write": lbl_write,
            "lbl_size": lbl_size,
            "lbl_riops": lbl_riops,
            "lbl_wiops": lbl_wiops,
        }

    def _update_disk_entry(self, disk: DiskInfo, hist: tuple[float, ...]) -> None:
        w = self._disk_widgets[disk.name]
        w["spark"].set_data(hist)
        w["main_chart"].set_data(hist)
        w["side_sub"].set_text(f"{disk.active_percent:.0f}%  R:{format_rate(disk.read_bps)}")
        w["lbl_active"].set_markup(f"<span size='large' weight='bold'>{disk.active_percent:.0f}%</span>")
        w["lbl_read"].set_markup(f"<span size='large' weight='bold'>{format_rate(disk.read_bps)}</span>")
        w["lbl_write"].set_markup(f"<span size='large' weight='bold'>{format_rate(disk.write_bps)}</span>")
        w["lbl_size"].set_markup(f"<span size='large' weight='bold'>{format_bytes(disk.size_bytes)}</span>")
        w["lbl_riops"].set_markup(f"<span size='large' weight='bold'>{disk.read_iops:.0f}</span>")
        w["lbl_wiops"].set_markup(f"<span size='large' weight='bold'>{disk.write_iops:.0f}</span>")

    @staticmethod
    def _friendly_net_label(iface: str) -> str:
        if iface.startswith(("wl", "wlan")):
            return f"Wi-Fi ({iface})"
        if iface.startswith(("en", "eth")):
            return f"Ethernet ({iface})"
        return iface

    def _ensure_net_entry(self, idx: int, net: NetInterfaceInfo) -> None:
        if net.name in self._net_widgets:
            return
        page_name = f"net:{net.name}"
        friendly = self._friendly_net_label(net.name)
        spark = LineChart(color=NET_RX_COLOR, show_grid=False, min_height=38, compact=True)
        side_sub = Gtk.Label(label="0 B/s")
        side_sub.set_xalign(0.0)
        side_sub.set_ellipsize(3)
        side_sub.get_style_context().add_class("dim-label")
        row = self._make_sidebar_row(friendly, side_sub, spark, page_name)
        self.sidebar.add(row)
        row.show_all()

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        box.set_border_width(14)

        header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        title = Gtk.Label()
        title.set_markup(f"<span size='x-large' weight='bold'>{friendly}</span>")
        title.set_xalign(0.0)
        header.pack_start(title, False, False, 0)
        state_lbl = Gtk.Label(label="Up" if net.is_up else "Down")
        state_lbl.set_xalign(1.0)
        state_lbl.get_style_context().add_class("dim-label")
        header.pack_end(state_lbl, True, True, 0)
        box.pack_start(header, False, False, 0)

        lbl_r = Gtk.Label(label="Receive (download)")
        lbl_r.set_xalign(0.0)
        lbl_r.get_style_context().add_class("dim-label")
        box.pack_start(lbl_r, False, False, 0)
        rx_chart = LineChart(color=NET_RX_COLOR, min_height=96)
        box.pack_start(rx_chart, True, True, 0)

        lbl_t = Gtk.Label(label="Send (upload)")
        lbl_t.set_xalign(0.0)
        lbl_t.get_style_context().add_class("dim-label")
        box.pack_start(lbl_t, False, False, 0)
        tx_chart = LineChart(color=NET_TX_COLOR, min_height=96)
        box.pack_start(tx_chart, True, True, 0)

        stats = Gtk.Grid(column_spacing=10, row_spacing=10)
        stats.set_column_homogeneous(True)
        stats.set_margin_top(4)
        lbl_rx = self._add_stat(stats, 0, 0, "Receive", "0 B/s")
        lbl_tx = self._add_stat(stats, 1, 0, "Send", "0 B/s")
        lbl_ip = self._add_stat(stats, 2, 0, "IPv4", net.ipv4)
        lbl_speed = self._add_stat(stats, 0, 1, "Link speed", f"{net.speed_mbps} Mbps" if net.speed_mbps else "—")
        lbl_tot_rx = self._add_stat(stats, 1, 1, "Total received", format_bytes(net.total_rx_bytes))
        lbl_tot_tx = self._add_stat(stats, 2, 1, "Total sent", format_bytes(net.total_tx_bytes))
        box.pack_start(stats, False, False, 0)

        wrapped_net = self._wrap_page(box)
        wrapped_net.show_all()
        self.detail_stack.add_named(wrapped_net, page_name)
        self._net_widgets[net.name] = {
            "spark": spark,
            "side_sub": side_sub,
            "rx_chart": rx_chart,
            "tx_chart": tx_chart,
            "state_lbl": state_lbl,
            "lbl_rx": lbl_rx,
            "lbl_tx": lbl_tx,
            "lbl_ip": lbl_ip,
            "lbl_speed": lbl_speed,
            "lbl_tot_rx": lbl_tot_rx,
            "lbl_tot_tx": lbl_tot_tx,
        }

    @staticmethod
    def _normalize_rate_series(values: tuple[float, ...]) -> tuple[float, ...]:
        peak = max(values, default=0.0)
        scale = max(peak * 1.15, 1024.0)
        return tuple(min(100.0, (v / scale) * 100.0) for v in values)

    def _update_net_entry(
        self, net: NetInterfaceInfo, rxh: tuple[float, ...], txh: tuple[float, ...]
    ) -> None:
        w = self._net_widgets[net.name]
        rx_norm = self._normalize_rate_series(rxh)
        tx_norm = self._normalize_rate_series(txh)
        w["spark"].set_data(rx_norm)
        w["rx_chart"].set_data(rx_norm, label=f"Peak: {format_rate(max(rxh, default=0.0))}")
        w["tx_chart"].set_data(tx_norm, label=f"Peak: {format_rate(max(txh, default=0.0))}")
        w["side_sub"].set_text(f"↓{format_rate(net.rx_bps)} ↑{format_rate(net.tx_bps)}")
        w["state_lbl"].set_text("Up" if net.is_up else "Down")
        w["lbl_rx"].set_markup(f"<span size='large' weight='bold'>{format_rate(net.rx_bps)}</span>")
        w["lbl_tx"].set_markup(f"<span size='large' weight='bold'>{format_rate(net.tx_bps)}</span>")
        w["lbl_ip"].set_markup(f"<span size='large' weight='bold'>{net.ipv4}</span>")
        w["lbl_speed"].set_markup(
            f"<span size='large' weight='bold'>{net.speed_mbps} Mbps</span>" if net.speed_mbps else "<span size='large' weight='bold'>—</span>"
        )
        w["lbl_tot_rx"].set_markup(f"<span size='large' weight='bold'>{format_bytes(net.total_rx_bytes)}</span>")
        w["lbl_tot_tx"].set_markup(f"<span size='large' weight='bold'>{format_bytes(net.total_tx_bytes)}</span>")

    def _ensure_gpu_entry(self, idx: int, gpu: GpuInfo) -> None:
        if gpu.id in self._gpu_widgets:
            return
        color = GPU_COLORS[idx % len(GPU_COLORS)]
        page_name = f"gpu:{gpu.id}"

        spark = LineChart(color=color, show_grid=False, min_height=40, compact=True)
        side_sub = Gtk.Label(label="—")
        side_sub.set_xalign(0.0)
        side_sub.set_ellipsize(3)
        side_sub.get_style_context().add_class("dim-label")
        short_label = f"GPU {idx} · {gpu.short_name}" if gpu.short_name else f"GPU {idx}"
        row = self._make_sidebar_row(short_label, side_sub, spark, page_name)
        self.sidebar.add(row)
        row.show_all()

        # Detail page
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        box.set_border_width(14)

        header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        title = Gtk.Label()
        title.set_markup(f"<span size='x-large' weight='bold'>GPU {idx}</span>")
        title.set_xalign(0.0)
        header.pack_start(title, False, False, 0)

        name_lbl = Gtk.Label(label=gpu.name)
        name_lbl.set_xalign(1.0)
        name_lbl.set_ellipsize(3)
        name_lbl.get_style_context().add_class("dim-label")
        header.pack_end(name_lbl, True, True, 0)
        box.pack_start(header, False, False, 0)

        chart_title = (
            "Clock activity % (estimated, 60 seconds)"
            if gpu.util_is_estimated
            else "GPU Utilization (60 seconds)"
        )
        sub_lbl = Gtk.Label(label=chart_title)
        sub_lbl.set_xalign(0.0)
        sub_lbl.get_style_context().add_class("dim-label")
        box.pack_start(sub_lbl, False, False, 0)

        main_chart = LineChart(color=color, min_height=150, show_scale=True)
        box.pack_start(main_chart, True, True, 0)

        vram_bar: MemoryBar | None = None
        if gpu.memory_total_bytes and gpu.memory_total_bytes > 0:
            vram_bar = MemoryBar(color_used=color, color_cached=color)
            box.pack_start(vram_bar, False, False, 0)

        stats = Gtk.Grid(column_spacing=10, row_spacing=10)
        stats.set_column_homogeneous(True)
        stats.set_margin_top(4)
        lbl_util = self._add_stat(stats, 0, 0, "Utilization", "—")
        lbl_vram = self._add_stat(stats, 1, 0, "Dedicated VRAM", "—")
        lbl_temp = self._add_stat(stats, 2, 0, "Temperature", "—")
        lbl_power = self._add_stat(stats, 0, 1, "Power Draw", "—")
        lbl_clock = self._add_stat(stats, 1, 1, "Clock Speed", "—")
        lbl_driver = self._add_stat(stats, 2, 1, "Driver", gpu.driver or "—")
        box.pack_start(stats, False, False, 0)

        note_lbl = Gtk.Label(label=gpu.note)
        note_lbl.set_xalign(0.0)
        note_lbl.set_ellipsize(3)
        note_lbl.get_style_context().add_class("dim-label")
        box.pack_end(note_lbl, False, False, 0)

        wrapped_gpu = self._wrap_page(box)
        wrapped_gpu.show_all()
        self.detail_stack.add_named(wrapped_gpu, page_name)

        self._gpu_widgets[gpu.id] = {
            "spark": spark,
            "side_sub": side_sub,
            "name_lbl": name_lbl,
            "main_chart": main_chart,
            "vram_bar": vram_bar,
            "lbl_util": lbl_util,
            "lbl_vram": lbl_vram,
            "lbl_temp": lbl_temp,
            "lbl_power": lbl_power,
            "lbl_clock": lbl_clock,
            "lbl_driver": lbl_driver,
            "note_lbl": note_lbl,
        }

    def _update_gpu_entry(self, gpu: GpuInfo, hist: tuple[float, ...]) -> None:
        w = self._gpu_widgets[gpu.id]
        w["spark"].set_data(hist)
        w["main_chart"].set_data(hist)
        w["name_lbl"].set_text(gpu.name)

        if gpu.utilization_percent is not None:
            prefix = "~" if gpu.util_is_estimated else ""
            util_txt = f"{prefix}{gpu.utilization_percent:.0f}%"
        else:
            util_txt = "N/A"
        w["lbl_util"].set_markup(f"<span size='large' weight='bold'>{util_txt}</span>")

        if gpu.temperature_c is not None:
            temp_txt = f"{gpu.temperature_c:.0f} °C"
            w["side_sub"].set_text(f"{util_txt} ({temp_txt})")
        else:
            temp_txt = "—"
            if gpu.clock_mhz is not None:
                w["side_sub"].set_text(f"{util_txt} ({gpu.clock_mhz} MHz)")
            else:
                w["side_sub"].set_text(util_txt)
        w["lbl_temp"].set_markup(f"<span size='large' weight='bold'>{temp_txt}</span>")

        if gpu.memory_used_bytes is not None and gpu.memory_total_bytes:
            vram_txt = f"{format_bytes(gpu.memory_used_bytes)} / {format_bytes(gpu.memory_total_bytes)}"
            if w["vram_bar"] is not None:
                w["vram_bar"].set_values(gpu.memory_used_bytes, 0, gpu.memory_total_bytes)
        else:
            vram_txt = "Shared" if gpu.vendor == "intel" else "—"
        w["lbl_vram"].set_markup(f"<span size='large' weight='bold'>{vram_txt}</span>")

        power_txt = f"{gpu.power_watts:.1f} W" if gpu.power_watts is not None else "—"
        w["lbl_power"].set_markup(f"<span size='large' weight='bold'>{power_txt}</span>")

        if gpu.clock_mhz is not None and gpu.clock_max_mhz:
            clock_txt = f"{gpu.clock_mhz} / {gpu.clock_max_mhz} MHz"
        elif gpu.clock_mhz is not None:
            clock_txt = f"{gpu.clock_mhz} MHz"
        else:
            clock_txt = "—"
        w["lbl_clock"].set_markup(f"<span size='large' weight='bold'>{clock_txt}</span>")
        w["lbl_driver"].set_markup(f"<span size='large' weight='bold'>{gpu.driver or '—'}</span>")
        w["note_lbl"].set_text(gpu.note)
