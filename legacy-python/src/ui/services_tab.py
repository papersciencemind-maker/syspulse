"""Services tab for listing, filtering, controlling, and viewing logs of systemd services."""

from __future__ import annotations

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402

from src.core.services import control_service, get_service_logs, list_services
from src.models import ServiceInfo

COL_UNIT = 0
COL_ACTIVE = 1
COL_SUB = 2
COL_LOAD = 3
COL_DESC = 4


class ServicesTab(Gtk.Box):
    """systemd service manager (system & user units)."""

    def __init__(self) -> None:
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        self.set_border_width(8)
        self._services: list[ServiceInfo] = []
        self._scope = "system"

        self._build_toolbar()
        self._build_table()
        self._build_actions()
        self.refresh()

    def _build_toolbar(self) -> None:
        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)

        self.search_entry = Gtk.SearchEntry()
        self.search_entry.set_placeholder_text("Search services…")
        self.search_entry.set_width_chars(18)
        self.search_entry.set_max_width_chars(34)
        self.search_entry.connect("search-changed", lambda *_: self._populate())
        bar.pack_start(self.search_entry, True, True, 0)

        self.scope_combo = Gtk.ComboBoxText()
        self.scope_combo.append("system", "System")
        self.scope_combo.append("user", "User")
        self.scope_combo.set_active_id("system")
        self.scope_combo.connect("changed", self._on_scope_changed)
        bar.pack_start(self.scope_combo, False, False, 0)

        self.state_combo = Gtk.ComboBoxText()
        for sid, label in (("all", "All"), ("active", "Active"), ("inactive", "Inactive"), ("failed", "Failed")):
            self.state_combo.append(sid, label)
        self.state_combo.set_active_id("all")
        self.state_combo.connect("changed", lambda *_: self._populate())
        bar.pack_start(self.state_combo, False, False, 0)

        refresh_btn = Gtk.Button(label="Refresh")
        refresh_btn.connect("clicked", lambda *_: self.refresh())
        bar.pack_end(refresh_btn, False, False, 0)

        self.pack_start(bar, False, False, 0)

    def _build_table(self) -> None:
        self.store = Gtk.ListStore(str, str, str, str, str)
        self.tree = Gtk.TreeView(model=self.store)
        self.tree.set_headers_visible(True)
        self.tree.get_selection().connect("changed", self._on_selection_changed)

        self._add_text_col("Unit", COL_UNIT, 240, False)
        self._add_text_col("Active", COL_ACTIVE, 84, False)
        self._add_text_col("Sub", COL_SUB, 90, False)
        self._add_text_col("Load", COL_LOAD, 80, False)
        self._add_text_col("Description", COL_DESC, 260, True)

        scroller = Gtk.ScrolledWindow()
        scroller.set_policy(Gtk.PolicyType.AUTOMATIC, Gtk.PolicyType.AUTOMATIC)
        scroller.set_shadow_type(Gtk.ShadowType.IN)
        scroller.add(self.tree)
        self.pack_start(scroller, True, True, 0)

    def _add_text_col(self, title: str, col_idx: int, min_width: int, expand: bool) -> None:
        r = Gtk.CellRendererText()
        r.set_property("ellipsize", 3)
        c = Gtk.TreeViewColumn(title, r, text=col_idx)
        c.set_resizable(True)
        c.set_expand(expand)
        c.set_min_width(min_width)
        c.set_sort_column_id(col_idx)
        self.tree.append_column(c)

    def _build_actions(self) -> None:
        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.status_label = Gtk.Label(label="")
        self.status_label.set_xalign(0.0)
        self.status_label.get_style_context().add_class("dim-label")
        bar.pack_start(self.status_label, True, True, 0)

        self.btn_logs = Gtk.Button(label="Logs…")
        self.btn_start = Gtk.Button(label="Start")
        self.btn_stop = Gtk.Button(label="Stop")
        self.btn_restart = Gtk.Button(label="Restart")

        self.btn_logs.connect("clicked", lambda *_: self._show_logs())
        self.btn_start.connect("clicked", lambda *_: self._run_action("start"))
        self.btn_stop.connect("clicked", lambda *_: self._run_action("stop"))
        self.btn_restart.connect("clicked", lambda *_: self._run_action("restart"))

        for btn in (self.btn_logs, self.btn_start, self.btn_stop, self.btn_restart):
            btn.set_sensitive(False)
            bar.pack_end(btn, False, False, 0)

        self.pack_start(bar, False, False, 0)

    def _on_scope_changed(self, combo: Gtk.ComboBoxText) -> None:
        self._scope = combo.get_active_id() or "system"
        self.refresh()

    def _on_selection_changed(self, selection: Gtk.TreeSelection) -> None:
        _, it = selection.get_selected()
        enabled = it is not None
        for btn in (self.btn_logs, self.btn_start, self.btn_stop, self.btn_restart):
            btn.set_sensitive(enabled)

    def _selected_unit(self) -> str | None:
        model, it = self.tree.get_selection().get_selected()
        if it is None:
            return None
        return str(model.get_value(it, COL_UNIT))

    def refresh(self) -> None:
        items, err = list_services(self._scope)
        self._services = items
        self._populate()
        if err:
            self.status_label.set_text(err)
        else:
            self.status_label.set_text(f"{len(items)} {self._scope} services")

    def _populate(self) -> None:
        q = self.search_entry.get_text().strip().lower()
        state_filter = self.state_combo.get_active_id() or "all"
        self.store.clear()
        for s in self._services:
            if state_filter != "all" and s.active != state_filter:
                continue
            if q and q not in s.unit.lower() and q not in s.description.lower():
                continue
            self.store.append([s.unit, s.active, s.sub, s.load, s.description])

    def _run_action(self, action: str) -> None:
        unit = self._selected_unit()
        if not unit:
            return
        ok, msg = control_service(unit, action, self._scope)
        if ok:
            self.status_label.set_text(f"{action.title()} succeeded: {unit}")
            self.refresh()
        else:
            self.status_label.set_text(f"Failed ({action} {unit}): {msg}")

    def _show_logs(self) -> None:
        unit = self._selected_unit()
        if not unit:
            return
        logs = get_service_logs(unit, self._scope, lines=30)
        parent = self.get_toplevel() if isinstance(self.get_toplevel(), Gtk.Window) else None
        dialog = Gtk.Dialog(title=f"Logs — {unit}", transient_for=parent, flags=Gtk.DialogFlags.MODAL)
        dialog.add_button("Close", Gtk.ResponseType.CLOSE)
        dialog.set_default_size(720, 420)

        view = Gtk.TextView()
        view.set_editable(False)
        view.set_monospace(True)
        view.get_buffer().set_text(logs)

        scroller = Gtk.ScrolledWindow()
        scroller.set_border_width(8)
        scroller.add(view)
        dialog.get_content_area().pack_start(scroller, True, True, 0)
        dialog.show_all()
        dialog.run()
        dialog.destroy()
