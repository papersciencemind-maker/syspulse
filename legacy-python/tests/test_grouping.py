"""Unit tests for DesktopAppIndex and process grouping heuristics."""

import unittest

from src.core.desktop_apps import DesktopApp, DesktopAppIndex
from src.core.processes import resolve_app_group


class _FakeDesktopIndex(DesktopAppIndex):
    def __init__(self, apps):
        self._by_exec = {a.exec_name: a for a in apps}
        self._by_id = {a.desktop_id: a for a in apps}


class TestGrouping(unittest.TestCase):
    def setUp(self):
        self.index = _FakeDesktopIndex(
            [
                DesktopApp(
                    name="Mozilla Firefox",
                    icon="firefox",
                    exec_name="firefox",
                    desktop_id="firefox",
                ),
            ]
        )

    def test_direct_desktop_match(self):
        proc_map = {100: (1, "firefox", "/usr/lib/firefox/firefox", "firefox")}
        key, label, icon, is_app = resolve_app_group(
            100, 1, "firefox", "/usr/lib/firefox/firefox", "firefox", self.index, proc_map
        )
        self.assertTrue(is_app)
        self.assertEqual(key, "app:firefox")
        self.assertEqual(label, "Mozilla Firefox")
        self.assertEqual(icon, "firefox")

    def test_child_inherits_parent_group(self):
        proc_map = {
            100: (1, "firefox", "/usr/lib/firefox/firefox", "firefox"),
            101: (100, "Isolated Web Co", "/usr/lib/firefox/firefox-bin", "firefox-bin -contentproc"),
        }
        key, label, _, is_app = resolve_app_group(
            101, 100, "Isolated Web Co", "/usr/lib/firefox/firefox-bin", "firefox-bin -contentproc", self.index, proc_map
        )
        self.assertTrue(is_app)
        self.assertEqual(key, "app:firefox")
        self.assertEqual(label, "Mozilla Firefox")

    def test_unknown_background_process(self):
        proc_map = {50: (1, "systemd-journald", "/lib/systemd/systemd-journald", "")}
        key, label, _, is_app = resolve_app_group(
            50, 1, "systemd-journald", "/lib/systemd/systemd-journald", "", self.index, proc_map
        )
        self.assertFalse(is_app)
        self.assertTrue(key.startswith("bg:"))
        self.assertEqual(label, "systemd-journald")


if __name__ == "__main__":
    unittest.main()
