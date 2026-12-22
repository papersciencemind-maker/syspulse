"""Unit tests for CPU delta and formatting helpers."""

import unittest

from src.core.actions import format_bytes, format_rate, format_uptime
from src.core.cpu_mem import compute_cpu_percent
from src.core.processes import compute_process_cpu_percent


class TestCpuDelta(unittest.TestCase):
    def test_total_cpu_percent_normal(self):
        prev = (100, 0, 50, 800, 50, 0, 0, 0)  # total=1000, idle=850
        curr = (150, 0, 100, 1700, 50, 0, 0, 0)  # total=2000, idle=1750 -> busy=100/1000=10%
        self.assertAlmostEqual(compute_cpu_percent(prev, curr), 10.0, places=3)

    def test_total_cpu_percent_zero_delta(self):
        sample = (100, 0, 50, 800, 50, 0, 0, 0)
        self.assertEqual(compute_cpu_percent(sample, sample), 0.0)

    def test_process_cpu_solaris_mode(self):
        # 2.0s CPU time over 1.0s wall time on 8 cores => 25% in Solaris mode
        pct = compute_process_cpu_percent(10.0, 12.0, elapsed_sec=1.0, logical_cores=8, solaris_mode=True)
        self.assertAlmostEqual(pct, 25.0, places=3)

    def test_process_cpu_irix_mode(self):
        pct = compute_process_cpu_percent(10.0, 12.0, elapsed_sec=1.0, logical_cores=8, solaris_mode=False)
        self.assertAlmostEqual(pct, 200.0, places=3)

    def test_process_cpu_negative_delta_clamped(self):
        self.assertEqual(compute_process_cpu_percent(5.0, 4.0, elapsed_sec=1.0, logical_cores=4), 0.0)

    def test_formatters(self):
        self.assertEqual(format_bytes(0), "0 B")
        self.assertEqual(format_bytes(2048), "2 KB")
        self.assertEqual(format_bytes(5 * 1024 * 1024), "5.0 MB")
        self.assertEqual(format_bytes(3 * 1024 ** 3), "3.00 GB")
        self.assertEqual(format_rate(None), "—")
        self.assertEqual(format_rate(512), "512 B/s")
        self.assertEqual(format_uptime(3661), "01:01:01")
        self.assertEqual(format_uptime(90061), "1d 01:01:01")


if __name__ == "__main__":
    unittest.main()
