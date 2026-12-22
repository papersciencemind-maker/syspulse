"""Processes tab with grouped Apps view, search, sorting, and in-place updates."""

from __future__ import annotations

from collections import defaultdict
from typing import Callable

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GObject, Gtk  # noqa: E402

from src.core.actions import format_bytes, format_rate, send_signal_to_pids
from src.models import ProcessInfo, SystemSnapshot

# TreeStore columns
COL_KEY = 0        # str: unique key ("group:..." or "pid:123")
COL_ICON = 1       # str: icon name
COL_NAME = 2       # str: display name
COL_PID_TEXT = 3   # str: PID or "(N)" for groups
COL_USER = 4       # str
COL_CPU_VAL = 5    # float (for sorting)
COL_CPU_TXT = 6    # str
COL_MEM_VAL = 7    # int64 bytes (for sorting)
COL_MEM_TXT = 8    # str
COL_IO_VAL = 9     # float total B/s (for sorting)
COL_IO_TXT = 10    # str
COL_NET_VAL = 11   # float total net B/s (for sorting)
COL_NET_TXT = 12   # str
COL_GPU_VAL = 13   # float GPU % (for sorting)
COL_GPU_TXT = 14   # str
COL_STATUS = 15    # str
COL_PIDS_CSV = 16  # str: comma-separated PIDs represented by this row
COL_IS_GROUP = 17  # bool


class ProcessesTab(Gtk.Box):
    """Task Manager-style Processes tab with optional App grouping."""

    def __init__(
        self,
        group_by_app: bool = True,
        on_group_toggled: Callable[[bool], None] | None = None,
    ) -> None:
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        self.set_border_width(8)
        self._group_by_app = group_by_app
        self._on_group_toggled = on_group_toggled
        self._filter_text = ""
        self._last_snapshot: SystemSnapshot | None = None
        self._proc_by_pid: dict[int, ProcessInfo] = {}
        self._row_iters: dict[str, Gtk.TreeIter] = {}
        self._icon_theme = Gtk.IconTheme.get_default()
        self._icon_cache: dict[str, str] = {}
        self._sort_col = COL_CPU_VAL
        self._sort_order = Gtk.SortType.DESCENDING

        self._build_toolbar()
        self._build_tree()
        self._build_action_bar()

    def _build_toolbar(self) -> None:
        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)

        self.search_entry = Gtk.SearchEntry()
        self.search_entry.set_placeholder_text("Search processes or PID (Ctrl+F)")
        self.search_entry.set_width_chars(22)
        self.search_entry.set_max_width_chars(38)
        self.search_entry.connect("search-changed", self._on_search_changed)
        bar.pack_start(self.search_entry, True, True, 0)

        self.group_check = Gtk.CheckButton(label="Group by App")
        self.group_check.set_active(self._group_by_app)
        self.group_check.connect("toggled", self._on_group_check_toggled)
        bar.pack_start(self.group_check, False, False, 4)

        self.count_label = Gtk.Label(label="0 processes")
        self.count_label.get_style_context().add_class("dim-label")
        bar.pack_end(self.count_label, False, False, 0)

        self.pack_start(bar, False, False, 0)

    def _build_tree(self) -> None:
        self.store = Gtk.TreeStore(
            str,    # COL_KEY
            str,    # COL_ICON
            str,    # COL_NAME
            str,    # COL_PID_TEXT
            str,    # COL_USER
            float,  # COL_CPU_VAL
            str,    # COL_CPU_TXT
            GObject.TYPE_INT64,  # COL_MEM_VAL (avoid 32-bit overflow for >2GB RAM)
            str,    # COL_MEM_TXT
            float,  # COL_IO_VAL
            str,    # COL_IO_TXT
            float,  # COL_NET_VAL
            str,    # COL_NET_TXT
            float,  # COL_GPU_VAL
            str,    # COL_GPU_TXT
            str,    # COL_STATUS
            str,    # COL_PIDS_CSV
            bool,   # COL_IS_GROUP
        )
        self.store.set_sort_column_id(COL_CPU_VAL, Gtk.SortType.DESCENDING)

        self.tree = Gtk.TreeView(model=self.store)
        self.tree.set_headers_visible(True)
        self.tree.set_enable_search(False)
        self.tree.set_search_column(COL_NAME)
        self.tree.set_rules_hint(False)
        self.tree.connect("button-press-event", self._on_button_press)

        selection = self.tree.get_selection()
        selection.set_mode(Gtk.SelectionMode.SINGLE)
        selection.connect("changed", self._on_selection_changed)

        # Name column (icon + text)
        col_name = Gtk.TreeViewColumn("Name")
        col_name.set_resizable(True)
        col_name.set_expand(True)
        col_name.set_min_width(220)
        col_name.set_sort_column_id(COL_NAME)

        icon_renderer = Gtk.CellRendererPixbuf()
        icon_renderer.set_property("stock-size", Gtk.IconSize.MENU)
        col_name.pack_start(icon_renderer, False)
        col_name.add_attribute(icon_renderer, "icon-name", COL_ICON)

        text_renderer = Gtk.CellRendererText()
        text_renderer.set_property("ellipsize", 3)  # Pango.EllipsizeMode.END
        col_name.pack_start(text_renderer, True)
        col_name.add_attribute(text_renderer, "text", COL_NAME)
        self.tree.append_column(col_name)

        self._add_text_col("PID", COL_PID_TEXT, COL_PID_TEXT, 72, 1.0)
        self._add_text_col("User", COL_USER, COL_USER, 88, 0.0)
        self._add_text_col("CPU", COL_CPU_TXT, COL_CPU_VAL, 78, 1.0)
        self._add_text_col("Memory", COL_MEM_TXT, COL_MEM_VAL, 96, 1.0)
        self._add_text_col("Disk I/O", COL_IO_TXT, COL_IO_VAL, 96, 1.0)
        self._add_text_col("Network", COL_NET_TXT, COL_NET_VAL, 96, 1.0)
        self._add_text_col("GPU", COL_GPU_TXT, COL_GPU_VAL, 92, 1.0)
        self._add_text_col("Status", COL_STATUS, COL_STATUS, 78, 0.0)

        scroller = Gtk.ScrolledWindow()
        scroller.set_policy(Gtk.PolicyType.AUTOMATIC, Gtk.PolicyType.AUTOMATIC)
        scroller.set_shadow_type(Gtk.ShadowType.IN)
        scroller.add(self.tree)
        self.pack_start(scroller, True, True, 0)

    def _add_text_col(
        self, title: str, text_col: int, sort_col: int, width: int, xalign: float
    ) -> None:
        renderer = Gtk.CellRendererText()
        renderer.set_property("xalign", xalign)
        col = Gtk.TreeViewColumn(title, renderer, text=text_col)
        col.set_resizable(True)
        col.set_min_width(width)
        col.set_sort_column_id(sort_col)
        col.set_alignment(xalign)
        self.tree.append_column(col)

    def _build_action_bar(self) -> None:
        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.feedback_label = Gtk.Label(label="")
        self.feedback_label.set_xalign(0.0)
        self.feedback_label.get_style_context().add_class("dim-label")
        bar.pack_start(self.feedback_label, True, True, 0)

        self.props_btn = Gtk.Button(label="Properties")
        self.props_btn.set_sensitive(False)
        self.props_btn.connect("clicked", lambda *_: self.show_selected_properties())
        bar.pack_end(self.props_btn, False, False, 0)

        self.end_task_btn = Gtk.Button(label="End Task")
        self.end_task_btn.set_sensitive(False)
        self.end_task_btn.get_style_context().add_class("destructive-action")
        self.end_task_btn.connect("clicked", lambda *_: self.kill_selected(force=False))
        bar.pack_end(self.end_task_btn, False, False, 0)

        self.pack_start(bar, False, False, 0)

    def _resolve_icon(self, icon_name: str) -> str:
        if icon_name in self._icon_cache:
            return self._icon_cache[icon_name]
        resolved = "application-x-executable"
        if icon_name and self._icon_theme and self._icon_theme.has_icon(icon_name):
            resolved = icon_name
        self._icon_cache[icon_name] = resolved
        return resolved

    def focus_search(self) -> None:
        self.search_entry.grab_focus()

    def _on_search_changed(self, entry: Gtk.SearchEntry) -> None:
        self._filter_text = entry.get_text().strip().lower()
        if self._last_snapshot is not None:
            self.update_snapshot(self._last_snapshot)

    def _on_group_check_toggled(self, btn: Gtk.CheckButton) -> None:
        self._group_by_app = btn.get_active()
        self.store.clear()
        self._row_iters.clear()
        if self._on_group_toggled:
            self._on_group_toggled(self._group_by_app)
        if self._last_snapshot is not None:
            self.update_snapshot(self._last_snapshot)

    def _on_selection_changed(self, selection: Gtk.TreeSelection) -> None:
        model, tree_iter = selection.get_selected()
        has_sel = tree_iter is not None
        self.end_task_btn.set_sensitive(has_sel)
        if has_sel:
            is_group = bool(model.get_value(tree_iter, COL_IS_GROUP))
            self.props_btn.set_sensitive(not is_group)
        else:
            self.props_btn.set_sensitive(False)

    def _get_selected_row(self) -> tuple[str, list[int], bool] | None:
        model, tree_iter = self.tree.get_selection().get_selected()
        if tree_iter is None:
            return None
        name = str(model.get_value(tree_iter, COL_NAME))
        csv_pids = str(model.get_value(tree_iter, COL_PIDS_CSV))
        pids = [int(x) for x in csv_pids.split(",") if x.isdigit()]
        is_group = bool(model.get_value(tree_iter, COL_IS_GROUP))
        return name, pids, is_group

    def kill_selected(self, force: bool = False) -> None:
        selected = self._get_selected_row()
        if not selected:
            return
        name, pids, is_group = selected
        action_word = "Force Kill" if force else "End Task"

        if is_group and len(pids) > 1:
            dialog = Gtk.MessageDialog(
                transient_for=self.get_toplevel() if isinstance(self.get_toplevel(), Gtk.Window) else None,
                flags=0,
                message_type=Gtk.MessageType.WARNING,
                buttons=Gtk.ButtonsType.YES_NO,
                text=f"{action_word} all {len(pids)} processes in '{name}'?",
            )
            dialog.format_secondary_text("Unsaved work in this application may be lost.")
            resp = dialog.run()
            dialog.destroy()
            if resp != Gtk.ResponseType.YES:
                return

        ok, msg = send_signal_to_pids(pids, force=force)
        if ok:
            self.feedback_label.set_text(f"Sent {action_word} to {name} ({len(pids)} PID).")
        else:
            self.feedback_label.set_text(f"Failed: {msg}")

    def show_selected_properties(self) -> None:
        selected = self._get_selected_row()
        if not selected:
            return
        _, pids, is_group = selected
        if is_group or not pids:
            return
        proc = self._proc_by_pid.get(pids[0])
        if not proc:
            return

        parent = self.get_toplevel() if isinstance(self.get_toplevel(), Gtk.Window) else None
        dialog = Gtk.Dialog(
            title=f"Properties — {proc.display_name}",
            transient_for=parent,
            flags=Gtk.DialogFlags.MODAL,
        )
        dialog.add_button("Close", Gtk.ResponseType.CLOSE)
        dialog.set_default_size(500, 320)

        grid = Gtk.Grid(column_spacing=14, row_spacing=6)
        grid.set_border_width(14)

        rows = [
            ("Name", proc.display_name),
            ("App Group", proc.group_name),
            ("PID", str(proc.pid)),
            ("Parent PID", str(proc.ppid)),
            ("User", proc.user),
            ("Status", proc.status),
            ("CPU %", f"{proc.cpu_percent:.1f}%"),
            ("Memory (RSS)", f"{format_bytes(proc.memory_bytes)} ({proc.memory_percent:.1f}%)"),
            ("Threads", str(proc.num_threads)),
            ("Disk Read", format_rate(proc.read_bps)),
            ("Disk Write", format_rate(proc.write_bps)),
            (
                "GPU",
                f"{proc.gpu_percent:.0f}% ({proc.gpu_name})"
                if proc.gpu_percent is not None
                else "—",
            ),
            (
                "GPU Memory",
                format_bytes(proc.gpu_mem_bytes) if proc.gpu_mem_bytes is not None else "—",
            ),
            ("Command Line", proc.cmdline or "(empty)"),
        ]
        for idx, (label_text, value_text) in enumerate(rows):
            lbl = Gtk.Label(label=f"{label_text}:")
            lbl.set_xalign(1.0)
            lbl.get_style_context().add_class("dim-label")
            val = Gtk.Label(label=value_text)
            val.set_xalign(0.0)
            val.set_selectable(True)
            val.set_line_wrap(True)
            val.set_max_width_chars(48)
            grid.attach(lbl, 0, idx, 1, 1)
            grid.attach(val, 1, idx, 1, 1)

        content = dialog.get_content_area()
        content.add(grid)
        dialog.show_all()
        dialog.run()
        dialog.destroy()

    def _on_button_press(self, tree: Gtk.TreeView, event: Gdk.EventButton) -> bool:
        if event.type == Gdk.EventType.BUTTON_PRESS and event.button == 3:
            path_info = tree.get_path_at_pos(int(event.x), int(event.y))
            if path_info is not None:
                path = path_info[0]
                tree.get_selection().select_path(path)
                menu = Gtk.Menu()

                end_item = Gtk.MenuItem(label="End Task (SIGTERM)")
                end_item.connect("activate", lambda *_: self.kill_selected(force=False))
                menu.append(end_item)

                kill_item = Gtk.MenuItem(label="Force Kill (SIGKILL)")
                kill_item.connect("activate", lambda *_: self.kill_selected(force=True))
                menu.append(kill_item)

                selected = self._get_selected_row()
                if selected and not selected[2]:
                    menu.append(Gtk.SeparatorMenuItem())
                    props_item = Gtk.MenuItem(label="Properties…")
                    props_item.connect("activate", lambda *_: self.show_selected_properties())
                    menu.append(props_item)

                menu.show_all()
                menu.popup_at_pointer(event)
                return True
        return False

    def _matches_filter(self, p: ProcessInfo) -> bool:
        if not self._filter_text:
            return True
        q = self._filter_text
        return (
            q in p.name.lower()
            or q in p.group_name.lower()
            or q in str(p.pid)
            or q in p.user.lower()
            or q in p.cmdline.lower()
        )

    def _upsert_row(self, key: str, parent_iter: Gtk.TreeIter | None, values: tuple) -> Gtk.TreeIter:
        existing = self._row_iters.get(key)
        if existing is not None and self.store.iter_is_valid(existing):
            for col_idx, val in enumerate(values):
                self.store.set_value(existing, col_idx, val)
            return existing
        new_iter = self.store.append(parent_iter, list(values))
        self._row_iters[key] = new_iter
        return new_iter

    def update_snapshot(self, snapshot: SystemSnapshot) -> None:
        self._last_snapshot = snapshot
        self._proc_by_pid = {p.pid: p for p in snapshot.processes}
        filtered = [p for p in snapshot.processes if self._matches_filter(p)]

        self.count_label.set_text(
            f"{len(filtered)} / {len(snapshot.processes)} processes"
            if self._filter_text
            else f"{len(snapshot.processes)} processes"
        )

        # Temporarily detach sort during batch updates only if store is empty.
        active_keys: set[str] = set()

        if self._group_by_app:
            groups: dict[str, list[ProcessInfo]] = defaultdict(list)
            for p in filtered:
                groups[p.group_key].append(p)

            for gkey, members in groups.items():
                first = members[0]
                if len(members) == 1:
                    p = first
                    row_key = f"pid:{p.pid}"
                    active_keys.add(row_key)
                    self._upsert_row(row_key, None, self._proc_values(row_key, p))
                else:
                    group_row_key = f"grp:{gkey}"
                    active_keys.add(group_row_key)
                    total_cpu = sum(m.cpu_percent for m in members)
                    total_mem = sum(m.memory_bytes for m in members)
                    io_known = [m for m in members if m.read_bps is not None or m.write_bps is not None]
                    if io_known:
                        total_io = sum((m.read_bps or 0.0) + (m.write_bps or 0.0) for m in io_known)
                        io_txt = format_rate(total_io)
                    else:
                        total_io = -1.0
                        io_txt = "—"
                    pids_csv = ",".join(str(m.pid) for m in members)
                    users = {m.user for m in members}
                    user_txt = next(iter(users)) if len(users) == 1 else "multiple"
                    net_members = [m for m in members if m.net_rx_bps is not None or m.net_tx_bps is not None]
                    if net_members:
                        total_net = sum((m.net_rx_bps or 0.0) + (m.net_tx_bps or 0.0) for m in net_members)
                        net_txt = format_rate(total_net)
                    else:
                        total_net = -1.0
                        net_txt = "—"
                    gpu_members = [m for m in members if m.gpu_percent is not None]
                    if gpu_members:
                        total_gpu = min(100.0, sum(m.gpu_percent or 0.0 for m in gpu_members))
                        total_vram = sum(m.gpu_mem_bytes or 0 for m in gpu_members)
                        gpu_txt = f"{total_gpu:.0f}% ({format_bytes(total_vram)})" if total_vram > 0 else f"{total_gpu:.0f}%"
                    else:
                        total_gpu = -1.0
                        gpu_txt = "—"
                    grp_vals = (
                        group_row_key,
                        self._resolve_icon(first.icon_name),
                        f"{first.group_name} ({len(members)})",
                        f"{len(members)} proc",
                        user_txt,
                        total_cpu,
                        f"{total_cpu:.1f}%",
                        total_mem,
                        format_bytes(total_mem),
                        total_io,
                        io_txt,
                        total_net,
                        net_txt,
                        total_gpu,
                        gpu_txt,
                        "running" if any(m.status == "running" for m in members) else "sleeping",
                        pids_csv,
                        True,
                    )
                    parent_iter = self._upsert_row(group_row_key, None, grp_vals)
                    for m in members:
                        child_key = f"child:{gkey}:{m.pid}"
                        active_keys.add(child_key)
                        self._upsert_row(child_key, parent_iter, self._proc_values(child_key, m))
        else:
            for p in filtered:
                row_key = f"pid:{p.pid}"
                active_keys.add(row_key)
                self._upsert_row(row_key, None, self._proc_values(row_key, p))

        # Remove stale rows (children first, then parents).
        stale = [k for k in self._row_iters if k not in active_keys]
        stale.sort(key=lambda k: (0 if k.startswith("child:") else 1))
        for k in stale:
            it = self._row_iters.pop(k, None)
            if it is not None and self.store.iter_is_valid(it):
                self.store.remove(it)

    def _proc_values(self, row_key: str, p: ProcessInfo) -> tuple:
        if p.read_bps is not None or p.write_bps is not None:
            io_val = (p.read_bps or 0.0) + (p.write_bps or 0.0)
            io_txt = format_rate(io_val)
        else:
            io_val = -1.0
            io_txt = "—"
        if p.net_rx_bps is not None or p.net_tx_bps is not None:
            net_val = (p.net_rx_bps or 0.0) + (p.net_tx_bps or 0.0)
            net_txt = format_rate(net_val)
        else:
            net_val = -1.0
            net_txt = "—"
        if p.gpu_percent is not None:
            gpu_val = p.gpu_percent
            if p.gpu_mem_bytes and p.gpu_mem_bytes > 0:
                gpu_txt = f"{p.gpu_percent:.0f}% ({format_bytes(p.gpu_mem_bytes)})"
            else:
                gpu_txt = f"{p.gpu_percent:.0f}%"
        else:
            gpu_val = -1.0
            gpu_txt = "—"
        return (
            row_key,
            self._resolve_icon(p.icon_name),
            p.display_name,
            str(p.pid),
            p.user,
            p.cpu_percent,
            f"{p.cpu_percent:.1f}%",
            p.memory_bytes,
            format_bytes(p.memory_bytes),
            io_val,
            io_txt,
            net_val,
            net_txt,
            gpu_val,
            gpu_txt,
            p.status,
            str(p.pid),
            False,
        )
