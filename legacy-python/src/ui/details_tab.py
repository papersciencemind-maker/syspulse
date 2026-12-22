"""Details tab: flat power-user table with renice, pause/resume, and full command lines."""

from __future__ import annotations

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GObject, Gtk  # noqa: E402

from src.core.actions import format_bytes, send_signal_to_pids, set_process_nice, signal_pause_resume
from src.models import ProcessInfo, SystemSnapshot

COL_PID = 0
COL_PPID = 1
COL_NAME = 2
COL_USER = 3
COL_NICE = 4
COL_CPU_VAL = 5
COL_CPU_TXT = 6
COL_RSS_VAL = 7
COL_RSS_TXT = 8
COL_VMS_VAL = 9
COL_VMS_TXT = 10
COL_THREADS = 11
COL_GPU_VAL = 12
COL_GPU_TXT = 13
COL_STATUS = 14
COL_CMD = 15


class DetailsTab(Gtk.Box):
    """Flat process view for power users."""

    def __init__(self) -> None:
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        self.set_border_width(8)
        self._row_iters: dict[int, Gtk.TreeIter] = {}
        self._proc_by_pid: dict[int, ProcessInfo] = {}
        self._last_snapshot: SystemSnapshot | None = None
        self._tree_mode = False

        self._build_toolbar()
        self._build_table()
        self._build_actions()

    def _build_toolbar(self) -> None:
        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.search_entry = Gtk.SearchEntry()
        self.search_entry.set_placeholder_text("Filter by PID, name, user, or command…")
        self.search_entry.set_width_chars(22)
        self.search_entry.set_max_width_chars(40)
        self.search_entry.connect("search-changed", self._on_search_changed)
        bar.pack_start(self.search_entry, True, True, 0)

        self.tree_check = Gtk.CheckButton(label="Tree View")
        self.tree_check.set_active(False)
        self.tree_check.connect("toggled", self._on_tree_toggled)
        bar.pack_start(self.tree_check, False, False, 4)

        self.count_label = Gtk.Label(label="0 processes")
        self.count_label.get_style_context().add_class("dim-label")
        bar.pack_end(self.count_label, False, False, 0)

        self.pack_start(bar, False, False, 0)

    def _build_table(self) -> None:
        self.store = Gtk.TreeStore(
            int,                 # COL_PID
            int,                 # COL_PPID
            str,                 # COL_NAME
            str,                 # COL_USER
            int,                 # COL_NICE
            float,               # COL_CPU_VAL
            str,                 # COL_CPU_TXT
            GObject.TYPE_INT64,  # COL_RSS_VAL
            str,                 # COL_RSS_TXT
            GObject.TYPE_INT64,  # COL_VMS_VAL
            str,                 # COL_VMS_TXT
            int,                 # COL_THREADS
            float,               # COL_GPU_VAL
            str,                 # COL_GPU_TXT
            str,                 # COL_STATUS
            str,                 # COL_CMD
        )
        self.store.set_sort_column_id(COL_PID, Gtk.SortType.ASCENDING)

        self.tree = Gtk.TreeView(model=self.store)
        self.tree.set_headers_visible(True)
        self.tree.get_selection().connect("changed", self._on_selection_changed)

        self._add_col("PID", COL_PID, COL_PID, 68, 1.0)
        self._add_col("PPID", COL_PPID, COL_PPID, 68, 1.0)
        self._add_col("Name", COL_NAME, COL_NAME, 150, 0.0)
        self._add_col("User", COL_USER, COL_USER, 84, 0.0)
        self._add_col("Nice", COL_NICE, COL_NICE, 54, 1.0)
        self._add_col("CPU", COL_CPU_TXT, COL_CPU_VAL, 72, 1.0)
        self._add_col("RSS", COL_RSS_TXT, COL_RSS_VAL, 86, 1.0)
        self._add_col("VMS", COL_VMS_TXT, COL_VMS_VAL, 86, 1.0)
        self._add_col("Threads", COL_THREADS, COL_THREADS, 68, 1.0)
        self._add_col("GPU", COL_GPU_TXT, COL_GPU_VAL, 84, 1.0)
        self._add_col("Status", COL_STATUS, COL_STATUS, 78, 0.0)
        self._add_col("Command Line", COL_CMD, COL_CMD, 260, 0.0, expand=True)

        scroller = Gtk.ScrolledWindow()
        scroller.set_policy(Gtk.PolicyType.AUTOMATIC, Gtk.PolicyType.AUTOMATIC)
        scroller.set_shadow_type(Gtk.ShadowType.IN)
        scroller.add(self.tree)
        self.pack_start(scroller, True, True, 0)

    def _add_col(
        self, title: str, text_col: int, sort_col: int, width: int, xalign: float, expand: bool = False
    ) -> None:
        r = Gtk.CellRendererText()
        r.set_property("xalign", xalign)
        r.set_property("ellipsize", 3)
        c = Gtk.TreeViewColumn(title, r, text=text_col)
        c.set_resizable(True)
        c.set_min_width(width)
        c.set_expand(expand)
        c.set_alignment(xalign)
        c.set_sort_column_id(sort_col)
        self.tree.append_column(c)

    def _build_actions(self) -> None:
        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.feedback_label = Gtk.Label(label="")
        self.feedback_label.set_xalign(0.0)
        self.feedback_label.get_style_context().add_class("dim-label")
        bar.pack_start(self.feedback_label, True, True, 0)

        self.btn_copy = Gtk.Button(label="Copy Cmd")
        self.btn_pause = Gtk.Button(label="Pause")
        self.btn_resume = Gtk.Button(label="Resume")
        self.btn_nice = Gtk.Button(label="Renice…")
        self.btn_kill = Gtk.Button(label="End Task")
        self.btn_kill.get_style_context().add_class("destructive-action")

        self.btn_copy.connect("clicked", lambda *_: self._copy_cmd())
        self.btn_pause.connect("clicked", lambda *_: self._pause_resume(True))
        self.btn_resume.connect("clicked", lambda *_: self._pause_resume(False))
        self.btn_nice.connect("clicked", lambda *_: self._renice_dialog())
        self.btn_kill.connect("clicked", lambda *_: self._kill_selected())

        for btn in (self.btn_copy, self.btn_pause, self.btn_resume, self.btn_nice, self.btn_kill):
            btn.set_sensitive(False)
            bar.pack_end(btn, False, False, 0)

        self.pack_start(bar, False, False, 0)

    def _on_tree_toggled(self, btn: Gtk.CheckButton) -> None:
        self._tree_mode = btn.get_active()
        self.store.clear()
        self._row_iters.clear()
        if self._last_snapshot is not None:
            self.update_snapshot(self._last_snapshot)
            if self._tree_mode:
                self.tree.expand_all()

    def _on_search_changed(self, _entry: Gtk.SearchEntry) -> None:
        if self._last_snapshot is not None:
            self.update_snapshot(self._last_snapshot)

    def _on_selection_changed(self, selection: Gtk.TreeSelection) -> None:
        _, it = selection.get_selected()
        enabled = it is not None
        for btn in (self.btn_copy, self.btn_pause, self.btn_resume, self.btn_nice, self.btn_kill):
            btn.set_sensitive(enabled)

    def _selected_pid(self) -> int | None:
        model, it = self.tree.get_selection().get_selected()
        if it is None:
            return None
        return int(model.get_value(it, COL_PID))

    def _copy_cmd(self) -> None:
        pid = self._selected_pid()
        if pid is None or pid not in self._proc_by_pid:
            return
        cmd = self._proc_by_pid[pid].cmdline or self._proc_by_pid[pid].display_name
        clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
        clipboard.set_text(cmd, -1)
        self.feedback_label.set_text(f"Copied command line for PID {pid}.")

    def _pause_resume(self, pause: bool) -> None:
        pid = self._selected_pid()
        if pid is None:
            return
        ok, msg = signal_pause_resume(pid, pause=pause)
        verb = "Paused" if pause else "Resumed"
        self.feedback_label.set_text(f"{verb} PID {pid}." if ok else f"Failed: {msg}")

    def _kill_selected(self) -> None:
        pid = self._selected_pid()
        if pid is None:
            return
        ok, msg = send_signal_to_pids([pid], force=False)
        self.feedback_label.set_text(f"Sent SIGTERM to PID {pid}." if ok else f"Failed: {msg}")

    def _renice_dialog(self) -> None:
        pid = self._selected_pid()
        if pid is None or pid not in self._proc_by_pid:
            return
        proc = self._proc_by_pid[pid]
        parent = self.get_toplevel() if isinstance(self.get_toplevel(), Gtk.Window) else None
        dialog = Gtk.Dialog(title=f"Renice PID {pid}", transient_for=parent, flags=Gtk.DialogFlags.MODAL)
        dialog.add_button("Cancel", Gtk.ResponseType.CANCEL)
        dialog.add_button("Apply", Gtk.ResponseType.OK)

        box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        box.set_border_width(14)
        box.pack_start(Gtk.Label(label="Priority (-20 highest … 19 lowest):"), False, False, 0)
        spin = Gtk.SpinButton.new_with_range(-20, 19, 1)
        spin.set_value(proc.nice)
        box.pack_start(spin, False, False, 0)
        dialog.get_content_area().add(box)
        dialog.show_all()

        if dialog.run() == Gtk.ResponseType.OK:
            val = int(spin.get_value())
            ok, msg = set_process_nice(pid, val)
            self.feedback_label.set_text(f"Set PID {pid} nice={val}." if ok else f"Failed: {msg}")
        dialog.destroy()

    def update_snapshot(self, snapshot: SystemSnapshot) -> None:
        self._last_snapshot = snapshot
        self._proc_by_pid = {p.pid: p for p in snapshot.processes}
        q = self.search_entry.get_text().strip().lower()

        filtered = [
            p
            for p in snapshot.processes
            if not q
            or (
                q in str(p.pid)
                or q in p.name.lower()
                or q in p.user.lower()
                or q in p.cmdline.lower()
            )
        ]

        if self._tree_mode and not q:
            self._update_tree(filtered)
        else:
            self._update_flat(filtered)

        shown = len(filtered)
        self.count_label.set_text(
            f"{shown} / {len(snapshot.processes)} processes" if q else f"{len(snapshot.processes)} processes"
        )

    @staticmethod
    def _row_values(p: ProcessInfo) -> list:
        gpu_val = p.gpu_percent if p.gpu_percent is not None else -1.0
        gpu_txt = f"{p.gpu_percent:.0f}%" if p.gpu_percent is not None else "—"
        return [
            p.pid,
            p.ppid,
            p.display_name,
            p.user,
            p.nice,
            p.cpu_percent,
            f"{p.cpu_percent:.1f}%",
            p.memory_bytes,
            format_bytes(p.memory_bytes),
            p.vms_bytes,
            format_bytes(p.vms_bytes),
            p.num_threads,
            gpu_val,
            gpu_txt,
            p.status,
            p.cmdline,
        ]

    def _update_flat(self, procs: list[ProcessInfo]) -> None:
        active_pids: set[int] = set()
        for p in procs:
            active_pids.add(p.pid)
            vals = self._row_values(p)
            it = self._row_iters.get(p.pid)
            if it is not None and self.store.iter_is_valid(it):
                for idx, v in enumerate(vals):
                    self.store.set_value(it, idx, v)
            else:
                self._row_iters[p.pid] = self.store.append(None, vals)
        for pid in [k for k in self._row_iters if k not in active_pids]:
            it = self._row_iters.pop(pid, None)
            if it is not None and self.store.iter_is_valid(it):
                self.store.remove(it)

    def _update_tree(self, procs: list[ProcessInfo]) -> None:
        # Rebuild tree cleanly when structure changes; update in-place otherwise.
        by_pid = {p.pid: p for p in procs}
        children: dict[int, list[ProcessInfo]] = {}
        roots: list[ProcessInfo] = []
        for p in procs:
            if p.ppid in by_pid and p.ppid != p.pid:
                children.setdefault(p.ppid, []).append(p)
            else:
                roots.append(p)

        new_pids = set(by_pid.keys())
        if new_pids == set(self._row_iters.keys()) and self._row_iters:
            for p in procs:
                it = self._row_iters.get(p.pid)
                if it is not None and self.store.iter_is_valid(it):
                    vals = self._row_values(p)
                    for idx, v in enumerate(vals):
                        self.store.set_value(it, idx, v)
            return

        self.store.clear()
        self._row_iters.clear()
        visited: set[int] = set()

        def _insert(proc: ProcessInfo, parent_iter: Gtk.TreeIter | None) -> None:
            if proc.pid in visited:
                return
            visited.add(proc.pid)
            it = self.store.append(parent_iter, self._row_values(proc))
            self._row_iters[proc.pid] = it
            for child in sorted(children.get(proc.pid, ()), key=lambda x: x.pid):
                _insert(child, it)

        for r in sorted(roots, key=lambda x: x.pid):
            _insert(r, None)
