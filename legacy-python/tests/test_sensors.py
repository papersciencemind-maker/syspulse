"""Unit tests for hwmon temperature and battery sysfs readers."""

import tempfile
import unittest
from pathlib import Path

from src.core.sensors import parse_hwmon_temps, read_battery_info


class TestSensors(unittest.TestCase):
    def test_parse_hwmon_prefers_coretemp_over_acpitz(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            hw1 = root / "hwmon1"
            hw1.mkdir()
            (hw1 / "name").write_text("acpitz\n")
            (hw1 / "temp1_input").write_text("71000\n")

            hw2 = root / "hwmon2"
            hw2.mkdir()
            (hw2 / "name").write_text("coretemp\n")
            (hw2 / "temp1_input").write_text("77000\n")

            hw3 = root / "hwmon3"
            hw3.mkdir()
            (hw3 / "name").write_text("nvme\n")
            (hw3 / "temp1_input").write_text("41500\n")

            cpu, nvme, wifi = parse_hwmon_temps(root)
            self.assertEqual(cpu, 77.0)
            self.assertEqual(nvme, 41.5)
            self.assertIsNone(wifi)

    def test_read_battery_info(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bat = root / "BAT0"
            bat.mkdir()
            (bat / "type").write_text("Battery\n")
            (bat / "capacity").write_text("85\n")
            (bat / "status").write_text("Discharging\n")
            (bat / "power_now").write_text("12500000\n")

            pct, status, power_w = read_battery_info(root)
            self.assertEqual(pct, 85)
            self.assertEqual(status, "Discharging")
            self.assertAlmostEqual(power_w, 12.5)


if __name__ == "__main__":
    unittest.main()
