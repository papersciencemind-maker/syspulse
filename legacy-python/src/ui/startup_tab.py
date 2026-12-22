"""Startup Apps tab reading/toggling XDG autostart entries."""

from __future__ import annotations

import subprocess
from pathlib import Path

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402

from src.core.startup import USER_AUTOSTART_DIR, list_startup_entries, set_startup_enabled
from src.models import StartupEntry

COL_ID = 0
COL_ENABLED = 1
COL_NAME = 2
COL_SCOPE = 3
COL_COMMAND = 4
COL_COMMENT = 5


class StartupTab(Gtk.Box):
    """Manage ~/.config/autostart and /etc/xdg/autostart applications safely."""

    def __init__(self) -> None:
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        self.set_border_width(8)
        self._entries: dict[str, StartupEntry] = {}

        self._build_toolbar()
        self._build_table()
        self._build_footer()
        self.refresh()

    def _build_toolbar(self) -> None:
        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self.search_entry = Gtk.SearchEntry()
        self.search_entry.set_placeholder_text("Search startup apps…")
        self.search_entry.set_width_chars(20)
        self.search_entry.set_max_width_chars(36)
        self.search_entry.connect("search-changed", lambda *_: self._populate())
        bar.pack_start(self.search_entry, True, True, 0)

        refresh_btn = Gtk.Button(label="Refresh")
        refresh_btn.connect("clicked", lambda *_: self.refresh())
        bar.pack_end(refresh_btn, False, False, 0)

        open_btn = Gtk.Button(label="Open User Folder")
        open_btn.connect("clicked", self._on_open_folder)
        bar.pack_end(open_btn, False, False, 0)

        self.pack_start(bar, False, False, 0)

    def _build_table(self) -> None:
        self.store = Gtk.ListStore(str, bool, str, str, str, str)
        self.tree = Gtk.TreeView(model=self.store)
        self.tree.set_headers_visible(True)

        toggle = Gtk.CellRendererToggle()
        toggle.connect("toggled", self._on_toggled)
        col_en = Gtk.TreeViewColumn("Enabled", toggle, active=COL_ENABLED)
        col_en.set_min_width(72)
        self.tree.append_column(col_en)

        self._add_text_col("Name", COL_NAME, 200, expand=False)
        self._add_text_col("Scope", COL_SCOPE, 80, expand=False)
        self._add_text_col("Command", COL_COMMAND, 260, expand=True)
        self._add_text_col("Description", COL_COMMENT, 180, expand=True)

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

    def _build_footer(self) -> None:
        self.status_label = Gtk.Label(label="")
        self.status_label.set_xalign(0.0)
        self.status_label.get_style_context().add_class("dim-label")
        self.pack_start(self.status_label, False, False, 0)

    def refresh(self) -> None:
        items = list_startup_entries()
        self._entries = {e.id: e for e in items}
        self._populate()
        self.status_label.set_text(
            f"{len(items)} startup entries (changes are saved safely to ~/.config/autostart)"
        )

    def _populate(self) -> None:
        q = self.search_entry.get_text().strip().lower()
        self.store.clear()
        for e in self._entries.values():
            if q and q not in e.name.lower() and q not in e.command.lower() and q not in e.comment.lower():
                continue
            self.store.append([e.id, e.enabled, e.name, e.scope, e.command, e.comment])

    def _on_toggled(self, _renderer: Gtk.CellRendererToggle, path_str: str) -> None:
        it = self.store.get_iter_from_string(path_str)
        if it is None:
            return
        entry_id = self.store.get_value(it, COL_ID)
        current = bool(self.store.get_value(it, COL_ENABLED))
        entry = self._entries.get(entry_id)
        if not entry:
            return
        new_state = not current
        ok, msg = set_startup_enabled(entry, new_state)
        if ok:
            self.status_label.set_text(f"{'Enabled' if new_state else 'Disabled'} '{entry.name}'.")
            self.refresh()
        else:
            self.status_label.set_text(f"Failed: {msg}")

    def _on_open_folder(self, _btn: Gtk.Button) -> None:
        USER_AUTOSTART_DIR.mkdir(parents=True, exist_ok=True)
        try:
            subprocess.Popen(["xdg-open", str(Path(USER_AUTOSTART_DIR))])
        except OSError as exc:
            self.status_label.set_text(f"Could not open folder: {exc}")
