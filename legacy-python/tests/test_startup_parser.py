"""Unit tests for XDG autostart .desktop parsing."""

import tempfile
import unittest
from pathlib import Path

from src.core.startup import parse_autostart_file


class TestStartupParser(unittest.TestCase):
    def test_enabled_entry(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "demo.desktop"
            p.write_text(
                "[Desktop Entry]\nType=Application\nName=Demo App\nExec=/usr/bin/demo\nComment=Starts demo\n",
                encoding="utf-8",
            )
            entry = parse_autostart_file(p, "user")
            self.assertIsNotNone(entry)
            self.assertTrue(entry.enabled)
            self.assertEqual(entry.name, "Demo App")
            self.assertEqual(entry.command, "/usr/bin/demo")

    def test_disabled_by_hidden_or_gnome_flag(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "off.desktop"
            p.write_text(
                "[Desktop Entry]\nName=Off App\nExec=/bin/true\nX-GNOME-Autostart-enabled=false\n",
                encoding="utf-8",
            )
            entry = parse_autostart_file(p, "system")
            self.assertIsNotNone(entry)
            self.assertFalse(entry.enabled)


if __name__ == "__main__":
    unittest.main()
